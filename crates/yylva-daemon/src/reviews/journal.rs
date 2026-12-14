//! SQLite and Git cannot commit atomically. Reserve an immutable operation,
//! then reconcile its exact post-image before committing the receipt, review,
//! undo data and event together. Never repeat a dispatched request.

use super::{ReviewEngine, combined_patch};
use crate::{state, store};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use std::{hash::Hasher, path::Path};
use yylva_core::{ApplyRequest, Artifact, Diff, Review, ReviewStatus, Run};

const KEY_CONFLICT: &str = "conflict: review request ID already used for a different operation";
const PENDING: &str = "conflict: a review change may have run. Inspect the checkout and retry that change to reconcile it";
const UNCERTAIN: &str =
    "conflict: review outcome uncertain. Inspect the checkout before using a new request ID";

pub(super) fn write(connection: &mut Connection) -> Result<Transaction<'_>, String> {
    connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())
}

struct Operation {
    kind: &'static str,
    key: String,
    request: Value,
}

impl Operation {
    fn new(kind: &'static str, request_id: &str, request: Value) -> Result<Self, String> {
        crate::journal::validate_key(request_id).map_err(|error| error.message())?;
        Ok(Self {
            kind,
            key: format!("review:{request_id}"),
            request,
        })
    }

    fn receipt(&self, db: &Connection) -> Result<Option<Value>, String> {
        // v9 stored raw keys. Only read an old receipt after matching *both*
        // its action and its original request. Never accept another namespace.
        let row = db
            .query_row(
                "SELECT idempotency_key, kind, request, status FROM operations
             WHERE idempotency_key = ?1 OR
             (idempotency_key = ?2 AND kind LIKE 'review.%' AND id LIKE 'op-%')
             ORDER BY idempotency_key = ?1 DESC LIMIT 1",
                params![self.key, &self.key["review:".len()..]],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((key, kind, request, status)) = row else {
            return Ok(None);
        };
        let payload = serde_json::from_str::<Value>(&request).map_err(|_| KEY_CONFLICT)?;
        if kind != self.kind || payload != self.request {
            return Err(KEY_CONFLICT.into());
        }
        match status.as_str() {
            "done" => state::operation_result(db, &key),
            "started" => Ok(None),
            _ => Err(UNCERTAIN.into()),
        }
    }

    fn reserve(&self, db: &Connection) -> Result<(), String> {
        let id = format!("review-op-{}", uuid::Uuid::new_v4().simple());
        if state::reserve_operation(db, &id, &self.key, self.kind, &self.request)
            .map_err(|e| e.to_string())?
            != 1
        {
            return Err(KEY_CONFLICT.into());
        }
        Ok(())
    }
}

fn pending(db: &Connection, review_id: &str) -> Result<Option<String>, String> {
    db.query_row(
        "SELECT idempotency_key FROM operations
         WHERE status='started' AND kind IN ('review.apply','review.undo')
         AND json_extract(request, '$.review') = ?1",
        [review_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

// A clean checkout can mean an undo completed just before a crash. Starting
// another review here would destroy the evidence needed to recover that undo.
fn ensure_checkout_available(db: &Connection, root: &str, id: &str) -> Result<(), String> {
    let other: Option<(String, String)> = db
        .query_row(
            "SELECT r.id, o.kind FROM operations o
         JOIN reviews r ON r.id=json_extract(o.request, '$.review')
         JOIN runs run ON run.id=r.run_id
         WHERE o.status='started' AND o.kind IN ('review.apply','review.undo')
         AND run.repository_root=?1 AND r.id<>?2 LIMIT 1",
            params![root, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some((review, kind)) = other {
        return Err(format!(
            "conflict: reconcile {kind} for {review} in this checkout first"
        ));
    }
    Ok(())
}

fn mark_uncertain(db: &Connection, key: &str) -> Result<(), String> {
    let count = db
        .execute(
            "UPDATE operations SET status='uncertain', updated_at=?2
         WHERE idempotency_key=?1 AND status='started'",
            params![key, state::now_millis()],
        )
        .map_err(|e| e.to_string())?;
    if count != 1 {
        return Err(PENDING.into());
    }
    Ok(())
}

pub(super) fn ensure_idle(db: &Connection, review_id: &str) -> Result<(), String> {
    if pending(db, review_id)?.is_some() {
        return Err(PENDING.into());
    }
    Ok(())
}

fn review(db: &Connection, review_id: &str) -> Result<Review, String> {
    store::get_review(db, review_id)?.ok_or_else(|| "review not found".into())
}

struct Change {
    operation: Operation,
    review: Review,
    run: Run,
    patch: String,
    source_generation: Option<u64>,
    undo: bool,
}

impl Change {
    fn load(db: &Connection, operation: Operation, review_id: &str) -> Result<Self, String> {
        let review = review(db, review_id)?;
        let run = store::get_run(db, &review.run_id)?.ok_or("run not found")?;
        let undo = operation.kind == "review.undo";
        if undo {
            if review.status != ReviewStatus::Applied {
                return Err("review is not applied".into());
            }
        } else {
            if review.tree_hash != operation.request["tree"] {
                return Err("review tree hash mismatch".into());
            }
            if !matches!(
                review.status,
                ReviewStatus::Open | ReviewStatus::Approved | ReviewStatus::ChangesRequested
            ) {
                return Err(format!("review cannot be applied from {:?}", review.status));
            }
        }

        let source = store::get_artifact(db, &format!("artifact-{review_id}-diff"))?
            .filter(|a| a.kind == "review_diff" && a.run_id == run.id)
            .ok_or("review diff artifact is missing")?;
        let mut metadata = source.metadata;
        let diff: Diff =
            serde_json::from_value(metadata["diff"].take()).map_err(|_| "invalid review diff")?;
        let patch = combined_patch(&diff);
        if patch.is_empty()
            || metadata["patch"] != patch
            || metadata["base_tree"] != run.base_tree
            || metadata["tree_hash"] != review.tree_hash
            || diff.tree_hash != review.tree_hash
            || review.tree_hash == run.base_tree
        {
            return Err("review source mismatch".into());
        }
        if undo {
            let applied = store::get_artifact(db, &format!("artifact-{review_id}-applied"))?
                .filter(|a| a.kind == "review_applied" && a.run_id == run.id)
                .ok_or("applied patch is missing")?;
            if applied.metadata["base_tree"] != run.base_tree || applied.metadata["patch"] != patch
            {
                return Err("applied patch mismatch".into());
            }
        }
        let source_generation = metadata
            .get("generation")
            .map(|value| value.as_u64().ok_or("invalid review generation"))
            .transpose()?;
        Ok(Self {
            source_generation,
            operation,
            review,
            run,
            patch,
            undo,
        })
    }

    fn reserve(&self, db: &mut Connection) -> Result<(), String> {
        let tx = write(db)?;
        ensure_checkout_available(&tx, &self.run.repository_root, &self.review.id)?;
        if review(&tx, &self.review.id)? != self.review || pending(&tx, &self.review.id)?.is_some()
        {
            return Err("conflict: review changed while checking the workspace".into());
        }
        if !self.undo {
            let run = store::get_run(&tx, &self.run.id)?.ok_or("run not found")?;
            if run.generation != self.run.generation
                || self
                    .source_generation
                    .is_some_and(|generation| generation != run.generation)
            {
                return Err("run generation changed during review".into());
            }
        }
        self.operation.reserve(&tx)?;
        tx.commit().map_err(|e| e.to_string())
    }

    fn finish(&self, db: &mut Connection, key: &str, now: i64) -> Result<Value, String> {
        let tx = write(db)?;
        let mut current = review(&tx, &self.review.id)?;
        if pending(&tx, &current.id)?.as_deref() != Some(key)
            || current.status != self.review.status
            || current.tree_hash != self.review.tree_hash
        {
            return Err(PENDING.into());
        }
        current.status = if self.undo {
            ReviewStatus::Approved
        } else {
            ReviewStatus::Applied
        };
        current.updated_at = now;
        let result = json!({"review": current, "tree_hash": current.tree_hash});
        let op = &self.operation;
        state::record_operation(&tx, key, op.kind, &op.request, &result)?;
        if key != op.key {
            // A client may have lost its request ID along with the HTTP reply.
            // Store an alias for the reconciled result, without running Git twice.
            op.reserve(&tx)?;
            state::record_operation(&tx, &op.key, op.kind, &op.request, &result)?;
        }
        #[cfg(all(test, target_os = "linux"))]
        crate::crash_tests::checkpoint(self.operation.kind, "receipt");
        store::save_review(&tx, &current)?;
        if !self.undo {
            store::save_artifact(
                &tx,
                &Artifact {
                    id: format!("artifact-{}-applied", current.id),
                    run_id: current.run_id.clone(),
                    task_id: String::new(),
                    kind: "review_applied".into(),
                    name: "applied.patch".into(),
                    path: String::new(),
                    metadata: json!({"base_tree": self.run.base_tree, "patch": self.patch}),
                    created_at: now,
                },
            )?;
        }
        let (event, data) = if self.undo {
            ("review.undone", json!({"review": current.id}))
        } else {
            (
                "review.applied",
                json!({"review": current.id, "tree": current.tree_hash}),
            )
        };
        store::append_event(&tx, &current.run_id, event, &data, now)?;
        state::bump_revision(&tx)?;
        #[cfg(all(test, target_os = "linux"))]
        crate::crash_tests::checkpoint(self.operation.kind, "advance");
        tx.commit().map_err(|e| e.to_string())?;
        #[cfg(all(test, target_os = "linux"))]
        crate::crash_tests::checkpoint(self.operation.kind, "committed");
        Ok(result)
    }
}

impl ReviewEngine {
    pub async fn apply(&self, request: &ApplyRequest) -> Result<Value, String> {
        if !request.patch.is_empty() {
            return Err("apply accepts only the stored review patch".into());
        }
        let op = Operation::new(
            "review.apply",
            &request.request_id,
            json!({"review": request.review_id, "tree": request.tree_hash}),
        )?;
        self.change(&request.review_id, op).await
    }

    pub async fn undo(&self, review_id: &str, request_id: &str) -> Result<Value, String> {
        let op = Operation::new("review.undo", request_id, json!({"review": review_id}))?;
        self.change(review_id, op).await
    }

    async fn change(&self, id: &str, operation: Operation) -> Result<Value, String> {
        let mut db = self.connection()?;
        if let Some(result) = operation.receipt(&db)? {
            return Ok(result);
        }
        let change = Change::load(&db, operation, id)?;
        let run = &change.run;
        let root = Path::new(&run.repository_root);
        // Keep SQLite writable by other tasks throughout Git I/O. The same
        // profile cannot dispatch a second review into this checkout, and
        // SIGKILL automatically releases the advisory lock.
        let locks = self
            .database
            .parent()
            .ok_or("invalid database path")?
            .join("review-locks");
        let mut hash = std::hash::DefaultHasher::new();
        hash.write(run.repository_root.as_bytes());
        let _guard = crate::acquire_instance_lock(&locks, &format!("{:016x}", hash.finish()))
            .map_err(|_| "conflict: cannot lock this checkout for review")?;
        let (before, after) = if change.undo {
            (&change.review.tree_hash, &run.base_tree)
        } else {
            (&run.base_tree, &change.review.tree_hash)
        };
        let prior = pending(&db, id)?;
        if let Some(key) = prior.as_deref()
            && self
                .git
                .matches_worktree(root, &run.base_head, after, before)
                .await?
        {
            return change.finish(&mut db, key, self.now());
        }
        if let Some(key) = prior.as_deref() {
            // Returning to the exact pre-image cannot prove that Git never
            // ran. Retire this key without preventing a fresh human decision,
            // even if the original review has since become stale.
            if !self
                .git
                .matches_worktree(root, &run.base_head, before, after)
                .await?
            {
                return Err(PENDING.into());
            }
            mark_uncertain(&db, key)?;
            if key == change.operation.key {
                return Err(UNCERTAIN.into());
            }
        }
        // Verify even a self-consistent stored diff against Git itself before
        // applying any bytes. A corrupt or pruned object must not damage the checkout.
        let approved = self
            .git
            .review_diff(root, &run.base_tree, &change.review.tree_hash)
            .await?;
        if approved.tree_hash != change.review.tree_hash
            || combined_patch(&approved) != change.patch
        {
            return Err("review patch mismatch with approved Git tree".into());
        }
        if !self
            .git
            .matches_worktree(root, &run.base_head, before, after)
            .await?
        {
            return Err(
                "review mismatch: inspect HEAD, index and workspace before continuing".into(),
            );
        }
        #[cfg(all(test, target_os = "linux"))]
        crate::crash_tests::checkpoint(change.operation.kind, "before");
        change.reserve(&mut db)?;
        #[cfg(all(test, target_os = "linux"))]
        crate::crash_tests::checkpoint(change.operation.kind, "intent");
        if change.undo {
            self.git
                .revert_patch(root, &run.base_tree, &change.patch)
                .await?;
        } else {
            self.git
                .apply_patch(root, &run.base_tree, &change.patch)
                .await?;
        }
        #[cfg(all(test, target_os = "linux"))]
        crate::crash_tests::checkpoint(change.operation.kind, "effect");
        if !self
            .git
            .matches_worktree(root, &run.base_head, after, before)
            .await?
        {
            return Err(PENDING.into());
        }
        change.finish(&mut db, &change.operation.key, self.now())
    }

    pub async fn decline(&self, review_id: &str, request_id: &str) -> Result<Value, String> {
        let op = Operation::new("review.decline", request_id, json!({"review": review_id}))?;
        let mut db = self.connection()?;
        let tx = write(&mut db)?;
        if let Some(receipt) = op.receipt(&tx)? {
            return Ok(receipt);
        }
        ensure_idle(&tx, review_id)?;
        let mut current = review(&tx, review_id)?;
        if current.status == ReviewStatus::Applied {
            return Err("applied review must be undone before declining".into());
        }
        op.reserve(&tx)?;
        current.status = ReviewStatus::Declined;
        current.updated_at = self.now();
        store::save_review(&tx, &current)?;
        let result = json!({"review": current});
        state::record_operation(&tx, &op.key, op.kind, &op.request, &result)?;
        state::bump_revision(&tx)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(result)
    }
}
