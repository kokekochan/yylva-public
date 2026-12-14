use super::*;
use KeyCode::*;
use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, Method, Uri},
};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use yylva_core::{Run, RunStatus, Task, TaskSpec, validate_task_graph};

fn run(id: &str, status: yylva_core::RunStatus) -> Run {
    let specs: Vec<TaskSpec> = serde_json::from_value(json!([
        {"id":"draft","title":"Write guide","description":"First task","files":["guide.md"]},
        {"id":"check","title":"Check guide","description":"Second task","depends":["draft"]}
    ]))
    .unwrap();
    let hash = validate_task_graph(&specs).unwrap();
    Run {
        id: id.to_owned(),
        goal: "Ship roadmap".to_owned(),
        mode: "team".to_owned(),
        status,
        phase: "execute".to_owned(),
        revision: 7,
        generation: 2,
        workspace: "/tmp/project".to_owned(),
        repository_root: "/tmp/project".to_owned(),
        base_head: String::new(),
        base_tree: String::new(),
        dirty_snapshot: String::new(),
        roles: yylva_core::RoleAssignment::default(),
        budget: 0,
        concurrency: 2,
        max_attempts: 2,
        plan: Some(yylva_core::Plan {
            goal: "Ship roadmap".to_owned(),
            notes: String::new(),
            acceptance: Vec::new(),
            tasks: specs.clone(),
            revision: 1,
            graph_hash: hash,
        }),
        tasks: specs.into_iter().map(Task::from_spec).collect(),
        sessions: Vec::new(),
        approved_revision: None,
        result: String::new(),
        error: String::new(),
        created_at: 0,
        updated_at: 0,
    }
}

fn card(id: &str) -> ManagerRunCard {
    ManagerRunCard {
        id: id.to_owned(),
        mode: "team".into(),
        workspace: "/tmp/project".into(),
        status: "awaiting_approval".into(),
        revision: 7,
        generation: 2,
        goal: "Ship roadmap".into(),
        updated_at: 10,
    }
}

fn screen(app: &mut Dashboard, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn refresh_tracks_identity_and_never_substitutes_a_missing_run() {
    let mut rows = Rows::default();
    let same = |a: &ManagerRunCard, b: &ManagerRunCard| a.id == b.id;
    rows.replace(vec![card("first")], same);
    rows.replace(vec![card("second"), card("first")], same);
    assert_eq!(rows.current().unwrap().id, "first");
    rows.replace(vec![card("second")], same);
    rows.replace(vec![card("second")], same);
    assert!(rows.current().is_none());
    rows.navigate(Down);
    assert_eq!(rows.current().unwrap().id, "second");
}

#[test]
fn selected_run_stays_visible_after_scrolling() {
    let mut app = Dashboard::default();
    app.runs.replace(
        (0..30).map(|id| card(&format!("row-{id}"))).collect(),
        |a, b| a.id == b.id,
    );
    app.runs.navigate(Up);
    let text = screen(&mut app, 80, 14);
    assert!(text.contains("› row-29"));
    assert!(text.contains("Sessions"));
}

#[test]
fn preview_scrolls_and_invalidates_on_plan_change() {
    let mut current = run("one", RunStatus::AwaitingApproval);
    let plan = current.plan.as_mut().unwrap();
    plan.acceptance = vec!["check".into(); 20];
    plan.tasks[1].acceptance = vec!["last criterion".into()];
    current.tasks[1].acceptance = plan.tasks[1].acceptance.clone();
    let mut app = Dashboard {
        detail: Some(Detail::new(current.clone(), RUNS)),
        ..Dashboard::default()
    };
    let detail = app.detail.as_mut().unwrap();
    assert!(detail.available(Action::Cancel).is_err());
    for _ in 0..100 {
        scroll(&mut detail.scroll, Down);
    }
    assert!(screen(&mut app, 90, 20).contains("last criterion"));
    let detail = app.detail.as_mut().unwrap();
    assert!(!detail.replace(current.clone()));
    assert!(detail.available(Action::Approve).is_ok());
    current.plan.as_mut().unwrap().graph_hash = "changed".into();
    assert!(detail.replace(current.clone()));
    assert!(detail.available(Action::Approve).is_err());
    detail.page = Page::Plan;
    assert!(detail.available(Action::Approve).is_err());
    current.revision += 1;
    assert!(detail.replace(current));
    assert!(detail.page == Page::Graph);
}

#[test]
fn terminal_fields_strip_control_bytes_on_wide_and_narrow_views() {
    let mut app = Dashboard::default();
    let mut item = card("row");
    item.goal = "goal\x1b[2J\u{202e}end".into();
    app.runs.replace(vec![item], |a, b| a.id == b.id);
    for (width, height) in [(1, 1), (18, 7), (40, 8), (44, 24), (120, 20), (151, 40)] {
        assert!(!screen(&mut app, width, height).contains(['\x1b', '\u{202e}']));
    }
}

struct Fixture {
    run: Run,
    item: Value,
    calls: Vec<String>,
    writes: Vec<(String, Value)>,
}

impl Fixture {
    fn reply(&mut self, method: Method, uri: Uri, body: Bytes) -> Value {
        self.calls.push(uri.to_string());
        let path = uri.path();
        if method == Method::GET {
            return match path {
                "/v1/manager" => json!({"active":[card("run-1")],"completed":[],"inbox_count":1}),
                "/v1/attention" => json!({"items":[self.item]}),
                "/v1/runs/run-1" => json!(self.run),
                "/v1/runs/run-1/checks" => json!({"checks":[{
                    "id":"check-1","run_id":"run-1","task_id":"check","tree_hash":"tree-a",
                    "command":"cargo test","status":"passed","output":"all green\n\u{1b}[7m"
                }]}),
                "/v1/runs/run-1/reviews" => json!({"reviews":[]}),
                "/v1/usage" => json!({"aggregate":{"providers":[{
                    "provider_id":"offline","scope":"device","stats":{
                        "todayPrompts":2,"todaySessions":1,"todayTotalTokens":150,
                        "totalPrompts":10,"totalSessions":4,"activeDays":3
                    }
                }]}}),
                "/v1/sessions" => {
                    json!({"sessions":[{"id":"session-1","title":"A chat","device_id":"local"}],"revision":7})
                }
                "/v1/ratchet/status" => {
                    json!({"projects":[],"active_runs":[],"pending_decisions":1,"waiting_workflows":0})
                }
                "/v1/ratchet/runs" => {
                    json!({"runs":[{"run_id":"remote","brief":"Offline","status":"running"}]})
                }
                "/v1/ratchet/runs/remote" => {
                    json!({"run":{"run_id":"remote","conversation_id":"demo"}})
                }
                "/v1/ratchet/decisions" => {
                    json!({"commands":[{"action":"stop","approval_id":"approval-1"}],"workflows":[]})
                }
                "/v1/git/status" => json!({
                    "root":"/project","branch":"main","default_branch":"main","head":"HEAD-1",
                    "index_hash":"index-1","dirty":true,"ahead":0,"behind":0,"entries":[]
                }),
                "/v1/git/diff" => {
                    json!({"root":"/project","branch":"main","head":"HEAD-1","mode":"working",
                        "diff":{"tree_hash":"index-1","files":[{"path":"guide.md","status":"M","additions":1,"deletions":0}]}
                    })
                }
                _ => panic!("unexpected read {uri}"),
            };
        }
        assert_eq!(method, Method::POST);
        let value: Value = serde_json::from_slice(&body).unwrap();
        self.writes.push((path.to_owned(), value));
        match path {
            "/v1/runs/run-1/approve" => {
                self.run.approved_revision = Some(1);
                self.run.status = RunStatus::Running;
                self.run.revision += 1;
                json!(self.run)
            }
            "/v1/runs/run-1/pause" => {
                self.run.status = RunStatus::Paused;
                json!(self.run)
            }
            "/v1/runs/run-1/resume" => {
                self.run.status = if self.run.tasks[0].status == yylva_core::TaskStatus::Running {
                    self.run.generation += 1;
                    self.run.tasks[0].status = yylva_core::TaskStatus::Pending;
                    RunStatus::AwaitingApproval
                } else {
                    RunStatus::Running
                };
                json!(self.run)
            }
            "/v1/runs/run-1/cancel" => {
                self.run.status = RunStatus::Cancelled;
                json!(self.run)
            }
            "/v1/attention/item/ack" => {
                self.item["status"] = json!("acknowledged");
                json!({"ok":true,"item":self.item})
            }
            "/v1/attention/item/snooze" | "/v1/attention/item/resolve" => {
                self.item["status"] = if path.ends_with("snooze") {
                    json!("snoozed")
                } else {
                    json!("resolved")
                };
                json!({"ok":true,"item":self.item})
            }
            "/v1/git/stage" => {
                json!({"ok":true,"action":"stage","head":"HEAD-1","branch":"main","detail":"staged"})
            }
            _ => panic!("unexpected write {uri}"),
        }
    }
}

async fn session(run_test: impl FnOnce(&Client, &mut Dashboard, &Mutex<Fixture>) + Send + 'static) {
    let state = Arc::new(Mutex::new(Fixture {
        run: run("run-1", RunStatus::AwaitingApproval),
        item: json!({"id":"item","kind":"approval","title":"Approval needed","body":"Ship roadmap","run_id":"run-1","status":"open","created_at":1}),
        calls: vec![],
        writes: vec![],
    }));
    let shared = state.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let info = yylva_core::RuntimeInfo::new(listener.local_addr().unwrap().port());
    let auth = format!("Bearer {}", info.token);
    let router = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| async move {
            assert_eq!(headers["authorization"], auth);
            Json(shared.lock().unwrap().reply(method, uri, body))
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let client = Client::from_runtime(info, Duration::from_secs(3)).unwrap();
        let mut app = Dashboard::default();
        app.open(&client, RUNS, "/project");
        assert!(app.message.is_empty(), "{}", app.message);
        run_test(&client, &mut app, &state);
    })
    .await
    .unwrap();
    server.abort();
}

fn press(app: &mut Dashboard, client: &Client, keys: &[KeyCode]) {
    for &key in keys {
        assert!(matches!(app.key(key.into(), client), Exit::Stay));
        assert!(app.message.is_empty(), "{key:?} failed: {}", app.message);
    }
}

#[tokio::test]
async fn renders_runs_and_builds_revisioned_approval() {
    session(|client, app, state| {
        let text = screen(app, 100, 20);
        assert!(text.starts_with("ᛉ yylva_") && text.contains("Ship roadmap"));
        press(app, client, &[Enter, Char('a'), Esc]);
        assert!(state.lock().unwrap().writes.is_empty());
        press(app, client, &[Char('a'), Enter]);
        let fixture = state.lock().unwrap();
        assert_eq!(fixture.writes.len(), 1);
        let (path, body) = &fixture.writes[0];
        assert_eq!(path, "/v1/runs/run-1/approve");
        assert_eq!(body["revision"], 7);
        assert_eq!(body["generation"], 2);
        assert_eq!(
            body["graph_hash"],
            fixture.run.plan.as_ref().unwrap().graph_hash
        );
    })
    .await;
}

#[tokio::test]
async fn stale_plan_cannot_be_approved_even_with_the_same_graph_and_revision() {
    session(|client, app, state| {
        press(app, client, &[Enter, Char('a')]);
        state.lock().unwrap().run.plan.as_mut().unwrap().notes = "Changed".into();
        app.refresh(client);
        assert!(matches!(app.key(Enter.into(), client), Exit::Stay));
        assert!(app.message.contains("changed"));
        assert!(app.detail.as_ref().unwrap().page == Page::Graph);
        assert!(state.lock().unwrap().writes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn read_only_views_cannot_control_a_local_run() {
    session(|client, app, state| {
        for tab in ['2', '3', '4', '5', '6'] {
            press(
                app,
                client,
                &[Char(tab), Char('a'), Char('p'), Char('u'), Char('c')],
            );
            assert!(app.detail.is_none());
        }
        assert!(state.lock().unwrap().writes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn ratchet_keyboard_sequence_is_read_only_and_never_timer_polled() {
    session(|client, app, state| {
        assert!(screen(app, 160, 36).contains("protocol"));
        press(app, client, &[Char('6')]);
        assert!(screen(app, 160, 36).contains("Offline"));
        let count = state.lock().unwrap().calls.len();
        app.refresh(client);
        assert_eq!(state.lock().unwrap().calls.len(), count);
        press(app, client, &[Enter]);
        assert!(screen(app, 160, 36).contains("Chat demo"));
        press(app, client, &[Char('d')]);
        assert!(screen(app, 160, 36).contains("Approval"));
        assert!(matches!(app.key(Char('q').into(), client), Exit::Quit));
        assert!(state.lock().unwrap().writes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn inbox_drilldown_review_verification_and_session_return() {
    session(|client, app, state| {
        assert_eq!(app.waiting(), 1);
        press(app, client, &[Char('2'), Enter]);
        assert!(screen(app, 120, 27).contains("First task"));
        press(app, client, &[Right]);
        let text = screen(app, 120, 27);
        assert!(
            text.contains("cargo test") && text.contains("all green") && !text.contains('\x1b')
        );
        press(app, client, &[Right]);
        assert!(screen(app, 120, 27).contains("← after  draft"));
        press(app, client, &[Char('v')]);
        assert!(screen(app, 120, 27).contains("No reviews"));
        press(app, client, &[Esc, Esc]);
        assert_eq!(app.tab, INBOX);
        press(app, client, &[Char('a'), Esc]);
        assert!(state.lock().unwrap().writes.is_empty());
        press(app, client, &[Char('a'), Enter]);
        assert_eq!(app.waiting(), 0);
        press(app, client, &[Char('3')]);
        assert!(screen(app, 100, 20).contains("150 tokens"));
        press(app, client, &[Char('4')]);
        assert!(
            matches!(app.key(Enter.into(),client),Exit::Session(session) if session.id=="session-1")
        );
        assert!(matches!(app.key(Esc.into(), client), Exit::Chat));
    })
    .await;
}

#[tokio::test]
async fn git_uses_selected_workspace_and_confirms_a_guarded_stage() {
    session(|client, app, state| {
        press(app, client, &[Char('5'), Char('/')]);
        app.paste("guide");
        press(app, client, &[Enter, Char('s'), Esc]);
        assert!(state.lock().unwrap().writes.is_empty());
        press(app, client, &[Char('s'), Enter]);
        let fixture = state.lock().unwrap();
        assert!(
            fixture
                .calls
                .iter()
                .any(|call| call.contains("workspace=%2Fproject"))
        );
        let (_, body) = &fixture.writes[0];
        assert_eq!(body["paths"], json!(["guide.md"]));
        assert_eq!(body["expected_head"], "HEAD-1");
        assert_eq!(body["expected_index_hash"], "index-1");
    })
    .await;
}

#[tokio::test]
async fn direct_run_controls_confirm_before_sending() {
    session(|client, app, state| {
        state.lock().unwrap().run.status = RunStatus::Running;
        app.open_run(client, "run-1");
        press(app, client, &[Char('p'), Esc, Char('c'), Esc]);
        assert!(state.lock().unwrap().writes.is_empty());
        press(
            app,
            client,
            &[Char('p'), Enter, Char('u'), Enter, Char('c'), Enter],
        );
        assert_eq!(state.lock().unwrap().writes.len(), 3);
        assert_eq!(
            app.detail.as_ref().unwrap().run.status,
            RunStatus::Cancelled
        );
        app.review(client, "run-1");
        assert!(screen(app, 100, 20).contains("No reviews"));
    })
    .await;
}

#[tokio::test]
async fn resuming_interrupted_work_previews_the_new_generation_without_approving() {
    session(|client, app, state| {
        {
            let mut fixture = state.lock().unwrap();
            fixture.run.status = RunStatus::Paused;
            fixture.run.tasks[0].status = yylva_core::TaskStatus::Running;
        }
        app.open_run(client, "run-1");
        press(app, client, &[Char('u'), Enter]);
        assert!(app.detail.as_ref().unwrap().page == Page::Plan);
        assert!(screen(app, 100, 25).contains("generation 3"));
        assert_eq!(state.lock().unwrap().writes.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn inbox_actions_recheck_the_exact_item_and_require_confirmation() {
    session(|client, app, state| {
        press(app, client, &[Char('2'), Char('x')]);
        state.lock().unwrap().item["body"] = json!("new scope");
        assert!(matches!(app.key(Enter.into(), client), Exit::Stay));
        assert!(app.message.contains("changed"));
        assert!(state.lock().unwrap().writes.is_empty());
        press(app, client, &[Char('s'), Enter]);
        assert!(screen(app, 100, 25).contains("Snoozed"));
        assert_eq!(app.waiting(), 0);
        press(app, client, &[Char('x'), Enter]);
        assert!(screen(app, 100, 25).contains("inbox is clear"));
        assert_eq!(state.lock().unwrap().writes.len(), 2);
    })
    .await;
}
