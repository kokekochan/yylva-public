//! Daemon-owned orchestration: plan, approve, schedule, verify, synthesize.
//!
//! The QML/CLI/TUI clients submit commands to this engine; they never advance
//! the state machine themselves. Every transition is revisioned and journaled.

use crate::backend::ExecutionBackend;
use crate::store;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yylva_core::*;

mod dispatch;

#[cfg(all(test, target_os = "linux"))]
fn crash_point(step: &str) {
    if std::env::var("YYLVA_TEST_SCHEDULER_STEP").as_deref() == Ok(step) {
        std::fs::write("checkpoint", step).unwrap();
        loop {
            std::thread::park();
        }
    }
}

type DispatchLocks = std::collections::HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>;

pub struct RunEngine {
    database: Arc<PathBuf>,
    backend: Arc<dyn ExecutionBackend>,
    git: Arc<dyn GitBackend>,
    clock: Arc<dyn Clock>,
    worktree_root: PathBuf,
    dispatch: std::sync::Mutex<DispatchLocks>,
}

impl RunEngine {
    pub fn new(
        database: Arc<PathBuf>,
        backend: Arc<dyn ExecutionBackend>,
        git: Arc<dyn GitBackend>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            database,
            backend,
            git,
            clock,
            dispatch: Default::default(),
            worktree_root: yylva_core::state_dir().join("worktrees"),
        }
    }

    #[cfg(test)]
    pub fn with_worktree_root(mut self, root: PathBuf) -> Self {
        self.worktree_root = root;
        self
    }

    // A provider launch is asynchronous: a database revision check after the
    // call is too late to prevent two scheduler ticks launching the same task.
    // Serialize dispatch only within a run, and never hold a DB transaction
    // across a provider call.
    async fn dispatch_guard(&self, run_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut dispatch = self.dispatch.lock().expect("run dispatch lock");
            dispatch.retain(|_, entry| entry.strong_count() > 0);
            let entry = dispatch.entry(run_id.to_owned()).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let lock = Arc::new(tokio::sync::Mutex::new(()));
                *entry = Arc::downgrade(&lock);
                lock
            })
        };
        lock.lock_owned().await
    }

    fn connection(&self) -> Result<rusqlite::Connection, String> {
        rusqlite::Connection::open(&*self.database).map_err(|error| error.to_string())
    }

    fn now(&self) -> Timestamp {
        self.clock.now_millis()
    }

    fn bump(run: &mut Run, now: Timestamp) {
        run.revision += 1;
        run.updated_at = now;
    }

    fn append(
        connection: &rusqlite::Connection,
        run_id: &str,
        kind: &str,
        data: &Value,
        at: Timestamp,
    ) {
        let _ = store::append_event(connection, run_id, kind, data, at);
    }

    fn attention(
        connection: &rusqlite::Connection,
        kind: &str,
        title: &str,
        body: &str,
        run_id: &str,
        task_id: &str,
        now: Timestamp,
    ) {
        let item = AttentionItem {
            id: format!("att-{}", uuid::Uuid::new_v4().simple()),
            kind: kind.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            run_id: run_id.to_owned(),
            task_id: task_id.to_owned(),
            status: AttentionStatus::Open,
            snoozed_until: 0,
            created_at: now,
            resolved_at: 0,
        };
        let _ = store::save_attention(connection, &item);
    }

    pub async fn create(&self, spec: RunSpec) -> Result<Run, String> {
        let roles = &spec.roles;
        if [&roles.orchestrator, &roles.executor, &roles.verifier]
            .into_iter()
            .chain(&roles.workers)
            .any(|s| crate::chat::reserved(s))
        {
            return Err("Chat-only connections cannot run tasks. Choose a run provider.".into());
        }
        if spec.goal.trim().is_empty() {
            return Err("run goal is required".to_owned());
        }
        if !matches!(spec.mode.as_str(), "plan" | "pair" | "team" | "boost") {
            return Err(format!("unsupported run mode: {}", spec.mode));
        }
        let workspace = if spec.mode == "plan" {
            crate::workspace_directory(&spec.workspace)?
        } else {
            crate::validate_workspace(&spec.workspace)?
        };
        let now = self.now();
        let mut run = Run {
            id: format!("run-{}", uuid::Uuid::new_v4().simple()),
            goal: spec.goal,
            mode: spec.mode,
            status: RunStatus::Planning,
            phase: "scope".to_owned(),
            revision: 1,
            generation: 0,
            workspace: workspace.to_string_lossy().into_owned(),
            repository_root: spec.repository_root,
            base_head: spec.base_head,
            base_tree: spec.base_tree,
            dirty_snapshot: spec.dirty_snapshot,
            roles: spec.roles,
            budget: spec.budget,
            concurrency: spec.concurrency.clamp(1, 8),
            // Persistent goals can have side effects across several turns.
            // Never replay them automatically after a crash or a quota stop.
            max_attempts: if self.backend.id() == "codex" {
                1
            } else {
                spec.max_attempts.clamp(1, 8)
            },
            plan: None,
            tasks: Vec::new(),
            sessions: Vec::new(),
            approved_revision: None,
            result: String::new(),
            error: String::new(),
            created_at: now,
            updated_at: now,
        };
        if run.mode != "plan" {
            let snapshot = self
                .git
                .snapshot(&workspace)
                .await
                .map_err(|error| format!("workspace must be a Git repository: {error}"))?;
            if snapshot.dirty && std::env::var("YYLVA_ALLOW_DIRTY").as_deref() != Ok("1") {
                return Err(
                    "workspace has uncommitted changes; commit/stash them or set YYLVA_ALLOW_DIRTY=1"
                        .to_owned(),
                );
            }
            run.repository_root = snapshot.root;
            run.base_head = snapshot.head;
            run.base_tree = snapshot.tree;
            run.dirty_snapshot = snapshot.status;
        }
        let connection = self.connection()?;
        store::create_run(&connection, &run)?;
        Self::append(
            &connection,
            &run.id,
            "run.created",
            &json!({"goal": run.goal}),
            now,
        );
        Ok(run)
    }

    pub fn get(&self, run_id: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())
    }

    pub fn schedulable_ids(&self) -> Result<Vec<String>, String> {
        store::schedulable_ids(&self.connection()?)
    }

    pub fn list(&self, limit: u32) -> Result<Vec<Run>, String> {
        let connection = self.connection()?;
        store::list_runs(&connection, limit)
    }

    pub async fn start_plan(&self, run_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        self.start_plan_locked(run_id).await
    }

    async fn start_plan_locked(&self, run_id: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status != RunStatus::Planning {
            return Err("run is not in planning state".to_owned());
        }
        if run
            .sessions
            .iter()
            .any(|session| session.purpose == SessionPurpose::Plan)
        {
            return Ok(run);
        }
        let model = if run.roles.orchestrator.trim().is_empty() {
            None
        } else {
            Some(Value::String(run.roles.orchestrator.clone()))
        };
        let prompt = match run.mode.as_str() {
            "team" | "boost" => Some(orchestration_plan_prompt(&run.goal)),
            "pair" => Some(pair_plan_prompt(&run.goal)),
            _ => None,
        };
        let planning = self
            .backend
            .start_plan_with_model(
                &run.goal,
                Path::new(&run.workspace),
                prompt.as_deref(),
                model,
            )
            .await;
        let plan = planning.map_err(|error| error.message)?;
        run.sessions.push(RunSession {
            session_id: plan.session_id.clone(),
            purpose: SessionPurpose::Plan,
            task_id: String::new(),
            attempt: 0,
            generation: run.generation,
            device_id: "local".to_owned(),
            model: String::new(),
            created_at: self.now(),
        });
        run.phase = "plan".to_owned();
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::append(
            &connection,
            run_id,
            "run.plan_started",
            &json!({"session": plan.session_id}),
            self.now(),
        );
        Ok(run)
    }

    pub fn submit_plan(&self, run_id: &str, text: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status != RunStatus::Planning {
            return Err("run is not planning".to_owned());
        }
        let now = self.now();
        if run.mode == "plan" {
            run.status = RunStatus::Done;
            run.phase = "done".to_owned();
            run.result = text.to_owned();
            Self::bump(&mut run, now);
            store::update_run(&connection, &run)?;
            Self::append(&connection, run_id, "run.completed", &json!({}), now);
            return Ok(run);
        }

        let parsed = if run.mode == "pair" {
            ParsedPlan {
                goal: run.goal.clone(),
                notes: String::new(),
                acceptance: Vec::new(),
                tasks: vec![TaskSpec {
                    id: "execute".to_owned(),
                    title: "Execute plan".to_owned(),
                    description: text.to_owned(),
                    depends: Vec::new(),
                    files: Vec::new(),
                    acceptance: Vec::new(),
                    role: "executor".to_owned(),
                }],
            }
        } else {
            parse_plan(text)?
        };
        let graph_hash = validate_task_graph(&parsed.tasks)?;
        let mut plan = Plan {
            goal: if parsed.goal.is_empty() {
                run.goal.clone()
            } else {
                parsed.goal
            },
            notes: parsed.notes,
            acceptance: parsed.acceptance,
            tasks: parsed.tasks,
            revision: 1,
            graph_hash,
        };
        if run.mode == "pair" && plan.tasks.is_empty() {
            plan.tasks.push(TaskSpec {
                id: "execute".to_owned(),
                title: "Execute plan".to_owned(),
                description: text.to_owned(),
                depends: Vec::new(),
                files: Vec::new(),
                acceptance: Vec::new(),
                role: "executor".to_owned(),
            });
            plan.graph_hash = validate_task_graph(&plan.tasks)?;
        }
        run.tasks = plan.tasks.iter().cloned().map(Task::from_spec).collect();
        run.plan = Some(plan);
        let revision = run.revision + 1;
        self.request_review(
            connection,
            run,
            "run.plan_ready",
            json!({"revision":revision}),
        )
    }

    fn request_review(
        &self,
        mut connection: rusqlite::Connection,
        mut run: Run,
        event: &str,
        data: Value,
    ) -> Result<Run, String> {
        let now = self.now();
        run.status = RunStatus::AwaitingApproval;
        run.phase = "approval".into();
        run.approved_revision = None;
        run.result.clear();
        run.error.clear();
        Self::bump(&mut run, now);
        let tx = connection
            .transaction()
            .map_err(|error| error.to_string())?;
        store::update_run(&tx, &run)?;
        tx.execute("DELETE FROM approvals WHERE run_id=?1", [&run.id])
            .map_err(|error| error.to_string())?;
        store::resolve_approval_attention(&tx, &run.id, now)?;
        store::save_attention(
            &tx,
            &AttentionItem {
                id: format!("att-{}", uuid::Uuid::new_v4().simple()),
                kind: "approval".into(),
                title: "Plan approval required".into(),
                body: run.goal.clone(),
                run_id: run.id.clone(),
                task_id: String::new(),
                status: AttentionStatus::Open,
                snoozed_until: 0,
                created_at: now,
                resolved_at: 0,
            },
        )?;
        store::append_event(&tx, &run.id, event, &data, now)?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok(run)
    }

    pub async fn approve(
        &self,
        run_id: &str,
        expected_revision: Revision,
        graph_hash: &str,
        generation: u64,
    ) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let mut connection = self.connection()?;
        store::approve_plan(
            &mut connection,
            run_id,
            expected_revision,
            graph_hash,
            generation,
            self.now(),
        )?;
        drop(connection);
        #[cfg(all(test, target_os = "linux"))]
        crash_point("approved");
        self.schedule_locked(run_id).await
    }

    fn ready_tasks(run: &Run) -> Vec<Task> {
        let mut ready = Vec::new();
        for task in &run.tasks {
            if task.status != TaskStatus::Pending {
                continue;
            }
            let dependencies_done = task.depends.iter().all(|dependency| {
                run.tasks
                    .iter()
                    .find(|candidate| candidate.id == *dependency)
                    .is_some_and(|candidate| candidate.status == TaskStatus::Done)
            });
            if dependencies_done {
                ready.push(task.clone());
            }
        }
        ready
    }

    pub async fn schedule_ready(&self, run_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        self.schedule_locked(run_id).await
    }

    async fn schedule_locked(&self, run_id: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status != RunStatus::Running {
            return Ok(run);
        }
        store::require_approval(&connection, &run)?;
        if self.recover_dispatch(&connection, &mut run)? {
            return Ok(run);
        }
        if let Some(task) = run.tasks.iter().find(|t| t.status == TaskStatus::Failed) {
            return self.fail_run(run_id, &task.error);
        }
        let running = run
            .tasks
            .iter()
            .filter(|task| matches!(task.status, TaskStatus::Running | TaskStatus::Verifying))
            .count() as u32;
        let capacity = run.concurrency.saturating_sub(running);
        if capacity == 0 {
            return Ok(run);
        }
        let ready = Self::ready_tasks(&run);
        if ready.is_empty() {
            return Ok(run);
        }
        'schedule: for task in ready.into_iter().take(capacity as usize) {
            let mut dependency_worktrees = Vec::new();
            for dependency in &task.depends {
                let dependency_task = run
                    .tasks
                    .iter()
                    .find(|candidate| candidate.id == *dependency)
                    .cloned();
                if let Some(dependency_task) = dependency_task {
                    match store::get_worktree(&connection, &dependency_task.worktree_id)? {
                        Some(worktree) => dependency_worktrees.push(worktree),
                        None => {
                            self.fail_task(
                                &connection,
                                &mut run,
                                &task.id,
                                &format!(
                                    "dependency {} has no persisted worktree",
                                    dependency_task.id
                                ),
                            )?;
                            break 'schedule;
                        }
                    }
                }
            }
            let dependency_integration = if dependency_worktrees.is_empty() {
                None
            } else {
                match self
                    .git
                    .integrate(
                        Path::new(&run.workspace),
                        &run.base_tree,
                        &dependency_worktrees,
                    )
                    .await
                {
                    Ok(diff) => Some(diff),
                    Err(error) => {
                        self.fail_task(&connection, &mut run, &task.id, &error)?;
                        break 'schedule;
                    }
                }
            };
            let idx = run
                .tasks
                .iter()
                .position(|t| t.id == task.id)
                .ok_or("Task disappeared")?;
            self.reserve_dispatch(&connection, &mut run, idx)?;
            #[cfg(all(test, target_os = "linux"))]
            crash_point("reserved");
            let attempt_number = run.tasks[idx].attempts;
            let worktree = if run.repository_root.is_empty() {
                Worktree {
                    id: format!("wt-{}", uuid::Uuid::new_v4().simple()),
                    run_id: run.id.clone(),
                    task_id: task.id.clone(),
                    path: run.workspace.clone(),
                    branch: String::new(),
                    base_head: String::new(),
                    base_tree: String::new(),
                    status: "direct".to_owned(),
                    created_at: self.now(),
                }
            } else {
                let spec = worktree_spec(&self.worktree_root, &run, &task, attempt_number);
                match self.git.create_worktree(&spec).await {
                    Ok(worktree) => worktree,
                    Err(error) => {
                        self.finish_dispatch(&connection, &run, &run.tasks[idx], "failed")?;
                        self.fail_task(&connection, &mut run, &task.id, &error)?;
                        break 'schedule;
                    }
                }
            };
            let mut worktree = worktree;
            run.tasks[idx].worktree_id = worktree.id.clone();
            if let Some(diff) = &dependency_integration {
                let mut failed = false;
                for file in &diff.files {
                    if file.patch.is_empty() {
                        break 'schedule;
                    }
                    if let Err(error) = self
                        .git
                        .apply_patch(Path::new(&worktree.path), &worktree.base_tree, &file.patch)
                        .await
                    {
                        self.finish_dispatch(&connection, &run, &run.tasks[idx], "failed")?;
                        self.fail_task(&connection, &mut run, &task.id, &error)?;
                        failed = true;
                        break;
                    }
                }
                if failed {
                    break 'schedule;
                }
                store::save_check(
                    &connection,
                    &CheckResult {
                        id: format!("check-{}", uuid::Uuid::new_v4().simple()),
                        run_id: run.id.clone(),
                        task_id: task.id.clone(),
                        tree_hash: diff.tree_hash.clone(),
                        command: "integrate dependencies".to_owned(),
                        status: CheckStatusKind::Passed,
                        output: format!("{} file(s)", diff.files.len()),
                        started_at: self.now(),
                        finished_at: self.now(),
                    },
                )?;
                // Only this task's own changes are reviewed relative to the
                // exact tree produced by its completed dependencies.
                worktree.base_tree = diff.tree_hash.clone();
            }
            let mut attempt = Attempt {
                id: format!("att-{}", uuid::Uuid::new_v4().simple()),
                run_id: run.id.clone(),
                task_id: task.id.clone(),
                generation: run.generation,
                session_id: String::new(),
                worktree_id: worktree.id.clone(),
                base_tree: worktree.base_tree.clone(),
                status: AttemptStatus::Running,
                started_at: self.now(),
                finished_at: 0,
            };
            {
                let tx = connection
                    .unchecked_transaction()
                    .map_err(|e| e.to_string())?;
                store::save_worktree(&tx, &worktree)?;
                store::save_attempt(&tx, &attempt)?;
                Self::bump(&mut run, self.now());
                store::update_run(&tx, &run)?;
                tx.commit().map_err(|e| e.to_string())?;
            }
            #[cfg(all(test, target_os = "linux"))]
            crash_point("prepared");
            let prompt = task_prompt(&run, &task);
            let result = self
                .backend
                .execute_task(&run, &task, &worktree, &prompt)
                .await;
            #[cfg(all(test, target_os = "linux"))]
            crash_point("effect");
            let tx = connection
                .unchecked_transaction()
                .map_err(|e| e.to_string())?;
            match result {
                Ok(mut session) => {
                    session.generation = run.generation;
                    session.attempt = attempt_number;
                    attempt.session_id = session.session_id.clone();
                    run.tasks[idx].session_id = session.session_id.clone();
                    run.sessions.push(session);
                    self.finish_dispatch(&tx, &run, &run.tasks[idx], "completed")?;
                    store::append_event(
                        &tx,
                        &run.id,
                        "task.started",
                        &json!({"task":task.id}),
                        self.now(),
                    )?;
                }
                Err(error) => {
                    self.finish_dispatch(&tx, &run, &run.tasks[idx], "failed")?;
                    attempt.status = AttemptStatus::Failed;
                    attempt.finished_at = self.now();
                    if self.backend.id() != "codex" && attempt_number < run.max_attempts {
                        run.tasks[idx].status = TaskStatus::Pending;
                        run.tasks[idx].error = error.message;
                    } else {
                        self.fail_task(&tx, &mut run, &task.id, &error.message)?;
                    }
                }
            }
            store::save_attempt(&tx, &attempt)?;
            #[cfg(all(test, target_os = "linux"))]
            crash_point("result");
            Self::bump(&mut run, self.now());
            store::update_run(&tx, &run)?;
            tx.commit().map_err(|e| e.to_string())?;
            #[cfg(all(test, target_os = "linux"))]
            crash_point("advanced");
            if run.tasks[idx].status == TaskStatus::Failed {
                break;
            }
        }
        if let Some(error) = run
            .tasks
            .iter()
            .find(|task| task.status == TaskStatus::Failed)
            .map(|task| task.error.clone())
        {
            run.status = RunStatus::Failed;
            run.phase = "failed".to_owned();
            run.error = error;
            Self::bump(&mut run, self.now());
            store::update_run(&connection, &run)?;
            Self::attention(
                &connection,
                "failure",
                "Run failed",
                &run.error,
                run_id,
                "",
                self.now(),
            );
            return Ok(run);
        }
        Ok(run)
    }

    fn fail_task(
        &self,
        connection: &rusqlite::Connection,
        run: &mut Run,
        task_id: &str,
        error: &str,
    ) -> Result<(), String> {
        if let Some(task) = run.tasks.iter_mut().find(|task| task.id == task_id) {
            task.status = TaskStatus::Failed;
            task.error = error.to_owned();
        }
        run.error = error.to_owned();
        Self::attention(
            connection,
            "failure",
            "Task failed",
            error,
            &run.id,
            task_id,
            self.now(),
        );
        Self::append(
            connection,
            &run.id,
            "task.failed",
            &json!({"task": task_id, "error": error}),
            self.now(),
        );
        Ok(())
    }

    pub async fn complete_task(
        &self,
        run_id: &str,
        task_id: &str,
        result: &str,
    ) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        self.complete_locked(run_id, task_id, result).await
    }

    async fn complete_locked(
        &self,
        run_id: &str,
        task_id: &str,
        result: &str,
    ) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status != RunStatus::Running {
            return Err("run is not active".into());
        }
        store::require_approval(&connection, &run)?;
        let task = run
            .tasks
            .iter_mut()
            .find(|task| task.id == task_id)
            .ok_or_else(|| "task not found".to_owned())?;
        if task.status != TaskStatus::Running {
            return Err("task is not running".to_owned());
        }
        task.result = result.to_owned();
        task.status = TaskStatus::Verifying;
        task.verify_attempts += 1;
        let mut task_snapshot = task.clone();
        task_snapshot.role = "verifier".to_owned();
        run.phase = "verify".to_owned();
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::append(
            &connection,
            run_id,
            "task.verifying",
            &json!({"task": task_id}),
            self.now(),
        );

        let prompt = verify_prompt(&run, &task_snapshot);
        let mut worktree = store::get_worktree(&connection, &task_snapshot.worktree_id)?
            .ok_or_else(|| "task worktree is missing".to_owned())?;
        if worktree.path.is_empty() {
            worktree.path = run.workspace.clone();
        }
        match self
            .backend
            .execute_task(&run, &task_snapshot, &worktree, &prompt)
            .await
        {
            Ok(mut session) => {
                session.purpose = SessionPurpose::Verify;
                session.task_id = task_id.to_owned();
                session.attempt = task_snapshot.attempts;
                session.generation = run.generation;
                if session.created_at == 0 {
                    session.created_at = self.now();
                }
                store::save_run_session(&connection, &run.id, &session)?;
                run.sessions.push(session);
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
                Ok(run)
            }
            Err(error) => {
                self.fail_task(&connection, &mut run, task_id, &error.message)?;
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
                Err(error.message)
            }
        }
    }

    pub async fn verify_task(
        &self,
        run_id: &str,
        task_id: &str,
        verdict: &str,
    ) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        self.verify_locked(run_id, task_id, verdict).await
    }

    async fn verify_locked(
        &self,
        run_id: &str,
        task_id: &str,
        verdict: &str,
    ) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status != RunStatus::Running {
            return Err("run is not active".into());
        }
        store::require_approval(&connection, &run)?;
        let task = run
            .tasks
            .iter_mut()
            .find(|task| task.id == task_id)
            .ok_or_else(|| "task not found".to_owned())?;
        if task.status != TaskStatus::Verifying {
            return Err("task is not awaiting verification".to_owned());
        }
        task.verdict = verdict.to_owned();
        let passed = verdict_passed(verdict);
        if passed {
            task.status = TaskStatus::Done;
        } else if self.backend.id() != "codex" && task.attempts < run.max_attempts {
            task.status = TaskStatus::Pending;
            task.error = verdict.to_owned();
        } else {
            task.status = TaskStatus::Failed;
            task.error = verdict.to_owned();
        }
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::append(
            &connection,
            run_id,
            "task.verified",
            &json!({"task": task_id, "passed": passed}),
            self.now(),
        );
        drop(connection);
        self.advance(run_id).await?;
        self.get(run_id)
    }

    async fn advance(&self, run_id: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        let failed = run
            .tasks
            .iter()
            .find(|task| task.status == TaskStatus::Failed)
            .map(|task| task.error.clone());
        if let Some(error) = failed {
            run.status = RunStatus::Failed;
            run.phase = "failed".to_owned();
            run.error = error;
            Self::bump(&mut run, self.now());
            store::update_run(&connection, &run)?;
            Self::attention(
                &connection,
                "failure",
                "Run failed",
                &run.error,
                run_id,
                "",
                self.now(),
            );
            return Ok(run);
        }
        let all_done =
            !run.tasks.is_empty() && run.tasks.iter().all(|task| task.status == TaskStatus::Done);
        if all_done {
            let scoped_fix = run.tasks.iter().any(|task| task.id.starts_with("fix-"));
            if run.mode == "team" && !scoped_fix {
                run.status = RunStatus::Synthesizing;
                run.phase = "synthesize".to_owned();
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
                Self::attention(
                    &connection,
                    "synthesis",
                    "Synthesis ready",
                    "All tasks passed verification",
                    run_id,
                    "",
                    self.now(),
                );
            } else {
                run.status = RunStatus::Done;
                run.phase = "done".to_owned();
                run.result = run
                    .tasks
                    .iter()
                    .map(|task| task.verdict.clone())
                    .collect::<Vec<_>>()
                    .join("\n");
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
            }
            return Ok(run);
        }
        drop(connection);
        self.schedule_locked(run_id).await
    }

    pub async fn add_scoped_fix(
        &self,
        run_id: &str,
        task_id: &str,
        title: &str,
        description: &str,
        files: Vec<String>,
    ) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.tasks.iter().any(|task| task.id == task_id) {
            return Ok(run);
        }
        let spec = TaskSpec {
            id: task_id.to_owned(),
            title: title.to_owned(),
            description: description.to_owned(),
            depends: Vec::new(),
            files,
            acceptance: vec!["Resolve the review comment without regressions.".to_owned()],
            role: "executor".to_owned(),
        };
        Self::require_finished_scope(&connection, &run)?;
        run.tasks.push(Task::from_spec(spec.clone()));
        let plan = run.plan.as_mut().ok_or("run has no plan")?;
        plan.tasks.push(spec);
        plan.revision += 1;
        let hash = validate_run_plan(&run)?;
        run.plan.as_mut().ok_or("run has no plan")?.graph_hash = hash;
        run.generation += 1;
        self.request_review(
            connection,
            run,
            "review.fix_requested",
            json!({"task":task_id}),
        )
    }

    fn require_finished_scope(connection: &rusqlite::Connection, run: &Run) -> Result<(), String> {
        store::require_approval(connection, run)?;
        if !run.status.terminal()
            || run
                .tasks
                .iter()
                .any(|task| matches!(task.status, TaskStatus::Running | TaskStatus::Verifying))
        {
            return Err("scope conflict: run must finish before changing generation".into());
        }
        Ok(())
    }

    // Keep attempt counters so a retry never overwrites an earlier worktree.
    fn prepare_retry(task: &mut Task) {
        task.status = TaskStatus::Pending;
        task.error.clear();
        task.session_id.clear();
        task.verdict.clear();
        task.result.clear();
        task.worktree_id.clear();
    }

    pub async fn retry_task(&self, run_id: &str, task_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        Self::require_finished_scope(&connection, &run)?;
        let task = run
            .tasks
            .iter_mut()
            .find(|task| task.id == task_id)
            .ok_or_else(|| "task not found".to_owned())?;
        if !task.status.terminal() {
            return Err("only a finished task can be retried".to_owned());
        }
        Self::prepare_retry(task);
        run.generation += 1;
        self.request_review(
            connection,
            run,
            "task.retry_requested",
            json!({"task":task_id}),
        )
    }

    pub async fn finish_synthesis(&self, run_id: &str, text: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status != RunStatus::Synthesizing {
            return Err("run is not synthesizing".to_owned());
        }
        run.status = RunStatus::Done;
        run.phase = "done".to_owned();
        run.result = text.to_owned();
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::append(&connection, run_id, "run.completed", &json!({}), self.now());
        Ok(run)
    }

    pub async fn pause(&self, run_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let run = self.get(run_id)?;
        if run.status.terminal() {
            return Err("run is already finished".to_owned());
        }
        if run.status == RunStatus::Paused {
            return Ok(run);
        }
        let active_task_sessions: Vec<String> = run
            .sessions
            .iter()
            .filter(|session| {
                session.purpose == SessionPurpose::Plan
                    || (session.purpose == SessionPurpose::Synthesize
                        && run.status == RunStatus::Synthesizing)
                    || run.tasks.iter().any(|task| {
                        task.id == session.task_id
                            && matches!(task.status, TaskStatus::Running | TaskStatus::Verifying)
                    })
            })
            .map(|session| session.session_id.clone())
            .collect();
        for session_id in active_task_sessions {
            let _ = self.backend.cancel_session("local", &session_id).await;
        }
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status == RunStatus::Running && self.recover_dispatch(&connection, &mut run)? {
            return Ok(run);
        }
        run.status = RunStatus::Paused;
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::append(
            &connection,
            run_id,
            "run.paused",
            &json!({"phase": run.phase}),
            self.now(),
        );
        Ok(run)
    }

    pub async fn resume(&self, run_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let run = self.get(run_id)?;
        if run.status != RunStatus::Paused {
            return Err("run is not paused".to_owned());
        }
        if !matches!(run.phase.as_str(), "scope" | "approval" | "plan") {
            store::require_approval(&self.connection()?, &run)?;
        }
        match run.phase.as_str() {
            "scope" => return self.transition(run_id, RunStatus::Planning, "scope"),
            "approval" => {
                return self.transition(run_id, RunStatus::AwaitingApproval, "approval");
            }
            "synthesize" => {
                let connection = self.connection()?;
                let mut run = store::get_run(&connection, run_id)?
                    .ok_or_else(|| "run not found".to_owned())?;
                run.sessions
                    .retain(|session| session.purpose != SessionPurpose::Synthesize);
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
                drop(connection);
                return self.transition(run_id, RunStatus::Synthesizing, "synthesize");
            }
            "plan" => {
                let connection = self.connection()?;
                let mut run = store::get_run(&connection, run_id)?
                    .ok_or_else(|| "run not found".to_owned())?;
                run.sessions
                    .retain(|session| session.purpose != SessionPurpose::Plan);
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
                drop(connection);
                self.transition(run_id, RunStatus::Planning, "plan")?;
                return self.start_plan_locked(run_id).await;
            }
            _ => {}
        }

        // A paused Codex executor was cancelled. A new process would be
        // another write, so show the interrupted scope and obtain approval
        // for its next generation instead of replaying the old reservation.
        if self.backend.id() == "codex"
            && run
                .tasks
                .iter()
                .any(|task| task.status == TaskStatus::Running)
        {
            let mut run = run;
            for task in &mut run.tasks {
                if matches!(task.status, TaskStatus::Running | TaskStatus::Verifying) {
                    Self::prepare_retry(task);
                }
            }
            run.generation += 1;
            return self.request_review(self.connection()?, run, "run.resume_requested", json!({}));
        }

        let mut reverify = Vec::new();
        {
            let connection = self.connection()?;
            let mut run =
                store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
            for task in &mut run.tasks {
                match task.status {
                    TaskStatus::Running => {
                        task.status = TaskStatus::Pending;
                        task.session_id.clear();
                    }
                    TaskStatus::Verifying => {
                        reverify.push(task.id.clone());
                    }
                    _ => {}
                }
            }
            run.status = RunStatus::Running;
            run.phase = "execute".to_owned();
            Self::bump(&mut run, self.now());
            store::update_run(&connection, &run)?;
        }
        for task_id in reverify {
            let task = self
                .get(run_id)?
                .tasks
                .into_iter()
                .find(|task| task.id == task_id)
                .ok_or_else(|| "task not found".to_owned())?;
            if task.status == TaskStatus::Verifying {
                let mut running = task;
                running.status = TaskStatus::Running;
                let connection = self.connection()?;
                let mut run = store::get_run(&connection, run_id)?
                    .ok_or_else(|| "run not found".to_owned())?;
                if let Some(target) = run
                    .tasks
                    .iter_mut()
                    .find(|candidate| candidate.id == running.id)
                {
                    target.status = TaskStatus::Running;
                }
                Self::bump(&mut run, self.now());
                store::update_run(&connection, &run)?;
                self.complete_locked(run_id, &running.id, &running.result)
                    .await?;
            }
        }
        self.schedule_locked(run_id).await?;
        self.get(run_id)
    }

    fn transition(&self, run_id: &str, status: RunStatus, phase: &str) -> Result<Run, String> {
        let mut connection = self.connection()?;
        let connection = connection
            .transaction()
            .map_err(|error| error.to_string())?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status.terminal() {
            return Err("run is already finished".to_owned());
        }
        if status == RunStatus::Cancelled && run.status == RunStatus::Running {
            self.interrupt_missing(&connection, &mut run)?;
        }
        run.status = status;
        run.phase = phase.to_owned();
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::append(
            &connection,
            run_id,
            "run.transitioned",
            &json!({"status": run.status}),
            self.now(),
        );
        if status == RunStatus::Cancelled {
            store::resolve_approval_attention(&connection, run_id, self.now())?;
        }
        connection.commit().map_err(|error| error.to_string())?;
        Ok(run)
    }

    fn fail_run(&self, run_id: &str, error: &str) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        if run.status.terminal() {
            return Ok(run);
        }
        run.status = RunStatus::Failed;
        run.phase = "failed".to_owned();
        run.error = error.to_owned();
        Self::bump(&mut run, self.now());
        store::update_run(&connection, &run)?;
        Self::attention(
            &connection,
            "failure",
            "Run failed",
            error,
            run_id,
            "",
            self.now(),
        );
        Ok(run)
    }

    async fn handle_task_failure(
        &self,
        run_id: &str,
        task_id: &str,
        verifier: bool,
        error: &str,
    ) -> Result<Run, String> {
        let connection = self.connection()?;
        let mut run =
            store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        let task = run
            .tasks
            .iter_mut()
            .find(|task| task.id == task_id)
            .ok_or_else(|| "task not found".to_owned())?;
        let retry = if verifier {
            task.verify_attempts < run.max_attempts
        } else {
            self.backend.id() != "codex" && task.attempts < run.max_attempts
        };
        if retry {
            task.error = error.to_owned();
            if verifier {
                task.status = TaskStatus::Running;
            } else {
                task.status = TaskStatus::Pending;
                task.session_id.clear();
            }
            let retry_task = task.clone();
            Self::bump(&mut run, self.now());
            store::update_run(&connection, &run)?;
            drop(connection);
            if verifier {
                self.complete_locked(run_id, task_id, &retry_task.result)
                    .await
            } else {
                self.schedule_locked(run_id).await
            }
        } else {
            task.status = TaskStatus::Failed;
            task.error = error.to_owned();
            Self::bump(&mut run, self.now());
            store::update_run(&connection, &run)?;
            drop(connection);
            self.advance(run_id).await
        }
    }

    pub async fn cancel(&self, run_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let run = self.transition(run_id, RunStatus::Cancelled, "cancelled")?;
        for session in &run.sessions {
            let _ = self
                .backend
                .cancel_session(&session.device_id, &session.session_id)
                .await;
        }
        Ok(run)
    }

    async fn session_outcome(
        &self,
        device_id: &str,
        session_id: &str,
    ) -> Option<Result<String, String>> {
        let raw = self
            .backend
            .session_action(device_id, session_id, &yylva_core::SessionAction::Get {})
            .await
            .ok()?;
        let data = raw.get("data").unwrap_or(&raw);
        let outcome = data.get("outcome").unwrap_or(&Value::Null);
        let status = data
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let outcome_status = outcome
            .get("status")
            .and_then(Value::as_str)
            .or_else(|| outcome.as_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let failed = matches!(
            status.as_str(),
            "failed" | "error" | "interrupted" | "cancelled"
        ) || matches!(
            outcome_status.as_str(),
            "failed" | "error" | "interrupted" | "cancelled"
        );
        if failed {
            let message = data
                .get("error")
                .and_then(Value::as_str)
                .or_else(|| outcome.get("error").and_then(Value::as_str))
                .or_else(|| outcome.get("message").and_then(Value::as_str))
                .filter(|message| !message.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if status.is_empty() {
                        format!("session ended with {outcome_status}")
                    } else {
                        format!("session ended with {status}")
                    }
                });
            return Some(Err(message));
        }
        let has_outcome = !outcome.is_null();
        let terminal = has_outcome || matches!(status.as_str(), "done" | "completed");
        let idle = status == "idle";
        if !terminal && !idle {
            return None;
        }
        let messages = self
            .backend
            .session_messages(device_id, session_id, 20, "desc")
            .await
            .ok()?;
        let text = messages
            .messages
            .into_iter()
            .find(|message| message.role == "assistant")
            .map(|message| message.text)
            .unwrap_or_default();
        if !text.trim().is_empty() {
            Some(Ok(text))
        } else if terminal {
            Some(Err("session completed without assistant output".to_owned()))
        } else {
            None
        }
    }

    fn latest_task_session<'a>(
        run: &'a Run,
        task: &Task,
        purpose: SessionPurpose,
    ) -> Option<&'a RunSession> {
        run.sessions.iter().rev().find(|session| {
            session.task_id == task.id
                && session.attempt == task.attempts
                && (purpose != SessionPurpose::Execute
                    || (!task.session_id.is_empty() && session.session_id == task.session_id))
                && session.purpose == purpose
                && session.generation == run.generation
        })
    }

    pub async fn tick(&self, run_id: &str) -> Result<Run, String> {
        let _guard = self.dispatch_guard(run_id).await;
        let run = self.get(run_id)?;
        if run.status.terminal() || run.status == RunStatus::Paused {
            return Ok(run);
        }

        if run.status == RunStatus::Planning {
            if let Some(session) = run
                .sessions
                .iter()
                .find(|session| session.purpose == SessionPurpose::Plan)
            {
                match self
                    .session_outcome(&session.device_id, &session.session_id)
                    .await
                {
                    Some(Ok(text)) if !text.trim().is_empty() => {
                        return match self.submit_plan(run_id, &text) {
                            Ok(run) => Ok(run),
                            Err(error) => self.fail_run(run_id, &error),
                        };
                    }
                    Some(Ok(_)) | None => {}
                    Some(Err(error)) => return self.fail_run(run_id, &error),
                }
            }
            return Ok(run);
        }

        if run.status == RunStatus::AwaitingApproval {
            return Ok(run);
        }
        store::require_approval(&self.connection()?, &run)?;
        if run.status == RunStatus::Synthesizing {
            let existing = run
                .sessions
                .iter()
                .rev()
                .find(|session| {
                    session.purpose == SessionPurpose::Synthesize
                        && session.generation == run.generation
                })
                .map(|session| (session.device_id.clone(), session.session_id.clone()));
            if let Some((device_id, session_id)) = existing {
                match self.session_outcome(&device_id, &session_id).await {
                    Some(Ok(text)) => return self.finish_synthesis(run_id, &text).await,
                    Some(Err(error)) => return self.fail_run(run_id, &error),
                    None => {}
                }
            } else {
                let task = Task {
                    id: "synthesis".to_owned(),
                    title: "Synthesize results".to_owned(),
                    description: String::new(),
                    depends: Vec::new(),
                    files: Vec::new(),
                    acceptance: Vec::new(),
                    role: "orchestrator".to_owned(),
                    status: TaskStatus::Running,
                    attempts: 0,
                    verify_attempts: 0,
                    session_id: String::new(),
                    worktree_id: String::new(),
                    result: String::new(),
                    verdict: String::new(),
                    error: String::new(),
                };
                let worktree = Worktree {
                    id: format!("wt-{}", uuid::Uuid::new_v4().simple()),
                    run_id: run.id.clone(),
                    task_id: "synthesis".to_owned(),
                    path: run.workspace.clone(),
                    branch: String::new(),
                    base_head: String::new(),
                    base_tree: String::new(),
                    status: "direct".to_owned(),
                    created_at: self.now(),
                };
                match self
                    .backend
                    .execute_task(&run, &task, &worktree, &synthesis_prompt(&run))
                    .await
                {
                    Ok(mut session) => {
                        session.purpose = SessionPurpose::Synthesize;
                        session.generation = run.generation;
                        let connection = self.connection()?;
                        store::save_run_session(&connection, &run.id, &session)?;
                        let mut updated = run;
                        updated.sessions.push(session);
                        Self::bump(&mut updated, self.now());
                        store::update_run(&connection, &updated)?;
                    }
                    Err(error) => return self.fail_run(run_id, &error.message),
                }
            }
            return self.get(run_id);
        }

        let mut completed = Vec::new();
        for task in &run.tasks {
            let purpose = match task.status {
                TaskStatus::Running => SessionPurpose::Execute,
                TaskStatus::Verifying => SessionPurpose::Verify,
                _ => continue,
            };
            let Some(session) = Self::latest_task_session(&run, task, purpose) else {
                let mut interrupted = run;
                self.recover_dispatch(&self.connection()?, &mut interrupted)?;
                return Ok(interrupted);
            };
            if let Some(outcome) = self
                .session_outcome(&session.device_id, &session.session_id)
                .await
            {
                completed.push((task.id.clone(), task.status, outcome));
            }
        }
        // Approval, verification or a retry may have committed immediately before a crash.
        if completed.is_empty()
            && (run
                .tasks
                .iter()
                .any(|task| task.status == TaskStatus::Failed)
                || run.tasks.iter().all(|task| task.status == TaskStatus::Done)
                || !Self::ready_tasks(&run).is_empty())
        {
            return self.advance(run_id).await;
        }
        for (task_id, status, outcome) in completed {
            if self.get(run_id)?.status.terminal() {
                break;
            }
            match (status, outcome) {
                (TaskStatus::Running, Ok(text)) => {
                    if let Err(error) = self.complete_locked(run_id, &task_id, &text).await {
                        self.advance(run_id).await?;
                        return self.fail_run(run_id, &error);
                    }
                }
                (TaskStatus::Running, Err(error)) => {
                    self.handle_task_failure(run_id, &task_id, false, &error)
                        .await?;
                }
                (TaskStatus::Verifying, Ok(text)) => {
                    self.verify_locked(run_id, &task_id, &text).await?;
                }
                (TaskStatus::Verifying, Err(error)) => {
                    self.handle_task_failure(run_id, &task_id, true, &error)
                        .await?;
                }
                _ => {}
            }
        }
        self.get(run_id)
    }
}

fn verdict_passed(text: &str) -> bool {
    for line in text.lines().rev() {
        let line = line.trim_start();
        if line
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("PASS"))
            && line
                .chars()
                .nth(4)
                .is_none_or(|character| !character.is_ascii_alphanumeric())
        {
            return true;
        }
        if line
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("FAIL"))
            && line
                .chars()
                .nth(4)
                .is_none_or(|character| !character.is_ascii_alphanumeric())
        {
            return false;
        }
    }
    false
}

pub(crate) fn worktree_spec(root: &Path, run: &Run, task: &Task, attempt: u32) -> WorktreeSpec {
    let run_slug = slug(&run.id);
    let task_slug = slug(&task.id);
    let path = root.join(&run_slug).join(format!("{task_slug}-{attempt}"));
    WorktreeSpec {
        run_id: run.id.clone(),
        task_id: task.id.clone(),
        repository: run.repository_root.clone(),
        base_head: run.base_head.clone(),
        branch: format!("yylva/{run_slug}/{task_slug}/{attempt}"),
        path: path.to_string_lossy().into_owned(),
    }
}

fn slug(value: &str) -> String {
    let mut result = String::new();
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            result.push(character.to_ascii_lowercase());
        } else if !result.ends_with('-') {
            result.push('-');
        }
        if result.len() >= 48 {
            break;
        }
    }
    let result = result.trim_matches('-').to_owned();
    if result.is_empty() {
        "task".to_owned()
    } else {
        result
    }
}

#[derive(Debug)]
struct ParsedPlan {
    goal: String,
    notes: String,
    acceptance: Vec<String>,
    tasks: Vec<TaskSpec>,
}

fn parse_plan(text: &str) -> Result<ParsedPlan, String> {
    let raw = text.trim();
    let candidate = if let Some(fence) = raw.find("```") {
        let rest = &raw[fence + 3..];
        let rest = rest.strip_prefix("json").unwrap_or(rest);
        let end = rest.find("```").unwrap_or(rest.len());
        rest[..end].trim()
    } else {
        raw
    };
    let start = candidate
        .find('{')
        .ok_or_else(|| "no JSON plan found".to_owned())?;
    let end = candidate
        .rfind('}')
        .ok_or_else(|| "no JSON plan found".to_owned())?;
    let value: Value = serde_json::from_str(&candidate[start..=end])
        .map_err(|error| format!("invalid plan JSON: {error}"))?;
    let tasks = value
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| "plan has no tasks".to_owned())?
        .iter()
        .enumerate()
        .map(|(index, task)| {
            let id = task
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("task-{}", index + 1));
            Ok(TaskSpec {
                id,
                title: task
                    .get("title")
                    .or_else(|| task.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("Task")
                    .to_owned(),
                description: task
                    .get("description")
                    .or_else(|| task.get("prompt"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                depends: task
                    .get("depends")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                files: task
                    .get("files")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                acceptance: task
                    .get("acceptance")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                role: task
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("executor")
                    .to_owned(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(ParsedPlan {
        goal: value
            .get("goal")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        notes: value
            .get("notes")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        acceptance: value
            .get("acceptance")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        tasks,
    })
}

fn orchestration_plan_prompt(goal: &str) -> String {
    format!(
        "You are the orchestrator for a multi-agent run. Decompose the goal into a dependency-aware task graph.\n\
         Do not implement anything yourself. Output JSON only, with no prose outside the object.\n\n\
         Planning rules:\n\
         1. Use the fewest tasks that can run safely in parallel (usually 2-5). Keep tightly coupled work together.\n\
         2. Give each task exclusive file ownership where possible; never assign one file to two parallel tasks.\n\
         3. Make every description self-contained: objective, context, constraints, expected output.\n\
         4. Use depends only for real ordering constraints; every id must reference a task in this plan.\n\
         5. Give every task acceptance checks a verifier can execute or inspect.\n\
         6. Use role 'executor' for implementation and 'verifier' only for independent review tasks.\n\
         7. Add a final integration/verification task when tasks touch shared behavior.\n\
         8. In notes, ask for unresolved scope, constraints, ownership and acceptance decisions. Use answers already provided. Leave risky work conditional on those answers.\n\n\
         Return exactly one JSON object matching this schema:\n\
         {{\"goal\": string, \"notes\": string, \"acceptance\": string[], \"tasks\": [{{\"id\": string, \"title\": string, \"description\": string, \"depends\": string[], \"files\": string[], \"acceptance\": string[], \"role\": string}}] }}\n\n\
         Goal: {goal}"
    )
}

fn pair_plan_prompt(goal: &str) -> String {
    format!(
        "You are the orchestrator in a planner/executor pair. Plan only; do not edit files.\n\
         Inspect the relevant code read-only. Identify exact files/symbols, the smallest safe change,\n\
         and the checks that prove it. Return a concise plan with: approach, ordered steps,\n\
         assumptions/risks, and an acceptance checklist. Ask focused questions about unresolved\n\
         scope, constraints and acceptance criteria. Use prior answers and flag any assumptions.\n\
         Goal: {goal}"
    )
}

fn task_prompt(run: &Run, task: &Task) -> String {
    let mut lines = vec![
        "You are an executor agent working on one task in a larger orchestrated run.".to_owned(),
        "Complete only the assigned task; the orchestrator owns integration.".to_owned(),
        String::new(),
        format!("Overall goal: {}", run.goal),
        format!("Task: {}", task.title),
        format!("Objective: {}", task.description),
        String::new(),
        "Rules:".to_owned(),
        "- Stay inside the owned files/scope. Never edit files owned by another task.".to_owned(),
        "- Inspect the actual code before changing it and follow existing conventions.".to_owned(),
        "- Keep the change minimal and reversible; do not refactor unrelated code.".to_owned(),
        "- Run the acceptance checks you can run. If a check cannot run, explain why.".to_owned(),
        "- Report files changed, commands run, observed results, and remaining risk.".to_owned(),
    ];
    if !task.files.is_empty() {
        lines.push(format!("Owned files/scope: {}", task.files.join(", ")));
    }
    if !task.acceptance.is_empty() {
        lines.push(format!(
            "Acceptance checks:\n- {}",
            task.acceptance.join("\n- ")
        ));
    }
    lines.join("\n")
}

fn verify_prompt(run: &Run, task: &Task) -> String {
    format!(
        "You are an independent verifier. Assume the executor may be wrong.\n\
         Do not implement or fix the task; review only.\n\n\
         Overall goal: {}\n\
         Task: {}\n\
         Objective: {}\n\n\
         Executor report:\n{}\n\n\
         Verify the actual workspace and diff, not the report. Run the most relevant checks.\n\
         Look for unmet acceptance criteria, regressions, missing edge cases, and out-of-scope edits.\n\
         End your reply with one final line starting PASS if everything holds, otherwise FAIL.",
        run.goal,
        task.title,
        task.description,
        task.result.chars().take(12000).collect::<String>()
    )
}

fn synthesis_prompt(run: &Run) -> String {
    let mut lines = vec![
        "You are the orchestrator. Synthesize the completed work into a concise walkthrough for the user.".to_owned(),
        "Use only evidence in the task results; never claim checks you did not run.".to_owned(),
        "Structure: outcome, what changed by area, verification evidence, failures/remaining risks, and next steps.".to_owned(),
        format!("Goal: {}", run.goal),
        String::new(),
        "Task results:".to_owned(),
    ];
    for task in &run.tasks {
        lines.push(format!(
            "- {} [{}]: {}",
            task.title,
            match task.status {
                TaskStatus::Done => "done",
                TaskStatus::Failed => "failed",
                TaskStatus::Cancelled => "cancelled",
                _ => "pending",
            },
            if task.verdict.is_empty() {
                task.result.chars().take(2000).collect::<String>()
            } else {
                task.verdict.chars().take(2000).collect::<String>()
            }
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use crate::backend::ExecutionBackend;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockBackend {
        sessions: AtomicUsize,
        auto: bool,
        plan_text: Option<String>,
        ledger: Option<PathBuf>,
        interrupted_codex: bool,
    }

    #[async_trait]
    impl ExecutionBackend for MockBackend {
        fn id(&self) -> &str {
            if self.interrupted_codex {
                "codex"
            } else {
                "mock"
            }
        }

        async fn start_plan(
            &self,
            _goal: &str,
            _workspace: &Path,
        ) -> Result<BackendPlan, BackendError> {
            let id = self.sessions.fetch_add(1, Ordering::SeqCst);
            Ok(BackendPlan {
                session_id: format!("ses-plan-{id}"),
            })
        }

        async fn list_sessions(
            &self,
            _device_id: &str,
            _limit: u32,
            _cursor: Option<&str>,
        ) -> Result<yylva_core::SessionListResponse, BackendError> {
            Ok(yylva_core::SessionListResponse {
                sessions: Vec::new(),
                cursor: None,
                revision: 0,
            })
        }

        async fn session_messages(
            &self,
            _device_id: &str,
            session_id: &str,
            _limit: u32,
            _order: &str,
        ) -> Result<yylva_core::SessionMessagesResponse, BackendError> {
            let text = if !self.auto {
                String::new()
            } else if session_id.starts_with("ses-plan-") {
                if let Some(text) = &self.plan_text {
                    text.clone()
                } else {
                    json!({
                        "goal": "Implement feature",
                        "tasks": [{
                            "id": "a",
                            "title": "A",
                            "description": "do a",
                            "depends": [],
                            "files": ["a.txt"],
                            "acceptance": ["test"]
                        }]
                    })
                    .to_string()
                }
            } else if session_id.starts_with("ses-verify-") {
                "independent evidence\nPASS".to_owned()
            } else if session_id.starts_with("ses-synthesis-") {
                "walkthrough".to_owned()
            } else {
                "implemented".to_owned()
            };
            Ok(yylva_core::SessionMessagesResponse {
                messages: vec![yylva_core::SessionMessage {
                    id: "msg".to_owned(),
                    session_id: session_id.to_owned(),
                    role: "assistant".to_owned(),
                    text,
                    parts: json!({}),
                    created_at: 1,
                }],
                cursor: None,
                revision: 0,
            })
        }

        async fn create_session(
            &self,
            _device_id: &str,
            _request: &crate::CreateSessionRequest,
        ) -> Result<yylva_core::CreateSessionResponse, BackendError> {
            let id = self.sessions.fetch_add(1, Ordering::SeqCst);
            Ok(yylva_core::CreateSessionResponse {
                session_id: format!("ses-{id}"),
                status: "created".to_owned(),
            })
        }

        async fn continue_session(
            &self,
            _device_id: &str,
            _request: &yylva_core::ContinueSessionRequest,
        ) -> Result<yylva_core::ContinueSessionResponse, BackendError> {
            Ok(yylva_core::ContinueSessionResponse {
                session_id: "ses-continue".to_owned(),
                message_id: "msg".to_owned(),
                status: "queued".to_owned(),
            })
        }

        async fn session_action(
            &self,
            _device_id: &str,
            _session_id: &str,
            _action: &yylva_core::SessionAction,
        ) -> Result<Value, BackendError> {
            if self.interrupted_codex {
                Ok(json!({"data":{"status":"interrupted","error":"Daemon restarted"}}))
            } else if self.auto {
                Ok(json!({"data": {"status": "done", "outcome": {"status": "success"}}}))
            } else {
                Ok(json!({"data": {"outcome": null}}))
            }
        }

        async fn catalog(
            &self,
            _device_id: &str,
            _kind: &str,
            _directory: Option<&str>,
        ) -> Result<Value, BackendError> {
            Ok(json!({"data": []}))
        }

        async fn server_info(&self, _device_id: &str) -> Result<Value, BackendError> {
            Ok(json!({}))
        }

        async fn execute_task(
            &self,
            _run: &Run,
            task: &Task,
            _worktree: &Worktree,
            prompt: &str,
        ) -> Result<RunSession, BackendError> {
            let id = self.sessions.fetch_add(1, Ordering::SeqCst);
            if let Some(ledger) = &self.ledger {
                use std::io::Write;
                writeln!(
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(ledger)
                        .unwrap(),
                    "{}",
                    task.id
                )
                .unwrap();
            }
            let prefix = if prompt.starts_with("You are an independent verifier") {
                "verify"
            } else if prompt.starts_with("You are the orchestrator. Synthesize") {
                "synthesis"
            } else {
                "exec"
            };
            Ok(RunSession {
                session_id: format!("ses-{prefix}-{}-{id}", task.id),
                purpose: SessionPurpose::Execute,
                task_id: task.id.clone(),
                attempt: task.attempts,
                generation: 0,
                device_id: "local".to_owned(),
                model: String::new(),
                created_at: 0,
            })
        }
    }

    fn repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("repo");
        std::fs::create_dir(&path).expect("repo");
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test"][..],
        ] {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&path)
                .status()
                .expect("git");
        }
        std::fs::write(path.join("README.md"), "base\n").expect("write");
        std::process::Command::new("git")
            .args(["add", "README.md"])
            .current_dir(&path)
            .status()
            .expect("add");
        std::process::Command::new("git")
            .args(["commit", "-q", "-m", "base"])
            .current_dir(&path)
            .status()
            .expect("commit");
        (directory, path)
    }

    fn engine_with_backend(directory: &tempfile::TempDir, auto: bool) -> RunEngine {
        engine_at(directory.path(), auto)
    }

    fn engine_at(root: &Path, auto: bool) -> RunEngine {
        let database = root.join("yylva.db");
        crate::state::initialize_database(&database).expect("db");
        RunEngine::new(
            Arc::new(database),
            Arc::new(MockBackend {
                sessions: AtomicUsize::new(0),
                auto,
                plan_text: None,
                ledger: Some(root.join("effects")),
                interrupted_codex: false,
            }),
            Arc::new(yylva_git::GitCli::new()),
            Arc::new(ManualClock::new(1000)),
        )
        .with_worktree_root(root.join("worktrees"))
    }

    fn engine(directory: &tempfile::TempDir) -> RunEngine {
        engine_with_backend(directory, false)
    }

    fn spec(repo: &Path) -> RunSpec {
        RunSpec {
            goal: "Implement feature".to_owned(),
            mode: "team".to_owned(),
            workspace: repo.to_string_lossy().into_owned(),
            repository_root: String::new(),
            base_head: String::new(),
            base_tree: String::new(),
            dirty_snapshot: String::new(),
            roles: RoleAssignment::default(),
            budget: 0,
            concurrency: 2,
            max_attempts: 2,
        }
    }

    async fn awaiting_pair(engine: &RunEngine, repo: &Path) -> Run {
        let mut request = spec(repo);
        request.mode = "pair".into();
        let run = engine.create(request).await.unwrap();
        engine
            .submit_plan(&run.id, "Implement the fixture")
            .unwrap()
    }

    async fn approve_current(engine: &RunEngine, run: &Run) -> Result<Run, String> {
        engine
            .approve(
                &run.id,
                run.revision,
                &run.plan.as_ref().unwrap().graph_hash,
                run.generation,
            )
            .await
    }

    #[cfg(target_os = "linux")]
    include!("runs/crash_tests.rs");

    #[tokio::test]
    async fn concurrent_approval_schedule_and_tick_create_one_executor_and_resolve_inbox() {
        let (directory, path) = repo();
        let engine = engine(&directory);
        let run = awaiting_pair(&engine, &path).await;
        assert!(engine.retry_task(&run.id, "execute").await.is_err());
        assert!(
            engine
                .add_scoped_fix(&run.id, "fix-1", "x", "y", vec![])
                .await
                .is_err()
        );
        assert!(
            engine
                .schedule_ready(&run.id)
                .await
                .unwrap()
                .sessions
                .is_empty()
        );
        let (first, second, schedule, tick) = tokio::join!(
            approve_current(&engine, &run),
            approve_current(&engine, &run),
            engine.schedule_ready(&run.id),
            engine.tick(&run.id)
        );
        assert_ne!(first.is_ok(), second.is_ok());
        schedule.unwrap();
        tick.unwrap();
        let current = engine.get(&run.id).unwrap();
        assert_eq!(current.status, RunStatus::Running);
        assert_eq!(current.sessions.len(), 1);
        assert_eq!(current.tasks[0].attempts, 1);
        let conn = engine.connection().unwrap();
        assert_eq!(store::list_worktrees(&conn, &run.id).unwrap().len(), 1);
        assert!(store::list_attention(&conn, false, 20).unwrap().is_empty());
        assert_eq!(
            store::list_attention(&conn, true, 20).unwrap()[0].status,
            AttentionStatus::Resolved
        );
    }

    #[tokio::test]
    async fn internal_retry_reuses_approval_but_explicit_retry_and_new_scope_require_review() {
        let (directory, path) = repo();
        let engine = engine(&directory);
        let run = awaiting_pair(&engine, &path).await;
        let running = approve_current(&engine, &run).await.unwrap();
        engine
            .complete_task(&run.id, "execute", "attempt one")
            .await
            .unwrap();
        let second = engine
            .verify_task(&run.id, "execute", "FAIL")
            .await
            .unwrap();
        assert_eq!(second.generation, running.generation);
        assert_eq!(second.approved_revision, running.approved_revision);
        assert_eq!(second.tasks[0].attempts, 2);
        engine
            .complete_task(&run.id, "execute", "attempt two")
            .await
            .unwrap();
        let failed = engine
            .verify_task(&run.id, "execute", "FAIL")
            .await
            .unwrap();
        assert_eq!(failed.status, RunStatus::Failed);
        let retry = engine.retry_task(&run.id, "execute").await.unwrap();
        assert_eq!(retry.status, RunStatus::AwaitingApproval);
        assert_eq!(retry.approved_revision, None);
        assert_eq!(retry.generation, failed.generation + 1);
        assert_eq!(
            engine.tick(&run.id).await.unwrap().sessions,
            failed.sessions
        );
        assert!(
            engine
                .approve(
                    &retry.id,
                    retry.revision,
                    &retry.plan.as_ref().unwrap().graph_hash,
                    failed.generation
                )
                .await
                .is_err()
        );
        let active = approve_current(&engine, &retry).await.unwrap();
        assert_eq!(active.tasks[0].attempts, 3);
        assert!(
            RunEngine::latest_task_session(&active, &active.tasks[0], SessionPurpose::Verify)
                .is_none()
        );
        engine
            .complete_task(&run.id, "execute", "retry")
            .await
            .unwrap();
        let done = engine
            .verify_task(&run.id, "execute", "PASS")
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Done);
        let fix = engine
            .add_scoped_fix(
                &run.id,
                "fix-1",
                "fix",
                "fix scope",
                vec!["test.txt".into()],
            )
            .await
            .unwrap();
        assert_eq!(fix.status, RunStatus::AwaitingApproval);
        assert_eq!(fix.approved_revision, None);
        assert_eq!(fix.sessions, done.sessions);
        assert_eq!(fix.plan.as_ref().unwrap().revision, 2);
        assert!(
            engine
                .approve(
                    &run.id,
                    fix.revision,
                    &done.plan.unwrap().graph_hash,
                    fix.generation
                )
                .await
                .is_err()
        );
        let approved = approve_current(&engine, &fix).await.unwrap();
        assert_eq!(approved.tasks[1].status, TaskStatus::Running);
        assert_eq!(approved.sessions.len(), fix.sessions.len() + 1);
    }

    #[tokio::test]
    async fn approval_failure_rolls_back_before_launch_and_stale_records_cannot_dispatch() {
        let (directory, path) = repo();
        let engine = engine(&directory);
        let run = awaiting_pair(&engine, &path).await;
        let mut conn = engine.connection().unwrap();
        conn.execute_batch(
            "CREATE TRIGGER reject_resolution BEFORE UPDATE ON attention_items
               BEGIN SELECT RAISE(ABORT,'injected resolution failure'); END;",
        )
        .unwrap();
        assert!(
            approve_current(&engine, &run)
                .await
                .unwrap_err()
                .contains("injected resolution failure")
        );
        assert_eq!(engine.get(&run.id).unwrap(), run);
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM approvals", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        conn.execute_batch("DROP TRIGGER reject_resolution")
            .unwrap();
        store::approve_plan(
            &mut conn,
            &run.id,
            run.revision,
            &run.plan.as_ref().unwrap().graph_hash,
            run.generation,
            10,
        )
        .unwrap();
        for change in [
            "UPDATE approvals SET generation = 9",
            "UPDATE approvals SET plan_revision = 9",
            "UPDATE approvals SET graph_hash = 'changed'",
            "UPDATE tasks SET description = 'changed scope'",
            "DELETE FROM approvals",
        ] {
            conn.execute_batch(change).unwrap();
            // The scheduler reads through its own connection, so publish the
            // invalid record and restore the known fixture after each check.
            assert!(engine.schedule_ready(&run.id).await.is_err());
            assert!(store::list_worktrees(&conn, &run.id).unwrap().is_empty());
            conn.execute(
                "UPDATE approvals SET generation=0, plan_revision=1, graph_hash=?1",
                [&run.plan.as_ref().unwrap().graph_hash],
            )
            .unwrap();
            conn.execute(
                "UPDATE tasks SET description=?1",
                [&run.tasks[0].description],
            )
            .unwrap();
        }
    }

    #[tokio::test]
    async fn team_run_plans_approves_executes_verifies_and_synthesizes() {
        let (directory, repo_path) = repo();
        let engine = engine(&directory);
        let run = engine.create(spec(&repo_path)).await.expect("create");
        let run = engine.start_plan(&run.id).await.expect("start plan");
        assert_eq!(run.sessions[0].purpose, SessionPurpose::Plan);

        let plan = serde_json::json!({
            "goal": "Implement feature",
            "tasks": [
                {"id": "a", "title": "A", "description": "do a", "depends": [], "files": ["a.txt"], "acceptance": ["test"]},
                {"id": "b", "title": "B", "description": "do b", "depends": ["a"], "files": ["b.txt"], "acceptance": ["test"]}
            ]
        });
        let run = engine
            .submit_plan(&run.id, &plan.to_string())
            .expect("submit plan");
        assert_eq!(run.status, RunStatus::AwaitingApproval);
        let graph_hash = run.plan.as_ref().unwrap().graph_hash.clone();
        let run = engine
            .approve(&run.id, run.revision, &graph_hash, run.generation)
            .await
            .expect("approve");
        assert_eq!(run.status, RunStatus::Running);
        assert_eq!(
            run.tasks.iter().find(|task| task.id == "a").unwrap().status,
            TaskStatus::Running
        );
        assert_eq!(
            run.tasks.iter().find(|task| task.id == "b").unwrap().status,
            TaskStatus::Pending
        );

        let run = engine
            .complete_task(&run.id, "a", "implemented a")
            .await
            .expect("complete a");
        assert_eq!(
            run.tasks.iter().find(|task| task.id == "a").unwrap().status,
            TaskStatus::Verifying
        );
        let run = engine
            .verify_task(&run.id, "a", "PASS evidence")
            .await
            .expect("verify a");
        assert_eq!(
            run.tasks.iter().find(|task| task.id == "b").unwrap().status,
            TaskStatus::Running
        );
        let run = engine
            .complete_task(&run.id, "b", "implemented b")
            .await
            .expect("complete b");
        let run = engine
            .verify_task(&run.id, "b", "PASS evidence")
            .await
            .expect("verify b");
        assert_eq!(run.status, RunStatus::Synthesizing);
        let run = engine
            .finish_synthesis(&run.id, "walkthrough")
            .await
            .expect("synthesis");
        assert_eq!(run.status, RunStatus::Done);
        assert_eq!(run.result, "walkthrough");
        let events =
            store::list_events(&engine.connection().expect("db"), &run.id, 0, 100).expect("events");
        assert!(events.iter().any(|event| event.kind == "run.approved"));
        assert!(events.iter().any(|event| event.kind == "task.verified"));
    }

    #[tokio::test]
    async fn plan_mode_completes_without_approval() {
        let (directory, repo_path) = repo();
        let engine = engine(&directory);
        let mut spec = spec(&repo_path);
        spec.mode = "plan".to_owned();
        let run = engine.create(spec).await.expect("create");
        let run = engine
            .submit_plan(&run.id, "read-only plan")
            .expect("submit");
        assert_eq!(run.status, RunStatus::Done);
        assert_eq!(run.result, "read-only plan");
    }

    #[tokio::test]
    async fn invalid_planner_output_fails_run_instead_of_looping() {
        let (directory, repo_path) = repo();
        let database = directory.path().join("yylva.db");
        crate::state::initialize_database(&database).expect("db");
        let engine = RunEngine::new(
            Arc::new(database),
            Arc::new(MockBackend {
                sessions: AtomicUsize::new(0),
                auto: true,
                ledger: None,
                interrupted_codex: false,
                plan_text: Some("not a JSON plan".to_owned()),
            }),
            Arc::new(yylva_git::GitCli::new()),
            Arc::new(ManualClock::new(1000)),
        )
        .with_worktree_root(directory.path().join("worktrees"));
        let run = engine.create(spec(&repo_path)).await.expect("create");
        engine.start_plan(&run.id).await.expect("plan");
        let run = engine.tick(&run.id).await.expect("tick");
        assert_eq!(run.status, RunStatus::Failed);
        assert!(run.error.contains("no JSON plan found"));
    }

    #[tokio::test]
    async fn dependent_tasks_start_from_integrated_prerequisites() {
        let (directory, repo_path) = repo();
        let engine = engine(&directory);
        let run = engine.create(spec(&repo_path)).await.expect("create");
        let plan = json!({
            "tasks": [
                {"id": "a", "title": "A", "description": "a", "depends": [], "files": ["a.txt"]},
                {"id": "b", "title": "B", "description": "b", "depends": ["a"], "files": ["b.txt"]}
            ]
        });
        let run = engine.start_plan(&run.id).await.expect("plan");
        let run = engine
            .submit_plan(&run.id, &plan.to_string())
            .expect("submit");
        let graph = run.plan.as_ref().expect("plan").graph_hash.clone();
        let run = engine
            .approve(&run.id, run.revision, &graph, run.generation)
            .await
            .expect("approve");
        let a = run.tasks.iter().find(|task| task.id == "a").expect("a");
        assert_eq!(a.status, TaskStatus::Running);
        let a_worktree = store::get_worktree(&engine.connection().expect("db"), &a.worktree_id)
            .expect("worktree")
            .expect("a worktree");
        std::fs::write(Path::new(&a_worktree.path).join("a.txt"), "from A\n").expect("write a");
        engine
            .complete_task(&run.id, "a", "implemented a")
            .await
            .expect("complete a");
        let run = engine
            .verify_task(&run.id, "a", "evidence\nPASS")
            .await
            .expect("verify a");
        let b = run.tasks.iter().find(|task| task.id == "b").expect("b");
        assert_eq!(b.status, TaskStatus::Running);
        let b_worktree = store::get_worktree(&engine.connection().expect("db"), &b.worktree_id)
            .expect("worktree")
            .expect("b worktree");
        assert_eq!(
            std::fs::read_to_string(Path::new(&b_worktree.path).join("a.txt"))
                .expect("dependent file"),
            "from A\n"
        );
        let checks =
            store::list_checks(&engine.connection().expect("db"), &run.id).expect("checks");
        assert!(checks.iter().any(|check| {
            check.task_id == "b"
                && check.command == "integrate dependencies"
                && check.status == CheckStatusKind::Passed
        }));
    }

    #[tokio::test]
    async fn scheduler_tick_advances_plan_execute_verify_and_synthesis() {
        let (directory, repo_path) = repo();
        let engine = engine_with_backend(&directory, true);
        let run = engine.create(spec(&repo_path)).await.expect("create");
        engine.start_plan(&run.id).await.expect("start plan");
        let run = engine.tick(&run.id).await.expect("plan tick");
        assert_eq!(run.status, RunStatus::AwaitingApproval);
        assert_eq!(run.tasks.len(), 1);

        let graph = run.plan.as_ref().expect("plan").graph_hash.clone();
        let run = engine
            .approve(&run.id, run.revision, &graph, run.generation)
            .await
            .expect("approve");
        assert_eq!(run.tasks[0].status, TaskStatus::Running);

        let run = engine.tick(&run.id).await.expect("execute tick");
        assert_eq!(run.tasks[0].status, TaskStatus::Verifying);
        assert!(
            run.sessions
                .iter()
                .any(|session| session.purpose == SessionPurpose::Verify)
        );

        let run = engine.tick(&run.id).await.expect("verify tick");
        assert_eq!(run.status, RunStatus::Synthesizing);
        let run = engine.tick(&run.id).await.expect("synthesis start tick");
        assert!(
            run.sessions
                .iter()
                .any(|session| session.purpose == SessionPurpose::Synthesize)
        );
        let run = engine.tick(&run.id).await.expect("synthesis done tick");
        assert_eq!(run.status, RunStatus::Done);
        assert_eq!(run.result, "walkthrough");
    }

    #[tokio::test]
    async fn dirty_workspace_is_rejected_by_default() {
        let (directory, repo_path) = repo();
        std::fs::write(repo_path.join("dirty.txt"), "dirty").expect("dirty");
        let engine = engine(&directory);
        assert!(engine.create(spec(&repo_path)).await.is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_parser_extracts_fenced_json() {
        let parsed =
            parse_plan("```json\n{\"goal\":\"g\",\"tasks\":[{\"id\":\"a\",\"title\":\"A\"}]}\n```")
                .expect("parse");
        assert_eq!(parsed.goal, "g");
        assert_eq!(parsed.tasks[0].id, "a");
        assert!(validate_task_graph(&parsed.tasks).is_ok());
    }

    #[test]
    fn verdict_uses_the_last_pass_or_fail_line() {
        assert!(verdict_passed("Evidence first\nPASS: all checks passed"));
        assert!(!verdict_passed(
            "PASS mentioned early\nmore evidence\nFAIL: regression"
        ));
        assert!(!verdict_passed("no verdict here"));
        assert!(!verdict_passed("PASSIVE is not a verdict"));
    }

    #[test]
    fn task_prompt_includes_scope_and_acceptance() {
        let mut run = Run {
            id: "run".to_owned(),
            goal: "goal".to_owned(),
            mode: "team".to_owned(),
            status: RunStatus::Running,
            phase: "execute".to_owned(),
            revision: 1,
            generation: 0,
            workspace: "/tmp".to_owned(),
            repository_root: String::new(),
            base_head: String::new(),
            base_tree: String::new(),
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
            created_at: 0,
            updated_at: 0,
        };
        let task = Task {
            id: "task".to_owned(),
            title: "Title".to_owned(),
            description: "Do it".to_owned(),
            depends: Vec::new(),
            files: vec!["src/lib.rs".to_owned()],
            acceptance: vec!["cargo test".to_owned()],
            role: "executor".to_owned(),
            status: TaskStatus::Pending,
            attempts: 0,
            verify_attempts: 0,
            session_id: String::new(),
            worktree_id: String::new(),
            result: String::new(),
            verdict: String::new(),
            error: String::new(),
        };
        let prompt = task_prompt(&run, &task);
        assert!(prompt.contains("src/lib.rs"));
        assert!(prompt.contains("cargo test"));
        run.tasks.push(task);
    }
}
