use super::*;
use axum::{Json, Router, routing::post};

#[test]
fn provider_selection_and_url_validation_are_offline() {
    let config = |url: &str, provider: &str, model: &str| {
        ProviderConfig::from_lookup(|key| match key {
            "YYLVA_NATIVE_BASE_URL" => Some(url.into()),
            "YYLVA_NATIVE_PROVIDER" => Some(provider.into()),
            "YYLVA_NATIVE_MODEL" => Some(model.into()),
            _ => None,
        })
    };
    assert!(ProviderConfig::from_lookup(|_| None).is_err());
    let url = "https://anthropic.invalid";
    assert_eq!(
        config(url, "", "model").unwrap().provider,
        ProviderKind::Anthropic
    );
    assert_eq!(
        config(url, "OpenAI-Compatible", "model").unwrap().provider,
        ProviderKind::OpenAi
    );
    assert!(config(url, "unknown", "model").is_err());
    assert!(config(url, "anthropic", " ").unwrap().validate().is_err());
    for invalid in [
        "http://remote.invalid",
        "https://user@example.invalid",
        "https://example.invalid/?access_token=hidden",
        "https://example.invalid/#hidden",
        "https://example.invalid/prefix ",
        "relative",
    ] {
        assert!(
            config(invalid, "openai", "model")
                .unwrap()
                .validate()
                .is_err()
        );
    }
}

#[test]
fn missing_provider_messages_fail_and_invalid_arguments_cannot_write() {
    for provider in [ProviderKind::OpenAi, ProviderKind::Anthropic] {
        assert!(parse_provider_turn(provider, &json!({"choices":[],"content":null})).is_err());
    }
    let body = json!({"choices":[{"message":{"content":null,"tool_calls":[
        {"id":"a","function":{"name":"read_file","arguments":"{\"path\":\"a\"}"}},
        {"id":"b","function":{"name":"write_file","arguments":"invalid"}}
    ]}}]});
    let turn = parse_provider_turn(ProviderKind::OpenAi, &body).unwrap();
    assert_eq!(turn.tool_calls.len(), 2);
    assert_eq!(turn.tool_calls[0].arguments["path"], "a");
    assert_eq!(turn.tool_calls[1].arguments, json!({}));
    assert_eq!(turn.assistant_message, body["choices"][0]["message"]);
}

#[tokio::test]
async fn anthropic_round_trip_preserves_tool_ids_and_read_only_session_on_restart() {
    let app = Router::new().route("/messages",post(|Json(request):Json<Value>|async move {
        assert_eq!(request["model"],"selected");
        assert!(request["system"].as_str().unwrap().contains("read-only"));
        assert_eq!(request["tools"].as_array().unwrap().len(),1);
        assert_eq!(request["tools"][0]["name"],"read_file");
        assert_eq!(request["messages"][0]["role"],"user");
        if request["messages"].as_array().unwrap().len()==1 {
            Json(json!({"content":[{"type":"tool_use","id":"read","name":"read_file","input":{"path":"example"}}]}))
        } else {
            let block = &request["messages"][2]["content"][0];
            assert_eq!(block["type"],"tool_result");
            assert_eq!(block["tool_use_id"],"read");
            let data:Value = serde_json::from_str(block["content"].as_str().unwrap()).unwrap();
            assert_eq!(data["result"]["content"], "local fixture");
            Json(json!({"content":[{"type":"text","text":"read "},{"type":"text","text":"complete"}]}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = ProviderConfig {
        provider: ProviderKind::Anthropic,
        base_url: format!("http://{}", listener.local_addr().unwrap()),
        model: "default".into(),
        api_key: None,
        allow_shell: true,
    };
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let directory = tempfile::tempdir().unwrap();
    let store = directory.path().join("store");
    std::fs::write(directory.path().join("example"), "local fixture").unwrap();
    let runtime = NativeRuntime::new(config.clone(), store.clone()).unwrap();
    assert_eq!(runtime.id(), "native");
    assert!(
        runtime
            .capabilities()
            .iter()
            .any(|entry| entry.name == "anthropic")
    );
    let request: CreateSessionRequest = serde_json::from_value(json!({
        "workspace": directory.path(), "agent":"plan", "request_id":"fixture"
    }))
    .unwrap();
    let id = runtime
        .create_session("local", &request)
        .await
        .unwrap()
        .session_id;
    assert_eq!(
        runtime
            .create_session("local", &request)
            .await
            .unwrap()
            .session_id,
        id
    );
    let mut next: ContinueSessionRequest = serde_json::from_value(json!({
        "session_id": id, "text":" ", "request_id":"prompt", "model":"anthropic/selected"
    }))
    .unwrap();
    assert!(runtime.continue_session("local", &next).await.is_err());
    next.text = "inspect".into();
    runtime.continue_session("local", &next).await.unwrap();
    runtime.continue_session("local", &next).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while runtime.inner.sessions.read().await[&id].status == "running" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let restored = NativeRuntime::new(config, store).unwrap();
    let summary = restored.list_sessions("local", 10, None).await.unwrap();
    assert_eq!(summary.sessions.len(), 1);
    assert_eq!(summary.sessions[0].agent.as_deref(), Some("plan"));
    let messages = restored
        .session_messages("local", &id, 10, "asc")
        .await
        .unwrap()
        .messages;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].text, "read complete");
}

#[tokio::test]
async fn looping_provider_hits_turn_limit_and_recovery_never_replays() {
    let body = json!({"choices":[{"message":{"role":"assistant","tool_calls":[
        {"id":"read","function":{"name":"read_file","arguments":"{}"}}
    ]}}]});
    let (runtime, dir) = super::tests::runtime_with_response(body).await;
    let id = runtime
        .start_plan_with_prompt("goal", dir.path(), "inspect")
        .await
        .unwrap()
        .session_id;
    let outcome = super::tests::wait_for_outcome(&runtime, &id).await;
    assert_eq!(outcome["data"]["status"], "failed");
    assert!(
        outcome["data"]["error"]
            .as_str()
            .unwrap()
            .contains("maximum tool turns")
    );
    let mut interrupted = runtime.inner.sessions.read().await[&id].clone();
    assert_eq!(
        interrupted
            .provider_messages
            .iter()
            .filter(|message| message["role"] == "tool")
            .count(),
        MAX_TURNS
    );
    interrupted.status = "running".into();
    runtime.persist(&interrupted.snapshot()).unwrap();
    let restored = NativeRuntime::new(
        runtime.inner.config.clone(),
        runtime.inner.store_dir.clone(),
    )
    .unwrap();
    let status = restored
        .session_action("local", &id, &yylva_core::SessionAction::Get {})
        .await
        .unwrap();
    assert_eq!(status["data"]["status"], "failed");
    assert!(
        status["data"]["error"]
            .as_str()
            .unwrap()
            .contains("restarted")
    );
    assert!(
        restored
            .session_action("local", &id, &yylva_core::SessionAction::Diff {})
            .await
            .is_err()
    );
}

#[tokio::test]
async fn provider_response_is_bounded_even_without_length_and_does_not_echo_payloads() {
    fn response(body: Vec<u8>) -> reqwest::Response {
        axum::http::Response::builder().body(body).unwrap().into()
    }
    let mut valid = b"true".to_vec();
    valid.resize(MAX_PROVIDER_RESPONSE, b' ');
    assert_eq!(
        provider_json(response(valid.clone())).await.unwrap(),
        json!(true)
    );
    valid.push(b' ');
    assert!(
        provider_json(response(valid))
            .await
            .unwrap_err()
            .contains("oversized")
    );
    let error = provider_json(response(b"hidden fixture".to_vec()))
        .await
        .unwrap_err();
    assert!(!error.contains("hidden"));
}
