//! Codex owns the thread. Yylva stores its ID, one redacted final message
//! and the launch reservation in the same journal as other daemon work.
use super::{BackendError, ResultB, missing};
use crate::state::{self, now_millis};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::path::PathBuf;
use yylva_core::{SessionListResponse, SessionMessage, SessionSummary};

pub(super) struct Sessions(pub PathBuf);

fn unavailable(_: rusqlite::Error) -> BackendError {
    BackendError::failed("Codex session journal unavailable")
}

impl Sessions {
    fn open(&self) -> ResultB<Connection> {
        Connection::open(&self.0).map_err(unavailable)
    }

    /// The caller holds the daemon's instance lock. Never re-send an executor
    /// after a restart, even if the run did not record its session in time.
    pub fn recover(database: PathBuf) -> rusqlite::Result<Self> {
        let mut db = Connection::open(&database)?;
        let tx = db.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO meta(key,value) VALUES ('codex_profile','1')",
            [],
        )?;
        let now = now_millis();
        tx.execute(
            "UPDATE sessions SET status='interrupted', updated_at=?1
             WHERE id IN (SELECT id FROM operations WHERE kind='codex.job' AND status='started')",
            [now],
        )?;
        tx.execute(
            "UPDATE operations SET status='interrupted', updated_at=?1,
              result=json_set(coalesce(result,'{}'),'$.error','Codex daemon restarted. Inspect the worktree before retrying.')
             WHERE kind='codex.job' AND status='started'", [now],
        )?;
        tx.commit()?;
        Ok(Self(database))
    }

    pub fn reserve(
        &self,
        summary: &SessionSummary,
        execution: Option<(String, String, u64)>,
    ) -> ResultB<()> {
        let mut db = self.open()?;
        let tx = db.transaction().map_err(unavailable)?;
        let key = match &execution {
            Some(scope) => format!("codex:{}", json!(scope)),
            None => summary.id.clone(),
        };
        if state::reserve_operation(&tx, &summary.id, &key, "codex.job", &json!(execution))
            .map_err(unavailable)?
            != 1
        {
            return Err(BackendError::failed(
                "Codex execution already reserved. Inspect the original session.",
            ));
        }
        state::save_session(&tx, summary).map_err(unavailable)?;
        tx.commit().map_err(unavailable)
    }

    /// This must succeed before the transport is allowed to send any prompt.
    pub fn record_thread(&self, id: &str, thread: &str) -> Result<(), &'static str> {
        let result = Connection::open(&self.0).and_then(|db| {
            db.execute(
                "UPDATE operations SET result=json_object('thread',?2), updated_at=?3
             WHERE id=?1 AND kind='codex.job' AND status='started' AND result IS NULL",
                params![id, thread, now_millis()],
            )
        });
        if matches!(result, Ok(1)) {
            Ok(())
        } else {
            Err("Could not save the Codex thread before dispatch")
        }
    }

    pub fn finish(
        &self,
        id: &str,
        status: &str,
        output: Result<String, &'static str>,
    ) -> ResultB<()> {
        let mut db = self.open()?;
        let tx = db.transaction().map_err(unavailable)?;
        let now = now_millis();
        if tx.execute(
            "UPDATE operations SET status=?2, updated_at=?3, result=json_set(coalesce(result,'{}'),'$.error',?4)
             WHERE id=?1 AND kind='codex.job' AND status='started'",
            params![id,status,now,output.as_ref().err()],
        ).map_err(unavailable)? == 0 {
            return Ok(());
        }
        tx.execute(
            "UPDATE sessions SET status=?2, updated_at=?3 WHERE id=?1",
            params![id, status, now],
        )
        .map_err(unavailable)?;
        if let Ok(text) = output {
            let message = SessionMessage {
                id: format!("{id}-final"),
                session_id: id.into(),
                role: "assistant".into(),
                text: yylva_diagnostics::Redactor::new(vec![]).redact(&text),
                parts: Value::Null,
                created_at: now,
            };
            state::save_message(&tx, id, &message).map_err(unavailable)?;
        }
        tx.commit().map_err(unavailable)
    }

    pub fn get(&self, id: &str) -> ResultB<Value> {
        let (summary, error) = self.open()?.query_row(
            "SELECT s.id,device_id,title,workspace,agent,model,parent_id,s.status,s.created_at,s.updated_at,
                    json_extract(o.result,'$.error')
             FROM sessions s JOIN operations o ON s.id=o.id
             WHERE s.id=?1 AND o.kind='codex.job'", [id],
            |row| Ok((state::session_row(row)?,row.get::<_,Option<String>>(10)?)),
        ).map_err(|e| if matches!(e,rusqlite::Error::QueryReturnedNoRows) { missing() } else { unavailable(e) })?;
        let mut value = json!(summary);
        if let Some(message) = error {
            value["error"] = Value::String(message);
        }
        Ok(value)
    }

    pub fn list(&self, limit: u32, cursor: Option<&str>) -> ResultB<SessionListResponse> {
        let db = self.open()?;
        let limit = limit.clamp(1, 500) as usize;
        let before: i64 = match cursor.filter(|c| !c.is_empty()) {
            Some(id) => db
                .query_row(
                    "SELECT rowid FROM operations WHERE id=?1 AND kind='codex.job'",
                    [id],
                    |row| row.get(0),
                )
                .map_err(|_| missing())?,
            None => i64::MAX,
        };
        let mut query = db.prepare(
            "SELECT s.id,device_id,title,workspace,agent,model,parent_id,s.status,s.created_at,s.updated_at
             FROM operations o JOIN sessions s ON s.id=o.id
             WHERE o.kind='codex.job' AND o.rowid<?1 ORDER BY o.rowid DESC LIMIT ?2",
        ).map_err(unavailable)?;
        let mut sessions = query
            .query_map(params![before, (limit + 1) as i64], state::session_row)
            .map_err(unavailable)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(unavailable)?;
        let cursor = (sessions.len() > limit).then(|| sessions[limit - 1].id.clone());
        sessions.truncate(limit);
        Ok(SessionListResponse {
            sessions,
            cursor,
            revision: 0,
        })
    }

    pub fn messages(&self, id: &str, limit: u32) -> ResultB<Vec<SessionMessage>> {
        self.get(id)?;
        state::cached_messages(&self.open()?, id, limit)
            .map_err(|_| BackendError::failed("Cannot read Codex messages"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state;

    fn stub(id: &str) -> SessionSummary {
        serde_json::from_value(
            json!({"id":id,"title":"Fixture","device_id":"local","status":"running"}),
        )
        .unwrap()
    }

    #[test]
    fn cursor_is_scoped_to_journaled_codex_sessions() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("test.db");
        state::initialize_database(&db_path).unwrap();
        let db = Connection::open(&db_path).unwrap();
        let store = Sessions::recover(db_path).unwrap();
        for id in ["s1", "s2", "s3"] {
            store.reserve(&stub(id), None).unwrap();
        }
        state::save_session(&db, &stub("external")).unwrap();
        let page = store.list(2, None).unwrap();
        assert_eq!(page.sessions, vec![stub("s3"), stub("s2")]);
        let last = store.list(2, page.cursor.as_deref()).unwrap();
        assert_eq!(last.sessions, vec![stub("s1")]);
        assert!(last.cursor.is_none());
        assert!(store.list(1, Some("external")).is_err());
        assert!(store.get("external").is_err());
        assert!(store.messages("external", 1).is_err());
    }

    #[test]
    fn save_and_cancel_leave_a_single_terminal_outcome() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("test.db");
        state::initialize_database(&db_path).unwrap();
        let db = Connection::open(&db_path).unwrap();
        let store = Sessions::recover(db_path).unwrap();
        store.reserve(&stub("s"), None).unwrap();
        store.record_thread("s", "thread").unwrap();
        assert!(store.record_thread("s", "other").is_err());
        db.execute_batch("CREATE TRIGGER broken BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
        assert!(
            store
                .finish("s", "completed", Ok("message".into()))
                .is_err()
        );
        assert_eq!(store.get("s").unwrap()["status"], "running");
        db.execute_batch("DROP TRIGGER broken;").unwrap();
        store.finish("s", "cancelled", Err("cancelled")).unwrap();
        store
            .finish("s", "completed", Ok("late reply".into()))
            .unwrap();
        let session = store.get("s").unwrap();
        assert_eq!(session["status"], "cancelled");
        assert_eq!(session["error"], "cancelled");
        assert!(store.messages("s", 10).unwrap().is_empty());
    }
}
