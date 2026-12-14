//! Exercise the real HTTP daemon at every transition around a Git mutation.
//! Count writes outside SQLite, so a rolled-back event cannot hide a replay.

use super::tests::fixture;
use crate::{
    crash_tests::{Daemon, database},
    state, store,
};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use yylva_core::{Review, ReviewStatus};

const STEPS: &[&str] = &[
    "before",
    "intent",
    "effect",
    "receipt",
    "advance",
    "committed",
];

fn count_git_writes(root: &Path) {
    fs::create_dir(root.join("bin")).unwrap();
    let script = root.join("bin/git");
    fs::write(
        &script,
        r#"#!/bin/sh
write=
for arg do
    case "$arg" in
      apply) write=apply ;;
      --check) write=check ;;
      --reverse) if [ "$write" = apply ]; then write=undo; fi ;;
    esac
done
if [ "$write" = apply ] || [ "$write" = undo ]; then
    echo "$write" >> "$HOME/writes"
fi
command -p git "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(script, fs::Permissions::from_mode(0o700)).unwrap();
}

fn assert_effect(root: &Path, undo: bool, occurred: bool, index: &[u8]) {
    let repo = root.join("repo");
    let calls = fs::read_to_string(root.join("home/writes")).unwrap_or_default();
    assert_eq!(
        calls,
        match (occurred, undo) {
            (false, _) => "",
            (true, false) => "apply\n",
            (true, true) => "undo\n",
        }
    );
    let applied = occurred != undo;
    for name in ["a", "b"] {
        let bytes = format!("{name}{}\n", if applied { " changed" } else { "" });
        assert_eq!(
            fs::read(repo.join(format!("{name}.txt"))).unwrap(),
            bytes.as_bytes()
        );
    }
    if applied {
        assert_eq!(fs::read(repo.join("c.txt")).unwrap(), b"c\n");
    } else {
        assert!(!repo.join("c.txt").exists());
    }
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
}

fn assert_projection(root: &Path, review: &Review, undo: bool, committed: bool, revision: u64) {
    let db = Connection::open(database(root)).unwrap();
    let check: String = db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    let expected = match (committed, undo) {
        (false, false) => ReviewStatus::Open,
        (true, true) => ReviewStatus::Approved,
        _ => ReviewStatus::Applied,
    };
    assert_eq!(
        store::get_review(&db, &review.id).unwrap().unwrap().status,
        expected
    );
    let events = store::list_events(&db, &review.run_id, 0, 100).unwrap();
    let wanted = if undo {
        "review.undone"
    } else {
        "review.applied"
    };
    assert_eq!(
        events.iter().filter(|e| e.kind == wanted).count(),
        usize::from(committed)
    );
    let snapshots = store::list_artifacts(&db, &review.run_id).unwrap();
    assert_eq!(
        snapshots
            .iter()
            .filter(|a| a.kind == "review_applied")
            .count(),
        usize::from(undo || committed)
    );
    assert_eq!(
        state::current_revision(&db).unwrap(),
        revision + u64::from(committed)
    );
}

async fn boundary(undo: bool, step: &str) {
    let (directory, repo, engine, review) = fixture().await;
    let root = directory.path();
    if undo {
        engine
            .apply(&yylva_core::ApplyRequest {
                review_id: review.id.clone(),
                tree_hash: review.tree_hash.clone(),
                patch: String::new(),
                request_id: "seed".into(),
            })
            .await
            .unwrap();
    }
    count_git_writes(root);
    let index = fs::read(repo.join(".git/index")).unwrap();
    let revision = state::current_revision(&engine.connection().unwrap()).unwrap();
    let action = if undo { "undo" } else { "apply" };
    let kind = format!("review.{action}");
    let path = format!("/v1/reviews/{}/{action}", review.id);
    let mut body = json!({"request_id": "original"});
    if !undo {
        body["tree_hash"] = json!(review.tree_hash);
    }
    let mut daemon = Daemon::start(root, Some((&kind, step))).await;
    daemon.kill_at(daemon.post(&path, &body)).await;

    let effect = !matches!(step, "before" | "intent");
    assert_effect(root, undo, effect, &index);
    assert_projection(root, &review, undo, step == "committed", revision);
    let status: Option<String> = engine
        .connection()
        .unwrap()
        .query_row(
            "SELECT status FROM operations WHERE idempotency_key='review:original'",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert_eq!(
        status.as_deref(),
        match step {
            "before" => None,
            "committed" => Some("done"),
            _ => Some("started"),
        }
    );

    let restarted = Daemon::start(root, None).await;
    let original = body.clone();
    if step == "intent" {
        // A crash after dispatch became possible cannot be distinguished from
        // a user restoring the previous bytes. Only a fresh explicit action
        // may perform the write after inspection.
        let uncertain = restarted.post(&path, &body).send().await.unwrap();
        assert_eq!(uncertain.status(), 409);
        assert_effect(root, undo, false, &index);
        let unresolved: String = engine
            .connection()
            .unwrap()
            .query_row(
                "SELECT status FROM operations WHERE idempotency_key='review:original'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(unresolved, "uncertain");
        body["request_id"] = json!("inspected");
    }
    if step == "effect" {
        // A concurrent user edit must survive recovery and prevent a false receipt.
        let file = repo.join("a.txt");
        let bytes = fs::read(&file).unwrap();
        fs::write(&file, "user edit").unwrap();
        let uncertain = restarted.post(&path, &body).send().await.unwrap();
        assert_eq!(uncertain.status(), 409);
        assert_eq!(fs::read(&file).unwrap(), b"user edit");
        assert_projection(root, &review, undo, false, revision);
        fs::write(file, bytes).unwrap();
    }
    if step == "advance" {
        // Simulate a client that did not persist its request ID.
        body["request_id"] = json!("lost-response");
    }
    let response = restarted.post(&path, &body).send().await.unwrap();
    let status = response.status();
    let result: Value = response.json().await.unwrap();
    assert_eq!(status, 200, "{action} at {step}: {result}");
    assert_eq!(
        result["review"]["status"],
        if undo { "approved" } else { "applied" }
    );
    // Never wrap a tree-aware receipt in a second automation reservation.
    // These clients must agree even after a crash in the original REST call.
    let mut params = body.clone();
    params["review_id"] = json!(review.id);
    let rpc = json!({"jsonrpc":"2.0","id":5,"method":format!("reviews.{action}"),"params":params});
    let via_rpc: Value = restarted
        .post("/v1/rpc", &rpc)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(via_rpc["result"], result);
    let replay = restarted.post(&path, &body).send().await.unwrap();
    assert_eq!(replay.json::<Value>().await.unwrap(), result);
    let first = restarted.post(&path, &original).send().await.unwrap();
    if step == "intent" {
        assert_eq!(first.status(), 409);
    } else {
        assert_eq!(first.json::<Value>().await.unwrap(), result);
    }
    assert_effect(root, undo, true, &index);
    assert_projection(root, &review, undo, true, revision);
}

#[tokio::test]
async fn sigkill_apply_at_every_journal_boundary() {
    for step in STEPS {
        boundary(false, step).await;
    }
}

#[tokio::test]
async fn sigkill_undo_at_every_journal_boundary() {
    for step in STEPS {
        boundary(true, step).await;
    }
}

#[tokio::test]
async fn sigkill_journal_at_each_comment_step_never_duplicates_feedback() {
    for step in ["before", "reserved", "effect", "receipt", "committed"] {
        let (dir, _, engine, review) = fixture().await;
        let path = format!("/v1/reviews/{}/comments", review.id);
        let mut body = crate::wire_tests::fixture()["writeExamples"]["review"].clone();
        let mut daemon = Daemon::start(dir.path(), Some(("reviews.comment", step))).await;
        daemon.kill_at(daemon.post(&path, &body)).await;
        let daemon = Daemon::start(dir.path(), None).await;
        let expected = if matches!(step, "before" | "committed") {
            200
        } else {
            409
        };
        for _ in 0..2 {
            assert_eq!(
                daemon.post(&path, &body).send().await.unwrap().status(),
                expected
            );
        }
        body["body"] = json!("changed");
        assert_eq!(
            daemon.post(&path, &body).send().await.unwrap().status(),
            409
        );
        let count: i64 = engine
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM review_comments WHERE review_id = ?1",
                [&review.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, i64::from(step != "reserved"), "{step}");
    }
}

#[tokio::test]
async fn rest_and_rpc_share_review_status_receipts_and_conflict_on_different_status() {
    let (dir, _, engine, review) = fixture().await;
    let daemon = Daemon::start(dir.path(), None).await;
    let path = format!("/v1/reviews/{}/status", review.id);
    let mut body = json!({"status":"approved","request_id":"review-status"});
    let receipt: Value = daemon
        .post(&path, &body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(receipt["status"], "approved");
    body["review_id"] = json!(review.id);
    let rpc = json!({"jsonrpc":"2.0","id":"a","method":"reviews.status","params":body});
    let result: Value = daemon
        .post("/v1/rpc", &rpc)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result["result"], receipt);
    body["status"] = json!("open");
    assert_eq!(
        daemon.post(&path, &body).send().await.unwrap().status(),
        409
    );
    let events = store::list_events(&engine.connection().unwrap(), &review.run_id, 0, 100).unwrap();
    assert_eq!(
        events.iter().filter(|e| e.kind == "review.status").count(),
        1
    );
    assert_eq!(
        engine.get(&review.id).unwrap().status,
        ReviewStatus::Approved
    );
}
