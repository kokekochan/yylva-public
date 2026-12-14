//! Manager snapshots, run detail cards and generation-bound steering records.

use crate::{AppState, authorized, error_response, state, store, unauthorized};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::json;
use yylva_core::{ManagerRunCard, ManagerSteerResponse, Run};

fn run_to_card(run: &Run) -> ManagerRunCard {
    let status = serde_json::to_value(run.status)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{:?}", run.status));
    ManagerRunCard {
        id: run.id.clone(),
        mode: run.mode.clone(),
        workspace: run.workspace.clone(),
        status,
        revision: run.revision,
        generation: run.generation,
        goal: run.goal.clone(),
        updated_at: run.updated_at,
    }
}

#[derive(Deserialize)]
pub(crate) struct SteerRequest {
    message: String,
    expected_generation: u64,
    #[serde(default)]
    request_id: String,
}

pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match Connection::open(&*state.database).and_then(|mut conn| store::manager_snapshot(&mut conn))
    {
        Ok(snapshot) => Json(snapshot).into_response(),
        Err(_) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "manager snapshot unavailable",
        ),
    }
}

pub(crate) async fn detail(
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
    match store::get_run(&conn, &id) {
        Ok(Some(run)) => Json(run_to_card(&run)).into_response(),
        Ok(None) => error_response(StatusCode::NOT_FOUND, "run not found"),
        Err(_) => error_response(StatusCode::INTERNAL_SERVER_ERROR, "run unavailable"),
    }
}

pub(crate) async fn steer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<SteerRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(mut conn) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match record_steer(&mut conn, &id, &req) {
        Ok(record) => Json(record).into_response(),
        Err((status, detail)) => error_response(status, detail),
    }
}

type Failure = (StatusCode, &'static str);
const UNAVAILABLE: Failure = (
    StatusCode::INTERNAL_SERVER_ERROR,
    "steering record unavailable",
);
const KEY_CONFLICT: Failure = (StatusCode::CONFLICT, "steering request ID already in use");

fn record_steer(
    conn: &mut Connection,
    id: &str,
    req: &SteerRequest,
) -> Result<ManagerSteerResponse, Failure> {
    let msg = req.message.trim();
    if msg.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "steering message must not be empty",
        ));
    }
    let key = req.request_id.trim();
    // Acquire the write reservation before checking generation or the key.
    // The local event and its receipt must survive or roll back together.
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| UNAVAILABLE)?;
    let run = store::get_run(&tx, id)
        .map_err(|_| UNAVAILABLE)?
        .ok_or((StatusCode::NOT_FOUND, "run not found"))?;
    if run.generation != req.expected_generation {
        return Err((StatusCode::CONFLICT, "stale generation"));
    }
    if run.status.terminal() {
        return Err((StatusCode::CONFLICT, "run has ended"));
    }
    let payload = json!({"run_id":id, "generation":run.generation, "message":msg});
    let receipt = ManagerSteerResponse {
        ok: true,
        run_id: run.id,
        generation: run.generation,
        message: msg.to_owned(),
        detail: "Recorded in the run history only. No message was sent to the agent.".to_owned(),
    };
    if !key.is_empty() {
        let existing = tx
            .query_row(
                "SELECT kind, status, request FROM operations WHERE idempotency_key = ?1",
                [key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| UNAVAILABLE)?;
        if let Some((kind, status, request)) = existing {
            if kind != "manager.steer"
                || status != "done"
                || serde_json::from_str::<serde_json::Value>(&request).map_err(|_| UNAVAILABLE)?
                    != payload
            {
                return Err(KEY_CONFLICT);
            }
            return Ok(receipt);
        }
    }
    store::append_event(
        &tx,
        id,
        "run.steer",
        &json!({
            "generation": run.generation, "message": msg,
        }),
        state::now_millis(),
    )
    .map_err(|_| UNAVAILABLE)?;
    state::record_operation(&tx, key, "manager.steer", &payload, &json!(receipt))
        .map_err(|_| UNAVAILABLE)?;
    tx.commit().map_err(|_| UNAVAILABLE)?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn fixture() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("db");
        state::initialize_database(&db).unwrap();
        let conn = Connection::open(db).unwrap();
        conn.execute_batch(
            "INSERT INTO runs(id, goal, workspace, status, created_at, generation)
             VALUES ('first', 'test', '/scratch', 'running', 1, 4),
                    ('second', 'test', '/scratch', 'paused', 2, 4)",
        )
        .unwrap();
        (dir, conn)
    }

    fn request() -> SteerRequest {
        SteerRequest {
            message: "check output".into(),
            expected_generation: 4,
            request_id: "key".into(),
        }
    }

    #[test]
    fn concurrent_retries_record_one_event_and_no_delivery_claim() {
        let (dir, mut conn) = fixture();
        let barrier = Arc::new(Barrier::new(2));
        let workers = [0, 1].map(|_| {
            let path = dir.path().join("db");
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut db = Connection::open(path).unwrap();
                barrier.wait();
                record_steer(&mut db, "first", &request()).unwrap()
            })
        });
        let [a, b] = workers.map(|handle| handle.join().unwrap());
        assert_eq!(a, b);
        assert!(a.detail.contains("history only"));
        assert_eq!(record_steer(&mut conn, "first", &request()).unwrap(), a);
        let events = store::list_events(&conn, "first", 0, 10).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "run.steer");
        assert_eq!(
            events[0].data,
            json!({"generation":4,"message":"check output"})
        );
        assert_eq!(
            state::operation_result(&conn, "key").unwrap(),
            Some(json!(a))
        );
    }

    #[test]
    fn key_is_bound_to_operation_run_generation_and_message() {
        let (_dir, mut conn) = fixture();
        state::record_operation(
            &conn,
            "other",
            "different",
            &json!({}),
            &json!({"private":true}),
        )
        .unwrap();
        record_steer(&mut conn, "first", &request()).unwrap();
        let mut req = request();
        assert_eq!(record_steer(&mut conn, "second", &req), Err(KEY_CONFLICT));
        req.message = "other payload".into();
        assert_eq!(record_steer(&mut conn, "first", &req), Err(KEY_CONFLICT));
        req.request_id = "other".into();
        assert_eq!(record_steer(&mut conn, "first", &req), Err(KEY_CONFLICT));
        conn.execute("UPDATE runs SET generation=5", []).unwrap();
        let mut req = request();
        assert_eq!(
            record_steer(&mut conn, "first", &req).unwrap_err().0,
            StatusCode::CONFLICT
        );
        req.expected_generation = 5;
        assert_eq!(record_steer(&mut conn, "first", &req), Err(KEY_CONFLICT));
        assert_eq!(store::list_events(&conn, "first", 0, 10).unwrap().len(), 1);
        assert!(
            store::list_events(&conn, "second", 0, 10)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn terminal_runs_cannot_be_steered() {
        let (_dir, mut conn) = fixture();
        for status in ["failed", "done", "cancelled"] {
            conn.execute("UPDATE runs SET status=?1", [status]).unwrap();
            assert_eq!(
                record_steer(&mut conn, "first", &request()).unwrap_err().0,
                StatusCode::CONFLICT
            );
        }
        assert!(
            store::list_events(&conn, "first", 0, 10)
                .unwrap()
                .is_empty()
        );
        assert!(state::operation_result(&conn, "key").unwrap().is_none());
    }

    #[test]
    fn event_and_receipt_fail_together() {
        let (_dir, mut conn) = fixture();
        for table in ["operations", "events"] {
            conn.execute_batch(&format!(
                "CREATE TRIGGER reject_insert BEFORE INSERT ON {table}
                 BEGIN SELECT RAISE(FAIL,'injected error'); END;"
            ))
            .unwrap();
            assert_eq!(
                record_steer(&mut conn, "first", &request()),
                Err(UNAVAILABLE)
            );
            assert!(
                store::list_events(&conn, "first", 0, 10)
                    .unwrap()
                    .is_empty()
            );
            assert!(state::operation_result(&conn, "key").unwrap().is_none());
            conn.execute_batch("DROP TRIGGER reject_insert").unwrap();
        }
        record_steer(&mut conn, "first", &request()).unwrap();
    }

    #[test]
    fn recent_history_cannot_hide_active_runs_scheduled_work_or_inbox() {
        let (_dir, mut conn) = fixture();
        conn.execute_batch(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<502)
             INSERT INTO runs(id, goal, workspace, status, created_at, updated_at)
             SELECT 'active'||n, 'work', '/scratch', 'running', n, n FROM seq;
             INSERT INTO runs(id, goal, workspace, status, created_at, updated_at)
             SELECT 'done'||id, 'done', '/scratch', 'done', created_at, updated_at+1000 FROM runs;
             INSERT INTO attention_items(id, kind, title, created_at)
             SELECT id, 'approval', 'waiting', updated_at FROM runs WHERE status='running';
             INSERT INTO attention_items(id, kind, title, created_at, status)
             SELECT id, 'approval', 'closed', updated_at, 'resolved' FROM runs WHERE status='done';
             INSERT INTO attention_items(id, kind, title, created_at, status)
             VALUES ('later','approval','later',2000,'snoozed'), ('seen','approval','seen',2001,'acknowledged');"
        ).unwrap();
        let result = store::manager_snapshot(&mut conn).unwrap();
        assert_eq!(result.active.len(), 504);
        assert!(result.active.iter().any(|r| r.id == "second"));
        assert_eq!(result.completed.len(), 50);
        assert_eq!(result.completed[0].id, "doneactive502");
        assert_eq!(result.inbox_count, 503);
        let ids = store::schedulable_ids(&conn).unwrap();
        assert_eq!(ids.len(), 503);
        assert_eq!(ids[0], "first");
        assert!(!ids.iter().any(|id| id == "second"));
        assert_eq!(store::list_attention(&conn, false, 200).unwrap().len(), 505);
        let all = store::list_attention(&conn, true, 500).unwrap();
        assert!(all.iter().any(|a| a.id == "first"));
        assert_eq!(all.len(), 1005);
    }
}
