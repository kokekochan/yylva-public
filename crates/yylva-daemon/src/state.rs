mod health;

pub(crate) use health::Probe as HealthProbe;
#[cfg(test)]
use health::check_once as database_health;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use yylva_core::{Draft, SessionMessage, SessionSummary, UiState, valid_resource_id};

pub const SCHEMA_VERSION: &str = "5";

const V5_EXTRA_TABLES: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    device_id TEXT NOT NULL,
    canonical_root TEXT NOT NULL,
    remote_url TEXT NOT NULL DEFAULT '',
    default_branch TEXT NOT NULL DEFAULT 'main',
    preferred_backend TEXT NOT NULL DEFAULT '',
    preferred_model TEXT NOT NULL DEFAULT '',
    note_text TEXT NOT NULL DEFAULT '',
    note_revision INTEGER NOT NULL DEFAULT 0,
    handoff_text TEXT NOT NULL DEFAULT '',
    last_session_id TEXT NOT NULL DEFAULT '',
    last_run_id TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL DEFAULT 0,
    UNIQUE(device_id, canonical_root)
);
"#;
pub type Result<T> = std::result::Result<T, String>;

const V3_TABLES: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL DEFAULT 'local',
    title TEXT NOT NULL DEFAULT '',
    workspace TEXT,
    agent TEXT,
    model TEXT,
    parent_id TEXT,
    status TEXT NOT NULL DEFAULT 'idle',
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0,
    raw TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    role TEXT NOT NULL,
    text TEXT NOT NULL DEFAULT '',
    parts TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL DEFAULT 0,
    raw TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS messages_session_idx ON messages(session_id, created_at);
CREATE TABLE IF NOT EXISTS ui_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL,
    state TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS drafts (
    session_id TEXT PRIMARY KEY,
    text TEXT NOT NULL DEFAULT '',
    files TEXT NOT NULL DEFAULT '[]',
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS operations (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    idempotency_key TEXT UNIQUE,
    status TEXT NOT NULL,
    request TEXT NOT NULL,
    result TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS session_owners (
    session_id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    config TEXT NOT NULL DEFAULT '{}',
    local INTEGER NOT NULL DEFAULT 0,
    online INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO ui_state(id, revision, state, updated_at) VALUES (1, 0, '{}', 0);
INSERT OR IGNORE INTO devices(id, kind, name, config, local, online)
    VALUES ('local', 'opencode', 'This device', '{}', 1, 1);
"#;

const V4_RUNS_COLUMNS: &str = r#"
CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL DEFAULT 'plan',
    goal TEXT NOT NULL,
    workspace TEXT NOT NULL,
    session_id TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    mode TEXT NOT NULL DEFAULT 'plan',
    phase TEXT NOT NULL DEFAULT 'planning',
    revision INTEGER NOT NULL DEFAULT 1,
    generation INTEGER NOT NULL DEFAULT 0,
    repository_root TEXT NOT NULL DEFAULT '',
    base_head TEXT NOT NULL DEFAULT '',
    base_tree TEXT NOT NULL DEFAULT '',
    dirty_snapshot TEXT NOT NULL DEFAULT '',
    roles TEXT NOT NULL DEFAULT '{}',
    budget INTEGER NOT NULL DEFAULT 0,
    concurrency INTEGER NOT NULL DEFAULT 2,
    max_attempts INTEGER NOT NULL DEFAULT 2,
    plan TEXT,
    approved_revision INTEGER,
    result TEXT NOT NULL DEFAULT '',
    error TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL DEFAULT 0
);
"#;

const V4_EXTRA_TABLES: &str = r#"
CREATE TABLE IF NOT EXISTS tasks (
    run_id TEXT NOT NULL,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    depends TEXT NOT NULL DEFAULT '[]',
    files TEXT NOT NULL DEFAULT '[]',
    acceptance TEXT NOT NULL DEFAULT '[]',
    role TEXT NOT NULL DEFAULT 'executor',
    status TEXT NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    verify_attempts INTEGER NOT NULL DEFAULT 0,
    session_id TEXT NOT NULL DEFAULT '',
    worktree_id TEXT NOT NULL DEFAULT '',
    result TEXT NOT NULL DEFAULT '',
    verdict TEXT NOT NULL DEFAULT '',
    error TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (run_id, id)
);
CREATE TABLE IF NOT EXISTS run_sessions (
    session_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    purpose TEXT NOT NULL,
    task_id TEXT NOT NULL DEFAULT '',
    attempt INTEGER NOT NULL DEFAULT 0,
    generation INTEGER NOT NULL DEFAULT 0,
    device_id TEXT NOT NULL DEFAULT 'local',
    model TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS run_sessions_run_idx ON run_sessions(run_id, task_id);
CREATE TABLE IF NOT EXISTS approvals (
    run_id TEXT PRIMARY KEY,
    plan_revision INTEGER NOT NULL,
    graph_hash TEXT NOT NULL,
    generation INTEGER NOT NULL,
    approved_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS attempts (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    generation INTEGER NOT NULL,
    session_id TEXT NOT NULL DEFAULT '',
    worktree_id TEXT NOT NULL DEFAULT '',
    base_tree TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS attempts_run_idx ON attempts(run_id, task_id);
CREATE TABLE IF NOT EXISTS worktrees (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    path TEXT NOT NULL,
    branch TEXT NOT NULL DEFAULT '',
    base_head TEXT NOT NULL DEFAULT '',
    base_tree TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS checks (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    task_id TEXT NOT NULL DEFAULT '',
    tree_hash TEXT NOT NULL,
    command TEXT NOT NULL,
    status TEXT NOT NULL,
    output TEXT NOT NULL DEFAULT '',
    started_at INTEGER NOT NULL,
    finished_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS checks_run_idx ON checks(run_id, task_id);
CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    task_id TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    metadata TEXT NOT NULL DEFAULT '{}',
    created_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS reviews (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    tree_hash TEXT NOT NULL,
    status TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    summary TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS review_comments (
    id TEXT PRIMARY KEY,
    review_id TEXT NOT NULL,
    path TEXT NOT NULL,
    line INTEGER NOT NULL DEFAULT 0,
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    created_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS review_comments_review_idx ON review_comments(review_id);
CREATE TABLE IF NOT EXISTS attention_items (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    run_id TEXT NOT NULL DEFAULT '',
    task_id TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    snoozed_until INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT 0,
    resolved_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS attention_open_idx ON attention_items(status, created_at);
CREATE TABLE IF NOT EXISTS usage_records (
    source TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    account_id TEXT NOT NULL DEFAULT '',
    collected_at INTEGER NOT NULL,
    stale INTEGER NOT NULL DEFAULT 0,
    payload TEXT NOT NULL,
    PRIMARY KEY (source, provider_id, account_id)
);
CREATE TABLE IF NOT EXISTS events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    data TEXT NOT NULL DEFAULT '{}',
    at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS events_run_idx ON events(run_id, sequence);
"#;

const V4_ALTER_RUNS: &str = r#"
CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    goal TEXT NOT NULL,
    workspace TEXT NOT NULL,
    session_id TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
ALTER TABLE runs ADD COLUMN mode TEXT NOT NULL DEFAULT 'plan';
ALTER TABLE runs ADD COLUMN phase TEXT NOT NULL DEFAULT 'planning';
ALTER TABLE runs ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;
ALTER TABLE runs ADD COLUMN generation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE runs ADD COLUMN repository_root TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN base_head TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN base_tree TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN dirty_snapshot TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN roles TEXT NOT NULL DEFAULT '{}';
ALTER TABLE runs ADD COLUMN budget INTEGER NOT NULL DEFAULT 0;
ALTER TABLE runs ADD COLUMN concurrency INTEGER NOT NULL DEFAULT 2;
ALTER TABLE runs ADD COLUMN max_attempts INTEGER NOT NULL DEFAULT 2;
ALTER TABLE runs ADD COLUMN plan TEXT;
ALTER TABLE runs ADD COLUMN approved_revision INTEGER;
ALTER TABLE runs ADD COLUMN result TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN error TEXT NOT NULL DEFAULT '';
ALTER TABLE runs ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
"#;

pub fn now_millis() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    i64::try_from(millis).unwrap_or(i64::MAX)
}

fn ensure_private_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn set_private_file(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.exists() {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn create_v4_schema(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(V4_RUNS_COLUMNS)
        .and_then(|_| connection.execute_batch(V3_TABLES))
        .and_then(|_| connection.execute_batch(V4_EXTRA_TABLES))
        .map_err(|error| error.to_string())
}

fn migrate_v3_to_v4(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(V4_ALTER_RUNS)
        .and_then(|_| connection.execute_batch(V3_TABLES))
        .and_then(|_| connection.execute_batch(V4_EXTRA_TABLES))
        .and_then(|_| {
            connection.execute(
                "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
                ["4"],
            )
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn migrate_v4_to_v5(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(V5_EXTRA_TABLES)
        .and_then(|_| {
            connection.execute(
                "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
                [SCHEMA_VERSION],
            )
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn create_v5_schema(connection: &Connection) -> Result<()> {
    create_v4_schema(connection)?;
    connection
        .execute_batch(V5_EXTRA_TABLES)
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn initialize_database(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let mut connection = Connection::open(path).map_err(|error| error.to_string())?;
    set_private_file(path)?;
    connection
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
        .map_err(|error| error.to_string())?;
    // Take the writer lock before checking the version. A failed upgrade must
    // leave both the old tables and the old version ready for another startup.
    let connection = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );",
        )
        .map_err(|error| error.to_string())?;

    let version: Option<String> = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    match version.as_deref() {
        None => {
            create_v5_schema(&connection)?;
            connection
                .execute(
                    "INSERT INTO meta(key, value) VALUES ('schema_version', ?1)",
                    [SCHEMA_VERSION],
                )
                .map_err(|error| error.to_string())?;
        }
        Some("2") => {
            connection
                .execute_batch(V3_TABLES)
                .map_err(|error| error.to_string())?;
            migrate_v3_to_v4(&connection)?;
            migrate_v4_to_v5(&connection)?;
        }
        Some("3") => {
            migrate_v3_to_v4(&connection)?;
            migrate_v4_to_v5(&connection)?;
        }
        Some("4") => {
            migrate_v4_to_v5(&connection)?;
        }
        Some(SCHEMA_VERSION) => {
            create_v5_schema(&connection)?;
        }
        Some(other) => {
            return Err(format!(
                "database schema version {other} is not supported; migration required"
            ));
        }
    }

    connection.commit().map_err(|error| error.to_string())?;
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        set_private_file(Path::new(&sidecar))?;
    }
    Ok(())
}

pub fn bump_revision(connection: &Connection) -> Result<u64> {
    connection
        .execute(
            "UPDATE ui_state SET revision = revision + 1, updated_at = ?1 WHERE id = 1",
            [now_millis()],
        )
        .map_err(|error| error.to_string())?;
    let revision: i64 = connection
        .query_row("SELECT revision FROM ui_state WHERE id = 1", [], |row| {
            row.get(0)
        })
        .map_err(|error| error.to_string())?;
    u64::try_from(revision).map_err(|_| "invalid revision".to_owned())
}

pub fn current_revision(connection: &Connection) -> Result<u64> {
    let revision: i64 = connection
        .query_row("SELECT revision FROM ui_state WHERE id = 1", [], |row| {
            row.get(0)
        })
        .map_err(|error| error.to_string())?;
    u64::try_from(revision).map_err(|_| "invalid revision".to_owned())
}

pub fn get_ui_state(connection: &Connection) -> Result<UiState> {
    let (revision, state): (i64, String) = connection
        .query_row(
            "SELECT revision, state FROM ui_state WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|error| error.to_string())?;
    Ok(UiState {
        revision: u64::try_from(revision).unwrap_or(0),
        state: serde_json::from_str(&state).unwrap_or(Value::Object(Default::default())),
    })
}

pub fn put_ui_state(
    connection: &mut Connection,
    expected_revision: u64,
    state: &Value,
    request_id: &str,
) -> Result<UiState> {
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    // UI keys predate namespaced write keys. Only replay this kind of
    // receipt. An unrelated operation can also have state and revision.
    if !request_id.is_empty() {
        let existing = transaction
            .query_row(
                "SELECT kind,status,result FROM operations WHERE idempotency_key=?1",
                [request_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((kind, status, result)) = existing {
            if kind != "ui_state.put" || status != "done" {
                return Err("state revision conflict: request ID already in use".into());
            }
            return serde_json::from_str(&result.ok_or("missing UI state receipt")?)
                .map_err(|error| error.to_string());
        }
    }
    let current = current_revision(&transaction)?;
    if current != expected_revision {
        return Err(format!(
            "state revision conflict: expected {expected_revision}, current {current}"
        ));
    }
    let revision = current + 1;
    let encoded = serde_json::to_string(state).map_err(|error| error.to_string())?;
    transaction
        .execute(
            "UPDATE ui_state SET revision = ?1, state = ?2, updated_at = ?3 WHERE id = 1",
            params![
                i64::try_from(revision).unwrap_or(i64::MAX),
                encoded,
                now_millis()
            ],
        )
        .map_err(|error| error.to_string())?;
    let result = UiState {
        revision,
        state: state.clone(),
    };
    record_operation(
        &transaction,
        request_id,
        "ui_state.put",
        state,
        &serde_json::to_value(&result).map_err(|error| error.to_string())?,
    )?;
    transaction.commit().map_err(|error| error.to_string())?;
    Ok(result)
}

pub fn get_draft(connection: &Connection, session_id: &str) -> Result<Option<Draft>> {
    connection
        .query_row(
            "SELECT session_id, text, files, updated_at FROM drafts WHERE session_id = ?1",
            [session_id],
            |row| {
                let files: String = row.get(2)?;
                Ok(Draft {
                    session_id: row.get(0)?,
                    text: row.get(1)?,
                    files: serde_json::from_str(&files).unwrap_or_default(),
                    updated_at: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())
}

pub fn put_draft(connection: &Connection, draft: &Draft) -> Result<()> {
    connection
        .execute(
            "INSERT INTO drafts(session_id, text, files, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_id) DO UPDATE SET text = excluded.text,
             files = excluded.files, updated_at = excluded.updated_at",
            params![
                draft.session_id,
                draft.text,
                serde_json::to_string(&draft.files).map_err(|error| error.to_string())?,
                draft.updated_at
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn operation_result(connection: &Connection, key: &str) -> Result<Option<Value>> {
    if key.is_empty() {
        return Ok(None);
    }
    let result: Option<String> = connection
        .query_row(
            "SELECT result FROM operations WHERE idempotency_key = ?1 AND status = 'done'",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    match result {
        Some(value) => serde_json::from_str(&value)
            .map(Some)
            .map_err(|error| error.to_string()),
        None => Ok(None),
    }
}

/// Insert an intent without replacing an earlier side effect or its receipt.
/// This also works inside a caller-owned transaction.
pub(crate) fn reserve_operation(
    connection: &Connection,
    id: &str,
    key: &str,
    kind: &str,
    request: &Value,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO operations (id,kind,idempotency_key,status,request,created_at,updated_at)
         VALUES (?1,?2,?3,'started',?4,?5,?5) ON CONFLICT(idempotency_key) DO NOTHING",
        params![id, kind, key, request.to_string(), now_millis()],
    )
}

pub fn record_operation(
    connection: &Connection,
    key: &str,
    kind: &str,
    request: &Value,
    result: &Value,
) -> Result<()> {
    if key.is_empty() {
        return Ok(());
    }
    let now = now_millis();
    let updated = connection
        .execute(
            "INSERT INTO operations(id, kind, idempotency_key, status, request, result, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'done', ?4, ?5, ?6, ?6)
             ON CONFLICT(idempotency_key) DO UPDATE SET status = 'done', result = excluded.result,
             updated_at = excluded.updated_at
             WHERE operations.kind = excluded.kind AND operations.request = excluded.request",
            params![
                format!("op-{}", uuid::Uuid::new_v4().simple()),
                kind,
                key,
                serde_json::to_string(request).map_err(|error| error.to_string())?,
                serde_json::to_string(result).map_err(|error| error.to_string())?,
                now
            ],
        )
        .map_err(|error| error.to_string())?;
    if updated != 1 {
        return Err("operation key was reserved for another request".into());
    }
    Ok(())
}

pub fn cache_sessions(connection: &mut Connection, sessions: &[SessionSummary]) -> Result<()> {
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;
    for session in sessions {
        resolve_session_owner(&transaction, &session.id, Some(&session.device_id))?;
        save_session(&transaction, session).map_err(|error| error.to_string())?;
    }
    transaction.commit().map_err(|error| error.to_string())
}

pub(crate) fn save_session(
    connection: &Connection,
    session: &SessionSummary,
) -> rusqlite::Result<()> {
    connection
            .execute(
                "INSERT INTO sessions(id, device_id, title, workspace, agent, model, parent_id,
                 status, created_at, updated_at, raw) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET title = excluded.title, workspace = excluded.workspace, agent = excluded.agent,
                 model = excluded.model, parent_id = excluded.parent_id, status = excluded.status,
                 created_at = excluded.created_at, updated_at = excluded.updated_at
                 WHERE sessions.device_id = excluded.device_id",
                params![
                    session.id,
                    session.device_id,
                    session.title,
                    session.workspace,
                    session.agent,
                    session.model,
                    session.parent_id,
                    session.status,
                    session.created_at,
                    session.updated_at,
                    "{}"
                ],
            )
            .and_then(require_update)
}

pub(crate) fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionSummary> {
    Ok(SessionSummary {
        id: row.get(0)?,
        device_id: row.get(1)?,
        title: row.get(2)?,
        workspace: row.get(3)?,
        agent: row.get(4)?,
        model: row.get(5)?,
        parent_id: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

#[cfg(test)]
pub fn cached_sessions(connection: &Connection, limit: u32) -> Result<Vec<SessionSummary>> {
    let mut statement = connection
        .prepare(
            "SELECT id, device_id, title, workspace, agent, model, parent_id, status,
             created_at, updated_at FROM sessions ORDER BY updated_at DESC LIMIT ?1",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([limit.clamp(1, 500)], session_row)
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn cached_sessions_for_device(
    connection: &Connection,
    device_id: &str,
    limit: u32,
) -> Result<Vec<SessionSummary>> {
    let mut statement = connection
        .prepare(
            "SELECT id, device_id, title, workspace, agent, model, parent_id, status,
             created_at, updated_at FROM sessions WHERE device_id = ?1
             ORDER BY updated_at DESC LIMIT ?2",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params![device_id, limit.clamp(1, 500)], session_row)
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

pub fn cache_messages(
    connection: &mut Connection,
    session_id: &str,
    device: &str,
    messages: &[SessionMessage],
) -> Result<()> {
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;
    if !messages.is_empty() {
        set_session_owner(&transaction, session_id, device)?;
    }
    for message in messages {
        if message.session_id != session_id || message.id.is_empty() {
            return Err("invalid message identity".into());
        }
        store_message(&transaction, session_id, message, Some(device))
            .map_err(|error| error.to_string())?;
    }
    transaction.commit().map_err(|error| error.to_string())
}

pub(crate) fn save_message(
    connection: &Connection,
    session_id: &str,
    message: &SessionMessage,
) -> rusqlite::Result<()> {
    store_message(connection, session_id, message, None)
}

fn store_message(
    connection: &Connection,
    session_id: &str,
    message: &SessionMessage,
    device: Option<&str>,
) -> rusqlite::Result<()> {
    connection
        .execute(
            "INSERT INTO messages(id, session_id, role, text, parts, created_at, raw)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, CASE WHEN ?7 IS NULL THEN '{}' ELSE json_object('device_id', ?7) END)
                 ON CONFLICT(id) DO UPDATE SET role = excluded.role, text = excluded.text,
                 parts = excluded.parts, created_at = excluded.created_at, raw = excluded.raw
                 WHERE messages.session_id = excluded.session_id
                   AND (json_extract(messages.raw,'$.device_id') IS NULL OR json_extract(messages.raw,'$.device_id')=?7)",
            params![
                message.id,
                session_id,
                message.role,
                message.text,
                message.parts.to_string(),
                message.created_at,
                device
            ],
        )
        .and_then(require_update)
}

// A conditional upsert that did not match must roll back its caller's
// transaction. Otherwise a collision would look like a successful cache write.
fn require_update(changed: usize) -> rusqlite::Result<()> {
    if changed == 1 {
        Ok(())
    } else {
        Err(rusqlite::Error::QueryReturnedNoRows)
    }
}

pub fn cached_messages_for_device(
    connection: &mut Connection,
    session_id: &str,
    device: &str,
    limit: u32,
) -> Result<Vec<SessionMessage>> {
    // Offline reads require positive evidence, unlike live requests where
    // unknown external sessions may be looked up on the selected device.
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;
    if known_owner(&tx, session_id)?.as_deref() != Some(device) {
        return Err("cached session device could not be verified".into());
    }
    // Legacy rows without provenance remain on disk. They become available
    // offline as each message is refreshed from its verified device.
    load_messages(&tx, session_id, limit, Some(device))
}

pub fn cached_messages(
    connection: &Connection,
    session_id: &str,
    limit: u32,
) -> Result<Vec<SessionMessage>> {
    load_messages(connection, session_id, limit, None)
}

fn load_messages(
    connection: &Connection,
    session_id: &str,
    limit: u32,
    device: Option<&str>,
) -> Result<Vec<SessionMessage>> {
    let mut statement = connection
        .prepare(
            "SELECT id, session_id, role, text, parts, created_at FROM messages
             WHERE session_id = ?1 AND (?3 IS NULL OR json_extract(raw, '$.device_id')=?3)
             ORDER BY created_at DESC LIMIT ?2",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params![session_id, limit.clamp(1, 500), device], |row| {
            let parts: String = row.get(4)?;
            Ok(SessionMessage {
                id: row.get(0)?,
                session_id: row.get(1)?,
                role: row.get(2)?,
                text: row.get(3)?,
                parts: serde_json::from_str(&parts).unwrap_or(Value::Array(Vec::new())),
                created_at: row.get(5)?,
            })
        })
        .map_err(|error| error.to_string())?;
    let mut messages = rows
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    messages.reverse();
    Ok(messages)
}

/// Keep the daemon's read-only policy in local session metadata. A later
/// provider list response can omit the workspace and must not clear it.
pub fn remember_plan(
    connection: &Connection,
    id: &str,
    workspace: &str,
    device: &str,
    home: bool,
) -> Result<()> {
    // Preserve the original home_plan marker for existing databases.
    let marker = if home { "home_plan" } else { "read_only_plan" };
    connection.execute(
        "INSERT INTO sessions(id, workspace, device_id, agent, raw) VALUES (?1, ?2, ?3, 'plan', json_object(?4, 1))
         ON CONFLICT(id) DO UPDATE SET workspace = excluded.workspace, agent = 'plan',
         raw = json_set(sessions.raw, '$.' || ?4, 1)
         WHERE sessions.device_id = excluded.device_id",
        params![id, workspace, device, marker],
    ).and_then(require_update).map_err(|err| err.to_string())
}

pub fn explicit_remote_plan(connection: &Connection, id: &str, device: &str) -> Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND device_id=?2
             AND json_extract(raw, '$.read_only_plan')=1 AND json_extract(raw, '$.home_plan') IS NULL)",
        params![id,device], |row| row.get(0),
    ).map_err(|err| err.to_string())
}

pub fn read_only_session(connection: &Connection, id: &str) -> Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND (json_extract(raw, '$.home_plan')=1
           OR json_extract(raw, '$.read_only_plan')=1))
           OR EXISTS(SELECT 1 FROM run_sessions WHERE session_id=?1 AND purpose IN ('plan','verify','synthesize'))",
        [id], |row| row.get(0),
    ).map_err(|err| err.to_string())
}

pub fn set_session_owner(connection: &Connection, session_id: &str, device_id: &str) -> Result<()> {
    if claim_session(connection, session_id, device_id)? {
        Ok(())
    } else {
        Err("conflicting session owner".into())
    }
}

pub(super) fn claim_session(
    connection: &Connection,
    session_id: &str,
    device_id: &str,
) -> Result<bool> {
    if !valid_resource_id(session_id) || !valid_resource_id(device_id) {
        return Err("invalid session or device ID".into());
    }
    // One conditional statement, also safe for callers outside a transaction.
    let changed = connection
        .execute(
            "INSERT INTO session_owners(session_id, device_id)
         SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM sessions WHERE id=?1 AND device_id<>?2)
            AND NOT EXISTS (SELECT 1 FROM run_sessions WHERE session_id=?1 AND device_id<>?2)
         ON CONFLICT(session_id) DO UPDATE SET device_id=excluded.device_id
            WHERE session_owners.device_id=excluded.device_id",
            params![session_id, device_id],
        )
        .map_err(|error| error.to_string())?;
    Ok(changed == 1)
}

/// Some typed routes have no device parameter. Refuse conflicting
/// records instead of sending a permission reply to the wrong service.
pub fn resolve_session_owner(
    connection: &Connection,
    id: &str,
    requested: Option<&str>,
) -> Result<String> {
    let owner = known_owner(connection, id)?;
    if let Some(device) = requested {
        if !valid_resource_id(device) || owner.as_deref().is_some_and(|known| known != device) {
            return Err("ambiguous or invalid device owner".into());
        }
        return Ok(device.to_owned());
    }
    Ok(owner.unwrap_or_else(|| "local".into()))
}

fn known_owner(connection: &Connection, id: &str) -> Result<Option<String>> {
    if !valid_resource_id(id) {
        return Err("invalid session ID".into());
    }
    let (count, owner) = connection
        .query_row(
            "SELECT count(*), coalesce(min(device_id), 'local') FROM (
                SELECT device_id FROM session_owners WHERE session_id=?1
                UNION SELECT device_id FROM run_sessions WHERE session_id=?1
                UNION SELECT device_id FROM sessions WHERE id=?1)",
            [id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .map_err(|err| err.to_string())?;
    match count {
        0 => Ok(None),
        1 if valid_resource_id(&owner) => Ok(Some(owner)),
        _ => Err("ambiguous or invalid device owner".into()),
    }
}

pub fn session_owners(connection: &Connection) -> Result<HashMap<String, String>> {
    let mut statement = connection
        .prepare("SELECT session_id, device_id FROM session_owners")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| error.to_string())?;
    rows.collect::<std::result::Result<HashMap<_, _>, _>>()
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_db() -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("yylva.db");
        (directory, path)
    }

    #[test]
    fn operation_reservations_cannot_be_replaced_by_another_request() {
        let (_directory, path) = temp_db();
        initialize_database(&path).unwrap();
        let db = Connection::open(path).unwrap();
        let request = json!({"path":"one"});
        assert_eq!(
            reserve_operation(&db, "id1", "key", "stage", &request).unwrap(),
            1
        );
        assert_eq!(
            reserve_operation(&db, "id2", "key", "stage", &request).unwrap(),
            0
        );
        assert!(record_operation(&db, "key", "commit", &request, &json!(true)).is_err());
        assert!(record_operation(&db, "key", "stage", &json!({}), &json!(true)).is_err());
        assert_eq!(operation_result(&db, "key").unwrap(), None);
        record_operation(&db, "key", "stage", &request, &json!(true)).unwrap();
        assert_eq!(operation_result(&db, "key").unwrap(), Some(json!(true)));
    }

    #[test]
    fn session_owner_fails_closed_on_ambiguous_or_empty_devices() {
        let (_directory, path) = temp_db();
        initialize_database(&path).unwrap();
        let db = Connection::open(path).unwrap();
        assert_eq!(
            resolve_session_owner(&db, "external", None).unwrap(),
            "local"
        );
        db.execute(
            "INSERT INTO sessions(id, device_id) VALUES ('s','east')",
            [],
        )
        .unwrap();
        assert_eq!(resolve_session_owner(&db, "s", None).unwrap(), "east");
        set_session_owner(&db, "s", "east").unwrap();
        assert_eq!(resolve_session_owner(&db, "s", None).unwrap(), "east");
        assert!(set_session_owner(&db, "s", "west").is_err());
        assert_eq!(resolve_session_owner(&db, "s", None).unwrap(), "east");
        // Pre-existing contradictory records must still fail closed.
        db.execute(
            "UPDATE session_owners SET device_id='west' WHERE session_id='s'",
            [],
        )
        .unwrap();
        assert!(resolve_session_owner(&db, "s", None).is_err());
        assert!(set_session_owner(&db, "external", " ").is_err());
        db.execute("INSERT INTO session_owners VALUES ('external', ' ')", [])
            .unwrap();
        assert!(resolve_session_owner(&db, "external", None).is_err());
    }

    #[test]
    fn migrates_v2_to_current_schema() {
        let (_directory, path) = temp_db();
        let connection = Connection::open(&path).expect("open");
        connection
            .execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta VALUES ('schema_version', '2');
                 CREATE TABLE runs (id TEXT PRIMARY KEY, kind TEXT NOT NULL, goal TEXT NOT NULL,
                 workspace TEXT NOT NULL, session_id TEXT NOT NULL, status TEXT NOT NULL,
                 created_at INTEGER NOT NULL);",
            )
            .expect("v2");
        drop(connection);

        initialize_database(&path).expect("migrate");
        let connection = Connection::open(&path).expect("reopen");
        let version: String = connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("version");
        assert_eq!(version, SCHEMA_VERSION);
        database_health(&path).expect("healthy");
    }

    #[test]
    fn migrates_v3_to_current_schema_with_roadmap_tables() {
        let (_directory, path) = temp_db();
        let connection = Connection::open(&path).expect("open");
        connection
            .execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta VALUES ('schema_version', '3');",
            )
            .and_then(|_| connection.execute_batch(V3_TABLES))
            .expect("v3");
        drop(connection);

        initialize_database(&path).expect("migrate");
        let connection = Connection::open(&path).expect("reopen");
        let version: String = connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("version");
        assert_eq!(version, SCHEMA_VERSION);
        for table in [
            "runs",
            "tasks",
            "attempts",
            "worktrees",
            "reviews",
            "attention_items",
            "usage_records",
            "events",
            "projects",
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |row| row.get(0),
                )
                .expect("table lookup");
            assert_eq!(count, 1, "missing table {table}");
        }
        database_health(&path).expect("healthy");
    }

    #[test]
    fn upgrade_preserves_v4_runs_and_v5_notes_across_restart() {
        let (_directory, path) = temp_db();
        let conn = Connection::open(&path).unwrap();
        create_v4_schema(&conn).unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('schema_version', '4');
             INSERT INTO runs(id, goal, workspace, status, created_at, revision)
                 VALUES ('run', 'keep', '/fixture', 'paused', 42, 7);",
        )
        .unwrap();
        drop(conn);
        initialize_database(&path).unwrap();
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO projects(id, name, device_id, canonical_root, note_text, note_revision)
                 VALUES ('p', 'name', 'local', '/fixture', 'resume', 3);",
        )
        .unwrap();
        drop(conn);
        initialize_database(&path).unwrap();
        database_health(&path).unwrap();
        let conn = Connection::open(&path).unwrap();
        let preserved: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM runs JOIN projects ON workspace = canonical_root
              WHERE runs.id='run' AND goal='keep' AND status='paused' AND revision=7
              AND projects.id='p' AND note_text='resume' AND note_revision=3)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(preserved);
    }

    #[test]
    fn failed_version_write_rolls_back_all_schema_steps() {
        let (_directory, path) = temp_db();
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(V3_TABLES).unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('schema_version', '3');
             CREATE TRIGGER reject_v5 BEFORE UPDATE ON meta WHEN NEW.value = '5'
             BEGIN SELECT RAISE(ABORT, 'injected upgrade failure'); END;",
        )
        .unwrap();
        drop(conn);
        assert!(
            initialize_database(&path)
                .unwrap_err()
                .contains("injected upgrade failure")
        );
        let conn = Connection::open(&path).unwrap();
        let old_schema: bool = conn
            .query_row(
                "SELECT value='3' AND NOT EXISTS (
               SELECT 1 FROM sqlite_master WHERE name IN ('projects','tasks')
             ) FROM meta WHERE key='schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(old_schema);
        conn.execute_batch("DROP TRIGGER reject_v5;").unwrap();
        drop(conn);
        initialize_database(&path).unwrap();
        database_health(&path).unwrap();
    }

    #[test]
    fn rejects_future_schema() {
        let (_directory, path) = temp_db();
        initialize_database(&path).expect("init");
        let connection = Connection::open(&path).expect("open");
        connection
            .execute(
                "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
                [],
            )
            .expect("future");
        drop(connection);
        assert!(initialize_database(&path).is_err());
    }

    #[test]
    fn state_updates_are_revisioned_and_idempotent() {
        let (_directory, path) = temp_db();
        initialize_database(&path).expect("init");
        let mut connection = Connection::open(&path).expect("open");
        let initial = get_ui_state(&connection).expect("initial");
        assert_eq!(initial.revision, 0);

        let state = json!({"openTabs": ["ses_1"]});
        let updated = put_ui_state(&mut connection, 0, &state, "req-1").expect("update");
        assert_eq!(updated.revision, 1);
        let replay = put_ui_state(&mut connection, 0, &json!({}), "req-1").expect("replay");
        assert_eq!(replay, updated);
        assert!(put_ui_state(&mut connection, 0, &state, "req-2").is_err());
    }

    #[test]
    fn unrelated_write_receipts_cannot_be_read_or_replaced_as_ui_state() {
        let (_directory, path) = temp_db();
        initialize_database(&path).unwrap();
        let mut db = Connection::open(path).unwrap();
        let value = json!({"revision":3,"state":{"private":true}});
        record_operation(&db, "session:old", "session.action", &json!({}), &value).unwrap();
        reserve_operation(&db, "pending", "git:new", "git.pr.create", &json!({})).unwrap();
        for key in ["session:old", "git:new"] {
            let error = put_ui_state(&mut db, 0, &json!({}), key).unwrap_err();
            assert!(error.contains("conflict") && !error.contains("private"));
        }
        assert_eq!(operation_result(&db, "session:old").unwrap(), Some(value));
        assert_eq!(current_revision(&db).unwrap(), 0);
    }

    #[test]
    fn provider_cache_binds_first_message_and_rejects_cross_device_collisions() {
        let (_directory, path) = temp_db();
        initialize_database(&path).unwrap();
        let mut db = Connection::open(path).unwrap();
        let message = SessionMessage {
            id: "shared".into(),
            session_id: "a".into(),
            role: "assistant".into(),
            text: "original".into(),
            parts: json!([]),
            created_at: 1,
        };
        let legacy = SessionMessage {
            id: "legacy".into(),
            ..message.clone()
        };
        save_message(&db, "a", &legacy).unwrap();
        assert!(cached_messages_for_device(&mut db, "a", "east", 10).is_err());
        let batch = std::slice::from_ref(&message);
        assert!(cache_messages(&mut db, "wrong", "west", batch).is_err());
        assert_eq!(known_owner(&db, "wrong").unwrap(), None);
        cache_messages(&mut db, "a", "east", batch).unwrap();
        assert_eq!(resolve_session_owner(&db, "a", None).unwrap(), "east");
        assert!(cache_messages(&mut db, "a", "west", batch).is_err());
        assert!(cached_messages_for_device(&mut db, "a", "west", 10).is_err());
        let collision = SessionMessage {
            session_id: "b".into(),
            text: "replacement".into(),
            ..message.clone()
        };
        assert!(cache_messages(&mut db, "b", "west", &[collision]).is_err());
        assert_eq!(known_owner(&db, "b").unwrap(), None);
        assert_eq!(
            cached_messages_for_device(&mut db, "a", "east", 10).unwrap(),
            batch
        );
        assert_eq!(cached_messages(&db, "a", 10).unwrap().len(), 2);
        cache_messages(&mut db, "a", "east", &[legacy]).unwrap();
        assert_eq!(
            cached_messages_for_device(&mut db, "a", "east", 10)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn sessions_and_messages_are_cached() {
        let (_directory, path) = temp_db();
        initialize_database(&path).expect("init");
        let mut connection = Connection::open(&path).expect("open");
        let session = SessionSummary {
            id: "ses_1".to_owned(),
            title: "Test".to_owned(),
            workspace: Some("/tmp/project".to_owned()),
            agent: Some("build".to_owned()),
            model: Some("test/model".to_owned()),
            parent_id: None,
            device_id: "local".to_owned(),
            created_at: 1,
            updated_at: 2,
            status: "idle".to_owned(),
        };
        cache_sessions(&mut connection, std::slice::from_ref(&session)).expect("cache");
        let remote = SessionSummary {
            device_id: "remote".into(),
            title: "unrelated".into(),
            ..session.clone()
        };
        assert!(cache_sessions(&mut connection, &[remote]).is_err());
        assert!(set_session_owner(&connection, &session.id, "remote").is_err());
        assert_eq!(
            cached_sessions(&connection, 10).expect("sessions"),
            vec![session]
        );

        let message = SessionMessage {
            id: "msg_1".to_owned(),
            session_id: "ses_1".to_owned(),
            role: "assistant".to_owned(),
            text: "hello".to_owned(),
            parts: json!([]),
            created_at: 3,
        };
        cache_messages(
            &mut connection,
            "ses_1",
            "local",
            std::slice::from_ref(&message),
        )
        .expect("cache messages");
        assert_eq!(
            cached_messages(&connection, "ses_1", 10).expect("messages"),
            vec![message]
        );
    }
}
