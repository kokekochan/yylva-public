use super::*;
use std::fs;
use std::os::unix::fs::symlink;

async fn fixture(shell: bool) -> (tempfile::TempDir, NativeRuntime, NativeSession) {
    let dir = tempfile::tempdir().unwrap();
    let runtime = NativeRuntime::new(
        ProviderConfig {
            provider: ProviderKind::OpenAi,
            base_url: "https://example.invalid".into(),
            model: "test".into(),
            api_key: None,
            allow_shell: shell,
        },
        dir.path().join("store"),
    )
    .unwrap();
    let root = dir.path().join("work");
    fs::create_dir(&root).unwrap();
    let session = runtime
        .create_native_session(
            root.to_string_lossy().into_owned(),
            "test".into(),
            "test".into(),
            false,
            SessionPurpose::Execute,
            "task".into(),
            1,
            0,
            String::new(),
            plan_system_prompt_if(false),
            Vec::new(),
        )
        .await
        .unwrap();
    (dir, runtime, session)
}

#[tokio::test]
async fn borrowed_requests_reproduce_both_provider_bodies() {
    let (_dir, runtime, mut session) = fixture(true).await;
    let question = json!({"role":"user","content":"read δ.txt"});
    let tool = json!({"role":"tool","content":[{"type":"tool_result","tool_use_id":"a"}]});
    let messages = vec![
        json!({"role":"system","content":"fixture"}),
        question.clone(),
        json!({"role":"system","content":"later"}),
        tool.clone(),
    ];
    session.provider_messages = Arc::new(messages.clone());
    let mut config = runtime.inner.config.clone();
    for read_only in [true, false] {
        session.read_only = read_only;
        config.provider = ProviderKind::OpenAi;
        let expected = json!({
            "model": session.model, "messages": messages,
            "tools": tool_definitions(read_only, true), "tool_choice": "auto",
        });
        assert_eq!(
            serde_json::to_value(provider_request(&config, &session, "")).unwrap(),
            expected
        );
        config.provider = ProviderKind::Anthropic;
        let expected = json!({
            "model": session.model, "max_tokens": 4096,
            "system": plan_system_prompt_if(read_only), "messages": [question, tool],
            "tools": anthropic_tool_definitions(read_only, true),
        });
        assert_eq!(
            serde_json::to_value(provider_request(&config, &session, "")).unwrap(),
            expected
        );
    }
}

#[tokio::test]
async fn managed_guidance_is_transient_and_preserves_provider_tool_policy() {
    let (_dir, runtime, mut session) = fixture(false).await;
    let marker = "Confidential fixture instruction";
    let question = json!({"role":"user","content":"tell me how"});
    Arc::make_mut(&mut session.provider_messages).push(question.clone());
    let mut config = runtime.inner.config.clone();
    for provider in [ProviderKind::OpenAi, ProviderKind::Anthropic] {
        config.provider = provider;
        for read_only in [true, false] {
            session.read_only = read_only;
            let guided = serde_json::to_value(provider_request(&config, &session, marker)).unwrap();
            let plain = serde_json::to_value(provider_request(&config, &session, "")).unwrap();
            assert_eq!(guided["tools"], plain["tools"]);
            assert!(!plain.to_string().contains(marker));
            assert_eq!(
                guided["messages"].as_array().unwrap().last().unwrap(),
                &question
            );
            let system = if provider == ProviderKind::OpenAi {
                &guided["messages"][0]["content"]
            } else {
                &guided["system"]
            };
            assert!(system.as_str().unwrap().ends_with(marker));
            assert!(!serde_json::to_string(&session).unwrap().contains(marker));
        }
    }
}

#[tokio::test]
async fn saving_and_extending_shared_history_preserves_prior_snapshots() {
    let (_dir, runtime, mut session) = fixture(false).await;
    let snapshot = session.snapshot();
    assert!(Arc::ptr_eq(&session.messages, &snapshot.messages));
    assert!(Arc::ptr_eq(
        &session.provider_messages,
        &snapshot.provider_messages
    ));
    let before = serde_json::to_value(&snapshot).unwrap();
    Arc::make_mut(&mut session.messages).push(NativeMessage {
        id: "one".into(),
        role: "user".into(),
        text: "hello".into(),
        parts: json!({}),
        created_at: 1,
    });
    Arc::make_mut(&mut session.provider_messages).push(json!({"role":"user","content":"hello"}));
    assert_eq!(serde_json::to_value(&snapshot).unwrap(), before);
    let next = session.snapshot();
    runtime.persist(&next).unwrap();
    runtime.persist(&snapshot).unwrap();
    let data = fs::read(runtime.session_path(&session.id)).unwrap();
    let disk: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(disk["messages"][0]["id"], "one");
    assert_eq!(disk["provider_messages"][1]["content"], "hello");
    assert_eq!(disk, serde_json::to_value(&session).unwrap());
    let restored: NativeSession = serde_json::from_slice(&data).unwrap();
    assert_eq!(restored.messages[0].text, "hello");
    assert_eq!(restored.provider_messages[0]["role"], "system");
}

async fn tool(runtime: &NativeRuntime, session: &NativeSession, name: &str, args: Value) -> Value {
    serde_json::from_str(&runtime.execute_tool(session, name, &args).await).unwrap()
}

#[tokio::test]
async fn file_tools_enforce_roles_scope_and_byte_limits() {
    let (_dir, runtime, mut session) = fixture(true).await;
    let root = Path::new(&session.workspace);
    fs::create_dir(root.join("src")).unwrap();
    session.allowed_files = vec!["src".into()];
    let args = json!({"path":"src/a","content":"ö"});
    let written = tool(&runtime, &session, "write_file", args.clone()).await;
    assert_eq!(
        written,
        json!({"ok":true,"result":{"path":"src/a","bytes":2}})
    );
    let read = tool(&runtime, &session, "read_file", args.clone()).await;
    assert_eq!(read["result"]["content"], "ö");
    for path in [
        "src2",
        "src/../b",
        "/tmp/b",
        "\\root",
        "",
        "src/missing/a",
        "src/.ENV.local",
        "src/auth.json",
    ] {
        assert!(
            runtime
                .write_file(&session, &json!({"path":path,"content":"bad"}))
                .is_err(),
            "{path}"
        );
    }
    assert!(
        runtime
            .write_file(
                &session,
                &json!({"path":"src/a","content":"x".repeat(1024*1024+1)})
            )
            .is_err()
    );
    assert_eq!(fs::read_to_string(root.join("src/a")).unwrap(), "ö");
    runtime
        .write_file(
            &session,
            &json!({"path":"src/.env.example","content":"x".repeat(256*1024+1)}),
        )
        .unwrap();
    assert!(
        runtime
            .read_file(&session, &json!({"path":"src/.env.example"}))
            .unwrap_err()
            .contains("too large")
    );
    session.read_only = true;
    for name in ["write_file", "run_command", "unknown"] {
        let response = tool(&runtime, &session, name, args.clone()).await;
        assert_eq!(response["ok"], false);
        if name != "unknown" {
            assert!(response["error"].as_str().unwrap().contains("read-only"));
        }
    }
    assert_eq!(
        tool(&runtime, &session, "read_file", args).await["ok"],
        true
    );
}

#[tokio::test]
async fn aliases_cannot_escape_or_modify_another_tasks_files() {
    let (dir, runtime, mut session) = fixture(false).await;
    let root = Path::new(&session.workspace);
    let outside = dir.path().join("other");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), "outside").unwrap();
    fs::write(root.join(".env"), "synthetic").unwrap();
    fs::write(root.join("other_task"), "protected").unwrap();
    fs::create_dir(root.join("owned")).unwrap();
    let owned = root.join("owned");
    symlink(&outside, owned.join("dir")).unwrap();
    symlink(outside.join("new"), owned.join("dangling")).unwrap();
    symlink("../.env", owned.join("alias")).unwrap();
    symlink("../other_task", owned.join("indirect")).unwrap();
    fs::hard_link(outside.join("file"), owned.join("hard")).unwrap();
    session.allowed_files = vec!["owned".into()];
    for path in [
        "owned/dir/file",
        "owned/dir/new",
        "owned/dangling",
        "owned/alias",
        "owned/hard",
    ] {
        let args = json!({"path":path,"content":"bad"});
        assert!(runtime.read_file(&session, &args).is_err(), "{path}");
        assert!(runtime.write_file(&session, &args).is_err(), "{path}");
    }
    assert!(
        runtime
            .write_file(&session, &json!({"path":"owned/indirect","content":"bad"}))
            .is_err()
    );
    assert_eq!(
        fs::read_to_string(root.join("other_task")).unwrap(),
        "protected"
    );
    assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), "synthetic");
    assert_eq!(fs::read_to_string(outside.join("file")).unwrap(), "outside");
    assert!(!outside.join("new").exists());
    // Simulate a directory replaced between validation and open.
    let (workspace, path) = runtime.safe_path(&session, "owned/new").unwrap();
    fs::rename(&owned, root.join("old")).unwrap();
    symlink(&outside, &owned).unwrap();
    assert!(NativeRuntime::open_file(&workspace, &path, true).is_err());
    assert!(!outside.join("new").exists());
}

#[test]
fn shell_requires_literal_opt_in_each_time() {
    for (setting, enabled) in [
        (None, false),
        (Some("1"), true),
        (None, false),
        (Some("0"), false),
        (Some("true"), false),
    ] {
        let config = ProviderConfig::from_lookup(|key| match key {
            "YYLVA_NATIVE_BASE_URL" => Some("https://example.invalid".into()),
            "YYLVA_NATIVE_MODEL" => Some("model".into()),
            "YYLVA_NATIVE_ALLOW_SHELL" => setting.map(str::to_owned),
            _ => None,
        })
        .unwrap();
        assert_eq!(config.allow_shell, enabled);
        for read_only in [true, false] {
            for tools in [
                tool_definitions(read_only, enabled),
                anthropic_tool_definitions(read_only, enabled),
            ] {
                assert_eq!(
                    tools.to_string().contains("run_command"),
                    enabled && !read_only
                );
                assert_eq!(tools.to_string().contains("write_file"), !read_only);
            }
        }
    }
}

#[tokio::test]
async fn shell_opt_in_never_survives_restart_without_configuration() {
    let (dir, runtime, session) = fixture(true).await;
    let result = tool(
        &runtime,
        &session,
        "run_command",
        json!({"command": r#"printf '%s' "$HOME"; printf err >&2; exit 7"#}),
    )
    .await;
    assert_eq!(
        result["result"],
        json!({"status":7,"stdout":session.workspace,"stderr":"err"})
    );
    let mut config = runtime.inner.config.clone();
    config.allow_shell = false;
    let restarted = NativeRuntime::new(config, dir.path().join("store")).unwrap();
    let loaded = restarted.inner.sessions.read().await[&session.id].clone();
    let denied = tool(
        &restarted,
        &loaded,
        "run_command",
        json!({"command":"touch wrong"}),
    )
    .await;
    assert_eq!(denied["ok"], false);
    assert!(!Path::new(&session.workspace).join("wrong").exists());
}

#[tokio::test]
async fn shell_drains_both_streams_with_utf8_byte_limits() {
    let (_dir, runtime, session) = fixture(true).await;
    let output = tool(&runtime, &session, "run_command", json!({
        "command": "printf a; yes 'ああああああああ' | head -c 400000; head -c 400000 /dev/zero >&2"
    })).await;
    assert_eq!(output["result"]["status"], 0);
    for stream in ["stdout", "stderr"] {
        let text = output["result"][stream].as_str().unwrap();
        let body = text.strip_suffix("\n[truncated]").unwrap();
        assert!((MAX_TOOL_OUTPUT - 3..=MAX_TOOL_OUTPUT).contains(&body.len()));
        assert!(!body.contains('�'));
    }
}

#[tokio::test]
async fn shell_timeout_cleans_up_descendants() {
    let dir = tempfile::tempdir().unwrap();
    let result = shell::execute(
        dir.path().to_str().unwrap(),
        "(sleep 0.3; touch escaped) & wait",
        Duration::from_millis(100),
    )
    .await;
    assert_eq!(result.unwrap_err(), "command timed out");
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert!(!dir.path().join("escaped").exists());
}

#[tokio::test]
async fn interrupt_stops_running_command_and_skips_remaining_tools() {
    use axum::{Json, Router, routing::post};
    let (dir, mut runtime, session) = fixture(true).await;
    let response = json!({"choices":[{"message":{"role":"assistant","tool_calls":[
        {"id":"1","function":{"name":"run_command","arguments":json!({"command":"touch started; (sleep 0.6; touch escaped) & wait"}).to_string()}},
        {"id":"2","function":{"name":"write_file","arguments":json!({"path":"later","content":"bad"}).to_string()}}
    ]}}]});
    let app = Router::new().route(
        "/chat/completions",
        post(move || async move { Json(response) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    Arc::get_mut(&mut runtime.inner).unwrap().config.base_url =
        format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    runtime
        .enqueue_prompt(&session.id, "test".into(), "request".into(), None)
        .await
        .unwrap();
    let root = dir.path().join("work");
    tokio::time::timeout(Duration::from_secs(3), async {
        while !root.join("started").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(
        Duration::from_millis(300),
        runtime.session_action(
            "local",
            &session.id,
            &yylva_core::SessionAction::Interrupt {},
        ),
    )
    .await
    .unwrap()
    .unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(
        runtime.inner.sessions.read().await[&session.id].status,
        "cancelled"
    );
    assert!(!root.join("escaped").exists());
    assert!(!root.join("later").exists());
}

#[tokio::test]
async fn first_idle_snapshot_already_enforces_task_ownership() {
    let (_dir, runtime, base) = fixture(false).await;
    let session = runtime
        .create_native_session(
            base.workspace.clone(),
            "restricted".into(),
            base.model,
            false,
            SessionPurpose::Execute,
            "restricted".into(),
            1,
            0,
            String::new(),
            plan_system_prompt_if(false),
            vec!["owned".into()],
        )
        .await
        .unwrap();
    let restarted = NativeRuntime::new(
        runtime.inner.config.clone(),
        runtime.inner.store_dir.clone(),
    )
    .unwrap();
    let mut loaded = restarted.inner.sessions.read().await[&session.id].clone();
    assert_eq!(loaded.status, "idle");
    assert_eq!(loaded.allowed_files, ["owned"]);
    let outside = json!({"path":"outside","content":"bad"});
    assert!(runtime.write_file(&session, &outside).is_err());
    assert!(restarted.write_file(&loaded, &outside).is_err());
    loaded.allowed_files.push(String::new());
    assert!(restarted.write_file(&loaded, &outside).is_err());
    assert!(!Path::new(&session.workspace).join("outside").exists());
}

#[tokio::test]
async fn busy_session_deduplicates_before_rejecting_overlap_without_changing_model() {
    let (_dir, runtime, session) = fixture(false).await;
    let mut request = ContinueSessionRequest {
        session_id: session.id.clone(),
        text: "read".into(),
        files: Vec::new(),
        model: Some(json!("first")),
        agent: None,
        device_id: None,
        request_id: "one".into(),
    };
    // This current-thread runtime never yields to the worker before cancellation.
    runtime.continue_session("local", &request).await.unwrap();
    request.model = Some(json!("other"));
    runtime.continue_session("local", &request).await.unwrap();
    request.request_id = "two".into();
    assert!(runtime.continue_session("local", &request).await.is_err());
    let active = runtime.inner.sessions.read().await[&session.id].clone();
    assert_eq!(active.messages.len(), 1);
    assert_eq!(active.model, "first");
    runtime.cancel_session("local", &session.id).await.unwrap();
    runtime.continue_session("local", &request).await.unwrap();
    assert_eq!(
        runtime.inner.sessions.read().await[&session.id].model,
        "other"
    );
    runtime.cancel_session("local", &session.id).await.unwrap();
}

#[tokio::test]
async fn late_snapshots_cannot_replace_cancellation_after_reload() {
    let (_dir, runtime, idle) = fixture(false).await;
    runtime
        .enqueue_prompt(&idle.id, "test".into(), "one".into(), None)
        .await
        .unwrap();
    let running = runtime.inner.sessions.read().await[&idle.id].clone();
    runtime.cancel_session("local", &idle.id).await.unwrap();
    // Force the exact ordering of two late writes, independent of scheduler timing.
    runtime.persist(&running).unwrap();
    runtime.persist(&idle).unwrap();
    let restored = NativeRuntime::new(
        runtime.inner.config.clone(),
        runtime.inner.store_dir.clone(),
    )
    .unwrap();
    let stored = restored.inner.sessions.read().await[&idle.id].clone();
    assert_eq!(stored.status, "cancelled");
    assert_eq!(stored.error, "interrupted");
    assert_eq!(stored.messages.len(), 1);
}

#[tokio::test]
async fn normal_shell_exit_stops_background_work_before_returning() {
    let dir = tempfile::tempdir().unwrap();
    let result = shell::execute(
        dir.path().to_str().unwrap(),
        "(sleep 0.3; touch escaped) >/dev/null 2>&1 & printf done; exit 7",
        Duration::from_secs(3),
    )
    .await
    .unwrap();
    assert_eq!(result, json!({"status":7,"stdout":"done","stderr":""}));
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert!(!dir.path().join("escaped").exists());
}

#[tokio::test]
async fn arbitrary_retry_keys_never_alias_snapshot_paths_after_restart() {
    let (_dir, runtime, base) = fixture(false).await;
    let prefix = "x".repeat(220);
    let mut ids = Vec::new();
    let keys = [
        "one/two",
        "one-two",
        &format!("{prefix}a"),
        &format!("{prefix}b"),
        "🟢",
    ];
    for key in keys {
        let request: CreateSessionRequest = serde_json::from_value(json!({
            "workspace":base.workspace,"request_id":key,"agent":"plan"
        }))
        .unwrap();
        let reply = runtime.create_session("local", &request).await.unwrap();
        assert!(valid_resource_id(&reply.session_id));
        assert!(reply.session_id.len() < 160);
        assert!(!ids.contains(&reply.session_id));
        ids.push(reply.session_id);
    }
    let restored = NativeRuntime::new(
        runtime.inner.config.clone(),
        runtime.inner.store_dir.clone(),
    )
    .unwrap();
    for (key, id) in keys.into_iter().zip(ids) {
        let mut request: CreateSessionRequest = serde_json::from_value(json!({
            "workspace":base.workspace,"request_id":key,"agent":"plan"
        }))
        .unwrap();
        assert_eq!(
            restored
                .create_session("local", &request)
                .await
                .unwrap()
                .session_id,
            id
        );
        request.agent = Some("build".into());
        assert!(restored.create_session("local", &request).await.is_err());
    }
}

#[tokio::test]
async fn storage_failure_prevents_provider_dispatch_and_visible_success() {
    let (dir, runtime, base) = fixture(false).await;
    let store = &runtime.inner.store_dir;
    fs::rename(store, dir.path().join("previous")).unwrap();
    fs::write(store, b"invalid directory").unwrap();
    let request: CreateSessionRequest = serde_json::from_value(json!({
        "workspace":base.workspace,"request_id":"new"
    }))
    .unwrap();
    assert!(runtime.create_session("local", &request).await.is_err());
    assert_eq!(runtime.inner.sessions.read().await.len(), 1);
    let err = runtime
        .enqueue_prompt(&base.id, "test".into(), "m1".into(), None)
        .await
        .unwrap_err();
    assert_eq!(err.message, "native session storage unavailable");
    let stored = runtime.inner.sessions.read().await[&base.id].clone();
    assert_eq!(stored.status, "failed");
    assert!(stored.cancel.is_none());
    assert_eq!(fs::read(store).unwrap(), b"invalid directory");
}

#[tokio::test]
async fn private_snapshots_do_not_follow_old_temporary_links_or_load_linked_sessions() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, runtime, session) = fixture(false).await;
    let path = runtime.session_path(&session.id);
    let other = dir.path().join("other");
    fs::write(&other, "original").unwrap();
    symlink(&other, path.with_extension("json.tmp")).unwrap();
    runtime.persist(&session).unwrap();
    assert_eq!(fs::read(&other).unwrap(), b"original");
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let external = dir.path().join("external.json");
    fs::rename(&path, &external).unwrap();
    symlink(&external, &path).unwrap();
    let restored = NativeRuntime::new(
        runtime.inner.config.clone(),
        runtime.inner.store_dir.clone(),
    )
    .unwrap();
    assert!(restored.inner.sessions.read().await.is_empty());
    let alias = dir.path().join("alias");
    symlink(&runtime.inner.store_dir, &alias).unwrap();
    assert!(NativeRuntime::new(runtime.inner.config.clone(), alias).is_err());
}
