//! Persistent project-keeping routes (P1/P2): register/open by canonical root,
//! list with fresh Git branch/dirty state, revisioned notes, preferences, and resume.

use crate::{AppState, authorized, error_response, unauthorized, validate_workspace};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use yylva_core::{ProjectListResponse, ProjectRecord, ProjectResumeResponse};
use yylva_git::workspace;

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn row_to_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectRecord> {
    Ok(ProjectRecord {
        id: row.get("id")?,
        name: row.get("name")?,
        device_id: row.get("device_id")?,
        canonical_root: row.get("canonical_root")?,
        remote_url: row.get("remote_url")?,
        default_branch: row.get("default_branch")?,
        preferred_backend: row.get("preferred_backend")?,
        preferred_model: row.get("preferred_model")?,
        note_text: row.get("note_text")?,
        note_revision: row.get("note_revision")?,
        handoff_text: row.get("handoff_text")?,
        last_session_id: row.get("last_session_id")?,
        last_run_id: row.get("last_run_id")?,
        updated_at: row.get("updated_at")?,
    })
}

async fn enrich_project(project: ProjectRecord, active_backend: &str) -> ProjectResumeResponse {
    let path = PathBuf::from(&project.canonical_root);
    let (current_branch, dirty, summary) = match workspace::status(&path).await {
        Ok(st) => {
            let label = if st.dirty { "dirty" } else { "clean" };
            let summary = format!("{} on {} ({label})", project.name, st.branch);
            (st.branch, st.dirty, summary)
        }
        // v7 has no unknown state. Keep notes accessible, but do not claim
        // a clean tree or invent a branch when Git cannot inspect the root.
        Err(_) => (
            String::new(),
            true,
            format!("{} (Git status unavailable)", project.name),
        ),
    };
    ProjectResumeResponse {
        project,
        active_backend: active_backend.to_owned(),
        current_branch,
        dirty,
        summary,
    }
}

#[derive(Deserialize)]
pub(crate) struct RegisterProjectRequest {
    workspace: String,
    #[serde(default)]
    name: String,
    #[serde(default = "default_device")]
    device_id: String,
}

fn default_device() -> String {
    "local".to_owned()
}

#[derive(Deserialize)]
pub(crate) struct UpdateNotesRequest {
    note_text: String,
    expected_revision: i64,
}

#[derive(Deserialize)]
pub(crate) struct UpdateProjectRequest {
    #[serde(default)]
    preferred_backend: Option<String>,
    #[serde(default)]
    preferred_model: Option<String>,
    #[serde(default)]
    last_session_id: Option<String>,
    #[serde(default)]
    last_run_id: Option<String>,
    #[serde(default)]
    handoff_text: Option<String>,
}

fn database_error() -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "project database operation failed",
    )
}

async fn project_response(record: rusqlite::Result<ProjectRecord>, backend: &str) -> Response {
    match record {
        Ok(rec) => Json(enrich_project(rec, backend).await).into_response(),
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            error_response(StatusCode::NOT_FOUND, "project not found")
        }
        Err(_) => database_error(),
    }
}

pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(conn) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let rows: Vec<ProjectRecord> = {
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, name, device_id, canonical_root, remote_url, default_branch, \
             preferred_backend, preferred_model, note_text, note_revision, handoff_text, \
             last_session_id, last_run_id, updated_at \
             FROM projects ORDER BY updated_at DESC, name ASC",
        ) else {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "query failed");
        };
        let Ok(iter) = stmt.query_map([], row_to_project) else {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "query map failed");
        };
        let Ok(rows) = iter.collect::<rusqlite::Result<_>>() else {
            return database_error();
        };
        rows
    };
    let mut projects = Vec::with_capacity(rows.len());
    for rec in rows {
        projects.push(enrich_project(rec, state.backend.id()).await);
    }
    Json(ProjectListResponse { projects }).into_response()
}

// A RETURNING row is produced before SQLite commits. Report success only
// after the row is decoded and the write has committed.
fn write_project(
    conn: &mut Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> rusqlite::Result<ProjectRecord> {
    let tx = conn.transaction()?;
    let project = tx.query_row(sql, values, row_to_project)?;
    tx.commit()?;
    Ok(project)
}

pub(crate) async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RegisterProjectRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let canonical = match validate_workspace(&req.workspace) {
        Ok(p) => p,
        Err(err) => return error_response(StatusCode::BAD_REQUEST, err),
    };
    let canonical_str = canonical.to_string_lossy().into_owned();
    let name = if req.name.trim().is_empty() {
        canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".to_owned())
    } else {
        req.name.trim().to_owned()
    };
    let device_id = if req.device_id.trim().is_empty() {
        "local".to_owned()
    } else {
        req.device_id.trim().to_owned()
    };

    let default_branch = workspace::status(&canonical)
        .await
        .map(|s| s.default_branch)
        .unwrap_or_default();
    let Ok(mut conn) = Connection::open(&*state.database) else {
        return database_error();
    };
    let record = write_project(
        &mut conn,
        "INSERT INTO projects(id,name,device_id,canonical_root,default_branch,updated_at)
         VALUES (?1,?2,?3,?4,?5,?6)
         ON CONFLICT(device_id,canonical_root) DO UPDATE SET updated_at=excluded.updated_at
         RETURNING *",
        params![
            format!("proj-{}", uuid::Uuid::new_v4().simple()),
            name,
            device_id,
            canonical_str,
            default_branch,
            now_unix()
        ],
    );
    project_response(record, state.backend.id()).await
}

pub(crate) async fn resume(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(conn) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let record = conn.query_row("SELECT * FROM projects WHERE id=?1", [&id], row_to_project);
    project_response(record, state.backend.id()).await
}

fn write_notes(
    conn: &mut Connection,
    id: &str,
    req: &UpdateNotesRequest,
) -> rusqlite::Result<ProjectRecord> {
    write_project(
        conn,
        "UPDATE projects SET note_text=?1, note_revision=note_revision+1, updated_at=?2
         WHERE id=?3 AND note_revision=?4 RETURNING *",
        params![req.note_text, now_unix(), id, req.expected_revision],
    )
}

pub(crate) async fn update_notes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<UpdateNotesRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(mut conn) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let record = write_notes(&mut conn, &id, &req);
    if matches!(record, Err(rusqlite::Error::QueryReturnedNoRows)) {
        match conn
            .query_row(
                "SELECT note_revision FROM projects WHERE id=?1",
                [&id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
        {
            Ok(Some(current)) => {
                return error_response(
                    StatusCode::CONFLICT,
                    format!(
                        "stale note revision: expected {}, current is {current}",
                        req.expected_revision
                    ),
                );
            }
            Ok(None) => (),
            Err(_) => return database_error(),
        }
    }
    project_response(record, state.backend.id()).await
}

pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<UpdateProjectRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(mut conn) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let record = write_project(
        &mut conn,
        "UPDATE projects SET preferred_backend=COALESCE(?1,preferred_backend),
         preferred_model=COALESCE(?2,preferred_model), last_session_id=COALESCE(?3,last_session_id),
         last_run_id=COALESCE(?4,last_run_id), handoff_text=COALESCE(?5,handoff_text),
         updated_at=?6 WHERE id=?7 RETURNING *",
        params![
            req.preferred_backend,
            req.preferred_model,
            req.last_session_id,
            req.last_run_id,
            req.handoff_text,
            now_unix(),
            id
        ],
    );
    project_response(record, state.backend.id()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("projects.db");
        crate::state::initialize_database(&db).unwrap();
        let conn = Connection::open(&db).unwrap();
        conn.execute(
            "INSERT INTO projects(id,name,device_id,canonical_root) VALUES ('p','Alpha','local',?1)",
            [temp.path().join("missing").to_str().unwrap()],
        ).unwrap();
        (temp, db)
    }

    #[test]
    fn concurrent_note_writers_cannot_overwrite_the_same_revision() {
        let (_temp, db) = fixture();
        let barrier = Barrier::new(2);
        let write = |text: &str| {
            let mut conn = Connection::open(&db).unwrap();
            barrier.wait();
            write_notes(
                &mut conn,
                "p",
                &UpdateNotesRequest {
                    note_text: text.to_owned(),
                    expected_revision: 0,
                },
            )
        };
        let winner = std::thread::scope(|scope| {
            let first = scope.spawn(|| write("one"));
            let second = write("two");
            match (first.join().unwrap(), second) {
                (Ok(saved), Err(rusqlite::Error::QueryReturnedNoRows))
                | (Err(rusqlite::Error::QueryReturnedNoRows), Ok(saved)) => saved,
                _ => panic!("one writer must win and one must be stale"),
            }
        });
        assert_eq!(winner.note_revision, 1);
        let conn = Connection::open(&db).unwrap();
        assert_eq!(
            winner,
            conn.query_row("SELECT * FROM projects WHERE id='p'", [], row_to_project)
                .unwrap()
        );
    }

    #[tokio::test]
    async fn database_failure_is_not_reported_as_success_or_missing_project() {
        let (_temp, db) = fixture();
        let mut conn = Connection::open(db).unwrap();
        let req = UpdateNotesRequest {
            note_text: "note".into(),
            expected_revision: 0,
        };
        let missing = write_notes(&mut conn, "unknown", &req);
        assert_eq!(
            project_response(missing, "none").await.status(),
            StatusCode::NOT_FOUND
        );
        conn.execute_batch(
            "CREATE TRIGGER reject_update BEFORE UPDATE ON projects
            BEGIN SELECT RAISE(ABORT,'write failure'); END;",
        )
        .unwrap();
        let failed = write_notes(&mut conn, "p", &req);
        assert_eq!(
            project_response(failed, "none").await.status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[tokio::test]
    async fn missing_repository_keeps_notes_without_claiming_clean_status() {
        let (_temp, db) = fixture();
        let mut conn = Connection::open(db).unwrap();
        let saved = write_notes(
            &mut conn,
            "p",
            &UpdateNotesRequest {
                note_text: "recover me".into(),
                expected_revision: 0,
            },
        )
        .unwrap();
        let response = enrich_project(saved, "none").await;
        assert!(response.current_branch.is_empty());
        assert!(response.dirty);
        assert_eq!(response.summary, "Alpha (Git status unavailable)");
        assert_eq!(response.project.note_text, "recover me");
    }
}
