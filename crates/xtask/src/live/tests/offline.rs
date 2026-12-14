//! These fixtures construct private loopback targets in the test process.
//! They never parse an owner's configuration, resolve a hostname or run a CLI.
use super::*;
use axum::{
    Json, Router,
    extract::{Path as Param, State},
    http::{HeaderMap, StatusCode, Uri},
    routing::{get, post},
};
use std::collections::BTreeMap;
use std::sync::Mutex;

fn trial(probe: impl FnOnce(&Profile) -> Outcome<()>) -> Outcome<()> {
    let binary = crate::workspace_root().join("target/debug/yylva-d");
    let timer = Timer::new(Duration::from_secs(40), Arc::default());
    let p = Profile::new(&binary, &timer).unwrap();
    let scratch = p.service.parent().unwrap().to_path_buf();
    let result = probe(&p);
    p.close().unwrap();
    assert!(!scratch.exists());
    result
}

fn serve(
    app: impl FnOnce(String) -> Router,
    probe: impl FnOnce(String) -> Outcome<()>,
) -> Outcome<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let url = rt.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = app(url.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    });
    probe(url)
}

#[test]
#[ignore = "cargo xtask verify builds the matching daemon first"]
fn read_only_plan_checks_both_provider_shapes_and_rejects_wrong_nonce() {
    for (provider, correct) in [
        ("openai-compatible", true),
        ("anthropic", true),
        ("openai-compatible", false),
    ] {
        let response = move |uri: Uri, headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(body["model"], "fixture");
            let tools = body["tools"].to_string();
            assert!(!tools.contains("write_file") && !tools.contains("run_command"));
            let prompt = body["messages"].as_array().unwrap().last().unwrap()["content"]
                .as_str()
                .unwrap();
            let marker = prompt.split_whitespace().last().unwrap();
            assert!(marker.starts_with("yylva-"));
            let text = if correct {
                marker
            } else {
                "RAW-SENSITIVE-FIXTURE"
            };
            if provider == "anthropic" {
                assert_eq!(headers["x-api-key"], "fixture");
                assert_eq!(uri.path(), "/v1/messages");
                Json(json!({"content":[{"type":"text","text":text}]}))
            } else {
                assert_eq!(headers["authorization"], "Bearer fixture");
                assert_eq!(uri.path(), "/v1/chat/completions");
                Json(json!({"choices":[{"message":{"role":"assistant","content":text}}]}))
            }
        };
        let result = serve(
            |_| {
                Router::new()
                    .route("/v1/chat/completions", post(response))
                    .route("/v1/messages", post(response))
            },
            |url| {
                trial(|p| {
                    execute(
                        p,
                        &Config::Native(config::Native {
                            provider: provider.into(),
                            url: format!("{url}/v1"),
                            model: "fixture".into(),
                            api_key: Some("fixture".into()),
                        }),
                    )
                })
            },
        );
        assert_eq!(
            result,
            if correct {
                Ok(())
            } else {
                Err("assistant nonce mismatch")
            }
        );
    }
}

const BASIC: &str = "Basic b3BlbmNvZGU6Zml4dHVyZQ==";

#[test]
#[ignore = "cargo xtask verify builds the matching daemon first"]
fn remote_pair_read_unpair_uses_real_transports_with_no_remote_writes() {
    for (kind, credential, session, expected) in [
        ("opencode", "fixture", "ses_verify", Ok(())),
        ("remote-harness", "fixture", "ses_verify", Ok(())),
        ("opencode", "other", "ses_verify", Err("read remote info")),
        ("opencode", "fixture", "error", Err("invalid remote info")),
        (
            "opencode",
            "fixture",
            "missing",
            Err("expected synthetic session missing"),
        ),
    ] {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = calls.clone();
        let read = move |uri: Uri, headers: HeaderMap| {
            let seen = seen.clone();
            async move {
                seen.lock().unwrap().push(uri.to_string());
                let auth = if kind == "opencode" {
                    BASIC
                } else {
                    "Bearer fixture"
                };
                if headers["authorization"] != auth {
                    return Err((StatusCode::UNAUTHORIZED, "RAW-SENSITIVE-FIXTURE"));
                }
                Ok(Json(if session == "error" {
                    json!({"ok":false, "version":"dev", "error":"RAW-SENSITIVE-FIXTURE"})
                } else if uri.path() == "/api/info" {
                    json!({"version":"dev"})
                } else {
                    json!({"data":[{"id":"ses_verify","title":"RAW-SENSITIVE-FIXTURE"}]})
                }))
            }
        };
        let result = serve(
            |_| {
                Router::new()
                    .route("/api/info", get(read.clone()))
                    .route("/api/session", get(read))
            },
            |url| {
                trial(|p| {
                    let result = execute(
                        p,
                        &Config::Remote(config::Remote {
                            kind: kind.into(),
                            url,
                            credential: credential.into(),
                            session_id: session.into(),
                        }),
                    );
                    let config = p.service.parent().unwrap().join("config/yylva-dev/yylva");
                    let paired: Value =
                        serde_json::from_slice(&fs::read(config.join("devices.json")).unwrap())
                            .unwrap();
                    assert_eq!(paired, json!([]));
                    // No credential may survive the scripted unpair, including on failure.
                    assert!(
                        !fs::read_to_string(config.join("secrets.json"))
                            .unwrap()
                            .contains(credential)
                    );
                    result
                })
            },
        );
        assert_eq!(result, expected);
        let requests = calls.lock().unwrap();
        assert_eq!(requests[0], "/api/info");
        if credential == "fixture" && session != "error" {
            assert_eq!(&requests[1..], ["/api/session?limit=1"]);
        } else {
            assert_eq!(requests.len(), 1);
        }
    }
}

#[derive(Clone)]
struct TeamDouble {
    url: String,
    workspace: PathBuf,
    worktrees: PathBuf,
    sessions: Arc<Mutex<BTreeMap<String, (Value, String)>>>,
    change_extra: bool,
}

async fn create(
    State(s): State<TeamDouble>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Json<Value> {
    assert_eq!(headers["authorization"], BASIC);
    assert_eq!(body["model"], json!({"providerID":"opencode","id":"test"}));
    let id = uuid::Uuid::new_v4().to_string();
    s.sessions
        .lock()
        .unwrap()
        .insert(id.clone(), (body, String::new()));
    Json(json!({"data":{"id":id}}))
}

async fn prompt(
    State(s): State<TeamDouble>,
    Param(id): Param<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    let mut sessions = s.sessions.lock().unwrap();
    let (spec, answer) = sessions.get_mut(&id).unwrap();
    let dir = Path::new(spec["location"]["directory"].as_str().unwrap())
        .canonicalize()
        .unwrap();
    let text = body["text"].as_str().unwrap();
    if text.starts_with("You are an executor") {
        assert_eq!(spec["permissions"][0]["effect"], "allow");
        assert!(dir.starts_with(&s.worktrees));
        let name = text
            .split("Owned files/scope: ")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap();
        assert!(matches!(name, "alpha.txt" | "beta.txt"));
        let marker = text
            .split("containing exactly ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        fs::write(dir.join(name), format!("{marker}\n")).unwrap();
        if s.change_extra && name == "alpha.txt" {
            fs::write(dir.join(name), "wrong\n").unwrap();
        }
        *answer = "updated".into();
    } else {
        assert_eq!(spec["permissions"][0]["effect"], "deny");
        if text.starts_with("You are an independent verifier") {
            assert!(dir.starts_with(&s.worktrees));
            *answer = "PASS".into();
        } else {
            assert!(text.contains("Synthesize"));
            assert_eq!(dir, s.workspace);
            *answer = "walkthrough".into();
        }
    }
    Json(json!({"id":"msg_verify"}))
}

fn router(state: TeamDouble) -> Router {
    Router::new()
        .route("/api/info",get(|State(s): State<TeamDouble>| async move {
            Json(json!({"pid":42, "version":"dev", "urls":[s.url], "paths":{"tmp":"/fixture/opencode"}}))
        }))
        .route("/api/model",get(|State(s): State<TeamDouble>| async move {
            let mut list = catalog();
            list["location"] = json!({"directory":s.workspace});
            Json(list)
        }))
        .route("/api/session",post(create))
        .route("/api/session/{id}/prompt",post(prompt))
        .route("/api/session/{id}",get(|| async {Json(json!({"data":{"status":"done"}}))}))
        .route("/api/session/{id}/message",get(|State(s): State<TeamDouble>, Param(id): Param<String>| async move {
            let sessions = s.sessions.lock().unwrap();
            Json(json!({"data":[{"id":format!("msg-{id}"),"role":"assistant","text":sessions[&id].1}]}))
        })).with_state(state)
}

fn team_probe(change_extra: bool) -> Outcome<()> {
    trial(|p| {
        let fixture = team::seed(p)?;
        let sessions = Arc::new(Mutex::new(BTreeMap::new()));
        let result = serve(
            |url| {
                router(TeamDouble {
                    url,
                    workspace: p.workspace.clone(),
                    worktrees: p.worktrees.clone(),
                    sessions: sessions.clone(),
                    change_extra,
                })
            },
            |url| {
                yylva_core::replace_private_file(
                    &p.service,
                    json!({"url":url,"password":"fixture"})
                        .to_string()
                        .as_bytes(),
                )
                .unwrap();
                let expected = server::Identity {
                    port: reqwest::Url::parse(&url).unwrap().port().unwrap(),
                    url,
                    tmp: "/fixture/opencode".into(),
                };
                let daemon = p.start(profile::Backend::Fixture, |_| {})?;
                team::verify(p, &daemon.client, "opencode/test", &expected, &fixture)
            },
        );
        if result.is_ok() {
            assert_eq!(sessions.lock().unwrap().len(), 5);
        }
        result
    })
}

#[test]
#[ignore = "cargo xtask verify builds the matching daemon first"]
fn real_git_review_of_two_synthetic_tasks_can_run_twice() {
    for _ in 0..2 {
        team_probe(false).unwrap();
    }
}

#[test]
#[ignore = "cargo xtask verify builds the matching daemon first"]
fn even_unanimous_fake_passes_cannot_hide_a_wrong_git_tree() {
    assert_eq!(
        team_probe(true),
        Err("review must match the expected Git tree")
    );
}
