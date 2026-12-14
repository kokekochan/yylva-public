use super::*;
use crate::screen;
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;

fn enter(chat: &mut Chat, line: &str) -> Next {
    chat.editor.replace(line);
    chat.key(KeyCode::Enter.into())
}

fn project() -> Chat {
    let mut chat = Chat::configured(None, Route::default);
    chat.target = Target::project(std::path::Path::new("/fixture/project"), Route::Ordinary);
    chat
}

fn frame_text(chat: &Chat, width: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, 31)).unwrap();
    terminal
        .draw(|frame| chat.draw(frame, Duration::ZERO))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .map(|line| {
            line.iter()
                .map(|c| c.symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn greeting_and_planning_questions_are_optional_local_hints() {
    let mut chat = project();
    chat.load_route = || panic!("rendering or editing must not read the saved profile");
    chat.target.home = true;
    let home = frame_text(&chat, 100);
    assert!(home.contains("What repo are we working in today?"));
    assert!(home.contains("/workspace PATH") && home.contains("/setup"));
    assert!(home.contains("█") && home.contains("Ask Yylva"));
    assert!(frame_text(&chat, 24).contains("Which repo?"));
    chat.target.home = false;
    let project = frame_text(&chat, 92);
    assert!(project.contains("What should change in project?"));
    assert!(project.contains("/plan GOAL") && !project.contains("What repo"));
    for command in ["/goal", "/swarm", "/boost", "/plan"] {
        assert!(matches!(enter(&mut chat, command), Next::Stay));
        assert_eq!(chat.editor.text(), format!("{command} "));
        let guide = frame_text(&chat, 98);
        assert!(guide.contains("What should stay as it is?"));
        assert!(guide.contains("Who owns each part? How will we check the result?"));
        assert!(chat.messages.is_empty() && chat.pending.is_none() && chat.history.is_empty());
        chat.key(KeyCode::Esc.into());
        assert!(chat.editor.empty());
    }
    chat.target.id = Some("old".into());
    assert!(!frame_text(&chat, 92).contains("What should change"));
    chat.target.home = true;
    assert!(!frame_text(&chat, 92).contains("What repo"));
}

fn gateway() -> Route {
    use yylva_core::chat_profile::{ChatKind, ChatProfile};
    Route::Saved(Arc::new(ChatProfile {
        kind: ChatKind::Hermes,
        service_id: String::new(),
        provider_id: "yylva-chat-12345678901234567890123456789012".into(),
        model: "lab/v1/foo".into(),
        base_url: "http://127.0.0.1:8080/private".into(),
        display_name: "Hermes · 127.0.0.1:8080".into(),
        has_key: false,
        project: None,
        digest: None,
    }))
}

#[test]
fn new_chats_take_the_saved_route_without_exporting_it_to_runs_or_jobs() {
    let mut chat = project();
    chat.load_route = gateway;
    assert!(matches!(enter(&mut chat, "/new"), Next::Stay));
    let view = frame_text(&chat, 96);
    assert!(view.contains("Chat only") && view.contains("Hermes · 127.0.0.1:8080 · lab/v1/foo"));
    assert!(!view.contains("/private") && !view.contains("yylva-chat-"));
    assert_eq!(chat.target.images, Some(false));
    let create = chat.target.creation().unwrap();
    assert_eq!(create.agent.as_deref(), Some("plan"));
    assert_eq!(create.model, gateway().model().map(|model| json!(model)));
    let mut stale = chat.target.clone();
    stale.model = session::parse_model("elsewhere/lab/v1/foo");
    assert!(stale.creation().is_err());
    stale = chat.target.clone();
    stale.route = Route::Ordinary;
    assert!(stale.creation().is_err());
    for command in ["/background task", "/watch task", "/agent build"] {
        assert!(matches!(enter(&mut chat, command), Next::Stay));
        assert_eq!(chat.editor.text(), command);
        assert!(chat.notice.contains("Chat-only") && chat.pending.is_none());
    }
    for command in [
        "/goal task",
        "/boost task",
        "/plan task",
        "/automation run check",
    ] {
        let Next::Cli(args) = enter(&mut chat, command) else {
            panic!()
        };
        assert!(
            !args
                .iter()
                .any(|arg| arg == "--model" || arg.contains("yylva-chat-"))
        );
    }
    assert!(matches!(
        enter(&mut chat, "/setup ignored-private-text"),
        Next::Stay
    ));
    let setup = frame_text(&chat, 96);
    assert!(setup.contains("Set up chat") && setup.contains("/new"));
    assert!(!setup.contains("ignored-private-text") && !setup.contains("/private"));
    assert!(chat.history.is_empty() && chat.editor.empty() && chat.pending.is_none());
    chat.load_route = Route::default;
    enter(&mut chat, "/new");
    assert!(chat.target.model.is_none());
    chat.load_route = || Route::Unavailable;
    enter(&mut chat, "/new");
    enter(&mut chat, "keep my draft");
    assert!(chat.notice.contains("unavailable") && chat.pending.is_none());
    assert_eq!(chat.editor.text(), "keep my draft");
}

#[test]
fn a_saved_route_never_retargets_ordinary_remote_or_existing_gateway_sessions() {
    let mut chat = project();
    chat.load_route = gateway;
    let summary = |id: &str, device: &str, model: &str| {
        serde_json::from_value(json!({"id":id,"device_id":device,"title":"Chat","model":model}))
            .unwrap()
    };
    let model = gateway().model().unwrap();
    let id = format!("{}/{}", model.provider_id, model.id);
    let reserved = Choice {
        id: id.clone(),
        label: "lab/v1/foo".into(),
        detail: id.clone(),
        model: Some(model),
        images: None,
        variants: vec![],
    };
    chat.accept(
        Work::Choices(Catalog::Models, "".into()),
        Ok(Response::Choices(vec![reserved.clone()])),
    )
    .unwrap();
    let picker = frame_text(&chat, 100);
    assert!(picker.contains("Chat only · Hermes") && !picker.contains("yylva-chat-"));
    chat.key(KeyCode::Enter.into());
    assert!(chat.target.route.gateway());
    for device in ["local", "west"] {
        chat.view_session(summary("old", device, "original/foo/bar"))
            .unwrap();
        assert_eq!(chat.target.model_label(), "original/foo/bar");
        assert!(
            chat.pick(Pick::Choice(Catalog::Models, reserved.clone()))
                .is_err()
        );
        assert!(chat.view_session(summary("ordinary", device, &id)).is_err());
    }
    chat.load_route = || panic!("a remote session must never consult local chat settings");
    assert!(
        chat.view_session(summary("ses-ychat-1", "west", &id))
            .is_err()
    );
    chat.load_route = gateway;
    assert!(
        chat.view_session(summary("ses-ychat-1", "local", "other/lab/v1/foo"))
            .is_err()
    );
    chat.view_session(summary("ses-ychat-1", "local", &id))
        .unwrap();
    assert!(chat.target.plan() && chat.target.route.gateway());
    let mut ordinary = reserved;
    ordinary.model = session::parse_model("other/lab/v1/foo");
    assert!(chat.pick(Pick::Choice(Catalog::Models, ordinary)).is_err());
    chat.editor.replace("continue");
    let turn = Turn::new(&chat.target, &chat.editor).unwrap();
    assert!(turn.create.is_none() && turn.prompt.model.is_none() && turn.prompt.agent.is_none());
    assert_eq!(turn.prompt.session_id, "ses-ychat-1");
}

#[test]
fn goal_and_plan_reuse_the_cli_without_shell_interpretation() {
    let mut chat = project();
    chat.target.model = session::parse_model("local/alpha");
    let goal = "-rf *; echo $(hello)";
    for alias in ["goal", "swarm", "orchestrate"] {
        let Next::Cli(argv) = enter(&mut chat, &format!("/{alias} {goal}")) else {
            panic!()
        };
        assert_eq!(
            argv,
            [
                "run",
                "start",
                "--workspace",
                "/fixture/project",
                "--interactive",
                "--model",
                "local/alpha",
                "--",
                goal
            ]
        );
    }
    let Next::Cli(argv) = enter(&mut chat, "/plan Describe this code") else {
        panic!()
    };
    assert_eq!(
        argv,
        [
            "run",
            "plan",
            "--workspace",
            "/fixture/project",
            "--",
            "Describe this code"
        ]
    );
    assert!(matches!(enter(&mut chat, "/inbox"), Next::Dashboard(1)));
    assert!(matches!(enter(&mut chat, "/runs"), Next::Dashboard(0)));
    assert!(matches!(enter(&mut chat, "/chat"), Next::Stay));
    assert_eq!(chat.notice, "");
    assert!(matches!(enter(&mut chat,"/runs r1"),Next::Run(id) if id=="r1"));
    assert!(matches!(enter(&mut chat,"/review r2"),Next::Review(id) if id=="r2"));
    assert!(matches!(enter(&mut chat, "/ratchet"), Next::Dashboard(5)));
    assert!(matches!(enter(&mut chat, "/changes"), Next::Dashboard(4)));
    assert!(matches!(
        enter(&mut chat, "/goal first\nsecond"),
        Next::Stay
    ));
    assert!(chat.notice.contains("one line"));
    for (home, device) in [(true, "local"), (false, "west")] {
        chat.target.home = home;
        chat.target.device = device.into();
        assert!(matches!(enter(&mut chat, "/boost Task"), Next::Stay));
        assert!(chat.notice.contains("local project"));
    }
}

#[test]
fn changing_destination_or_model_never_retries_the_old_draft() {
    let mut chat = project();
    chat.editor.replace("Question");
    let turn = Turn::new(&chat.target, &chat.editor).unwrap();
    assert!(turn.same_draft(Turn::new(&chat.target, &chat.editor).unwrap()));
    chat.failed = Some(Work::Prompt(Box::new(turn)));
    let choice = Choice {
        id: "p/alpha".into(),
        label: "Example".into(),
        detail: "".into(),
        images: Some(true),
        model: session::parse_model("p/alpha"),
        variants: vec!["medium".into()],
    };
    chat.pick(Pick::Choice(Catalog::Models, choice)).unwrap();
    chat.pick(Pick::Effort("medium".into())).unwrap();
    assert!(chat.pick(Pick::Effort("unsupported".into())).is_err());
    assert_eq!(chat.target.images, Some(true));
    assert_eq!(chat.target.model_label(), "p/alpha · medium");
    chat.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
    assert!(chat.notice.contains("destination changed"));
    assert!(chat.pending.is_none());
    assert_eq!(chat.editor.text(), "Question");
    chat.target.id = Some("s1".into());
    let action = Action::new(&chat.target, SessionAction::Archive { archived: true }).unwrap();
    chat.failed = Some(Work::Action(Box::new(action), None));
    chat.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
    assert!(chat.notice.contains("draft is open"));
}

#[test]
fn deletion_needs_the_same_chat_a_second_time_before_expiry() {
    let mut chat = project();
    chat.target.id = Some("first".into());
    enter(&mut chat, "/delete");
    assert!(chat.notice.contains("again within 10s"));
    chat.key(KeyCode::Esc.into());
    assert!(chat.delete.is_none());
    chat.delete = Some(("first".into(), Instant::now() - Duration::from_secs(11)));
    enter(&mut chat, "/delete");
    assert!(chat.notice.contains("again within 10s"));
    chat.target.id = Some("next".into());
    enter(&mut chat, "/delete");
    assert!(chat.notice.contains("again within 10s"));
    enter(&mut chat, "/delete");
    assert!(chat.delete.is_none());
    assert!(chat.notice.contains("offline"));
    assert_eq!(chat.target.id.as_deref(), Some("next"));
    let action = Action::new(&chat.target, SessionAction::Delete {}).unwrap();
    chat.editor.replace("");
    chat.accept(
        Work::Action(Box::new(action), None),
        Ok(Response::Action(json!({"ok":true}))),
    )
    .unwrap();
    assert!(chat.target.id.is_none());
    assert_eq!(chat.workspace(), "/fixture/project");
}

#[test]
fn fork_stays_with_the_device_and_drops_stale_fetches() {
    let mut chat = project();
    chat.target.id = Some("parent".into());
    chat.target.device = "west".into();
    chat.fetch = Some(mpsc::channel().1);
    chat.info = Some("old".into());
    let action = Action::new(&chat.target, SessionAction::Fork {}).unwrap();
    chat.accept(
        Work::Action(Box::new(action), None),
        Ok(Response::Action(json!({"id":"child"}))),
    )
    .unwrap();
    assert!(chat.fetch.is_none() && chat.info.is_none());
    assert_eq!(chat.target.device, "west");
    assert_eq!(chat.target.id.as_deref(), Some("child"));
    assert!(chat.target.creation().is_err());
}

#[test]
fn reduced_motion_stops_the_trees_and_a_transcript_replaces_the_forest() {
    let mut chat = project();
    let mut terminal = Terminal::new(TestBackend::new(104, 32)).unwrap();
    let mut render = |chat: &Chat, tick| {
        terminal
            .draw(|frame| {
                chat.draw(frame, Duration::from_millis(tick));
                screen::monochrome(frame.buffer_mut());
            })
            .unwrap();
        terminal.backend().buffer().clone()
    };
    chat.animated = false;
    let still = render(&chat, 0);
    assert_eq!(still, render(&chat, 1600));
    chat.animated = true;
    assert_ne!(still, render(&chat, 1600));
    chat.last_input = Some("ᛉ █ pasted text".into());
    let sent = render(&chat, 1600);
    assert_eq!(sent[(3, 0)].symbol(), "ᛉ");
    assert_eq!(sent[(3, 0)].fg, *screen::ACCENT);
    for cell in &sent.content[104..] {
        assert!(matches!(cell.fg, Color::Rgb(r,g,b) if r == g && g == b));
    }
}

#[test]
fn prompts_picker_and_pictures_fit_tiny_to_wide_monochrome_terminals() {
    let mut chat = project();
    chat.editor.replace("λ 你好 👩‍💻\nwhat is in this picture?");
    chat.editor
        .paste(Paste::Image(clipboard::Image {
            name: "clipboard.png".into(),
            mime: "image/png".into(),
            bytes: 12,
            file: json!({"uri":"private-image-data"}),
        }))
        .unwrap();
    for menu in [false, true] {
        chat.menu = menu.then(|| Menu::commands(""));
        for (w, h) in [
            (1, 1),
            (15, 4),
            (18, 7),
            (20, 12),
            (44, 24),
            (98, 33),
            (151, 40),
        ] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            // Ratatui skips the second cell of a double-width glyph in a
            // backend diff. Inspect the complete frame, including that cell.
            let frame = terminal
                .draw(|frame| {
                    chat.draw(frame, Duration::ZERO);
                    screen::monochrome(frame.buffer_mut());
                })
                .unwrap();
            let mut text = String::new();
            let (mut marks, mut blocks) = (0, 0);
            for c in &frame.buffer.content {
                // The command picker has its own monochrome block cursor.
                if c.symbol() == "ᛉ" || !menu && matches!(c.symbol(), "█" | "▀" | "▄") {
                    assert_eq!(c.fg, *screen::ACCENT);
                    assert_eq!(c.bg, Color::Rgb(0, 0, 0));
                    if c.symbol() == "ᛉ" {
                        marks += 1;
                    } else {
                        blocks += 1;
                    }
                } else {
                    for color in [c.fg, c.bg] {
                        assert!(matches!(color, Color::Rgb(r,g,b) if r==g && g==b));
                    }
                }
                text.push_str(c.symbol());
            }
            if w >= 15 {
                assert_eq!(marks, 1);
                assert!(text.contains("ᛉ yylva_"));
            }
            assert!(!text.contains("private-image-data"));
            if w >= 44 {
                assert_eq!(blocks > 0, !menu);
                assert!(text.contains(if menu { "Commands" } else { "clipboard.png" }));
            }
        }
    }
    chat.menu = None;
    chat.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT));
    assert!(chat.editor.images.is_empty());
    assert!(chat.editor.text().ends_with("picture?"));
}

#[test]
fn transport_failures_never_print_request_bodies() {
    for body in [
        "text",
        "{\"error\":\"private\"}",
        "data:image/png;base64,SECRET",
    ] {
        assert_eq!(
            safe_error(&format!(
                "daemon returned HTTP 503 Service Unavailable: {body}"
            )),
            "Daemon returned HTTP 503."
        );
    }
    assert!(!safe_error("Bearer private").contains("private"));
}
#[test]
fn background_prompts_always_create_a_new_session_and_leave_the_current_chat_open() {
    let mut chat = project();
    chat.target.id = Some("current".into());
    chat.target.home = true;
    chat.target.agent = Some("build".into());
    for name in ["Background", "Watch"] {
        let mut turn = Turn::background(&chat.target, "Audit changes", name).unwrap();
        let create = turn.create.take().unwrap();
        assert_eq!(create.title, format!("{name}: Audit changes"));
        assert_eq!(create.agent.as_deref(), Some("plan"));
        assert!(turn.prompt.session_id.is_empty());
        turn.prompt.session_id = "job".into();
        chat.accept(
            Work::Prompt(Box::new(turn)),
            Ok(Response::Sent("job".into())),
        )
        .unwrap();
        assert!(chat.notice.contains("/jobs"));
        assert_eq!(chat.target.id.as_deref(), Some("current"));
        assert!(chat.last_input.is_none());
    }
    chat.target.device = "another".into();
    assert!(Turn::background(&chat.target, "Audit changes", "Watch").is_err());
}

#[test]
fn sessions_and_jobs_are_filtered_to_the_selected_device() {
    let mut chat = project();
    let row = |id: &str, device: &str, title: &str| {
        serde_json::from_value(json!({"id":id,"device_id":device,"title":title})).unwrap()
    };
    for (work, expected) in [
        (Work::Jobs(String::new()), "job"),
        (Work::Sessions(String::new()), "chat"),
    ] {
        chat.accept(
            work,
            Ok(Response::Sessions(vec![
                row("remote", "west", "Watch: logs"),
                row("chat", "local", "Project"),
                row("job", "local", "Background: notes"),
            ])),
        )
        .unwrap();
        let mut menu = chat.menu.take().unwrap();
        let Some(Pick::Session(session)) = menu.key(KeyCode::Enter.into()) else {
            panic!()
        };
        assert_eq!(session.id, expected);
    }
    let mut commands = Menu::commands("swarm");
    assert!(matches!(commands.key(KeyCode::Enter.into()),Some(Pick::Command(c)) if c=="/goal"));
}
