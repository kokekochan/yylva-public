//! Persistent run, review, attention, and usage state.
//!
//! All mutations are revisioned and journaled. Callers pass a timestamp so
//! tests can use a deterministic clock.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use yylva_core::*;

pub type Result<T> = std::result::Result<T, String>;

fn encode<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

fn decode<T: for<'de> serde::Deserialize<'de>>(value: String) -> Result<T> {
    serde_json::from_str(&value).map_err(|error| error.to_string())
}

fn encode_enum<T: serde::Serialize>(value: &T) -> Result<String> {
    match serde_json::to_value(value).map_err(|error| error.to_string())? {
        Value::String(value) => Ok(value),
        other => Ok(other.to_string()),
    }
}

fn decode_enum<T: for<'de> serde::Deserialize<'de>>(value: &str) -> Option<T> {
    serde_json::from_str(value)
        .ok()
        .or_else(|| serde_json::from_value(Value::String(value.to_owned())).ok())
}

fn sql_u64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn sql_opt_u64(value: Option<u64>) -> Option<i64> {
    value.map(sql_u64)
}

pub fn create_run(connection: &Connection, run: &Run) -> Result<()> {
    connection
        .execute(
            "INSERT INTO runs(id, kind, goal, workspace, session_id, status, created_at,
             mode, phase, revision, generation, repository_root, base_head, base_tree,
             dirty_snapshot, roles, budget, concurrency, max_attempts, plan,
             approved_revision, result, error, updated_at)
             VALUES (?1, ?2, ?3, ?4, '', ?5, ?6, ?2, ?7, ?8, ?9, ?10, ?11, ?12,
             ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
            params![
                run.id,
                run.mode,
                run.goal,
                run.workspace,
                encode_enum(&run.status)?,
                run.created_at,
                run.phase,
                sql_u64(run.revision),
                sql_u64(run.generation),
                run.repository_root,
                run.base_head,
                run.base_tree,
                run.dirty_snapshot,
                encode(&run.roles)?,
                sql_u64(run.budget),
                run.concurrency,
                run.max_attempts,
                run.plan.as_ref().map(encode).transpose()?,
                sql_opt_u64(run.approved_revision),
                run.result,
                run.error,
                run.updated_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    for task in &run.tasks {
        save_task(connection, &run.id, task)?;
    }
    for session in &run.sessions {
        save_run_session(connection, &run.id, session)?;
    }
    Ok(())
}

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let status: String = row.get("status")?;
    let roles: String = row.get("roles")?;
    let plan: Option<String> = row.get("plan")?;
    Ok(Run {
        id: row.get("id")?,
        goal: row.get("goal")?,
        mode: row.get("mode")?,
        status: decode_enum(&status).unwrap_or(RunStatus::Failed),
        phase: row.get("phase")?,
        revision: row.get::<_, i64>("revision")? as u64,
        generation: row.get::<_, i64>("generation")? as u64,
        workspace: row.get("workspace")?,
        repository_root: row.get("repository_root")?,
        base_head: row.get("base_head")?,
        base_tree: row.get("base_tree")?,
        dirty_snapshot: row.get("dirty_snapshot")?,
        roles: serde_json::from_str(&roles).unwrap_or_default(),
        budget: row.get::<_, i64>("budget")? as u64,
        concurrency: row.get::<_, i64>("concurrency")? as u32,
        max_attempts: row.get::<_, i64>("max_attempts")? as u32,
        plan: plan.and_then(|value| serde_json::from_str(&value).ok()),
        tasks: Vec::new(),
        sessions: Vec::new(),
        approved_revision: row
            .get::<_, Option<i64>>("approved_revision")?
            .map(|value| value as u64),
        result: row.get("result")?,
        error: row.get("error")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub fn get_run(connection: &Connection, id: &str) -> Result<Option<Run>> {
    let mut run = connection
        .query_row("SELECT * FROM runs WHERE id = ?1", [id], run_from_row)
        .optional()
        .map_err(|error| error.to_string())?;
    if let Some(run) = &mut run {
        run.tasks = list_tasks(connection, id)?;
        run.sessions = list_run_sessions(connection, id)?;
    }
    Ok(run)
}

pub fn list_runs(connection: &Connection, limit: u32) -> Result<Vec<Run>> {
    let mut statement = connection
        .prepare("SELECT id FROM runs ORDER BY updated_at DESC LIMIT ?1")
        .map_err(|error| error.to_string())?;
    let ids = statement
        .query_map([limit.clamp(1, 500)], |row| row.get::<_, String>(0))
        .map_err(|error| error.to_string())?;
    let mut runs = Vec::new();
    for id in ids {
        if let Some(run) = get_run(connection, &id.map_err(|error| error.to_string())?)? {
            runs.push(run);
        }
    }
    Ok(runs)
}

// Management and scheduling must filter by state before applying any
// history limit. Never hydrate the tasks and sessions of every old run.
const ACTIVE_RUN: &str = "status NOT IN ('done', 'failed', 'cancelled')";

pub fn schedulable_ids(connection: &Connection) -> Result<Vec<String>> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT id FROM runs WHERE {ACTIVE_RUN} AND status != 'paused'
             ORDER BY updated_at, id"
        ))
        .map_err(|error| error.to_string())?;
    statement
        .query_map([], |row| row.get(0))
        .and_then(|rows| rows.collect())
        .map_err(|error| error.to_string())
}

pub fn manager_snapshot(connection: &mut Connection) -> rusqlite::Result<ManagerListResponse> {
    let tx = connection.transaction()?;
    let cards = |condition: &str, limit: i64| -> rusqlite::Result<Vec<ManagerRunCard>> {
        let mut statement = tx.prepare(&format!(
            "SELECT id, mode, workspace, status, revision, generation, goal, updated_at
             FROM runs WHERE {condition} ORDER BY updated_at DESC, id LIMIT ?1"
        ))?;
        statement
            .query_map([limit], |row| {
                Ok(ManagerRunCard {
                    id: row.get("id")?,
                    mode: row.get("mode")?,
                    workspace: row.get("workspace")?,
                    status: row.get("status")?,
                    revision: row.get::<_, i64>("revision")? as u64,
                    generation: row.get::<_, i64>("generation")? as u64,
                    goal: row.get("goal")?,
                    updated_at: row.get("updated_at")?,
                })
            })?
            .collect()
    };
    let snapshot = ManagerListResponse {
        active: cards(ACTIVE_RUN, -1)?,
        completed: cards(&format!("NOT ({ACTIVE_RUN})"), 50)?,
        inbox_count: tx.query_row(
            "SELECT COUNT(*) FROM attention_items WHERE status = 'open'",
            [],
            |row| row.get::<_, i64>(0).map(|n| n as usize),
        )?,
    };
    tx.commit()?;
    Ok(snapshot)
}

pub fn update_run(connection: &Connection, run: &Run) -> Result<()> {
    // The optimistic revision and its task/session snapshot are indivisible.
    // Approval and dispatch callers already own the surrounding transaction.
    if !connection.is_autocommit() {
        return update_run_rows(connection, run);
    }
    let tx = connection
        .unchecked_transaction()
        .map_err(|e| e.to_string())?;
    update_run_rows(&tx, run)?;
    tx.commit().map_err(|e| e.to_string())
}

fn update_run_rows(connection: &Connection, run: &Run) -> Result<()> {
    let changed = connection
        .execute(
            "UPDATE runs SET status=?2, phase=?3, revision=?4, generation=?5,
             repository_root=?6, base_head=?7, base_tree=?8, dirty_snapshot=?9,
             roles=?10, budget=?11, concurrency=?12, max_attempts=?13, plan=?14,
             approved_revision=?15, result=?16, error=?17, updated_at=?18
             WHERE id=?1 AND revision=?19",
            params![
                run.id,
                encode_enum(&run.status)?,
                run.phase,
                sql_u64(run.revision),
                sql_u64(run.generation),
                run.repository_root,
                run.base_head,
                run.base_tree,
                run.dirty_snapshot,
                encode(&run.roles)?,
                sql_u64(run.budget),
                run.concurrency,
                run.max_attempts,
                run.plan.as_ref().map(encode).transpose()?,
                sql_opt_u64(run.approved_revision),
                run.result,
                run.error,
                run.updated_at,
                sql_u64(run.revision.saturating_sub(1)),
            ],
        )
        .map_err(|error| error.to_string())?;
    if changed == 0 {
        return Err(format!("run revision conflict: {}", run.id));
    }
    for task in &run.tasks {
        save_task(connection, &run.id, task)?;
        // Close only the matching worker attempt. Prior generations and retries
        // have independent worktrees, even for the same task.
        if !task.worktree_id.is_empty() {
            let status = match (run.status, task.status) {
                (RunStatus::Cancelled | RunStatus::Paused, _) => AttemptStatus::Cancelled,
                (_, TaskStatus::Done) => AttemptStatus::Done,
                (_, TaskStatus::Failed | TaskStatus::Pending) => AttemptStatus::Failed,
                _ => continue,
            };
            connection
                .execute(
                    "UPDATE attempts SET status=?4,finished_at=?5
                 WHERE run_id=?1 AND task_id=?2 AND worktree_id=?3 AND status='running'",
                    params![
                        run.id,
                        task.id,
                        task.worktree_id,
                        encode_enum(&status)?,
                        run.updated_at
                    ],
                )
                .map_err(|e| e.to_string())?;
        }
    }
    for session in &run.sessions {
        save_run_session(connection, &run.id, session)?;
    }
    Ok(())
}

pub fn save_task(connection: &Connection, run_id: &str, task: &Task) -> Result<()> {
    connection
        .execute(
            "INSERT INTO tasks(run_id, id, title, description, depends, files, acceptance,
             role, status, attempts, verify_attempts, session_id, worktree_id, result,
             verdict, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11,
             ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(run_id, id) DO UPDATE SET title=excluded.title,
             description=excluded.description, depends=excluded.depends,
             files=excluded.files, acceptance=excluded.acceptance, role=excluded.role,
             status=excluded.status, attempts=excluded.attempts,
             verify_attempts=excluded.verify_attempts, session_id=excluded.session_id,
             worktree_id=excluded.worktree_id, result=excluded.result,
             verdict=excluded.verdict, error=excluded.error",
            params![
                run_id,
                task.id,
                task.title,
                task.description,
                encode(&task.depends)?,
                encode(&task.files)?,
                encode(&task.acceptance)?,
                task.role,
                encode_enum(&task.status)?,
                task.attempts,
                task.verify_attempts,
                task.session_id,
                task.worktree_id,
                task.result,
                task.verdict,
                task.error,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn list_tasks(connection: &Connection, run_id: &str) -> Result<Vec<Task>> {
    let mut statement = connection
        .prepare("SELECT * FROM tasks WHERE run_id = ?1 ORDER BY rowid")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([run_id], |row| {
            let depends: String = row.get("depends")?;
            let files: String = row.get("files")?;
            let acceptance: String = row.get("acceptance")?;
            let status: String = row.get("status")?;
            Ok(Task {
                id: row.get("id")?,
                title: row.get("title")?,
                description: row.get("description")?,
                depends: serde_json::from_str(&depends).unwrap_or_default(),
                files: serde_json::from_str(&files).unwrap_or_default(),
                acceptance: serde_json::from_str(&acceptance).unwrap_or_default(),
                role: row.get("role")?,
                status: decode_enum(&status).unwrap_or(TaskStatus::Pending),
                attempts: row.get::<_, i64>("attempts")? as u32,
                verify_attempts: row.get::<_, i64>("verify_attempts")? as u32,
                session_id: row.get("session_id")?,
                worktree_id: row.get("worktree_id")?,
                result: row.get("result")?,
                verdict: row.get("verdict")?,
                error: row.get("error")?,
            })
        })
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn save_run_session(connection: &Connection, run_id: &str, session: &RunSession) -> Result<()> {
    connection
        .execute(
            "INSERT INTO run_sessions(session_id, run_id, purpose, task_id, attempt,
             generation, device_id, model, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(session_id) DO UPDATE SET purpose=excluded.purpose,
             task_id=excluded.task_id, attempt=excluded.attempt,
             generation=excluded.generation, device_id=excluded.device_id,
             model=excluded.model",
            params![
                session.session_id,
                run_id,
                encode_enum(&session.purpose)?,
                session.task_id,
                session.attempt,
                sql_u64(session.generation),
                session.device_id,
                session.model,
                session.created_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn list_run_sessions(connection: &Connection, run_id: &str) -> Result<Vec<RunSession>> {
    let mut statement = connection
        .prepare("SELECT * FROM run_sessions WHERE run_id = ?1 ORDER BY created_at")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([run_id], |row| {
            let purpose: String = row.get("purpose")?;
            Ok(RunSession {
                session_id: row.get("session_id")?,
                purpose: decode_enum(&purpose).unwrap_or(SessionPurpose::Execute),
                task_id: row.get("task_id")?,
                attempt: row.get::<_, i64>("attempt")? as u32,
                generation: row.get::<_, i64>("generation")? as u64,
                device_id: row.get("device_id")?,
                model: row.get("model")?,
                created_at: row.get("created_at")?,
            })
        })
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn require_approval(connection: &Connection, run: &Run) -> Result<()> {
    let plan = run.plan.as_ref().ok_or("run has no plan")?;
    if run.approved_revision != Some(plan.revision) || validate_run_plan(run)? != plan.graph_hash {
        return Err("plan approval mismatch".into());
    }
    let approved: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM approvals WHERE run_id=?1 AND plan_revision=?2
             AND graph_hash=?3 AND generation=?4)",
            params![
                run.id,
                sql_u64(plan.revision),
                plan.graph_hash,
                sql_u64(run.generation)
            ],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if !approved {
        return Err("missing or stale plan approval conflict".into());
    }
    Ok(())
}

pub fn resolve_approval_attention(
    connection: &Connection,
    run_id: &str,
    now: Timestamp,
) -> Result<()> {
    connection
        .execute(
            "UPDATE attention_items SET status='resolved', resolved_at=?2, snoozed_until=0
         WHERE run_id=?1 AND kind='approval' AND status!='resolved'",
            params![run_id, now],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn approve_plan(
    connection: &mut Connection,
    run_id: &str,
    expected_revision: Revision,
    graph_hash: &str,
    generation: u64,
    now: Timestamp,
) -> Result<Approval> {
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    let run = get_run(&transaction, run_id)?.ok_or_else(|| "run not found".to_owned())?;
    if run.revision != expected_revision {
        return Err(format!(
            "run revision conflict: expected {expected_revision}, current {}",
            run.revision
        ));
    }
    if run.generation != generation {
        return Err("run generation changed".to_owned());
    }
    let plan = run
        .plan
        .as_ref()
        .ok_or_else(|| "run has no plan".to_owned())?;
    if plan.graph_hash != graph_hash || validate_run_plan(&run)? != graph_hash {
        return Err("plan graph hash mismatch".to_owned());
    }
    if run.status != RunStatus::AwaitingApproval {
        return Err(format!("run cannot be approved from {:?}", run.status));
    }
    let plan_revision = plan.revision;
    let plan_graph_hash = plan.graph_hash.clone();
    let approval = Approval {
        run_id: run_id.to_owned(),
        plan_revision,
        graph_hash: plan_graph_hash,
        generation,
        approved_at: now,
    };
    transaction
        .execute(
            "INSERT INTO approvals(run_id, plan_revision, graph_hash, generation, approved_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(run_id) DO UPDATE SET plan_revision=excluded.plan_revision,
             graph_hash=excluded.graph_hash, generation=excluded.generation,
             approved_at=excluded.approved_at",
            params![
                approval.run_id,
                sql_u64(approval.plan_revision),
                approval.graph_hash,
                sql_u64(approval.generation),
                approval.approved_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    let mut updated = run;
    updated.status = RunStatus::Running;
    updated.phase = "execute".into();
    updated.approved_revision = Some(plan_revision);
    updated.revision += 1;
    updated.updated_at = now;
    update_run(&transaction, &updated)?;
    resolve_approval_attention(&transaction, run_id, now)?;
    append_event(
        &transaction,
        run_id,
        "run.approved",
        &serde_json::json!({"generation":generation,"plan_revision":plan_revision,"graph_hash":graph_hash}),
        now,
    )?;
    transaction.commit().map_err(|error| error.to_string())?;
    Ok(approval)
}

pub fn append_event(
    connection: &Connection,
    run_id: &str,
    kind: &str,
    data: &Value,
    at: Timestamp,
) -> Result<u64> {
    connection
        .execute(
            "INSERT INTO events(run_id, kind, data, at) VALUES (?1, ?2, ?3, ?4)",
            params![run_id, kind, encode(data)?, at],
        )
        .map_err(|error| error.to_string())?;
    let sequence = connection.last_insert_rowid();
    u64::try_from(sequence).map_err(|_| "invalid event sequence".to_owned())
}

pub fn list_events(
    connection: &Connection,
    run_id: &str,
    after: u64,
    limit: u32,
) -> Result<Vec<EventEnvelope>> {
    let mut statement = connection
        .prepare(
            "SELECT sequence, kind, data, at FROM events
             WHERE run_id = ?1 AND sequence > ?2 ORDER BY sequence LIMIT ?3",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(
            params![run_id, sql_u64(after), limit.clamp(1, 1000)],
            |row| {
                let data: String = row.get("data")?;
                Ok(EventEnvelope {
                    sequence: row.get::<_, i64>("sequence")? as u64,
                    kind: row.get("kind")?,
                    data: serde_json::from_str(&data).unwrap_or(Value::Null),
                    at: row.get("at")?,
                })
            },
        )
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn save_attempt(connection: &Connection, attempt: &Attempt) -> Result<()> {
    connection
        .execute(
            "INSERT INTO attempts(id, run_id, task_id, generation, session_id, worktree_id,
             base_tree, status, started_at, finished_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status,
             session_id=excluded.session_id, worktree_id=excluded.worktree_id,
             finished_at=excluded.finished_at",
            params![
                attempt.id,
                attempt.run_id,
                attempt.task_id,
                sql_u64(attempt.generation),
                attempt.session_id,
                attempt.worktree_id,
                attempt.base_tree,
                encode_enum(&attempt.status)?,
                attempt.started_at,
                attempt.finished_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn save_worktree(connection: &Connection, worktree: &Worktree) -> Result<()> {
    connection
        .execute(
            "INSERT INTO worktrees(id, run_id, task_id, path, branch, base_head, base_tree,
             status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, path=excluded.path",
            params![
                worktree.id,
                worktree.run_id,
                worktree.task_id,
                worktree.path,
                worktree.branch,
                worktree.base_head,
                worktree.base_tree,
                worktree.status,
                worktree.created_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn worktree_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Worktree> {
    Ok(Worktree {
        id: row.get("id")?,
        run_id: row.get("run_id")?,
        task_id: row.get("task_id")?,
        path: row.get("path")?,
        branch: row.get("branch")?,
        base_head: row.get("base_head")?,
        base_tree: row.get("base_tree")?,
        status: row.get("status")?,
        created_at: row.get("created_at")?,
    })
}

pub fn get_worktree(connection: &Connection, id: &str) -> Result<Option<Worktree>> {
    connection
        .query_row(
            "SELECT * FROM worktrees WHERE id = ?1",
            [id],
            worktree_from_row,
        )
        .optional()
        .map_err(|error| error.to_string())
}

pub fn list_worktrees(connection: &Connection, run_id: &str) -> Result<Vec<Worktree>> {
    let mut statement = connection
        .prepare("SELECT * FROM worktrees WHERE run_id = ?1 ORDER BY created_at, rowid")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([run_id], worktree_from_row)
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn save_check(connection: &Connection, check: &CheckResult) -> Result<()> {
    connection
        .execute(
            "INSERT INTO checks(id, run_id, task_id, tree_hash, command, status, output,
             started_at, finished_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, output=excluded.output,
             finished_at=excluded.finished_at",
            params![
                check.id,
                check.run_id,
                check.task_id,
                check.tree_hash,
                check.command,
                encode_enum(&check.status)?,
                check.output,
                check.started_at,
                check.finished_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn list_checks(connection: &Connection, run_id: &str) -> Result<Vec<CheckResult>> {
    let mut statement = connection
        .prepare("SELECT * FROM checks WHERE run_id = ?1 ORDER BY started_at, rowid")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([run_id], |row| {
            let status: String = row.get("status")?;
            Ok(CheckResult {
                id: row.get("id")?,
                run_id: row.get("run_id")?,
                task_id: row.get("task_id")?,
                tree_hash: row.get("tree_hash")?,
                command: row.get("command")?,
                status: decode_enum(&status).unwrap_or(CheckStatusKind::Pending),
                output: row.get("output")?,
                started_at: row.get("started_at")?,
                finished_at: row.get("finished_at")?,
            })
        })
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn save_artifact(connection: &Connection, artifact: &Artifact) -> Result<()> {
    connection
        .execute(
            "INSERT INTO artifacts(id, run_id, task_id, kind, name, path, metadata, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET path=excluded.path, metadata=excluded.metadata",
            params![
                artifact.id,
                artifact.run_id,
                artifact.task_id,
                artifact.kind,
                artifact.name,
                artifact.path,
                encode(&artifact.metadata)?,
                artifact.created_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn artifact_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Artifact> {
    let metadata: String = row.get("metadata")?;
    Ok(Artifact {
        id: row.get("id")?,
        run_id: row.get("run_id")?,
        task_id: row.get("task_id")?,
        kind: row.get("kind")?,
        name: row.get("name")?,
        path: row.get("path")?,
        metadata: serde_json::from_str(&metadata).unwrap_or(Value::Object(Default::default())),
        created_at: row.get("created_at")?,
    })
}

pub fn get_artifact(connection: &Connection, id: &str) -> Result<Option<Artifact>> {
    connection
        .query_row(
            "SELECT * FROM artifacts WHERE id = ?1",
            [id],
            artifact_from_row,
        )
        .optional()
        .map_err(|error| error.to_string())
}

pub fn list_artifacts(connection: &Connection, run_id: &str) -> Result<Vec<Artifact>> {
    let mut statement = connection
        .prepare("SELECT * FROM artifacts WHERE run_id = ?1 ORDER BY created_at, rowid")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([run_id], artifact_from_row)
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn save_review(connection: &Connection, review: &Review) -> Result<()> {
    connection
        .execute(
            "INSERT INTO reviews(id, run_id, tree_hash, status, title, summary, created_at,
             updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, title=excluded.title,
             summary=excluded.summary, updated_at=excluded.updated_at",
            params![
                review.id,
                review.run_id,
                review.tree_hash,
                encode_enum(&review.status)?,
                review.title,
                review.summary,
                review.created_at,
                review.updated_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    for comment in &review.comments {
        save_review_comment(connection, comment)?;
    }
    Ok(())
}

pub fn save_review_comment(connection: &Connection, comment: &ReviewComment) -> Result<()> {
    connection
        .execute(
            "INSERT INTO review_comments(id, review_id, path, line, body, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET body=excluded.body, status=excluded.status",
            params![
                comment.id,
                comment.review_id,
                comment.path,
                comment.line,
                comment.body,
                comment.status,
                comment.created_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn get_review(connection: &Connection, id: &str) -> Result<Option<Review>> {
    let mut review = connection
        .query_row("SELECT * FROM reviews WHERE id = ?1", [id], |row| {
            let status: String = row.get("status")?;
            Ok(Review {
                id: row.get("id")?,
                run_id: row.get("run_id")?,
                tree_hash: row.get("tree_hash")?,
                status: decode_enum(&status).unwrap_or(ReviewStatus::Open),
                title: row.get("title")?,
                summary: row.get("summary")?,
                comments: Vec::new(),
                created_at: row.get("created_at")?,
                updated_at: row.get("updated_at")?,
            })
        })
        .optional()
        .map_err(|error| error.to_string())?;
    if let Some(review) = &mut review {
        let mut statement = connection
            .prepare("SELECT * FROM review_comments WHERE review_id = ?1 ORDER BY created_at")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([id], |row| {
                Ok(ReviewComment {
                    id: row.get("id")?,
                    review_id: row.get("review_id")?,
                    path: row.get("path")?,
                    line: row.get::<_, i64>("line")? as u32,
                    body: row.get("body")?,
                    status: row.get("status")?,
                    created_at: row.get("created_at")?,
                })
            })
            .map_err(|error| error.to_string())?;
        review.comments = rows
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
    }
    Ok(review)
}

pub fn list_reviews(connection: &Connection, run_id: &str) -> Result<Vec<Review>> {
    let mut statement = connection
        .prepare("SELECT id FROM reviews WHERE run_id = ?1 ORDER BY created_at DESC, rowid DESC")
        .map_err(|error| error.to_string())?;
    let ids = statement
        .query_map([run_id], |row| row.get::<_, String>(0))
        .map_err(|error| error.to_string())?;
    let mut reviews = Vec::new();
    for id in ids {
        if let Some(review) = get_review(connection, &id.map_err(|error| error.to_string())?)? {
            reviews.push(review);
        }
    }
    Ok(reviews)
}

pub fn save_attention(connection: &Connection, item: &AttentionItem) -> Result<()> {
    connection
        .execute(
            "INSERT INTO attention_items(id, kind, title, body, run_id, task_id, status,
             snoozed_until, created_at, resolved_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status,
             snoozed_until=excluded.snoozed_until, resolved_at=excluded.resolved_at",
            params![
                item.id,
                item.kind,
                item.title,
                item.body,
                item.run_id,
                item.task_id,
                encode_enum(&item.status)?,
                item.snoozed_until,
                item.created_at,
                item.resolved_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn list_attention(
    connection: &Connection,
    include_resolved: bool,
    limit: u32,
) -> Result<Vec<AttentionItem>> {
    // Bound history only. Both inbox display and action lookups need access
    // to all unresolved items, regardless of newer resolved or snoozed rows.
    let sql = "SELECT * FROM attention_items WHERE status != 'resolved'
               UNION ALL SELECT * FROM (
                   SELECT * FROM attention_items WHERE status = 'resolved'
                   ORDER BY created_at DESC, id LIMIT ?1
               ) ORDER BY created_at DESC, id";
    let history_limit = if include_resolved {
        limit.clamp(1, 500)
    } else {
        0
    };
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([history_limit], |row| {
            let status: String = row.get("status")?;
            Ok(AttentionItem {
                id: row.get("id")?,
                kind: row.get("kind")?,
                title: row.get("title")?,
                body: row.get("body")?,
                run_id: row.get("run_id")?,
                task_id: row.get("task_id")?,
                status: decode_enum(&status).unwrap_or(AttentionStatus::Open),
                snoozed_until: row.get("snoozed_until")?,
                created_at: row.get("created_at")?,
                resolved_at: row.get("resolved_at")?,
            })
        })
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn save_usage(connection: &Connection, snapshot: &UsageSnapshot) -> Result<()> {
    connection
        .execute(
            "INSERT INTO usage_records(source, provider_id, account_id, collected_at, stale, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(source, provider_id, account_id) DO UPDATE SET
             collected_at=excluded.collected_at, stale=excluded.stale, payload=excluded.payload
             WHERE excluded.collected_at >= usage_records.collected_at",
            params![
                snapshot.source,
                snapshot.provider_id,
                snapshot.account_id,
                snapshot.collected_at,
                snapshot.stale as i64,
                encode(snapshot)?,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn list_usage(connection: &Connection) -> Result<Vec<UsageSnapshot>> {
    let mut statement = connection
        .prepare("SELECT payload FROM usage_records ORDER BY provider_id, account_id")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| error.to_string())?;
    rows.map(|row| decode(row.map_err(|error| error.to_string())?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(id: &str) -> Run {
        let mut run = Run {
            id: id.to_owned(),
            goal: "goal".to_owned(),
            mode: "team".to_owned(),
            status: RunStatus::AwaitingApproval,
            phase: "scope".to_owned(),
            revision: 1,
            generation: 0,
            workspace: "/tmp/project".to_owned(),
            repository_root: "/tmp/project".to_owned(),
            base_head: "head".to_owned(),
            base_tree: "tree".to_owned(),
            dirty_snapshot: String::new(),
            roles: RoleAssignment::default(),
            budget: 0,
            concurrency: 2,
            max_attempts: 2,
            plan: None,
            tasks: Vec::new(),
            sessions: Vec::new(),
            approved_revision: None,
            result: String::new(),
            error: String::new(),
            created_at: 1,
            updated_at: 1,
        };
        run.plan = Some(Plan {
            goal: "goal".to_owned(),
            notes: String::new(),
            acceptance: Vec::new(),
            tasks: vec![TaskSpec {
                id: "task-1".to_owned(),
                title: "Task".to_owned(),
                description: String::new(),
                depends: Vec::new(),
                files: Vec::new(),
                acceptance: Vec::new(),
                role: "executor".to_owned(),
            }],
            revision: 1,
            graph_hash: String::new(),
        });
        run.plan.as_mut().unwrap().graph_hash =
            validate_task_graph(&run.plan.as_ref().unwrap().tasks).unwrap();
        run.tasks = vec![Task::from_spec(run.plan.as_ref().unwrap().tasks[0].clone())];
        run
    }

    #[test]
    fn run_round_trips_and_approval_is_atomic() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("yylva.db");
        crate::state::initialize_database(&path).expect("init");
        let mut connection = Connection::open(&path).expect("open");
        let mut run = run("run-1");
        create_run(&connection, &run).expect("create");
        let loaded = get_run(&connection, "run-1").expect("get").expect("run");
        assert_eq!(loaded.tasks.len(), 1);
        let graph = loaded.plan.unwrap().graph_hash;

        let approval = approve_plan(&mut connection, "run-1", 1, &graph, 0, 10).expect("approve");
        assert_eq!(approval.plan_revision, 1);
        let loaded = get_run(&connection, "run-1").expect("get").expect("run");
        assert_eq!(loaded.status, RunStatus::Running);
        require_approval(&connection, &loaded).unwrap();
        assert!(approve_plan(&mut connection, "run-1", 1, &graph, 0, 11).is_err());

        run = loaded;
        run.status = RunStatus::Running;
        run.revision += 1;
        update_run(&connection, &run).expect("update");
        let loaded = get_run(&connection, "run-1").expect("get").expect("run");
        assert_eq!(loaded.status, RunStatus::Running);
        assert_eq!(loaded.revision, 3);
    }

    #[test]
    fn events_attention_and_usage_round_trip() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("yylva.db");
        crate::state::initialize_database(&path).expect("init");
        let connection = Connection::open(&path).expect("open");
        let sequence =
            append_event(&connection, "run-1", "test", &json!({"x": 1}), 5).expect("event");
        assert_eq!(sequence, 1);
        let events = list_events(&connection, "run-1", 0, 10).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data["x"], 1);

        let item = AttentionItem {
            id: "att-1".to_owned(),
            kind: "approval".to_owned(),
            title: "Approve".to_owned(),
            body: String::new(),
            run_id: "run-1".to_owned(),
            task_id: String::new(),
            status: AttentionStatus::Open,
            snoozed_until: 0,
            created_at: 5,
            resolved_at: 0,
        };
        save_attention(&connection, &item).expect("attention");
        assert_eq!(
            list_attention(&connection, false, 10).expect("list").len(),
            1
        );

        let usage = UsageSnapshot {
            source: "test".to_owned(),
            provider_id: "anthropic".to_owned(),
            account_id: String::new(),
            plan: "pro".to_owned(),
            limits: Vec::new(),
            balance: None,
            spend: None,
            tokens: json!({}),
            metadata: json!({}),
            collected_at: 5,
            stale: false,
        };
        save_usage(&connection, &usage).expect("usage");
        assert_eq!(list_usage(&connection).expect("usage").len(), 1);
    }
}
