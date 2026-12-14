#[tokio::test]
async fn scheduler_sigkill_matrix() {
    use std::{
        fs,
        os::unix::process::ExitStatusExt,
        process::Command,
        time::{Duration, Instant},
    };

    if let Ok(id) = std::env::var("YYLVA_TEST_SCHEDULER_CHILD") {
        let engine = engine_at(&std::env::current_dir().unwrap(), false);
        let run = engine.get(&id).unwrap();
        approve_current(&engine, &run).await.unwrap();
        panic!("scheduler checkpoint missed");
    }

    for (step, effects, committed) in [
        ("approved", 1, true),
        ("reserved", 0, false),
        ("prepared", 0, false),
        ("effect", 1, false),
        ("result", 1, false),
        ("advanced", 1, true),
    ] {
        let (dir, path) = repo();
        let root = dir.path();
        let plan = awaiting_pair(&engine(&dir), &path).await;
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "runs::engine_tests::scheduler_sigkill_matrix",
                "--nocapture",
            ])
            .env_clear()
            .env("HOME", root)
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("YYLVA_TEST_SCHEDULER_CHILD", &plan.id)
            .env("YYLVA_TEST_SCHEDULER_STEP", step)
            .current_dir(root)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while fs::read_to_string(root.join("checkpoint")).as_deref().ok() != Some(step) {
            assert!(
                child.try_wait().unwrap().is_none(),
                "child exited before {step}"
            );
            if Instant::now() > deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("timeout at {step}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        let mut restarted = engine(&dir);
        let run = restarted.tick(&plan.id).await.unwrap();
        assert_eq!(
            run.status,
            if committed {
                RunStatus::Running
            } else {
                RunStatus::Failed
            },
            "{step}"
        );
        assert_eq!(run.tasks[0].attempts, 1);
        assert_eq!(run.tasks[0].session_id.is_empty(), !committed);
        assert_eq!(
            restarted.schedule_ready(&plan.id).await.unwrap().revision,
            run.revision
        );
        assert_eq!(
            restarted.tick(&plan.id).await.unwrap().revision,
            run.revision
        );
        assert_eq!(
            fs::read_to_string(root.join("effects")).unwrap_or_default(),
            "execute\n".repeat(effects),
            "{step}"
        );
        let db = restarted.connection().unwrap();
        let integrity: String = db
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        let status: String = db
            .query_row(
                "SELECT group_concat(status) FROM operations
             WHERE kind='scheduler.execute' AND idempotency_key IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            status,
            if committed {
                "completed"
            } else {
                "interrupted"
            },
            "{step}"
        );
        let active: i64 = db
            .query_row(
                "SELECT count(*) FROM attempts WHERE status='running'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active, i64::from(committed));

        if step == "advanced" {
            // A committed session may have a legacy retry budget greater than
            // the current Codex creation cap. Simulate its restart receipt.
            assert!(run.max_attempts > run.tasks[0].attempts);
            restarted.backend = Arc::new(MockBackend {
                sessions: AtomicUsize::new(0),
                auto: false,
                plan_text: None,
                ledger: Some(root.join("effects")),
                interrupted_codex: true,
            });
            let failed = restarted.tick(&plan.id).await.unwrap();
            assert_eq!(failed.status, RunStatus::Failed);
            assert_eq!(failed.tasks[0].attempts, 1);
            assert_eq!(failed.tasks[0].status, TaskStatus::Failed);
            assert_eq!(
                restarted.tick(&plan.id).await.unwrap().revision,
                failed.revision
            );
            assert_eq!(
                fs::read_to_string(root.join("effects")).unwrap(),
                "execute\n"
            );
        }
    }
}
