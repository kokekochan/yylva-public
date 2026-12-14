//! An executor is not safe to replay if its process died before the session
//! receipt committed. Reserve before touching Git and fail closed on ambiguity.
use super::*;
use rusqlite::{Connection, params};

fn key(run: &Run, task: &Task) -> String {
    format!(
        "scheduler:{}",
        json!([run.id, run.generation, task.id, task.attempts])
    )
}

impl RunEngine {
    pub(super) fn reserve_dispatch(
        &self,
        db: &Connection,
        run: &mut Run,
        idx: usize,
    ) -> Result<(), String> {
        let task = &mut run.tasks[idx];
        task.attempts += 1;
        task.status = TaskStatus::Running;
        task.session_id.clear();
        task.worktree_id.clear();
        let task = &run.tasks[idx];
        let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
        // No public idempotency_key. Client-provided keys cannot bind this intent.
        tx.execute(
            "INSERT INTO operations(id,kind,status,request,created_at,updated_at)
             VALUES (?1,'scheduler.execute','started',?2,?3,?3)",
            params![
                key(run, task),
                json!({"run":run.id,"generation":run.generation,
                "task":task.id,"attempt":task.attempts})
                .to_string(),
                self.now()
            ],
        )
        .map_err(|e| e.to_string())?;
        Self::bump(run, self.now());
        store::update_run(&tx, run)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub(super) fn finish_dispatch(
        &self,
        db: &Connection,
        run: &Run,
        task: &Task,
        status: &str,
    ) -> Result<(), String> {
        let changed = db
            .execute(
                "UPDATE operations SET status=?2,result=?3,updated_at=?4
             WHERE id=?1 AND kind='scheduler.execute' AND status='started'",
                params![
                    key(run, task),
                    status,
                    json!({"session_id":task.session_id,"worktree_id":task.worktree_id})
                        .to_string(),
                    self.now()
                ],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("Missing scheduler reservation".into());
        }
        Ok(())
    }

    // Only called under the run dispatch guard. A live dispatch cannot overlap
    // this check. A verifier may have a separate session from the executor.
    pub(super) fn interrupt_missing(&self, db: &Connection, run: &mut Run) -> Result<bool, String> {
        let mut interrupted = Vec::new();
        for task in &run.tasks {
            let purpose = match task.status {
                TaskStatus::Running => SessionPurpose::Execute,
                TaskStatus::Verifying => SessionPurpose::Verify,
                _ => continue,
            };
            if Self::latest_task_session(run, task, purpose).is_some() {
                continue;
            }
            db.execute(
                "UPDATE operations SET status='interrupted',updated_at=?2
                 WHERE id=?1 AND kind='scheduler.execute' AND status='started'",
                params![key(run, task), self.now()],
            )
            .map_err(|e| e.to_string())?;
            interrupted.push(task.id.clone());
        }
        for id in &interrupted {
            self.fail_task(
                db,
                run,
                id,
                "Dispatch interrupted before session receipt. Inspect worktrees before retrying.",
            )?;
        }
        Ok(!interrupted.is_empty())
    }

    pub(super) fn recover_dispatch(&self, db: &Connection, run: &mut Run) -> Result<bool, String> {
        let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
        if !self.interrupt_missing(&tx, run)? {
            return Ok(false);
        }
        run.status = RunStatus::Failed;
        run.phase = "failed".to_owned();
        Self::bump(run, self.now());
        store::update_run(&tx, run)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }
}
