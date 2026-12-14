//! Local dashboard. Run details, plan approval and review are separate modes.
//! Ratchet is read-only and never participates in the local refresh timer.

use crate::{git::GitView, ratchet, review::Browser};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde::Deserialize;
use yylva_client::{Client, encode_component, ratchet::terminal_text};
use yylva_core::{
    AttentionItem, AttentionStatus, ManagerRunCard, SessionListResponse, SessionSummary,
};

mod draw;
mod run;
#[cfg(test)]
mod tests;

use run::{Action, Detail, Page};

const TABS: [&str; 6] = ["Runs", "Inbox", "Usage", "Sessions", "Git", "Ratchet"];
const RUNS: usize = 0;
const INBOX: usize = 1;
const USAGE: usize = 2;
const SESSIONS: usize = 3;
const GIT: usize = 4;
const RATCHET: usize = 5;

pub(crate) enum Exit {
    Stay,
    Chat,
    Quit,
    Session(Box<SessionSummary>),
}

// Keep selection by identity across refreshes. A disappeared selection stays
// empty until an explicit navigation key, even when another row takes its place.
struct Rows<T> {
    items: Vec<T>,
    selected: Option<usize>,
    missing: bool,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self {
            items: vec![],
            selected: None,
            missing: false,
        }
    }
}

impl<T> Rows<T> {
    fn current(&self) -> Option<&T> {
        self.selected.and_then(|i| self.items.get(i))
    }

    fn replace(&mut self, items: Vec<T>, same: impl Fn(&T, &T) -> bool) {
        if let Some(old) = self.current() {
            self.selected = items.iter().position(|next| same(old, next));
            self.missing = self.selected.is_none();
        } else if !self.missing {
            self.selected = (!items.is_empty()).then_some(0);
        }
        self.items = items;
    }

    fn load(
        &mut self,
        result: Result<Vec<T>, String>,
        title: &str,
        same: impl Fn(&T, &T) -> bool,
    ) -> Result<(), String> {
        match result {
            Ok(items) => {
                self.replace(items, same);
                Ok(())
            }
            Err(_) => {
                self.replace(Vec::new(), same);
                Err(format!("{title} unavailable. Press r to retry."))
            }
        }
    }

    fn navigate(&mut self, key: KeyCode) {
        use KeyCode::*;
        let n = self.items.len();
        if n == 0 {
            return;
        }
        self.selected = Some(match key {
            Up | Char('k') => self.selected.unwrap_or(0).checked_sub(1).unwrap_or(n - 1),
            Down | Char('j') => self.selected.map_or(0, |i| (i + 1) % n),
            PageUp => self.selected.unwrap_or(0).saturating_sub(10),
            PageDown => (self.selected.unwrap_or(0) + 10).min(n - 1),
            Home => 0,
            End => n - 1,
            _ => return,
        });
        self.missing = false;
    }
}

fn scroll(offset: &mut u16, key: KeyCode) {
    use KeyCode::*;
    *offset = match key {
        Up | Char('k') => offset.saturating_sub(1),
        Down | Char('j') => offset.saturating_add(1),
        PageUp => offset.saturating_sub(10),
        PageDown => offset.saturating_add(10),
        Home => 0,
        End => u16::MAX,
        _ => *offset,
    };
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && !matches!(id, "." | "..") && id == terminal_text(id)
}

#[derive(Deserialize)]
struct Inbox {
    items: Vec<AttentionItem>,
}

fn inbox(client: &Client) -> Result<Vec<AttentionItem>, String> {
    let mut inbox: Inbox =
        serde_json::from_value(client.manager_inbox()?).map_err(|_| "Invalid inbox response")?;
    inbox
        .items
        .retain(|item| item.status != AttentionStatus::Resolved);
    inbox
        .items
        .sort_by_key(|item| item.status != AttentionStatus::Open);
    Ok(inbox.items)
}

#[derive(Clone, Copy)]
enum Prompt {
    Run(Action),
    Inbox(&'static str),
    Stage,
}

#[derive(Default)]
pub(crate) struct Dashboard {
    tab: usize,
    workspace: String,
    runs: Rows<ManagerRunCard>,
    attention: Rows<AttentionItem>,
    waiting: usize,
    sessions: Rows<SessionSummary>,
    usage: Vec<draw::Provider>,
    usage_scroll: u16,
    git: GitView,
    ratchet: ratchet::Dashboard,
    detail: Option<Detail>,
    review: Option<Browser>,
    prompt: Option<Prompt>,
    message: String,
}

impl Dashboard {
    pub(crate) fn open(&mut self, client: &Client, tab: usize, workspace: &str) {
        if workspace != self.workspace {
            self.workspace = workspace.to_owned();
            self.git = GitView::new(self.workspace.clone());
        }
        self.switch(client, tab);
    }

    fn switch(&mut self, client: &Client, tab: usize) {
        self.tab = if tab < TABS.len() { tab } else { RUNS };
        self.detail = None;
        self.review = None;
        self.prompt = None;
        self.message.clear();
        match self.tab {
            RATCHET => self.ratchet.open(client),
            GIT => {
                self.update_count(client);
                self.git.open(client);
            }
            _ => self.refresh(client),
        }
    }

    pub(crate) fn waiting(&self) -> usize {
        self.waiting
    }

    fn update_count(&mut self, client: &Client) {
        if let Ok(snapshot) = client.manager_list() {
            self.waiting = snapshot.inbox_count;
        }
    }

    pub(crate) fn refresh(&mut self, client: &Client) {
        if self.prompt.is_some() || self.review.is_some() || self.tab == RATCHET {
            return;
        }
        if self.detail.is_some() || !matches!(self.tab, RUNS | INBOX) {
            self.update_count(client);
        }
        if let Some(detail) = &mut self.detail {
            match detail.refresh(client) {
                Err(error) => {
                    self.detail = None;
                    self.message = error;
                }
                Ok(true) => self.message = "Run changed. Reopen the plan before approval.".into(),
                Ok(false) => {}
            }
            return;
        }
        self.message = self.load(client).err().unwrap_or_default();
    }

    fn load(&mut self, client: &Client) -> Result<(), String> {
        match self.tab {
            RUNS => {
                let rows = client.manager_list().map(|mut snapshot| {
                    self.waiting = snapshot.inbox_count;
                    snapshot.active.extend(snapshot.completed);
                    snapshot.active
                });
                self.runs.load(rows, TABS[RUNS], |a, b| a.id == b.id)?;
            }
            INBOX => {
                self.attention
                    .load(inbox(client), TABS[INBOX], |a, b| a.id == b.id)?;
                self.waiting = self
                    .attention
                    .items
                    .iter()
                    .filter(|item| item.status == AttentionStatus::Open)
                    .count();
            }
            SESSIONS => {
                let response = client.get::<SessionListResponse>("/v1/sessions?limit=50");
                self.sessions
                    .load(response.map(|r| r.sessions), TABS[SESSIONS], |a, b| {
                        a.id == b.id && a.device_id == b.device_id
                    })?;
            }
            USAGE => {
                self.usage.clear();
                self.usage = client
                    .get::<draw::Usage>("/v1/usage")
                    .map_err(|_| "Usage unavailable. Press r to retry.")?
                    .aggregate
                    .providers;
            }
            GIT => self.git.refresh(client),
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn open_run(&mut self, client: &Client, id: &str) {
        self.message.clear();
        self.review = None;
        self.prompt = None;
        self.detail = None;
        if let Err(error) = self.inspect(client, id, RUNS) {
            self.tab = RUNS;
            self.message = error;
        } else {
            self.update_count(client);
        }
    }

    fn inspect(&mut self, client: &Client, id: &str, back: usize) -> Result<(), String> {
        self.detail = Some(Detail::open(client, id, back)?);
        self.tab = RUNS;
        Ok(())
    }

    pub(crate) fn review(&mut self, client: &Client, id: &str) {
        self.prompt = None;
        self.review = None;
        self.message.clear();
        self.tab = RUNS;
        if self
            .detail
            .as_ref()
            .is_some_and(|detail| detail.run.id != id)
        {
            self.detail = None;
        }
        let mut browser = Browser::default();
        browser.open(client, id);
        self.review = Some(browser);
    }

    pub(crate) fn paste(&mut self, text: &str) {
        if let Some(review) = &mut self.review {
            review.paste(text);
        } else if self.tab == GIT && self.prompt.is_none() {
            self.git.paste(text);
        }
    }

    pub(crate) fn key(&mut self, key: KeyEvent, client: &Client) -> Exit {
        if key.kind != KeyEventKind::Press {
            return Exit::Stay;
        }
        self.message.clear();
        match self.handle(key, client) {
            Ok(exit) => exit,
            Err(error) => {
                self.message = terminal_text(&error);
                Exit::Stay
            }
        }
    }

    fn handle(&mut self, key: KeyEvent, client: &Client) -> Result<Exit, String> {
        use KeyCode::*;
        if let Some(browser) = &mut self.review {
            if browser.key(key, client) {
                self.review = None;
                self.refresh(client);
            }
            return Ok(Exit::Stay);
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Ok(Exit::Stay);
        }
        if let Some(prompt) = self.prompt.take() {
            if key.code == Char('q') {
                return Ok(Exit::Quit);
            }
            if key.code == Enter {
                self.confirm(prompt, client)?;
            }
            return Ok(Exit::Stay);
        }
        if self.tab == GIT && self.git.browse_key(key) {
            return Ok(Exit::Stay);
        }
        match key.code {
            Char('q') => return Ok(Exit::Quit),
            Char(n @ '1'..='6') => self.switch(client, n as usize - '1' as usize),
            _ if self.tab == RATCHET => {
                if self.ratchet.key(key.code, client) {
                    if key.code == Esc {
                        return Ok(Exit::Chat);
                    }
                    self.switch(client, RUNS);
                }
            }
            Esc => {
                let Some(detail) = self.detail.take() else {
                    return Ok(Exit::Chat);
                };
                self.switch(client, detail.back);
            }
            Char('r') => self.refresh(client),
            _ if self.detail.is_some() => self.run_key(key.code, client)?,
            Tab => self.switch(client, (self.tab + 1) % TABS.len()),
            BackTab => self.switch(client, (self.tab + TABS.len() - 1) % TABS.len()),
            code => match self.tab {
                RUNS if matches!(code, Enter | Char('a' | 'v' | 'p' | 'u' | 'c')) => {
                    let id = self
                        .runs
                        .current()
                        .ok_or("Select a run with ↑ or ↓")?
                        .id
                        .clone();
                    if code == Char('v') {
                        self.review(client, &id);
                    } else {
                        self.inspect(client, &id, RUNS)?;
                        if matches!(code, Char('p' | 'u' | 'c')) {
                            self.run_key(code, client)?;
                        }
                    }
                }
                RUNS => self.runs.navigate(code),
                INBOX => self.inbox_key(code, client)?,
                USAGE => scroll(&mut self.usage_scroll, code),
                SESSIONS if code == Enter => {
                    let session = self
                        .sessions
                        .current()
                        .ok_or("Select a session with ↑ or ↓")?;
                    if !valid_id(&session.id) {
                        return Err("Invalid session ID".into());
                    }
                    return Ok(Exit::Session(Box::new(session.clone())));
                }
                SESSIONS => self.sessions.navigate(code),
                GIT if code == Char('m') => self.git.toggle_mode(client),
                GIT if code == Char('s') => {
                    self.git.comment_target().ok_or("Select a file to stage")?;
                    self.prompt = Some(Prompt::Stage);
                }
                _ => {}
            },
        }
        Ok(Exit::Stay)
    }

    fn inbox_key(&mut self, code: KeyCode, client: &Client) -> Result<(), String> {
        use KeyCode::*;
        match code {
            Enter => {
                let id = self
                    .attention
                    .current()
                    .map(|i| i.run_id.clone())
                    .filter(|id| valid_id(id))
                    .ok_or("No linked run selected")?;
                self.inspect(client, &id, INBOX)?;
            }
            Char('a' | 's' | 'x') => {
                self.attention.current().ok_or("Select an inbox item")?;
                self.prompt = Some(Prompt::Inbox(match code {
                    Char('a') => "ack",
                    Char('s') => "snooze",
                    _ => "resolve",
                }));
            }
            _ => self.attention.navigate(code),
        }
        Ok(())
    }

    fn run_key(&mut self, code: KeyCode, client: &Client) -> Result<(), String> {
        use KeyCode::*;
        let detail = self.detail.as_mut().ok_or("Select a run")?;
        match code {
            Char('v') => {
                let id = detail.run.id.clone();
                self.review(client, &id);
            }
            Char('a') if detail.page != Page::Plan => detail.show(Page::Plan, client),
            Char('a' | 'p' | 'u' | 'c') => {
                let action = match code {
                    Char('a') => Action::Approve,
                    Char('p') => Action::Pause,
                    Char('u') => Action::Resume,
                    _ => Action::Cancel,
                };
                detail.available(action)?;
                self.prompt = Some(Prompt::Run(action));
            }
            Right | Tab => detail.show(detail.page.next(), client),
            Left | BackTab => detail.show(detail.page.next().next(), client),
            _ => scroll(&mut detail.scroll, code),
        }
        Ok(())
    }

    // The timer and navigation are suspended for this prompt. Recheck the
    // target itself too, because another client may have updated the daemon.
    fn confirm(&mut self, prompt: Prompt, client: &Client) -> Result<(), String> {
        match prompt {
            Prompt::Run(action) if self.tab == RUNS => {
                let detail = self.detail.as_mut().ok_or("Select a run")?;
                let result = detail.perform(client, action);
                self.refresh(client);
                result?;
            }
            Prompt::Inbox(action) if self.tab == INBOX => {
                let item = self.attention.current().ok_or("Select an inbox item")?;
                if !valid_id(&item.id) || !inbox(client)?.contains(item) {
                    self.refresh(client);
                    return Err("Inbox item changed. Check the current item.".into());
                }
                let path = format!("/v1/attention/{}/{action}", encode_component(&item.id));
                #[derive(Deserialize)]
                struct Reply {
                    ok: bool,
                    item: AttentionItem,
                }
                let result: Reply = client.post(&path, &serde_json::json!({}))?;
                let expected = match action {
                    "ack" => AttentionStatus::Acknowledged,
                    "snooze" => AttentionStatus::Snoozed,
                    _ => AttentionStatus::Resolved,
                };
                if !result.ok || result.item.id != item.id || result.item.status != expected {
                    return Err("Unexpected inbox result. Press r to refresh.".into());
                }
                self.refresh(client);
            }
            Prompt::Stage if self.tab == GIT => self.git.stage_active(client),
            _ => return Err("The target is no longer visible".into()),
        }
        Ok(())
    }
}
