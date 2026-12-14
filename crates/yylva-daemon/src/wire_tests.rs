//! Matched-client protocol tests against a real, isolated daemon and a
//! loopback-only, independently counting OpenCode fixture.
use crate::crash_tests::{Daemon, database};
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Uri},
    response::IntoResponse,
};
use reqwest::{Method, StatusCode};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};
use tempfile::tempdir;
use tokio::task::JoinHandle;

struct Mock {
    url: String,
    calls: Arc<Mutex<Vec<Value>>>,
    task: JoinHandle<()>,
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Mock {
    async fn new(root: &Path) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let router = Router::new().fallback(answer).with_state(calls.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        fs::write(
            root.join("opencode.json"),
            json!({"url":url,"password":"fixture"}).to_string(),
        )
        .unwrap();
        Self { url, calls, task }
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

async fn answer(
    State(calls): State<Arc<Mutex<Vec<Value>>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    bytes: Bytes,
) -> axum::response::Response {
    let path = uri.path();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    let auth = headers["authorization"].to_str().unwrap();
    let scheme = if auth == "Bearer wire-test" {
        "bearer"
    } else if auth.starts_with("Basic ") {
        "basic"
    } else {
        "invalid"
    };
    calls
        .lock()
        .unwrap()
        .push(json!({"method":method.as_str(),"path":uri.to_string(),"body":body,"scheme":scheme}));
    if path == "/api/event" && uri.query() == Some("types=invalid.response") {
        return Json(json!({"error":"hidden"})).into_response();
    }
    if path == "/api/event" {
        return ([("content-type", "text/event-stream")], "data: test\n\n").into_response();
    }
    if body["title"] == "negative" || body["text"] == "negative" {
        return Json(json!({"data":{"id":"plausible"},"error":"hidden"})).into_response();
    }
    if body["text"] == "invalid-id" {
        return Json(json!({"data":{"id":".."}})).into_response();
    }
    let value = match (method, path) {
        (Method::GET, "/api/session/s1") => {
            json!({"data":{"id":"s1","permissions":[{"action":"*","resource":"*","effect":"allow"}]}})
        }
        (
            Method::POST,
            "/api/session"
            | "/api/session/s1/fork"
            | "/api/experimental/session/import"
            | "/api/shell",
        ) => json!({"data":{"id":"child","token":"hidden"}}),
        (Method::GET, "/api/credential") => {
            json!({"data":[{"id":"c1","label":"A","token":"hidden"}],"secret":"hidden"})
        }
        (Method::GET, "/api/config") => {
            json!([{"type":"file","path":"folder","password":"hidden"}])
        }
        (Method::GET, _) => json!({"data":[]}),
        (Method::POST, "/api/session/s1/interrupt" | "/api/session/s1/permission/pr1/reply") => {
            json!({"data":true})
        }
        (Method::POST, "/api/session/s1/prompt") => json!({"data":{"id":"sent"}}),
        (Method::POST, "/api/worktree") => json!({"directory":"/src"}),
        _ => return StatusCode::NO_CONTENT.into_response(),
    };
    Json(value).into_response()
}

pub(super) fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v10.json")).unwrap()
}

fn commands() -> Vec<(String, Value, Value)> {
    let inventory = fixture();
    let mut cases = Vec::new();
    for case in inventory["sessionActions"].as_array().unwrap() {
        let action = case["action"].as_str().unwrap();
        let path = format!("{}{action}", inventory["sessionRoute"].as_str().unwrap());
        let mut payload = case["args"].clone();
        payload["deviceId"] = json!("local");
        payload["requestId"] = json!(format!("test-{action}"));
        cases.push((path, payload, case.clone()));
    }
    for case in inventory["operations"].as_array().unwrap() {
        let op = &case["operation"];
        let key = format!("req-{}", op["kind"].as_str().unwrap());
        let payload = json!({"deviceId":"local","requestId":key,"operation":op});
        cases.push((
            inventory["operationRoute"].as_str().unwrap().to_owned(),
            payload,
            case.clone(),
        ));
    }
    cases
}

#[tokio::test]
async fn v10_routes_forward_only_the_expected_calls_and_replay_writes() {
    let dir = tempdir().unwrap();
    let mock = Mock::new(dir.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    let inventory = fixture();
    assert_eq!(inventory["protocol"], yylva_core::PROTOCOL_VERSION);
    for (path, payload, case) in commands() {
        let response = daemon.post(&path, &payload).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{case}");
        let result: Value = response.json().await.unwrap();
        assert!(!result.to_string().contains("hidden"), "{case}");
        let mut calls = mock.take();
        if case["action"] == "permissions.update" {
            // Validate the migration against the current permission set.
            assert_eq!(calls.remove(0)["path"], "/api/session/s1");
        }
        assert_eq!(
            calls,
            vec![
                json!({"method":case["method"],"path":case["path"],"body":case["body"],"scheme":"basic"})
            ],
            "{case}"
        );
        if case["method"] != "GET" {
            let again: Value = daemon
                .post(&path, &payload)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(result, again, "{case}");
            assert!(mock.take().is_empty(), "replayed {case}");
        }
    }
}

#[tokio::test]
async fn v10_retries_cannot_change_session_or_operation_arguments() {
    let dir = tempdir().unwrap();
    let mock = Mock::new(dir.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    let cases = fixture();
    for (name, path) in [
        ("session", "/v1/sessions/s1/action/rename"),
        ("operation", "/v1/opencode/operations"),
    ] {
        let mut body = cases["writeExamples"][name].clone();
        let key = body.as_object_mut().unwrap().remove("requestId").unwrap();
        // The operation envelope requires the field at decode time, while
        // session actions share a decoder with reads that omit requestId.
        assert_eq!(
            daemon.post(path, &body).send().await.unwrap().status(),
            if name == "session" { 400 } else { 422 }
        );
        assert!(mock.take().is_empty());
        body["requestId"] = key;
        let _ = post_value(&daemon, path, &body).await;
        assert_eq!(mock.take().len(), 1);
        if name == "session" {
            body["title"] = json!("second");
        } else {
            body["operation"]["credentialId"] = json!("c2");
        }
        assert_eq!(daemon.post(path, &body).send().await.unwrap().status(), 409);
        assert!(mock.take().is_empty());
    }
}

#[tokio::test]
async fn v10_read_only_blocks_every_mutation_before_contact() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("read-only"), "").unwrap();
    let mock = Mock::new(dir.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    // The test child points OPENCODE_BIN at an inert, nonexistent path.
    assert_eq!(
        daemon
            .post("/v1/system/backend/restart", &json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    for (path, payload, case) in commands() {
        let status = daemon.post(&path, &payload).send().await.unwrap().status();
        if case["method"] == "GET" {
            assert_eq!(status, StatusCode::OK, "{case}");
            assert_eq!(mock.take().len(), 1);
        } else {
            assert_eq!(status, StatusCode::FORBIDDEN, "{case}");
            assert!(mock.take().is_empty());
        }
    }
}

#[tokio::test]
async fn v10_removed_or_invalid_operations_never_reach_a_provider() {
    let dir = tempdir().unwrap();
    let mock = Mock::new(dir.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    for path in fixture()["removed"].as_array().unwrap() {
        let response = daemon
            .post(
                path.as_str().unwrap(),
                &json!({"method":"POST","path":"arbitrary"}),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    for (name, payload) in [
        ("other", json!({})),
        ("get", json!({"path":"arbitrary"})),
        ("get", json!({"action":"rename","title":"incidental"})),
        ("form.get", json!({"formId":".."})),
        ("form.reply", json!({"formId":"%2F","answer":{}})),
        (
            "permissions.reply",
            json!({"decision":"always","permissionId":"pr1"}),
        ),
        (
            "permissions.update",
            json!({"permissions":[{"action":"*","resource":"*","effect":"allow"}]}),
        ),
        ("rename", json!({"title":"missing key"})),
    ] {
        let status = daemon
            .post(&format!("/v1/sessions/s1/action/{name}"), &payload)
            .send()
            .await
            .unwrap()
            .status();
        assert!(status.is_client_error(), "{name}: {status}");
    }
    for operation in [
        json!({"kind":"mcp.add","name":"m","directory":"/src","command":[]}),
        json!({"kind":"files.find","directory":"d","method":"POST","limit":1,"query":""}),
        json!({"kind":"unknown","path":"any"}),
        json!({"kind":"shell.get","shellId":"..","directory":"/src"}),
        json!({"kind":"credentials.delete","credentialId":"part/child"}),
        json!({"kind":"worktrees.delete","projectID":"p","directory":"/path","force":true}),
    ] {
        let payload = json!({"deviceId":"local","requestId":"invalid","operation":operation});
        assert!(
            daemon
                .post("/v1/opencode/operations", &payload)
                .send()
                .await
                .unwrap()
                .status()
                .is_client_error()
        );
    }
    for selector in [
        "types=",
        "types=%26inject",
        "types=allowed&other=all",
        "device=local&device=east",
        "device=",
    ] {
        assert_eq!(
            daemon
                .request(Method::GET, &format!("/v1/events?{selector}"))
                .send()
                .await
                .unwrap()
                .status(),
            400
        );
    }
    assert!(mock.take().is_empty());
}

#[tokio::test]
async fn pairing_rotates_credentials_and_routes_remote_events_without_a_local_fallback() {
    let root = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let local = Mock::new(root.path()).await;
    let remote = Mock::new(peer.path()).await;
    let daemon = Daemon::start(root.path(), None).await;
    let pair = json!({"id":"east","name":"Remote","kind":"remote-harness","url":remote.url,"token":"wire-test"});
    for _ in 0..2 {
        assert_eq!(
            daemon
                .post("/v1/devices", &pair)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }
    let public = fs::read_to_string(root.path().join("config/yylva/devices.json")).unwrap();
    assert!(!public.contains("wire-test"));
    let records: Value = serde_json::from_str(&public).unwrap();
    assert_eq!(records.as_array().unwrap().len(), 1);
    let stolen = &records[0]["credentialRef"];
    assert!(stolen.is_string());
    let secrets: Value =
        serde_json::from_slice(&fs::read(root.path().join("config/yylva/secrets.json")).unwrap())
            .unwrap();
    assert_eq!(secrets.as_object().unwrap().len(), 1);
    for bad in [
        json!({"id":"east","kind":"remote-harness","url":local.url}),
        json!({"id":"west","kind":"remote-harness","url":local.url,"credentialRef":stolen}),
        json!({"id":"west","kind":"remote-harness","url":format!("{}?query=value",local.url),"token":"x"}),
        json!({"id":"west","kind":"unknown","url":local.url,"password":"x"}),
    ] {
        assert!(
            daemon
                .post("/v1/devices", &bad)
                .send()
                .await
                .unwrap()
                .status()
                .is_client_error()
        );
    }
    let query = "/v1/events?device=east&types=session.idle&types=message.updated";
    let result = daemon.request(Method::GET, query).send().await.unwrap();
    assert_eq!(result.status(), 200);
    assert_eq!(result.text().await.unwrap(), "data: test\n\n");
    let payload =
        json!({"deviceId":"east","requestId":"r","operation":{"kind":"credentials.list"}});
    let result: Value = daemon
        .post("/v1/opencode/operations", &payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result, json!({"data":[{"id":"c1","label":"A"}]}));
    let calls = remote.take();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0]["path"],
        "/api/event?types=session.idle&types=message.updated"
    );
    assert!(calls.iter().all(|call| call["scheme"] == "bearer"));
    assert_eq!(
        daemon
            .request(Method::DELETE, "/v1/devices/east")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(
        !daemon
            .request(Method::GET, query)
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    assert!(local.take().is_empty());
}

#[tokio::test]
async fn device_id_survives_removal_without_sending_old_credentials_to_a_different_server() {
    let dir = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let other = Mock::new(dir.path()).await;
    let original = Mock::new(peer.path()).await;
    let pair = json!({"id":"east","kind":"remote-harness","url":original.url,"token":"wire-test"});
    let moved = json!({"id":"east","kind":"remote-harness","url":other.url,"token":"new-secret"});
    let changed_transport =
        json!({"id":"east","kind":"opencode","url":original.url,"password":"new-secret"});
    let query = "/v1/events?device=east";
    {
        let daemon = Daemon::start(dir.path(), None).await;
        assert_eq!(post_value(&daemon, "/v1/devices", &pair).await["ok"], true);
        for bad in [&moved, &changed_transport] {
            assert_eq!(
                daemon
                    .post("/v1/devices", bad)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                409
            );
        }
        let secrets = dir.path().join("config/yylva/secrets.json");
        assert!(!fs::read_to_string(&secrets).unwrap().contains("new-secret"));
        let registry = dir.path().join("config/yylva/devices.json");
        let mut records: Value = serde_json::from_slice(&fs::read(&registry).unwrap()).unwrap();
        records[0]["baseUrl"] = json!(other.url);
        fs::write(&registry, serde_json::to_vec(&records).unwrap()).unwrap();
        assert!(
            !daemon
                .request(Method::GET, query)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        assert!(other.take().is_empty());
    }
    {
        let daemon = Daemon::start(dir.path(), None).await;
        assert!(
            !daemon
                .request(Method::GET, query)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        assert!(other.take().is_empty());
        assert_eq!(
            daemon
                .request(Method::DELETE, "/v1/devices/east")
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }
    let daemon = Daemon::start(dir.path(), None).await;
    for bad in [&moved, &changed_transport] {
        assert_eq!(
            daemon
                .post("/v1/devices", bad)
                .send()
                .await
                .unwrap()
                .status(),
            409
        );
    }
    assert_eq!(post_value(&daemon, "/v1/devices", &pair).await["ok"], true);
    assert_eq!(
        daemon
            .request(Method::GET, query)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(other.take().is_empty());
    assert_eq!(original.take().len(), 1);
    let mut new_id = moved;
    new_id["id"] = json!("west");
    assert_eq!(
        post_value(&daemon, "/v1/devices", &new_id).await["ok"],
        true
    );
}

#[tokio::test]
async fn first_session_write_claims_one_paired_destination_before_sending() {
    let dir = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let local = Mock::new(dir.path()).await;
    let remote = Mock::new(peer.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    let path = "/v1/sessions/s1/action/rename";
    let east = json!({"title":"east","deviceId":"east","requestId":"one"});
    let here = json!({"title":"here","deviceId":"local","requestId":"two"});
    // An unpaired ID must never acquire a session via the first write.
    assert_eq!(daemon.post(path, &east).send().await.unwrap().status(), 409);
    let db = Connection::open(database(dir.path())).unwrap();
    assert!(crate::state::session_owners(&db).unwrap().is_empty());
    let pair = json!({"id":"east","kind":"remote-harness","url":remote.url,"token":"wire-test"});
    assert_eq!(post_value(&daemon, "/v1/devices", &pair).await["ok"], true);
    let (a, b) = tokio::join!(
        daemon.post(path, &east).send(),
        daemon.post(path, &here).send()
    );
    let mut codes = [a.unwrap().status().as_u16(), b.unwrap().status().as_u16()];
    codes.sort();
    assert_eq!(codes, [200, 409]);
    let owner = &crate::state::session_owners(&db).unwrap()["s1"];
    assert_eq!(remote.take().len(), usize::from(owner == "east"));
    assert_eq!(local.take().len(), usize::from(owner == "local"));
    let wrong = if owner == "east" { here } else { east };
    assert_eq!(
        daemon.post(path, &wrong).send().await.unwrap().status(),
        409
    );
    assert!(remote.take().is_empty() && local.take().is_empty());
}

const STEPS: [&str; 5] = ["before", "reserved", "effect", "receipt", "committed"];

fn assert_journal(root: &Path, kind: &str, step: &str) {
    let db = Connection::open(database(root)).unwrap();
    let integrity: String = db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let (status, input): (String, String) = db
        .query_row(
            "SELECT status,request FROM operations WHERE kind=?1",
            [kind],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        status,
        if matches!(step, "before" | "committed") {
            "done"
        } else {
            "started"
        }
    );
    assert!(!input.contains("private fixture"));
}

async fn recover(root: &Path, kind: &str, path: &str, payload: &Value, step: &str) {
    let mut daemon = Daemon::start(root, Some((kind, step))).await;
    daemon.kill_at(daemon.post(path, payload)).await;
    drop(daemon);
    let daemon = Daemon::start(root, None).await;
    let status = daemon.post(path, payload).send().await.unwrap().status();
    assert_eq!(
        status,
        if matches!(step, "before" | "committed") {
            200
        } else {
            409
        },
        "{kind} after {step}"
    );
    assert_eq!(
        daemon.post(path, payload).send().await.unwrap().status(),
        status
    );
    assert_journal(root, kind, step);
}

#[tokio::test]
async fn sigkill_journal_at_each_session_and_workspace_step_prevents_duplicate_calls() {
    for step in STEPS {
        for (kind, path, payload) in [
            (
                "session.create",
                "/v1/sessions",
                json!({"request_id":"r","title":"private fixture"}),
            ),
            (
                "session.continue",
                "/v1/sessions/s1/continue",
                json!({"request_id":"r","session_id":"s1","text":"private fixture"}),
            ),
            (
                "session.action",
                "/v1/sessions/s1/action/command",
                json!({"requestId":"r","name":"check","text":"private fixture"}),
            ),
            (
                "opencode.operation",
                "/v1/opencode/operations",
                json!({"deviceId":"local","requestId":"r","operation":{"kind":"shell.start","directory":"/src","command":"private fixture"}}),
            ),
        ] {
            let root = tempdir().unwrap();
            let mock = Mock::new(root.path()).await;
            let mut payload = payload;
            if kind == "session.create" {
                payload["workspace"] = json!(root.path());
            }
            recover(root.path(), kind, path, &payload, step).await;
            assert_eq!(
                mock.take().len(),
                usize::from(step != "reserved"),
                "{kind} {step}"
            );
        }
    }
}

#[tokio::test]
async fn sigkill_journal_at_each_git_step_never_creates_two_pull_requests() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    for step in STEPS {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        let shim = bin.join("gh");
        fs::write(
            &shim,
            r#"#!/bin/sh
set -eu
[ "$1" = pr ] && [ "$2" = create ] || exit 1
echo done >> "$HOME/effects"
echo 'https://github.com/example/project/pull/42'
"#,
        )
        .unwrap();
        fs::set_permissions(shim, fs::Permissions::from_mode(0o700)).unwrap();
        let repo = root.join("repo");
        fs::create_dir(&repo).unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec![
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "-qm",
                "seed",
                "--allow-empty",
            ],
            vec!["switch", "-qc", "feature"],
        ] {
            assert!(
                Command::new("git")
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .env("HOME", root)
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .current_dir(&repo)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut payload = fixture()["writeExamples"]["git"].clone();
        payload["workspace"] = json!(repo);
        recover(root, "git.pr.create", "/v1/git/pr", &payload, step).await;
        let count = fs::read_to_string(root.join("home/effects"))
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(count, usize::from(step != "reserved"), "{step}");
    }
}

#[tokio::test]
async fn sigkill_journal_at_each_github_step_never_starts_a_second_clone() {
    use std::os::unix::fs::PermissionsExt;
    for step in STEPS {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("bin")).unwrap();
        let shim = root.join("bin/gh");
        fs::write(
            &shim,
            r#"#!/bin/sh
set -eu
[ "$1" = repo ] && [ "$2" = clone ] && [ "$3" = example/fixture ] || exit 1
echo done >> "$HOME/effects"
"#,
        )
        .unwrap();
        fs::set_permissions(shim, fs::Permissions::from_mode(0o700)).unwrap();
        let payload = fixture()["writeExamples"]["github"].clone();
        recover(root, "github.clone", "/v1/github/clone", &payload, step).await;
        assert_eq!(
            fs::read_to_string(root.join("home/effects"))
                .unwrap_or_default()
                .lines()
                .count(),
            usize::from(step != "reserved"),
            "{step}"
        );
    }
}

async fn post_value(daemon: &Daemon, path: &str, body: &Value) -> Value {
    let response = daemon.post(path, body).send().await.unwrap();
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}

fn run_writes(root: &Path) -> [(&'static str, Value); 2] {
    let cases = fixture();
    let mut request = cases["writeExamples"]["automation"].clone();
    let mut rpc = cases["writeExamples"]["rpc"].clone();
    request["payload"]["workspace"] = json!(root);
    rpc["params"]["workspace"] = json!(root);
    [("/v1/automation", request), ("/v1/rpc", rpc)]
}

async fn get_runs(daemon: &Daemon) -> Vec<Value> {
    let body: Value = daemon
        .request(Method::GET, "/v1/runs")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    body["runs"].as_array().unwrap().clone()
}

#[tokio::test]
async fn sigkill_journal_at_each_automation_step_is_safe_across_rpc_transports() {
    let kind = "automation.runs.create";
    for step in STEPS {
        for first in 0..2 {
            let dir = tempdir().unwrap();
            let root = dir.path();
            let requests = run_writes(root);
            let mut child = Daemon::start(root, Some((kind, step))).await;
            child
                .kill_at(child.post(requests[first].0, &requests[first].1))
                .await;
            drop(child);
            let daemon = Daemon::start(root, None).await;
            let (path, body) = &requests[1 - first];
            let switched = post_value(&daemon, path, body).await;
            let (path, body) = &requests[first];
            let repeated = post_value(&daemon, path, body).await;
            let runs = get_runs(&daemon).await;
            assert_eq!(
                runs.len(),
                usize::from(step != "reserved"),
                "{path} at {step}"
            );
            for reply in [switched, repeated] {
                if matches!(step, "before" | "committed") {
                    assert_eq!(reply["result"]["id"], runs[0]["id"]);
                    assert!(reply["result"]["id"].is_string());
                } else {
                    assert!(
                        reply.to_string().contains("operation may have run"),
                        "{reply}"
                    );
                }
            }
            assert_journal(root, kind, step);
        }
    }
}

#[tokio::test]
async fn matching_rpc_ids_do_not_replace_write_ids_or_bind_changed_arguments() {
    let root = tempdir().unwrap();
    let daemon = Daemon::start(root.path(), None).await;
    let [(api, mut request), (rpc, mut envelope)] = run_writes(root.path());
    let mut invalid = envelope.clone();
    invalid["params"]
        .as_object_mut()
        .unwrap()
        .remove("request_id");
    assert_eq!(
        post_value(&daemon, rpc, &invalid).await["error"]["code"],
        -32602
    );
    invalid = envelope.clone();
    invalid["jsonrpc"] = json!("1.0");
    assert_eq!(
        post_value(&daemon, rpc, &invalid).await["error"]["code"],
        -32602
    );
    request["payload"]["request_id"] = json!("different");
    assert_eq!(post_value(&daemon, api, &request).await["status"], "error");
    assert!(get_runs(&daemon).await.is_empty());

    let first = post_value(&daemon, rpc, &envelope).await;
    envelope["id"] = json!("new-connection");
    let replay = post_value(&daemon, rpc, &envelope).await;
    assert_eq!(replay["id"], "new-connection");
    assert!(first["result"]["id"].is_string());
    assert_eq!(first["result"], replay["result"]);
    request["payload"]["request_id"] = json!("plan-1");
    request["payload"]["goal"] = json!("changed");
    assert_eq!(post_value(&daemon, api, &request).await["status"], "error");
    envelope["method"] = json!("runs.pause");
    assert!(
        post_value(&daemon, rpc, &envelope).await["error"]["message"]
            .as_str()
            .unwrap()
            .contains("another operation")
    );
    assert_eq!(get_runs(&daemon).await.len(), 1);
}

#[tokio::test]
async fn missing_github_write_ids_are_rejected_before_starting_a_clone() {
    let root = tempdir().unwrap();
    let daemon = Daemon::start(root.path(), None).await;
    for id in ["", "  ", "bad\nkey", &"a".repeat(513)] {
        let request = json!({"repo":"example/fixture","request_id":id});
        assert_eq!(
            daemon
                .post("/v1/github/clone", &request)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert!(!root.path().join("home/Projects").exists());
}

#[tokio::test]
async fn explicit_rejections_or_invalid_message_ids_do_not_consume_drafts() {
    let dir = tempdir().unwrap();
    let mock = Mock::new(dir.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    let db = Connection::open(database(dir.path())).unwrap();
    let draft = yylva_core::Draft {
        session_id: "s1".into(),
        text: "unsent".into(),
        files: vec![],
        updated_at: 1,
    };
    crate::state::put_draft(&db, &draft).unwrap();
    for text in ["negative", "invalid-id"] {
        let body = json!({"request_id":text,"session_id":"s1","text":text});
        let response = daemon
            .post("/v1/sessions/s1/continue", &body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 502);
        assert!(!response.text().await.unwrap().contains("hidden"));
        assert_eq!(crate::state::get_draft(&db, "s1").unwrap().unwrap(), draft);
    }
    let body = json!({"request_id":"new","workspace":dir.path(),"title":"negative"});
    assert_eq!(
        daemon
            .post("/v1/sessions", &body)
            .send()
            .await
            .unwrap()
            .status(),
        502
    );
    let response = daemon
        .request(Method::GET, "/v1/events?types=invalid.response")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 502);
    assert!(!response.text().await.unwrap().contains("hidden"));
    assert_eq!(mock.take().len(), 4);
}

#[tokio::test]
async fn session_target_preserves_checked_unix_directory_bytes() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("home ");
    fs::create_dir(&target).unwrap();
    let mock = Mock::new(dir.path()).await;
    let daemon = Daemon::start(dir.path(), None).await;
    let body = json!({"request_id":"exact","workspace":target,"title":"fixture"});
    assert_eq!(
        daemon
            .post("/v1/sessions", &body)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        mock.take()[0]["body"]["location"]["directory"],
        json!(target)
    );
}
