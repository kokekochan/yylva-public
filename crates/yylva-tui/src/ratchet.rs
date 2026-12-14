//! Explicit, read-only snapshots. Never poll Ratchet from the local refresh loop.
use crossterm::event::KeyCode;
use ratatui::prelude::*;
use ratatui::widgets::{Block, List, ListState, Paragraph, Wrap};
use serde_json::Value;
use yylva_client::{Client, ratchet::terminal_text};

#[derive(Default)]
enum Page {
    #[default]
    Runs,
    Detail(String),
    Decisions,
}

#[derive(Default)]
pub(super) struct Dashboard {
    page: Page,
    summary: String,
    runs: Vec<(String, String)>,
    selected: Option<usize>,
    report: Vec<String>,
    offset: u16,
}

// Keep the original run ID for requests. Only sanitized, single-line fields
// belong on screen, never a serialized response, raw errors or tool transcripts.
fn field(value: &Value, key: &str) -> String {
    terminal_text(value[key].as_str().unwrap_or_default())
}

fn summary(value: &Value) -> Option<String> {
    Some(format!(
        "Chats {} · Active {} · Decisions {} · Paused workflows {}",
        value["projects"].as_array()?.len(),
        value["active_runs"].as_array()?.len(),
        value["pending_decisions"].as_u64()?,
        value["waiting_workflows"].as_u64()?
    ))
}

fn decisions(value: &Value) -> Option<Vec<String>> {
    let mut rows = Vec::new();
    for command in value["commands"].as_array()? {
        rows.push(format!(
            "Approval · {} · {}",
            field(command, "action"),
            field(command, "approval_id")
        ));
    }
    for workflow in value["workflows"].as_array()? {
        rows.push(format!(
            "Paused · {} · {}",
            field(workflow, "workflow_id"),
            field(workflow, "run_id")
        ));
    }
    if rows.is_empty() {
        rows.push("No pending decisions".into());
    }
    Some(rows)
}

fn details(value: &Value, id: &str) -> Option<Vec<String>> {
    let run = &value["run"];
    if run["run_id"].as_str() != Some(id) {
        return None;
    }
    let mut rows = vec![
        format!(
            "{} · {} · {}",
            field(run, "status"),
            field(run, "mode"),
            field(run, "executor")
        ),
        format!("Run {}", field(run, "run_id")),
        format!("Chat {}", field(run, "conversation_id")),
        field(run, "brief"),
    ];
    let review = &run["review"];
    if review.is_object() {
        rows.push(format!(
            "Review · {} · {}",
            field(review, "decision"),
            field(review, "reason")
        ));
    }
    if let Some(attempt) = run["attempts"].as_array().and_then(|a| a.last()) {
        rows.push(field(attempt, "summary"));
        if let Some(files) = attempt["files_changed"].as_array() {
            rows.extend(
                files
                    .iter()
                    .map(|file| format!("Changed · {}", field(file, "path"))),
            );
        }
    }
    Some(rows)
}

impl Dashboard {
    pub fn open(&mut self, client: &Client) {
        self.page = Page::Runs;
        self.refresh(client);
    }

    fn set_runs(&mut self, value: Option<&Value>) {
        let Some(items) = value.and_then(|v| v["runs"].as_array()) else {
            self.runs.clear();
            self.selected = None;
            self.report = vec!["Runs unavailable. Check connection and list_runs scope.".into()];
            return;
        };
        let runs: Vec<_> = items
            .iter()
            .filter_map(|run| {
                let id = run["run_id"].as_str().filter(|id| !id.is_empty())?;
                Some((
                    id.to_owned(),
                    format!(
                        "{} · {} · {}",
                        field(run, "status"),
                        field(run, "brief"),
                        field(run, "run_id")
                    ),
                ))
            })
            .collect();
        self.selected = if self.runs.is_empty() {
            (!runs.is_empty()).then_some(0)
        } else {
            self.selected
                .and_then(|i| runs.iter().position(|(id, _)| id == &self.runs[i].0))
        };
        self.runs = runs;
        self.report = vec!["No recent runs".into()];
    }

    fn refresh(&mut self, client: &Client) {
        self.offset = 0;
        self.report = match &self.page {
            Page::Runs => {
                self.summary = client
                    .ratchet_status()
                    .ok()
                    .as_ref()
                    .and_then(summary)
                    .unwrap_or_else(|| {
                        "Status unavailable. Check bridge configuration and scopes.".into()
                    });
                self.set_runs(client.ratchet_runs().ok().as_ref());
                return;
            }
            Page::Detail(id) => client
                .ratchet_run(id)
                .ok()
                .and_then(|value| details(&value, id)),
            Page::Decisions => client.ratchet_decisions().ok().as_ref().and_then(decisions),
        }
        .unwrap_or_else(|| vec!["Unavailable. Check connection and token scopes.".into()]);
    }

    pub fn key(&mut self, key: KeyCode, client: &Client) -> bool {
        use KeyCode::*;
        match key {
            Tab => return true,
            Esc if matches!(self.page, Page::Runs) => return true,
            Esc => self.open(client),
            Char('r') => self.refresh(client),
            Char('d') => {
                self.page = Page::Decisions;
                self.refresh(client);
            }
            Enter if matches!(self.page, Page::Runs) => {
                if let Some(index) = self.selected {
                    self.page = Page::Detail(self.runs[index].0.clone());
                    self.refresh(client);
                }
            }
            Down | Up if matches!(self.page, Page::Runs) && !self.runs.is_empty() => {
                let last = self.runs.len() - 1;
                self.selected = Some(match (key, self.selected) {
                    (Down, Some(i)) => (i + 1).min(last),
                    (Down, None) => 0,
                    (_, Some(i)) => i.saturating_sub(1),
                    (_, None) => last,
                });
            }
            Down => self.offset = self.offset.saturating_add(1),
            Up => self.offset = self.offset.saturating_sub(1),
            _ => {}
        }
        false
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>) {
        let (label, hint) = match self.page {
            Page::Runs => (
                "Recent runs",
                "↑/↓ select · Enter details · d decisions · r refresh · Esc local",
            ),
            Page::Detail(_) => (
                "Run details",
                "↑/↓ scroll · r refresh · d decisions · Esc back",
            ),
            Page::Decisions => ("Pending decisions", "↑/↓ scroll · r refresh · Esc back"),
        };
        let runs = matches!(self.page, Page::Runs);
        let [header, body, footer] = Layout::vertical([
            Constraint::Length(if runs { 2 } else { 1 }),
            Constraint::Min(2),
            Constraint::Length(2),
        ])
        .areas(frame.area());
        let mut lines = vec![Line::from("Ratchet · read only").green().bold()];
        if runs {
            lines.push(Line::from(self.summary.as_str()));
        }
        frame.render_widget(Paragraph::new(lines), header);
        let block = Block::bordered().title(label);
        if runs && !self.runs.is_empty() {
            let list = List::new(self.runs.iter().map(|(_, text)| text.as_str()))
                .block(block)
                .highlight_symbol("› ")
                .highlight_style(Style::new().green().bold());
            frame.render_stateful_widget(
                list,
                body,
                &mut ListState::default().with_selected(self.selected),
            );
        } else {
            let report = self
                .report
                .iter()
                .map(|row| Line::from(row.as_str()))
                .collect::<Vec<_>>();
            let inner = block.inner(body);
            let paragraph = Paragraph::new(report).wrap(Wrap { trim: false });
            let max = paragraph
                .line_count(inner.width)
                .saturating_sub(inner.height.into());
            self.offset = self.offset.min(u16::try_from(max).unwrap_or(u16::MAX));
            frame.render_widget(paragraph.scroll((self.offset, 0)).block(block), body);
        }
        frame.render_widget(Paragraph::new(hint).wrap(Wrap { trim: true }), footer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    #[test]
    fn selection_survives_reordering_and_clears_on_disappearance_or_failure() {
        let mut dashboard = Dashboard::default();
        let first = json!({"run_id":"one","status":"queued","brief":"A"});
        let second = json!({"run_id":"two","status":"running","brief":"B"});
        dashboard.set_runs(Some(&json!({"runs":[first,second]})));
        assert_eq!(dashboard.selected, Some(0));
        dashboard.set_runs(Some(&json!({"runs":[second,first]})));
        assert_eq!(dashboard.selected, Some(1));
        dashboard.set_runs(Some(&json!({"runs":[second]})));
        assert_eq!(dashboard.selected, None);
        dashboard.set_runs(None);
        assert!(dashboard.runs.is_empty());
        assert!(dashboard.report[0].contains("unavailable"));
    }

    #[test]
    fn snapshot_uses_chat_counts_and_only_displays_safe_decision_fields() {
        let data = json!({"projects":[{"id":"chat"}],"active_runs":[],"pending_decisions":2,"waiting_workflows":1});
        assert_eq!(
            summary(&data).unwrap(),
            "Chats 1 · Active 0 · Decisions 2 · Paused workflows 1"
        );
        let data = json!({"commands":[{"action":"run_direct\u{1b}\n","approval_id":"a","body":"PRIVATE"}],
            "workflows":[{"run_id":"r","workflow_id":"w"}]});
        let rows = decisions(&data).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].contains("run_direct"));
        assert!(!rows[0].contains("PRIVATE"));
        assert!(!rows[0].chars().any(char::is_control));
        assert_eq!(rows[1], "Paused · w · r");
    }

    #[test]
    fn long_wrapped_report_scrolls_to_end_and_keeps_raw_transcripts_out() {
        let payload = json!({"run":{"run_id":"r","brief":"long ".repeat(128),
            "partial_text":"PRIVATE","attempts":[{"files_changed":[{"path":"guide.md"}]}]}});
        assert!(details(&payload, "other").is_none());
        let mut dashboard = Dashboard {
            page: Page::Detail("r".into()),
            report: details(&payload, "r").unwrap(),
            offset: u16::MAX,
            ..Default::default()
        };
        assert!(!dashboard.report.join("").contains("PRIVATE"));
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
        terminal.draw(|frame| dashboard.draw(frame)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("Ratchet · read only"));
        assert!(screen.contains("guide.md"));
    }
}
