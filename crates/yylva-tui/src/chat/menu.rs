use super::{commands, tone};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
};
use yylva_client::{
    catalog::{Catalog, Choice},
    ratchet::terminal_text,
};
use yylva_core::SessionSummary;

#[derive(Clone)]
pub(super) enum Pick {
    Command(String),
    Session(SessionSummary),
    Choice(Catalog, Choice),
    Effort(String),
    History(String),
}

struct Entry {
    label: String,
    description: String,
    search: String,
    item: Pick,
}

impl Entry {
    fn new(label: &str, description: &str, item: Pick) -> Self {
        let label = terminal_text(label);
        let description = terminal_text(description);
        let search = format!("{label} {description}").to_lowercase();
        Self {
            label,
            description,
            search,
            item,
        }
    }
}

pub(super) struct Menu {
    name: &'static str,
    entries: Vec<Entry>,
    query: String,
    visible: Vec<usize>,
    row: usize,
}

impl Menu {
    fn new(name: &'static str, entries: Vec<Entry>, query: &str) -> Self {
        let mut menu = Self {
            name,
            entries,
            query: String::new(),
            visible: vec![],
            row: 0,
        };
        menu.insert(query);
        menu
    }

    pub fn commands(query: &str) -> Self {
        let entries = commands::HELP
            .iter()
            .map(|&(name, description)| {
                let command = format!("/{name}");
                let mut entry = Entry::new(&command, description, Pick::Command(command.clone()));
                for alias in commands::aliases(name) {
                    entry.search.push(' ');
                    entry.search.push_str(alias);
                }
                entry
            })
            .collect();
        Self::new("Commands", entries, query)
    }

    pub fn history(history: &[String]) -> Self {
        let entries = history
            .iter()
            .rev()
            .map(|text| {
                let label = text.chars().take(120).collect::<String>();
                Entry::new(&label, "", Pick::History(text.clone()))
            })
            .collect();
        Self::new("Recent prompts · this terminal", entries, "")
    }

    pub fn sessions(sessions: Vec<SessionSummary>, query: &str) -> Self {
        let entries = sessions
            .into_iter()
            .map(|session| {
                let title = if session.title.is_empty() {
                    &session.id
                } else {
                    &session.title
                }
                .to_owned();
                let detail = format!(
                    "{} · {} · {} · {}",
                    session.device_id,
                    if session.status.is_empty() {
                        "—"
                    } else {
                        &session.status
                    },
                    session.workspace.as_deref().unwrap_or(""),
                    session.id
                );
                Entry::new(&title, &detail, Pick::Session(session))
            })
            .collect();
        Self::new("Sessions", entries, query)
    }

    pub fn catalog(kind: Catalog, choices: Vec<Choice>, query: &str) -> Self {
        let name = match kind {
            Catalog::Models => "Models",
            Catalog::Agents => "Agents",
            Catalog::Commands => "OpenCode commands",
            Catalog::Skills => "Skills",
        };
        let entries = choices
            .into_iter()
            .map(|c| {
                let label = c.label.clone();
                let mut detail = if kind == Catalog::Models {
                    c.detail.clone()
                } else {
                    format!("{}  {}", c.id, c.detail)
                };
                if c.images == Some(true) {
                    detail.push_str(" · images");
                }
                Entry::new(&label, &detail, Pick::Choice(kind, c))
            })
            .collect();
        Self::new(name, entries, query)
    }

    pub fn efforts(values: &[String]) -> Self {
        let entries = values
            .iter()
            .map(|v| Entry::new(v, "", Pick::Effort(v.clone())))
            .collect();
        Self::new("Reasoning effort", entries, "")
    }

    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                query
                    .split_whitespace()
                    .all(|word| entry.search.contains(word))
            })
            .map(|(i, _)| i)
            .collect();
        self.visible.sort_by_key(|&i| {
            let name = self.entries[i].label.trim_start_matches('/').to_lowercase();
            if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else {
                2
            }
        });
        self.row = 0;
    }

    pub fn insert(&mut self, text: &str) {
        let room = 120usize.saturating_sub(self.query.chars().count());
        self.query.extend(terminal_text(text).chars().take(room));
        self.filter();
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<Pick> {
        let count = self.visible.len();
        match key.code {
            KeyCode::Char(ch) if !ch.is_control() => self.insert(&ch.to_string()),
            KeyCode::Backspace => {
                self.query.pop();
                self.filter();
            }
            KeyCode::Up | KeyCode::BackTab if count > 0 => {
                self.row = (self.row + count - 1) % count
            }
            KeyCode::Down | KeyCode::Tab if count > 0 => self.row = (self.row + 1) % count,
            KeyCode::PageDown => self.row = (self.row + 8).min(count.saturating_sub(1)),
            KeyCode::PageUp => self.row = self.row.saturating_sub(8),
            KeyCode::Enter => {
                return self
                    .visible
                    .get(self.row)
                    .map(|&i| self.entries[i].item.clone());
            }
            _ => {}
        }
        None
    }

    pub fn draw(&self, frame: &mut Frame<'_>, area: Rect) {
        let title = format!(" {}   {} ", self.name, self.visible.len());
        let block = Block::default()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::new().fg(tone(100)))
            .title(Line::styled(title, Style::new().fg(tone(255))));
        let inside = block.inner(area);
        frame.render_widget(block, area);
        let search = format!(" / {}█", self.query);
        frame.render_widget(
            Paragraph::new(search),
            Rect {
                height: inside.height.min(1),
                ..inside
            },
        );
        let mut list = Rect {
            y: inside.y.saturating_add(1),
            height: inside.height.saturating_sub(1),
            ..inside
        };
        if self.visible.is_empty() {
            frame.render_widget(
                Paragraph::new("   No matches").style(Style::new().fg(tone(170))),
                list,
            );
            return;
        }
        if list.is_empty() {
            return;
        }
        let stacked = list.width < 66;
        if stacked && list.height > 5 {
            let entry = &self.entries[self.visible[self.row]];
            if !entry.description.is_empty() {
                let h = if list.width < 34 { 3 } else { 2 };
                list.height -= h;
                let note = Rect::new(list.x, list.bottom(), list.width, h);
                frame.render_widget(
                    Paragraph::new(entry.description.as_str())
                        .style(Style::new().fg(tone(192)))
                        .wrap(Wrap { trim: true }),
                    note,
                );
            }
        }
        let items = self.visible.iter().map(|&i| {
            let entry = &self.entries[i];
            let label = Span::styled(
                format!("{:<16}", entry.label),
                Style::new().add_modifier(Modifier::BOLD),
            );
            if stacked {
                return ListItem::new(Line::from(label));
            }
            let detail = Span::styled(
                format!("  {}", entry.description),
                Style::new().fg(tone(163)),
            );
            ListItem::new(Line::from(vec![label, detail]))
        });
        let mut selected = ListState::default().with_selected(Some(self.row));
        frame.render_stateful_widget(
            List::new(items)
                .highlight_symbol(" › ")
                .highlight_style(Style::new().fg(tone(0)).bg(tone(238))),
            list,
            &mut selected,
        );
        if area.width >= 28 {
            frame.render_widget(
                Paragraph::new(if area.width < 40 {
                    " Enter select  Esc back "
                } else {
                    " ↑↓ move   enter select   esc back "
                })
                .right_aligned()
                .style(Style::new().fg(tone(182))),
                Rect {
                    y: area.bottom() - 1,
                    height: 1,
                    ..area
                },
            );
        }
    }
}
