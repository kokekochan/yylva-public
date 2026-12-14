use super::*;
use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri},
};
use ratatui::{Terminal, backend::TestBackend};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

fn sample() -> Review {
    Review {
        id: "rev".into(),
        run_id: "run".into(),
        tree_hash: "tree".into(),
        status: Status::Open,
        title: "Update docs".into(),
        summary: String::new(),
        comments: vec![],
        created_at: 1,
        updated_at: 1,
    }
}

#[test]
fn only_approved_reviews_offer_exact_tree_apply() {
    let mut review = sample();
    for status in [
        Status::Open,
        Status::ChangesRequested,
        Status::Applied,
        Status::Declined,
        Status::Superseded,
    ] {
        review.status = status;
        assert!(Decision::Apply.request(&review).is_err());
    }
    review.status = Status::Approved;
    assert_eq!(
        Decision::Apply.request(&review).unwrap(),
        ("/v1/reviews/rev/apply".into(), json!({"tree_hash":"tree"}))
    );
}

use KeyCode::*;

struct Daemon {
    review: Review,
    diff: Value,
    posts: Vec<(String, Value)>,
    fail_next: bool,
    empty: bool,
}

impl Daemon {
    fn new() -> Self {
        Self {
            review: sample(),
            diff: json!({"tree_hash":"tree","files":[{
                "path":"docs/guide.md","status":"M","additions":1,"deletions":1,
                "patch":"-before\n+after", "rows":[
                    {"kind":"hunk","text":"@@ -10 +12 @@"},
                    {"kind":"deletion","old_line":10,"text":"before"},
                    {"kind":"addition","new_line":12,"text":"after"}
                ]
            },{
                "path":"src/main.ts","status":"A","additions":1,"deletions":0,
                "rows":[{"kind":"addition","new_line":1,"text":"let ready = true;"}]
            }]}),
            posts: vec![],
            empty: false,
            fail_next: false,
        }
    }

    fn reply(&mut self, method: Method, path: &str, data: &[u8]) -> (StatusCode, Json<Value>) {
        const HISTORY: &str = "/v1/runs/run/reviews";
        if method == Method::GET {
            let value = match path {
                HISTORY if self.empty => json!({"reviews":[]}),
                HISTORY => json!({"reviews":[self.review]}),
                "/v1/reviews/rev" => json!(self.review),
                "/v1/reviews/rev/diff" => self.diff.clone(),
                _ => panic!("unexpected GET {path}"),
            };
            return (StatusCode::OK, Json(value));
        }
        assert_eq!(method, Method::POST);
        let mut body: Value = serde_json::from_slice(data).unwrap();
        uuid::Uuid::parse_str(body["request_id"].as_str().unwrap()).unwrap();
        self.posts.push((path.into(), body.clone()));
        if std::mem::take(&mut self.fail_next) {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error":"offline"})),
            );
        }
        let value = match path {
            HISTORY => {
                self.empty = false;
                json!(self.review)
            }
            "/v1/reviews/rev/status" => {
                self.review.status = serde_json::from_value(body["status"].clone()).unwrap();
                json!(self.review)
            }
            "/v1/reviews/rev/comments" => {
                body["id"] = json!("comment");
                body["review_id"] = json!("rev");
                body["created_at"] = json!(2);
                body["status"] = json!("open");
                let comment = serde_json::from_value(body.clone()).unwrap();
                self.review.comments.push(comment);
                body
            }
            "/v1/reviews/rev/apply" => {
                assert_eq!(body["tree_hash"], self.review.tree_hash);
                assert!(body.get("patch").is_none());
                self.review.status = Status::Applied;
                json!({"review":self.review,"tree_hash":self.review.tree_hash})
            }
            "/v1/reviews/rev/undo" => {
                self.review.status = Status::Approved;
                json!({"review":self.review,"tree_hash":self.review.tree_hash})
            }
            "/v1/reviews/rev/decline" => {
                self.review.status = Status::Declined;
                json!({"review":self.review})
            }
            _ => panic!("unexpected POST {path}"),
        };
        (StatusCode::OK, Json(value))
    }
}

async fn session(run: impl FnOnce(&Client, &mut Browser, &Mutex<Daemon>) + Send + 'static) {
    let state = Arc::new(Mutex::new(Daemon::new()));
    let shared = state.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let info = yylva_core::RuntimeInfo::new(listener.local_addr().unwrap().port());
    let auth = format!("Bearer {}", info.token);
    let router = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, data: Bytes| async move {
            assert_eq!(headers["authorization"], auth);
            shared.lock().unwrap().reply(method, uri.path(), &data)
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let client = Client::from_runtime(info, Duration::from_secs(3)).unwrap();
        let mut view = Browser::default();
        view.open(&client, "run");
        assert!(view.error.is_empty(), "{}", view.error);
        run(&client, &mut view, &state);
    })
    .await
    .unwrap();
    server.abort();
}

fn screen(view: &mut Browser, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| view.draw(frame)).unwrap();
    term.backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn press(view: &mut Browser, client: &Client, keys: &[KeyCode]) {
    for &key in keys {
        assert!(!view.key(key.into(), client));
        assert!(view.error.is_empty(), "{key:?} failed: {}", view.error);
    }
}

#[tokio::test]
async fn review_keyboard_flow_rechecks_server_before_approval() {
    session(|client, view, server| {
        assert!(screen(view, 100, 18).contains("Update docs"));
        press(view, client, &[Enter, Char('a'), Esc]);
        assert!(server.lock().unwrap().posts.is_empty());
        press(view, client, &[Char('a')]);
        server.lock().unwrap().review.status = Status::ChangesRequested;
        assert!(!view.key(Enter.into(), client));
        assert!(view.error.contains("changed"));
        assert!(view.diff.is_none());
        assert!(server.lock().unwrap().posts.is_empty());
        press(view, client, &[Enter, Char('a'), Enter]);
        assert_eq!(view.reviews[0].status, Status::Approved);

        // A replaced artifact is stale even when its tree label did not change.
        press(view, client, &[Char('A')]);
        server.lock().unwrap().diff["files"][0]["patch"] = json!("different");
        assert!(!view.key(Enter.into(), client));
        assert!(view.error.contains("changed"));
        assert_eq!(server.lock().unwrap().posts.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn create_comment_and_filter_use_the_visible_diff_and_escape_stack() {
    session(|client, view, server| {
        server.lock().unwrap().empty = true;
        press(view, client, &[Char('r')]);
        assert!(screen(view, 80, 16).contains("No reviews"));
        press(view, client, &[Char('n')]);
        let wide = screen(view, 124, 20);
        for expected in [
            "Changed files (2)",
            "docs",
            "guide.md",
            "10      - before",
            "12 + after",
        ] {
            assert!(wide.contains(expected), "missing {expected} in {wide}");
        }
        press(view, client, &[End, Char('m')]);
        assert!(screen(view, 80, 16).contains("docs/guide.md:12"));
        view.paste("q\r\nA");
        press(view, client, &[Esc, Char('m')]);
        assert!(!view.key(Enter.into(), client));
        assert!(view.error.contains("empty"));
        press(view, client, &[Char('q')]);
        view.paste("uit?\r\nNo");
        press(view, client, &[Enter, Char('c')]);
        let comments = screen(view, 80, 16);
        assert!(comments.contains("docs/guide.md:12") && comments.contains("quit?"));
        assert!(comments.contains("No"));
        assert!(comments.contains("2 files · 1 comment · tree"));
        assert_eq!(view.reviews[0].comments[0].body, "quit?\nNo");
        press(view, client, &[Esc, Char('/')]);
        view.paste("main");
        press(view, client, &[Enter]);
        assert!(screen(view, 76, 15).contains("main.ts"));
        press(view, client, &[Enter]);
        let filtered = screen(view, 76, 15);
        assert!(filtered.contains("let ready") && !filtered.contains("docs/guide.md"));
        // Filtering the file list does not narrow the decision to one file.
        press(view, client, &[Char('a')]);
        assert!(screen(view, 100, 18).contains("Approve · all 2 files?"));
        press(view, client, &[Esc, Esc, Esc]);
        assert!(view.key(Esc.into(), client));
        let state = server.lock().unwrap();
        assert_eq!(state.posts.len(), 2);
        assert_eq!(state.posts[1].1["path"], "docs/guide.md");
        assert_eq!(state.posts[1].1["line"], 12);
    })
    .await;
}

#[tokio::test]
async fn approval_apply_undo_and_decline_are_distinct_confirmed_operations() {
    session(|client, view, server| {
        press(view, client, &[Enter, Char('x'), Enter]);
        assert!(screen(view, 100, 18).contains("Changes requested"));
        press(view, client, &[Char('a'), Enter]);
        assert_eq!(view.reviews[0].status, Status::Approved);
        press(view, client, &[Char('A')]);
        let prompt = screen(view, 100, 18);
        assert!(prompt.contains("Apply to workspace") && prompt.contains("all 2 files"));
        view.paste("\n");
        press(view, client, &[Esc]);
        assert_eq!(server.lock().unwrap().posts.len(), 2);
        press(view, client, &[Char('A'), Enter]);
        assert_eq!(view.reviews[0].status, Status::Applied);
        press(view, client, &[Char('u')]);
        assert!(screen(view, 100, 18).contains("Undo in workspace"));
        press(view, client, &[Esc, Char('m')]);
        assert!(matches!(view.overlay, Overlay::None));
        assert_eq!(server.lock().unwrap().posts.len(), 3);
        press(view, client, &[Char('u'), Enter, Char('d'), Enter]);
        assert_eq!(view.reviews[0].status, Status::Declined);
        let state = server.lock().unwrap();
        assert_eq!(state.posts.len(), 5);
        let ids: HashSet<_> = state
            .posts
            .iter()
            .map(|(_, b)| b["request_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), state.posts.len());
    })
    .await;
}

#[tokio::test]
async fn retry_only_reuses_an_id_for_the_same_request() {
    session(|client, view, server| {
        press(view, client, &[Enter, Char('m'), Char('a')]);
        server.lock().unwrap().fail_next = true;
        assert!(!view.key(Enter.into(), client));
        assert!(view.error.contains("offline"));
        press(view, client, &[Char('b'), Enter]);
        let (first, second) = {
            let state = server.lock().unwrap();
            (state.posts[0].1.clone(), state.posts[1].1.clone())
        };
        assert_ne!(first["request_id"], second["request_id"]);
        assert_eq!(second["body"], "ab");
        press(view, client, &[Char('a'), Enter, Char('A')]);
        server.lock().unwrap().fail_next = true;
        assert!(!view.key(Enter.into(), client));
        assert!(view.error.contains("offline"));
        press(view, client, &[Char('A'), Enter]);
        let state = server.lock().unwrap();
        assert_eq!(state.posts[3], state.posts[4]);
        assert_eq!(view.reviews[0].status, Status::Applied);
    })
    .await;
}

#[tokio::test]
async fn mismatched_history_and_artifacts_cannot_be_approved() {
    session(|client, view, server| {
        server.lock().unwrap().diff["tree_hash"] = json!("wrong");
        assert!(!view.key(Enter.into(), client));
        assert!(view.diff.is_none());
        server.lock().unwrap().review.run_id = "other".into();
        view.open(client, "run");
        assert!(view.error.contains("history"));
        assert!(view.reviews.is_empty());
        view.open(client, "..");
        assert!(view.error.contains("Invalid"));
        assert!(server.lock().unwrap().posts.is_empty());
    })
    .await;
}

#[tokio::test]
async fn metadata_only_diffs_and_tiny_panes_stay_readable_and_safe() {
    session(|client, view, server| {
        {
            let mut state = server.lock().unwrap();
            state.review.title = "hello\u{1b}[2J\u{202e}world".into();
            state.diff["files"][0] = json!({
                "path":"bin/tool", "status":"M", "additions":0, "deletions":0,
                "patch":"old mode 100644\nnew mode 100755\n"
            });
        }
        press(view, client, &[Char('r'), Enter]);
        let rendered = screen(view, 100, 18);
        assert!(rendered.contains("new mode 100755"));
        assert!(!rendered.contains(['\u{1b}', '\u{202e}']));
        for keys in [
            vec![],
            vec![Tab],
            vec![Enter, Char('m')],
            vec![Esc, Char('a')],
            vec![Esc, Char('c')],
            vec![Esc, Esc],
        ] {
            press(view, client, &keys);
            for (w, h) in [(1, 1), (12, 4), (30, 8), (80, 16), (90, 8)] {
                screen(view, w, h);
            }
        }
        assert!(server.lock().unwrap().posts.is_empty());
    })
    .await;
}

#[tokio::test]
async fn stale_comment_anchor_keeps_the_draft_and_sends_nothing() {
    session(|client, view, server| {
        press(view, client, &[Enter, Down, Char('m')]);
        view.paste("keep this");
        server.lock().unwrap().diff["files"][0]["rows"][1]["old_line"] = json!(35);
        assert!(!view.key(Enter.into(), client));
        assert!(view.error.contains("changed"));
        assert!(screen(view, 100, 18).contains("keep this"));
        assert!(server.lock().unwrap().posts.is_empty());
    })
    .await;
}
