//! The interactive prompt and its local display state. Durable session state,
//! command permissions and run execution stay in the daemon.
mod commands;
mod draw;
mod editor;
mod export;
mod input;
mod inspect;
mod menu;
mod route;
mod session;
#[cfg(test)]
mod tests;

use crate::clipboard::{self, Paste};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use editor::Editor;
use menu::{Menu, Pick};
use ratatui::style::Color;
use route::Route;
use serde_json::Value;
use session::{Action, Target, Turn};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use yylva_client::{
    Client,
    catalog::{Catalog, Choice},
    ratchet::terminal_text,
};
use yylva_core::{SessionAction, SessionMessage, SessionSummary};

pub(crate) enum Next {
    Stay,
    Quit,
    Dashboard(usize),
    Run(String),
    Review(String),
    Cli(Vec<String>),
    Reconnect,
}

fn tone(v: u8) -> Color {
    Color::Rgb(v, v, v)
}

#[derive(Clone)]
enum Work {
    Prompt(Box<Turn>),
    Action(Box<Action>, Option<Box<Choice>>),
    Sessions(String),
    Jobs(String),
    Choices(Catalog, String),
    Inspect(inspect::View),
    Clipboard(bool),
    Image(PathBuf),
}

enum Response {
    Sent(String),
    Blocked(&'static str),
    Action(Value),
    Sessions(Vec<SessionSummary>),
    Choices(Vec<Choice>),
    Info(String),
    Paste(Paste),
}

fn spawn<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Receiver<Result<T, String>> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

fn poll<T>(rx: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err("Background request stopped.".into())),
    }
}

struct Pending {
    work: Work,
    rx: Receiver<Result<Response, String>>,
    typed: String,
    overflow: bool,
}

impl Pending {
    // Preserve input order even when wl-paste takes a moment. Never
    // reinterpret the buffered text as keys or defer an Enter submission.
    fn type_ahead(&mut self, text: &str) -> bool {
        if !matches!(self.work, Work::Clipboard(_) | Work::Image(_)) {
            return false;
        }
        if self.typed.len() + text.len() > editor::TEXT_LIMIT {
            self.overflow = true;
        } else if !self.overflow {
            self.typed.push_str(text);
        }
        true
    }
}

pub(crate) struct Chat {
    pub client: Option<Arc<Client>>,
    pub notice: String,
    pub waiting: usize,
    load_route: fn() -> Route,
    target: Target,
    editor: Editor,
    menu: Option<Menu>,
    info: Option<String>,
    messages: Vec<SessionMessage>,
    pending: Option<Pending>,
    failed: Option<Work>,
    delete: Option<(String, Instant)>,
    fetch: Option<Receiver<Result<Vec<SessionMessage>, String>>>,
    next_poll: Option<Instant>,
    history: Vec<String>,
    scroll: u16,
    last_input: Option<String>,
    hidden: bool,
    pub animated: bool,
}

impl Chat {
    pub fn new(client: Option<Arc<Client>>) -> Self {
        Self::configured(client, Route::load)
    }

    fn configured(client: Option<Arc<Client>>, load_route: fn() -> Route) -> Self {
        Self {
            client,
            notice: String::new(),
            waiting: 0,
            load_route,
            target: Target::initial(load_route()),
            editor: Editor::default(),
            menu: None,
            info: None,
            messages: vec![],
            pending: None,
            failed: None,
            delete: None,
            fetch: None,
            next_poll: None,
            history: vec![],
            scroll: 0,
            last_input: None,
            hidden: false,
            animated: std::env::var_os("YYLVA_REDUCED_MOTION").is_none(),
        }
    }

    pub fn workspace(&self) -> &str {
        &self.target.workspace
    }
    pub fn is_local(&self) -> bool {
        self.target.device == "local"
    }
    pub fn is_pending(&self) -> bool {
        self.pending.is_some() || self.fetch.is_some()
    }
    pub fn forest_visible(&self) -> bool {
        self.menu.is_none()
            && self.info.is_none()
            && self.messages.is_empty()
            && self.last_input.is_none()
    }
    pub fn view_session(&mut self, session: SessionSummary) -> Result<(), String> {
        self.switch(Target::resume(session, self.load_route)?)?;
        self.refresh();
        Ok(())
    }

    fn switch(&mut self, target: Target) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("Wait for the pending request.".into());
        }
        if !self.editor.empty() {
            return Err("Finish the draft or clear it with Ctrl+U before switching.".into());
        }
        self.delete = None;
        self.target = target;
        self.fetch = None;
        self.next_poll = None;
        self.failed = None;
        self.last_input = None;
        self.messages.clear();
        self.info = None;
        self.menu = None;
        self.scroll = 0;
        self.hidden = false;
        self.notice.clear();
        Ok(())
    }

    pub fn refresh(&mut self) {
        self.hidden = false;
        self.next_poll = Some(Instant::now());
    }

    fn start(&mut self, work: Work) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("Wait for the pending request.".into());
        }
        let client = self.client.clone();
        if client.is_none() && !matches!(work, Work::Clipboard(_) | Work::Image(_)) {
            return Err("Daemon offline. Use /connect to retry.".into());
        }
        let device = self.target.device.clone();
        let directory = self.target.workspace.clone();
        let request = work.clone();
        let load_route = self.load_route;
        self.notice.clear();
        self.menu = None;
        self.info = None;
        let rx = spawn(move || {
            let client = || client.as_deref().ok_or("Daemon offline.");
            match request {
                Work::Prompt(turn) => {
                    let client = client()?;
                    if let Err(message) = turn.route.check(
                        client,
                        turn.create.is_some(),
                        !turn.prompt.files.is_empty(),
                        load_route,
                    ) {
                        return Ok(Response::Blocked(message));
                    }
                    turn.send_step(client).map(Response::Sent)
                }
                Work::Action(action, _) => action.send(client()?).map(Response::Action),
                Work::Sessions(_) | Work::Jobs(_) => client()?
                    .sessions(100, Some(&device))
                    .map(|list| Response::Sessions(list.sessions)),
                Work::Choices(kind, _) => client()?
                    .choices(kind, &directory, &device)
                    .map(Response::Choices),
                Work::Inspect(view) => view.load(client()?, directory, &device).map(Response::Info),
                Work::Clipboard(image_only) => clipboard::paste(image_only).map(Response::Paste),
                Work::Image(path) => {
                    clipboard::from_path(&path).map(|image| Response::Paste(Paste::Image(image)))
                }
            }
        });
        self.pending = Some(Pending {
            work,
            rx,
            typed: String::new(),
            overflow: false,
        });
        Ok(())
    }

    fn accept(&mut self, work: Work, result: Result<Response, String>) -> Result<(), String> {
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                if matches!(work, Work::Prompt(_))
                    || matches!(&work, Work::Action(a,_) if !a.kind.is_read())
                {
                    self.failed = Some(work);
                    return Err(format!(
                        "Unconfirmed · Ctrl+R to retry safely · {}",
                        safe_error(&error)
                    ));
                }
                return Err(safe_error(&error));
            }
        };
        match (work, response) {
            (Work::Prompt(_), Response::Blocked(message)) => {
                // Preflight failed before the write. Keep the draft and any
                // genuinely unconfirmed request available for a safe retry.
                self.notice = message.into();
            }
            (Work::Prompt(mut turn), Response::Sent(id)) => {
                if turn.create.take().is_some() {
                    if !turn.background {
                        self.target.id = Some(id.clone());
                    }
                    turn.prompt.session_id = id;
                    return self.start(Work::Prompt(turn));
                }
                if turn.background {
                    self.failed = None;
                    self.notice = "Queued separately · /jobs to resume".into();
                    return Ok(());
                }
                self.target.id = Some(id);
                let prompt = turn.prompt;
                if prompt.files.is_empty() && !prompt.text.trim_start().starts_with('/') {
                    if self.history.len() >= 40 {
                        self.history.remove(0);
                    }
                    self.history.push(prompt.text.clone());
                }
                self.failed = None;
                self.editor = Editor::default();
                self.last_input = Some(if prompt.files.is_empty() {
                    prompt.text
                } else {
                    format!("{}   [{} image(s)]", prompt.text, prompt.files.len())
                });
                self.scroll = 0;
                self.notice = "Queued".into();
                self.refresh();
            }
            (Work::Action(action, choice), Response::Action(data)) => {
                if !action.kind.is_read() {
                    self.failed = None;
                }
                self.notice = "Confirmed".into();
                match action.kind {
                    SessionAction::Model { model } => {
                        self.target.route = Route::Ordinary;
                        self.target.model = Some(model);
                        self.set_modalities(choice.as_deref());
                    }
                    SessionAction::Agent { agent } => self.target.agent = Some(agent),
                    SessionAction::Rename { title } => self.target.title = title,
                    SessionAction::Fork {} | SessionAction::Delete {} => {
                        let mut target = self.target.clone();
                        if matches!(action.kind, SessionAction::Fork {}) {
                            let child = data["id"]
                                .as_str()
                                .filter(|id| yylva_core::valid_resource_id(id))
                                .ok_or("Missing forked chat ID.")?;
                            target.id = Some(child.into());
                            target.title = format!("Fork · {}", target.title);
                            self.switch(target)?;
                            self.notice = "Opened fork".into();
                        } else {
                            if self.is_local() {
                                self.new_local(target.workspace)?;
                            } else {
                                target.id = None;
                                target.title.clear();
                                self.switch(target)?;
                            }
                            self.notice = "Chat deleted".into();
                        }
                    }
                    SessionAction::Export {} => {
                        let bytes = serde_json::to_vec_pretty(&data)
                            .map_err(|_| "Cannot encode session.")?;
                        self.notice = export::save(&yylva_core::state_dir(), "json", &bytes)?;
                    }
                    action if action.is_read() => {
                        self.notice.clear();
                        self.scroll = 0;
                        self.info = Some(serde_json::to_string_pretty(&data).unwrap_or_default());
                    }
                    _ => {}
                }
                self.refresh();
            }
            (Work::Jobs(query), Response::Sessions(mut entries)) => {
                entries.retain(|item| {
                    item.device_id == self.target.device
                        && (item.title.starts_with("Background: ")
                            || item.title.starts_with("Watch: "))
                });
                self.menu = Some(Menu::sessions(entries, &query));
            }
            (Work::Sessions(query), Response::Sessions(entries)) => {
                let scoped = entries
                    .into_iter()
                    .filter(|s| s.device_id == self.target.device)
                    .collect();
                self.menu = Some(Menu::sessions(scoped, &query));
            }
            (Work::Choices(kind, query), Response::Choices(mut entries)) => {
                if kind == Catalog::Models {
                    let route = if self.is_local() && self.target.id.is_none() {
                        (self.load_route)()
                    } else {
                        Route::Ordinary
                    };
                    route.label_models(&mut entries);
                }
                if !query.is_empty()
                    && let Some(choice) = entries.iter().find(|c| c.id == query)
                {
                    self.pick(Pick::Choice(kind, choice.clone()))?;
                } else {
                    self.menu = Some(Menu::catalog(kind, entries, &query));
                }
            }
            (Work::Inspect(_), Response::Info(text)) => {
                self.info = Some(text);
                self.scroll = 0;
            }
            (_, Response::Paste(item)) => {
                self.notice = self.editor.paste(item)?;
            }
            _ => return Err("Unexpected response.".into()),
        }
        Ok(())
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let Some(result) = self.pending.as_ref().and_then(|p| poll(&p.rx)) {
            let Pending {
                work,
                typed,
                overflow,
                ..
            } = self.pending.take().unwrap();
            if let Err(error) = self.accept(work, result) {
                self.notice = error;
            }
            if overflow {
                self.notice = "Typing during paste exceeded 64 KiB. Check the draft.".into();
            } else if !typed.is_empty()
                && let Err(error) = self.editor.paste(Paste::Text(typed))
            {
                self.notice = error;
            }
            changed = true;
        }
        if let Some(result) = self.fetch.as_ref().and_then(poll) {
            self.fetch = None;
            match result {
                Ok(messages) => {
                    if messages.iter().rev().any(|m| {
                        m.role == "user"
                            && self.last_input.as_ref().is_some_and(|s| {
                                s == &m.text
                                    || (!m.text.is_empty()
                                        && s.starts_with(&format!("{}   [", m.text)))
                            })
                    }) {
                        self.last_input = None;
                        if self.notice == "Queued" {
                            self.notice.clear();
                        }
                    }
                    if messages != self.messages {
                        self.messages = messages;
                        changed = true;
                    }
                    self.next_poll = Some(
                        now + if self.last_input.is_some()
                            || self.messages.last().is_some_and(|m| m.role == "user")
                        {
                            Duration::from_millis(900)
                        } else {
                            Duration::from_secs(3)
                        },
                    );
                }
                Err(error) => {
                    self.notice = format!("Refresh failed · {}", safe_error(&error));
                    self.next_poll = Some(now + Duration::from_secs(8));
                    changed = true;
                }
            }
        }
        if !self.hidden
            && self.fetch.is_none()
            && self.next_poll.is_some_and(|time| now >= time)
            && let (Some(id), Some(client)) = (self.target.id.clone(), self.client.clone())
        {
            let device = self.target.device.clone();
            self.fetch = Some(spawn(move || session::transcript(&client, &id, &device)));
            self.next_poll = None;
        }
        changed
    }
}

fn safe_error(error: &str) -> String {
    // Do not echo upstream JSON, pasted content or transport bodies.
    if let Some((_, status)) = error.split_once("HTTP ") {
        let code = status
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches(':');
        return match code.parse::<u16>() {
            Ok(value @ 100..=599) => format!("Daemon returned HTTP {value}."),
            _ => "Daemon request failed.".into(),
        };
    }
    if error.contains("data:image/") || error.contains("Bearer ") || error.contains("http://") {
        return "Request failed. Check the connection and try again.".into();
    }
    terminal_text(error).chars().take(240).collect()
}
