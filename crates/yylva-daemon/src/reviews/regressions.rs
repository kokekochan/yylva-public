use super::tests::fixture;
use crate::{state, store};
use serde_json::json;
use std::fs;
use yylva_core::{ApplyRequest, Review, ReviewStatus};

fn request(review: &Review, key: &str) -> ApplyRequest {
    ApplyRequest {
        review_id: review.id.clone(),
        tree_hash: review.tree_hash.clone(),
        patch: String::new(),
        request_id: key.into(),
    }
}

#[tokio::test]
async fn receipt_is_bound_to_operation_review_and_tree() {
    let (_directory, repo, engine, review) = fixture().await;
    let valid = request(&review, "apply");
    let applied = engine.apply(&valid).await.unwrap();
    let mut invalid = valid.clone();
    invalid.tree_hash.push('x');
    assert!(
        engine
            .apply(&invalid)
            .await
            .unwrap_err()
            .contains("conflict")
    );
    invalid = valid.clone();
    invalid.review_id.push('x');
    assert!(
        engine
            .apply(&invalid)
            .await
            .unwrap_err()
            .contains("conflict")
    );
    assert!(
        engine
            .undo(&review.id, "apply")
            .await
            .unwrap_err()
            .contains("conflict")
    );
    assert!(
        engine
            .decline(&review.id, "apply")
            .await
            .unwrap_err()
            .contains("conflict")
    );
    let undone = engine.undo(&review.id, "undo").await.unwrap();
    assert_eq!(applied, engine.apply(&valid).await.unwrap());
    assert_eq!(undone, engine.undo(&review.id, "undo").await.unwrap());
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
    let declined = engine.decline(&review.id, "decline").await.unwrap();
    assert_eq!(
        declined,
        engine.decline(&review.id, "decline").await.unwrap()
    );
    assert_eq!(
        engine.get(&review.id).unwrap().status,
        ReviewStatus::Declined
    );
}

#[tokio::test]
async fn missing_keys_and_caller_patches_cannot_modify_the_checkout() {
    let (_directory, repo, engine, review) = fixture().await;
    let mut invalid = request(&review, "apply");
    invalid.patch = "unreviewed bytes".into();
    assert!(
        engine
            .apply(&invalid)
            .await
            .unwrap_err()
            .contains("stored review patch")
    );
    for id in ["", "  ", " id", "id\t1", &"x".repeat(513)] {
        assert!(engine.apply(&request(&review, id)).await.is_err());
        assert!(engine.undo(&review.id, id).await.is_err());
        assert!(engine.decline(&review.id, id).await.is_err());
    }
    assert_eq!(engine.get(&review.id).unwrap(), review);
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
}

#[tokio::test]
async fn existing_v9_receipts_are_replayed_only_for_an_exact_match() {
    let (_directory, repo, engine, review) = fixture().await;
    let db = engine.connection().unwrap();
    let original = json!({"review": review.id, "tree": review.tree_hash});
    let receipt = json!({"review": {"status":"applied"}, "tree_hash":review.tree_hash});
    state::record_operation(&db, "v9", "review.apply", &original, &receipt).unwrap();
    assert_eq!(
        engine.apply(&request(&review, "v9")).await.unwrap(),
        receipt
    );
    assert!(
        engine
            .undo(&review.id, "v9")
            .await
            .unwrap_err()
            .contains("conflict")
    );
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
    assert_eq!(engine.get(&review.id).unwrap(), review);
}

#[tokio::test]
async fn review_from_a_previous_generation_is_not_applied() {
    let (_directory, repo, engine, review) = fixture().await;
    let db = engine.connection().unwrap();
    db.execute(
        "UPDATE runs SET generation=generation+1 WHERE id=?1",
        [&review.run_id],
    )
    .unwrap();
    let error = engine.apply(&request(&review, "stale")).await.unwrap_err();
    assert!(error.contains("generation"), "{error}");
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
    assert_eq!(engine.get(&review.id).unwrap(), review);
}

#[tokio::test]
async fn approved_tree_is_checked_even_if_both_stored_patch_copies_change() {
    let (_directory, repo, engine, review) = fixture().await;
    let db = engine.connection().unwrap();
    let artifact = format!("artifact-{}-diff", review.id);
    let count = db
        .execute(
            "UPDATE artifacts SET metadata=replace(metadata,'a changed','unapproved') WHERE id=?1",
            [&artifact],
        )
        .unwrap();
    assert_eq!(count, 1);
    let error = engine.apply(&request(&review, "wrong")).await.unwrap_err();
    assert!(error.contains("approved Git tree"), "{error}");
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
    assert_eq!(engine.get(&review.id).unwrap(), review);
}

#[tokio::test]
async fn failed_metadata_transaction_is_reconciled_without_losing_the_undo() {
    let (_directory, repo, engine, review) = fixture().await;
    let db = engine.connection().unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_receipt BEFORE INSERT ON artifacts
        WHEN NEW.kind='review_applied' BEGIN SELECT RAISE(ABORT,'no space'); END;",
    )
    .unwrap();
    let valid = request(&review, "apply");
    assert!(engine.apply(&valid).await.unwrap_err().contains("no space"));
    assert_eq!(fs::read(repo.join("c.txt")).unwrap(), b"c\n");
    assert_eq!(engine.get(&review.id).unwrap(), review);
    assert!(
        state::operation_result(&db, "review:apply")
            .unwrap()
            .is_none()
    );
    assert!(
        engine
            .update_status(&review.id, ReviewStatus::Approved)
            .is_err()
    );
    assert!(engine.decline(&review.id, "decline").await.is_err());
    db.execute_batch(
        "DROP TRIGGER reject_receipt;
        UPDATE runs SET generation=generation+1;",
    )
    .unwrap();
    engine.apply(&valid).await.unwrap();
    assert_eq!(
        engine.get(&review.id).unwrap().status,
        ReviewStatus::Applied
    );
    engine.undo(&review.id, "undo").await.unwrap();
    assert!(!repo.join("c.txt").exists());
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
}

#[tokio::test]
async fn failed_creation_does_not_expose_a_review_without_its_diff() {
    let (_directory, _repo, engine, review) = fixture().await;
    let db = engine.connection().unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_diff BEFORE INSERT ON artifacts
        WHEN NEW.kind='review_diff' BEGIN SELECT RAISE(ABORT,'no space'); END;",
    )
    .unwrap();
    assert!(
        engine
            .create(&review.run_id)
            .await
            .unwrap_err()
            .contains("no space")
    );
    assert_eq!(engine.list(&review.run_id).unwrap(), vec![review.clone()]);
    assert_eq!(store::list_artifacts(&db, &review.run_id).unwrap().len(), 1);
}

#[tokio::test]
async fn simultaneous_requests_have_only_one_effect_and_one_event() {
    let (_directory, repo, engine, review) = fixture().await;
    let a = request(&review, "a");
    let b = request(&review, "b");
    let (a, b) = tokio::join!(engine.apply(&a), engine.apply(&b));
    assert_ne!(a.is_ok(), b.is_ok(), "{a:?} {b:?}");
    let db = engine.connection().unwrap();
    let applied = store::list_events(&db, &review.run_id, 0, 100)
        .unwrap()
        .into_iter()
        .filter(|e| e.kind == "review.applied")
        .count();
    assert_eq!(applied, 1);
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a changed\n");
}

#[tokio::test]
async fn user_edits_or_staged_changes_block_undo_without_mutating_the_index() {
    let (_directory, repo, engine, review) = fixture().await;
    engine.apply(&request(&review, "apply")).await.unwrap();
    fs::write(repo.join("c.txt"), "mine").unwrap();
    assert!(engine.undo(&review.id, "undo").await.is_err());
    assert_eq!(fs::read(repo.join("c.txt")).unwrap(), b"mine");
    fs::write(repo.join("c.txt"), "c\n").unwrap();
    assert!(
        std::process::Command::new("git")
            .current_dir(&repo)
            .args(["add", "--", "a.txt"])
            .status()
            .unwrap()
            .success()
    );
    let index = fs::read(repo.join(".git/index")).unwrap();
    assert!(engine.undo(&review.id, "undo").await.is_err());
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a changed\n");
    assert_eq!(
        engine.get(&review.id).unwrap().status,
        ReviewStatus::Applied
    );
}

#[cfg(unix)]
#[tokio::test]
async fn reviewed_binary_rename_and_mode_change_round_trip_exactly() {
    use std::os::unix::fs::PermissionsExt;
    let (directory, repo, engine, first) = fixture().await;
    let worktree = directory.path().join("wt");
    fs::set_permissions(worktree.join("a.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(worktree.join("b.txt"), "b\n").unwrap();
    fs::rename(worktree.join("b.txt"), worktree.join("new name.txt")).unwrap();
    fs::create_dir(worktree.join("assets")).unwrap();
    fs::write(worktree.join("assets/icon"), b"\0\xff\xfe").unwrap();
    let review = engine.create(&first.run_id).await.unwrap();
    let index = fs::read(repo.join(".git/index")).unwrap();
    engine.apply(&request(&review, "apply")).await.unwrap();
    assert_eq!(fs::read(repo.join("assets/icon")).unwrap(), b"\0\xff\xfe");
    assert_eq!(fs::read(repo.join("new name.txt")).unwrap(), b"b\n");
    assert_ne!(
        fs::metadata(repo.join("a.txt"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    engine.undo(&review.id, "undo").await.unwrap();
    assert_eq!(fs::read(repo.join("b.txt")).unwrap(), b"b\n");
    assert!(!repo.join("new name.txt").exists());
    assert!(!repo.join("assets/icon").exists());
    assert_eq!(
        fs::metadata(repo.join("a.txt"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
}

#[tokio::test]
async fn another_review_cannot_overwrite_an_unrecorded_undo() {
    let (_directory, repo, engine, review) = fixture().await;
    let second = engine.create(&review.run_id).await.unwrap();
    engine.apply(&request(&review, "apply")).await.unwrap();
    let db = engine.connection().unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_undo BEFORE INSERT ON events
        WHEN NEW.kind='review.undone' BEGIN SELECT RAISE(ABORT,'no space'); END;",
    )
    .unwrap();
    assert!(
        engine
            .undo(&review.id, "undo")
            .await
            .unwrap_err()
            .contains("no space")
    );
    db.execute_batch("DROP TRIGGER reject_undo").unwrap();
    let retry = request(&second, "another");
    let error = engine.apply(&retry).await.unwrap_err();
    assert!(
        error.contains("review.undo") && error.contains(&review.id),
        "{error}"
    );
    assert_eq!(fs::read(repo.join("a.txt")).unwrap(), b"a\n");
    engine.undo(&review.id, "undo").await.unwrap();
    engine.apply(&retry).await.unwrap();
    assert_eq!(
        engine.get(&review.id).unwrap().status,
        ReviewStatus::Approved
    );
    assert_eq!(
        engine.get(&second.id).unwrap().status,
        ReviewStatus::Applied
    );
}
