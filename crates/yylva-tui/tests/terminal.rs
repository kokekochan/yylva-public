//! Exercise the actual executable in a Linux pseudo-terminal. No display,
//! personal clipboard, provider or installed profile is involved.
#![cfg(target_os = "linux")]

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    process::{Child, Command},
    time::timeout,
};
use yylva_core::{HealthResponse, RuntimeInfo};

const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRfoAAAAASUVORK5CYII=";
const LIMIT: Duration = Duration::from_secs(12);

struct Fixture {
    info: RuntimeInfo,
    home: String,
    creates: Mutex<Vec<Value>>,
    turns: Mutex<Vec<Value>>,
    unexpected: Mutex<Vec<String>>,
}

async fn respond(
    State(fixture): State<Arc<Fixture>>,
    headers: HeaderMap,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let auth = format!("Bearer {}", fixture.info.token);
    if headers
        .get("authorization")
        .is_none_or(|v| v != auth.as_str())
    {
        fixture.unexpected.lock().unwrap().push("auth".into());
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match (method, uri.path()) {
        (Method::GET, "/v1/attention") => Json(json!({"items":[
            {"status":"open"},{"status":"resolved"},{"status":"open"}
        ]})).into_response(),
        (Method::GET, "/v1/health") => Json(HealthResponse::ok("ok","opencode")).into_response(),
        (Method::GET, "/v1/info") if uri.query()==Some("device=local") =>
            Json(json!({"data":{"version":"fixture-build","pid":1,"urls":["DO-NOT-ECHO-BODY"]}})).into_response(),
        (Method::POST, "/v1/opencode/operations") => {
            let read: yylva_core::OpenCodeRequest=serde_json::from_slice(&body).unwrap();
            assert_eq!(read.device_id,"local");
            assert!(read.operation.is_read() && !read.request_id.is_empty());
            use yylva_core::OpenCodeOperation::*;
            let data = match read.operation {
                Location{directory} if directory==fixture.home=>json!({"project":{"id":"project-1"}}),
                Worktrees{project_id} if project_id=="project-1"=>json!([{"directory":"/isolated/run-one"}]),
                McpList{directory} if directory==fixture.home=>json!([{"name":"fixture-search","status":{"status":"ok","error":"DO-NOT-ECHO-BODY"}}]),
                _=>panic!("unexpected inspection")
            };
            Json(json!({"data":data})).into_response()
        }
        (Method::POST, route @ ("/v1/sessions" | "/v1/sessions/s1/continue")) => {
            let create = route == "/v1/sessions";
            let mut writes = if create { &fixture.creates } else { &fixture.turns }.lock().unwrap();
            writes.push(serde_json::from_slice(&body).unwrap());
            // A missing receipt for *each* step must be recoverable without
            // a fresh write ID or a duplicate creation after confirmation.
            if writes.len() == 1 {
                return (StatusCode::SERVICE_UNAVAILABLE,"DO-NOT-ECHO-BODY").into_response();
            }
            if create {
                Json(json!({"session_id":"s1","status":"created"})).into_response()
            } else {
                Json(json!({"session_id":"s1","message_id":"m1","status":"queued"})).into_response()
            }
        }
        (Method::GET, "/v1/sessions/s1/messages") if uri.query()==Some("limit=100&order=desc&device=local") => {
            Json(json!({"messages":[
                {"id":"m2","session_id":"s1","created_at":2,"role":"assistant","text":"Fixture received the picture"},
                {"id":"m1","session_id":"s1","created_at":1,"role":"user","text":"Inspect this\nq6"}
            ],"revision":1})).into_response()
        }
        _ => {
            fixture.unexpected.lock().unwrap().push(uri.path().to_owned());
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

struct Terminal {
    child: Child,
    output: Vec<u8>,
    offset: usize,
}

fn contains(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

impl Terminal {
    fn launch(base: &Path, info: Option<&RuntimeInfo>) -> Self {
        for name in ["home", "bin", "run/yylva"] {
            fs::create_dir_all(base.join(name)).unwrap();
        }
        let runtime = base.join("run/yylva/daemon.json");
        if let Some(info) = info {
            fs::write(&runtime, serde_json::to_vec(info).unwrap()).unwrap();
            fs::set_permissions(runtime, fs::Permissions::from_mode(0o600)).unwrap();
        } else {
            assert!(runtime.is_file());
        }
        fs::write(
            base.join("home/fixture.png"),
            STANDARD.decode(PIXEL).unwrap(),
        )
        .unwrap();
        let paste = base.join("bin/wl-paste");
        fs::write(
            &paste,
            r#"#!/bin/sh
case "$*" in
  --list-types) echo image/png ;;
  "--no-newline --type image/png") exec /bin/cat "$HOME/fixture.png" ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(paste, fs::Permissions::from_mode(0o700)).unwrap();
        let child = Command::new("script")
            .args([
                "-qec",
                r#"stty cols 100 rows 32
saved=$(stty -g)
"$TUI" || exit 1
test "$saved" = "$(stty -g)" && printf 'RESTORED'
"#,
                "/dev/null",
            ])
            .env_clear()
            .env("HOME", base.join("home"))
            .env("XDG_RUNTIME_DIR", base.join("run"))
            .env("PATH", format!("{}/bin:/usr/bin:/bin", base.display()))
            .env("WAYLAND_DISPLAY", "synthetic-only")
            .env("YYLVA_NO_AUTOSTART", "1")
            .env("YYLVA_ACCENT", "#AF46e5")
            .env("LANG", "C.UTF-8")
            .env("TERM", "xterm-256color")
            .env("TUI", env!("CARGO_BIN_EXE_yylva-tui"))
            .current_dir(base.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("util-linux script is required for the terminal test");
        Self {
            child,
            output: Vec::new(),
            offset: 0,
        }
    }

    async fn send(&mut self, text: &str) {
        self.offset = self.output.len();
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(text.as_bytes())
            .await
            .unwrap();
    }

    async fn expect(&mut self, marker: &str) {
        timeout(LIMIT, async {
            let mut data = [0; 16384];
            while !contains(&self.output[self.offset..], marker) {
                let count = self
                    .child
                    .stdout
                    .as_mut()
                    .unwrap()
                    .read(&mut data)
                    .await
                    .unwrap();
                assert_ne!(count, 0, "terminal closed before {marker}");
                self.output.extend_from_slice(&data[..count]);
                assert!(self.output.len() < 4 * 1024 * 1024);
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {marker}"));
    }
}

#[tokio::test]
async fn terminal_image_draft_waiting_title_retry_and_restore() {
    let base = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fixture = Arc::new(Fixture {
        info: RuntimeInfo::new(listener.local_addr().unwrap().port()),
        home: base.path().join("home").to_str().unwrap().to_owned(),
        creates: Mutex::default(),
        turns: Mutex::default(),
        unexpected: Mutex::default(),
    });
    let app = Router::new().fallback(respond).with_state(fixture.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut term = Terminal::launch(base.path(), Some(&fixture.info));
    term.expect("Ask Yylva").await;
    term.expect("What repo are we working in today?").await;
    term.expect("/workspace PATH").await;
    term.expect("38;2;175;70;229").await;
    term.expect("ᛉ").await;
    term.expect("█").await;
    term.expect("(2 waiting) yylva_").await;
    for (command, expected) in [
        ("/service", "fixture-build"),
        ("/worktrees", "/isolated/run-one"),
        ("/mcp", "fixture-search"),
    ] {
        term.send(&format!("\x1b[200~{command}\x1b[201~\r")).await;
        term.expect(expected).await;
        term.send("\x1b").await;
        term.expect("Ctrl+V").await;
    }
    // Ctrl+V followed immediately by a multiline bracketed paste.
    term.send("\x16\x1b[200~Inspect this\nq6\x1b[201~").await;
    term.expect("clipboard.png").await;
    term.expect("Inspect this").await;
    assert!(fixture.creates.lock().unwrap().is_empty());
    assert!(fixture.turns.lock().unwrap().is_empty());
    term.send("\r").await;
    term.expect("Unconfirmed").await;
    term.send("\r").await;
    term.expect("original ID").await;
    assert_eq!(fixture.creates.lock().unwrap().len(), 1);
    term.send("\x12").await;
    term.expect("Unconfirmed").await;
    term.send("\x12").await;
    term.expect("Fixture received the picture").await;
    term.send("\x03").await;
    term.expect("RESTORED").await;
    let exit = timeout(LIMIT, term.child.wait()).await.unwrap().unwrap();
    assert!(exit.success());
    server.abort();
    for marker in [
        "\x1b[?1049h",
        "\x1b[?2004h",
        "\x1b[?2004l",
        "\x1b[?1049l",
        "\x1b[23;2t",
    ] {
        assert!(
            contains(&term.output, marker),
            "terminal sequence missing {marker:?}"
        );
    }
    for secret in ["DO-NOT-ECHO-BODY", PIXEL, &fixture.info.token] {
        assert!(!contains(&term.output, secret));
    }
    assert!(fixture.unexpected.lock().unwrap().is_empty());
    let creates = fixture.creates.lock().unwrap();
    let turns = fixture.turns.lock().unwrap();
    assert_eq!((creates.len(), turns.len()), (2, 2));
    for requests in [&creates, &turns] {
        assert_eq!(requests[0], requests[1]);
        assert!(
            requests[0]["request_id"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
        );
        assert_eq!(requests[0]["device_id"], "local");
    }
    assert_ne!(creates[0]["request_id"], turns[0]["request_id"]);
    assert_eq!(
        creates[0]["workspace"],
        base.path().join("home").to_str().unwrap()
    );
    assert_eq!(creates[0]["agent"], "plan");
    let turn = &turns[0];
    assert!(turn["agent"].is_null() && turn["model"].is_null());
    assert_eq!(turn["text"], "Inspect this\nq6");
    assert_eq!(turn["session_id"], "s1");
    assert_eq!(
        turn["files"],
        json!([{"name":"clipboard.png","source":{"type":"inline"},"uri":format!("data:image/png;base64,{PIXEL}")}])
    );
}

#[tokio::test]
async fn terminal_saved_chat_requires_the_exact_service_provider_and_model() {
    use axum::routing::get;
    use std::sync::atomic::{AtomicBool, Ordering};
    use yylva_core::chat_profile;

    // Use the real settings writer only in a clean child with a brand-new
    // private HOME. Never change the test runner's environment or profile.
    const SETUP: &str = "YYLVA_TUI_TEST_NEW_HOME";
    if let Some(home) = std::env::var_os(SETUP) {
        assert_eq!(std::env::var_os("HOME"), Some(home.clone()));
        assert!(yylva_core::config_dir().starts_with(&home));
        fs::create_dir(home).unwrap();
        chat_profile::save(
            serde_json::from_value(json!({
                "kind":"managed","service_id":"opencode","provider_id":"east","model":"lab/v1/foo"
            }))
            .unwrap(),
        )
        .unwrap();
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("home");
    let child = Command::new(std::env::current_exe().unwrap())
        .env_clear()
        .env(SETUP, &home)
        .env("HOME", &home)
        .args([
            "--exact",
            "terminal_saved_chat_requires_the_exact_service_provider_and_model",
        ])
        .output()
        .await
        .unwrap();
    assert!(child.status.success());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fixture = Arc::new(Fixture {
        info: RuntimeInfo::new(listener.local_addr().unwrap().port()),
        home: home.to_str().unwrap().to_owned(),
        creates: Mutex::default(),
        turns: Mutex::default(),
        unexpected: Mutex::default(),
    });
    let service_ok = Arc::new(AtomicBool::new(false));
    let available = Arc::new(AtomicBool::new(false));
    let matched = service_ok.clone();
    let enabled = available.clone();
    let app = Router::new()
        .route(
            "/v1/health",
            get(move || async move {
                let backend = if matched.load(Ordering::SeqCst) {
                    "opencode"
                } else {
                    "codex"
                };
                Json(HealthResponse::ok("ok", backend))
            }),
        )
        .route(
            "/v1/catalog/models",
            get(move || async move {
                Json(json!({"data":[
                    {"providerID":"west","id":"lab/v1/foo"},
                    {"providerID":"east","id":"foo"},
                    {"providerID":"east","id":"lab/v1/foo","enabled":enabled.load(Ordering::SeqCst)}
                ]}))
            }),
        )
        .fallback(respond)
        .with_state(fixture.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut term = Terminal::launch(scratch.path(), Some(&fixture.info));
    term.expect("lab/v1/foo").await;
    term.send("\x1b[200~Inspect this\x1b[201~\r").await;
    // A terminal redraw may move the cursor across unchanged spaces.
    term.expect("another").await;
    service_ok.store(true, Ordering::SeqCst);
    term.send("\r").await;
    term.expect("unavailable").await;
    assert!(fixture.creates.lock().unwrap().is_empty());
    available.store(true, Ordering::SeqCst);
    term.send("\r").await;
    term.expect("Unconfirmed").await;
    // Same draft through two preflight failures. The fixture drops the
    // first actual receipt for each write, then accepts the retries.
    term.send("\x12").await;
    term.expect("Unconfirmed").await;
    term.send("\x12").await;
    term.expect("Fixture received the picture").await;
    term.send("\x03").await;
    term.expect("RESTORED").await;
    assert!(
        timeout(LIMIT, term.child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    server.abort();
    let creates = fixture.creates.lock().unwrap();
    let turns = fixture.turns.lock().unwrap();
    assert_eq!((creates.len(), turns.len()), (2, 2));
    assert_eq!(creates[0], creates[1]);
    assert_eq!(creates[0]["model"]["providerID"], "east");
    assert_eq!(creates[0]["model"]["id"], "lab/v1/foo");
    assert_eq!(turns[0], turns[1]);
    assert_eq!(turns[0]["text"], "Inspect this");
    assert!(turns[0]["model"].is_null() && turns[0]["agent"].is_null());
    assert!(fixture.unexpected.lock().unwrap().is_empty());
}

// The normal workspace test does not guarantee that sibling binaries
// exist yet. xtask runs this case immediately after the locked build.
#[tokio::test]
#[ignore = "requires the matching yylva-d binary"]
async fn pasted_image_reaches_the_opencode_adapter_through_the_real_daemon() {
    use axum::routing::{get, post};
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fs::create_dir(root.join("home")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service = root.join("mock.json");
    let url = format!("http://{}", listener.local_addr().unwrap());
    fs::write(
        &service,
        json!({"url":url,"password":"fixture"}).to_string(),
    )
    .unwrap();

    let (tx, mut rx) = tokio::sync::mpsc::channel::<Value>(4);
    let sessions = tx.clone();
    let app=Router::new()
        .route("/api/session",post(move |Json(body):Json<Value>| {
            let tx=sessions.clone();
            async move {
                tx.send(body).await.unwrap();
                Json(json!({"data":{"id":"session-a"}}))
            }
        }))
        .route("/api/session/session-a/prompt",post(move |Json(body):Json<Value>| {
            let tx=tx.clone();
            async move {
                tx.send(body).await.unwrap();
                Json(json!({"data":{"id":"message-a"}}))
            }
        }))
        .route("/api/session/session-a/message",get(||async{
            Json(json!({"data":[
                {"type":"assistant","text":"Through the adapter","id":"message-b","createdAt":2},
                {"type":"user","text":"Describe this image.","id":"message-a","createdAt":1}
            ]}))
        }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let binary = Path::new(env!("CARGO_BIN_EXE_yylva-tui")).with_file_name("yylva-d");
    let mut daemon = Command::new(binary)
        .env_clear()
        .current_dir(root.join("home"))
        .env("HOME", root.join("home"))
        .env("TMPDIR", root)
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("YYLVA_BACKEND", "opencode")
        .env("OPENCODE_SERVICE_FILE", service)
        .env("YYLVA_SUPERVISE_OPENCODE", "0")
        .env("YYLVA_NO_AUTOSTART", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    timeout(LIMIT, async {
        while !root.join("run/yylva/daemon.json").is_file() {
            assert!(daemon.try_wait().unwrap().is_none());
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("daemon discovery");
    let mut term = Terminal::launch(root, None);
    term.expect("Ask Yylva").await;
    term.send("\x16").await;
    term.expect("clipboard.png").await;
    assert!(rx.try_recv().is_err());
    term.send("\r").await;
    let create = timeout(LIMIT, rx.recv())
        .await
        .expect("session creation")
        .unwrap();
    assert_eq!(create["agent"], "plan");
    assert_eq!(
        create["location"]["directory"],
        root.join("home").to_str().unwrap()
    );
    assert_eq!(create["permissions"][0]["effect"], "deny");
    let prompt = timeout(LIMIT, rx.recv())
        .await
        .expect("image delivery")
        .unwrap();
    assert_eq!(
        prompt,
        json!({
            "text":"Describe this image.",
            "files":[{"name":"clipboard.png","source":{"type":"inline"},"uri":format!("data:image/png;base64,{PIXEL}")}]
        })
    );
    term.expect("Through the adapter").await;
    term.send("\x03").await;
    term.expect("RESTORED").await;
    assert!(
        timeout(LIMIT, term.child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(rx.try_recv().is_err());
    assert!(!contains(&term.output, PIXEL));
    daemon.kill().await.unwrap();
    server.abort();
}
