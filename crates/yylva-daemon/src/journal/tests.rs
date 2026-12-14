use super::*;
use std::cell::Cell;

fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    state::initialize_database(&path).unwrap();
    let db = Connection::open(path).unwrap();
    (dir, db)
}

#[test]
fn legacy_operations_cannot_be_replayed_under_a_fresh_namespace() {
    let (_dir, db) = fixture();
    state::record_operation(
        &db,
        "old",
        "session.create",
        &json!({}),
        &json!({"id":"private"}),
    )
    .unwrap();
    for ns in ["session", "automation"] {
        assert!(matches!(
            begin(&db, ns, "old", "session.create", &json!({})),
            Err(Failure::Conflict)
        ));
    }
}

#[test]
fn a_payload_and_route_must_match_before_a_receipt_can_be_read() {
    let (_dir, db) = fixture();
    let reserve = |action: &str, device: &str| {
        begin(
            &db,
            "session",
            "one",
            action,
            &json!({"device":device,"text":"fixture private"}),
        )
    };
    let Start::New(intent) = reserve("session.create", "east").unwrap() else {
        panic!()
    };
    assert!(matches!(
        reserve("session.create", "east"),
        Err(Failure::Uncertain)
    ));
    assert!(matches!(
        reserve("session.create", "west"),
        Err(Failure::Conflict)
    ));
    let stored: String = db
        .query_row("SELECT request FROM operations", [], |row| row.get(0))
        .unwrap();
    assert!(!stored.contains("fixture private"));
    let value = json!({"id":"s1"});
    intent.finish(&db, &value, |_| Ok(())).unwrap();
    assert!(matches!(
        reserve("session.action", "east"),
        Err(Failure::Conflict)
    ));
    assert!(matches!(
        reserve("session.create", "west"),
        Err(Failure::Conflict)
    ));
    assert!(matches!(reserve("session.create","east"),Ok(Start::Replay(v)) if v==value));
}

#[test]
fn projection_failure_rolls_back_receipt_without_permitting_a_second_effect() {
    let (_dir, db) = fixture();
    let reserve = || begin(&db, "session", "one", "session.create", &json!({}));
    let Start::New(intent) = reserve().unwrap() else {
        panic!()
    };
    let result = intent.finish(&db, &json!({"id":"s1"}), |tx| {
        state::set_session_owner(tx, "s1", "east")?;
        Err("local update failed".into())
    });
    assert_eq!(result, Err(Failure::Unavailable));
    assert!(
        state::operation_result(&db, "session:one")
            .unwrap()
            .is_none()
    );
    state::set_session_owner(&db, "s1", "west").unwrap();
    assert!(matches!(reserve(), Err(Failure::Uncertain)));
}

#[tokio::test]
async fn reservation_failure_never_polls_the_effect() {
    let (dir, db) = fixture();
    db.execute_batch(
        "CREATE TRIGGER unavailable BEFORE INSERT ON operations
        BEGIN SELECT RAISE(FAIL,'out of space'); END;",
    )
    .unwrap();
    let path = dir.path().join("db");
    let result = run(
        &path,
        "automation",
        "one",
        "automation.runs.create",
        &json!({}),
        async { panic!("no write is safe without the intent") },
    )
    .await;
    assert_eq!(result.unwrap_err(), Failure::Unavailable.message());
}

#[tokio::test]
async fn failed_receipt_withholds_success_and_blocks_reentry() {
    let (dir, db) = fixture();
    db.execute_batch(
        "CREATE TRIGGER unavailable BEFORE UPDATE ON operations
        BEGIN SELECT RAISE(FAIL,'out of space'); END;",
    )
    .unwrap();
    let path = dir.path().join("db");
    let calls = Cell::new(0);
    for failure in [Failure::Unavailable, Failure::Uncertain] {
        let result = run(
            &path,
            "github",
            "one",
            "github.publish",
            &json!({}),
            async {
                calls.set(calls.get() + 1);
                Ok(json!(true))
            },
        )
        .await;
        assert_eq!(result.unwrap_err(), failure.message());
    }
    assert_eq!(calls.get(), 1);
}

#[tokio::test]
async fn another_connection_cannot_start_the_same_write_while_the_first_is_awaiting() {
    let (dir, _db) = fixture();
    let path = dir.path().join("db");
    let input = json!({"review_id":"r"});
    let nested = || {
        run(&path, "review-edit", "one", "reviews.fix", &input, async {
            panic!("duplicate write")
        })
    };
    let receipt = run(&path, "review-edit", "one", "reviews.fix", &input, async {
        assert_eq!(nested().await.unwrap_err(), Failure::Uncertain.message());
        Ok(json!({"ok":true}))
    })
    .await
    .unwrap();
    assert_eq!(nested().await.unwrap(), receipt);
}

#[test]
fn ids_are_bounded_and_unambiguous_without_silent_trimming() {
    for bad in [
        "",
        " ",
        " name",
        "name ",
        "a\u{0}b",
        "id\n",
        &"é".repeat(257),
    ] {
        assert_eq!(validate_key(bad), Err(Failure::InvalidKey));
    }
    assert!(validate_key(&"é".repeat(256)).is_ok());
}
