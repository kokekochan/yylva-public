use super::{Action, Dashboard, GIT, INBOX, Prompt, RATCHET, RUNS, Rows, SESSIONS, TABS, USAGE};
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, List, ListState, Paragraph, Wrap},
};
use serde::Deserialize;
use yylva_client::ratchet::terminal_text;
use yylva_core::{AttentionStatus, PROTOCOL_VERSION};

#[derive(Deserialize)]
pub(super) struct Usage {
    pub(super) aggregate: Aggregate,
}

#[derive(Deserialize)]
pub(super) struct Aggregate {
    pub(super) providers: Vec<Provider>,
}

#[derive(Deserialize)]
pub(super) struct Provider {
    provider_id: String,
    scope: String,
    stats: Stats,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    today_prompts: f64,
    today_sessions: f64,
    today_total_tokens: f64,
    total_prompts: f64,
    total_sessions: f64,
    active_days: f64,
}

impl Dashboard {
    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>) {
        if let Some(browser) = &mut self.review {
            browser.draw(frame);
            return;
        }
        if self.tab == RATCHET {
            self.ratchet.draw(frame);
            return;
        }
        let area = frame.area();
        if area.is_empty() {
            return;
        }
        let [header, body, footer] = Layout::vertical([
            Constraint::Length(3),
            Constraint::Min(1),
            Constraint::Length(3),
        ])
        .areas(area);
        let mut tabs = Vec::new();
        for (index, name) in TABS.iter().enumerate() {
            if area.width < 60 && index != self.tab {
                continue;
            }
            let text = format!("{} {name}", index + 1);
            tabs.push(if self.tab == index {
                text.white().underlined().bold()
            } else {
                text.gray()
            });
            tabs.push(Span::raw("  "));
        }
        let mut heading = crate::screen::wordmark();
        heading.spans.extend([
            format!("  protocol {PROTOCOL_VERSION}  ").dark_gray(),
            format!("Needs me {}", self.waiting).white().bold(),
            format!("  ·  {}", crate::screen::local_path(&self.workspace)).gray(),
        ]);
        frame.render_widget(
            Paragraph::new(vec![heading, tabs.into()]).block(rule(Borders::BOTTOM)),
            header,
        );

        if let Some(detail) = &mut self.detail {
            detail.draw(frame, body);
        } else {
            match self.tab {
                RUNS => self.runs.draw(frame, body, "No runs yet.", |run| {
                    let status = terminal_text(&run.status).replace('_', " ");
                    if body.width < 60 {
                        return Line::from(vec![
                            format!("{status}  ").gray(),
                            terminal_text(&run.goal).white(),
                        ]);
                    }
                    Line::from(vec![
                        format!("{}  ", short_id(&run.id)).gray(),
                        format!("{status}  ").white().bold(),
                        terminal_text(&run.goal).white(),
                        format!(
                            "  ·  {}  ·  {}",
                            terminal_text(&run.mode),
                            terminal_text(&run.workspace)
                        )
                        .gray(),
                    ])
                }),
                INBOX => self.draw_inbox(frame, body),
                SESSIONS => self
                    .sessions
                    .draw(frame, body, "No recent sessions.", |session| {
                        let title = if session.title.is_empty() {
                            &session.id
                        } else {
                            &session.title
                        };
                        Line::from(vec![
                            terminal_text(title).white().bold(),
                            format!(
                                "  ·  {}  {}",
                                terminal_text(&session.device_id),
                                terminal_text(&session.status)
                            )
                            .gray(),
                            format!(
                                "  {}",
                                terminal_text(session.workspace.as_deref().unwrap_or_default())
                            )
                            .gray(),
                        ])
                    }),
                USAGE => self.draw_usage(frame, body),
                GIT => self.git.draw(frame, body),
                _ => {}
            }
        }
        let hint = self.hint();
        frame.render_widget(
            Paragraph::new(hint)
                .gray()
                .wrap(Wrap { trim: false })
                .block(rule(Borders::TOP)),
            footer,
        );
    }

    fn hint(&self) -> String {
        if let Some(prompt) = self.prompt {
            let target = match prompt {
                Prompt::Run(action) => {
                    let Some(detail) = &self.detail else {
                        return "Run unavailable.".into();
                    };
                    let run = &detail.run;
                    let verb = match action {
                        Action::Approve => "Start isolated work for",
                        Action::Pause => "Pause",
                        Action::Resume => "Resume",
                        Action::Cancel => "Cancel",
                    };
                    format!("{verb} {} · {}", run.id, terminal_text(&run.workspace))
                }
                Prompt::Inbox(action) => {
                    let label = match action {
                        "ack" => "Mark seen",
                        "snooze" => "Snooze for one hour",
                        _ => "Resolve",
                    };
                    let title = self
                        .attention
                        .current()
                        .map(|item| terminal_text(&item.title))
                        .unwrap_or_default();
                    format!("{label} · {title}")
                }
                Prompt::Stage => format!(
                    "Stage {}",
                    self.git
                        .comment_target()
                        .map(|(path, _)| path)
                        .unwrap_or_default()
                ),
            };
            return format!("Enter confirm · Esc cancel\n{target}?");
        }
        if !self.message.is_empty() {
            return terminal_text(&self.message);
        }
        if let Some(detail) = &self.detail {
            return format!(
                "{}\n← → pages · ↑↓ scroll · r refresh · Esc back",
                detail.hint()
            );
        }
        if (self.tab == RUNS && self.runs.missing)
            || (self.tab == INBOX && self.attention.missing)
            || (self.tab == SESSIONS && self.sessions.missing)
        {
            return "Selection disappeared · ↑↓ select · r refresh · Esc chat".into();
        }
        let hint = match self.tab {
            RUNS => "↑↓ select · Enter details and plan · v review changes",
            INBOX => "Enter linked run · a mark seen · s snooze · x resolve",
            USAGE => "↑↓ scroll · PgUp/PgDn page",
            SESSIONS => "↑↓ select · Enter open chat",
            GIT if self.git.filter_active => {
                return "Filter files · Enter select · Esc clear".into();
            }
            GIT => {
                return format!(
                    "{}\n1-6 views · r refresh · Esc chat · q quit",
                    terminal_text(&self.git.notice)
                );
            }
            _ => "",
        };
        format!("{hint}\n1-6 views · Tab next · r refresh · Esc chat · q quit")
    }

    fn draw_inbox(&self, frame: &mut Frame<'_>, area: Rect) {
        let mut list = area;
        if let Some(item) = self.attention.current()
            && area.height >= 8
        {
            let [top, preview] =
                Layout::vertical([Constraint::Min(3), Constraint::Length(5)]).areas(area);
            list = top;
            let scope = [item.kind.as_str(), &item.run_id, &item.task_id]
                .into_iter()
                .filter(|s| !s.is_empty())
                .map(terminal_text)
                .collect::<Vec<_>>()
                .join(" · ");
            frame.render_widget(
                Paragraph::new(vec![
                    Line::raw(scope).gray().bold(),
                    Line::raw(terminal_text(&item.body)),
                ])
                .wrap(Wrap { trim: false })
                .block(rule(Borders::TOP)),
                preview,
            );
        }
        self.attention
            .draw(frame, list, "Your inbox is clear.", |item| {
                let label = match item.status {
                    AttentionStatus::Open => "Needs me",
                    AttentionStatus::Acknowledged => "Seen",
                    AttentionStatus::Snoozed => "Snoozed",
                    AttentionStatus::Resolved => "Resolved",
                };
                Line::from(vec![
                    format!("{label}  ").white().bold(),
                    terminal_text(&item.title).white(),
                    format!("  ·  {}", terminal_text(&item.kind)).gray(),
                ])
            });
    }

    fn draw_usage(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let mut lines = Vec::new();
        for provider in &self.usage {
            let stats = &provider.stats;
            lines.push(Line::from(vec![
                terminal_text(&provider.provider_id).bold().white(),
                format!("  ·  {}", terminal_text(&provider.scope)).gray(),
            ]));
            lines.push(Line::raw(format!(
                "  Today    {:.0} prompts · {:.0} sessions · {:.0} tokens",
                stats.today_prompts, stats.today_sessions, stats.today_total_tokens
            )));
            lines.push(
                Line::raw(format!(
                    "  Overall  {:.0} prompts · {:.0} sessions · {:.0} active days",
                    stats.total_prompts, stats.total_sessions, stats.active_days
                ))
                .gray(),
            );
            lines.push(Line::raw(""));
        }
        if lines.is_empty() {
            lines.push(Line::raw("No usage collected yet."));
        }
        report(frame, area, lines, &mut self.usage_scroll);
    }
}

fn rule(edge: Borders) -> Block<'static> {
    Block::default()
        .borders(edge)
        .border_style(Style::new().dark_gray())
}

fn short_id(id: &str) -> String {
    let text = terminal_text(id);
    if text.chars().count() > 13 {
        format!("{}…", text.chars().take(12).collect::<String>())
    } else {
        text
    }
}

impl<T> Rows<T> {
    fn draw(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        empty: &str,
        item: impl Fn(&T) -> Line<'static>,
    ) {
        if self.items.is_empty() {
            frame.render_widget(Paragraph::new(empty).gray(), area);
            return;
        }
        let list = List::new(self.items.iter().map(item))
            .highlight_symbol("› ")
            .highlight_style(Style::new().bold().underlined());
        frame.render_stateful_widget(
            list,
            area,
            &mut ListState::default().with_selected(self.selected),
        );
    }
}

pub(super) fn report(
    frame: &mut Frame<'_>,
    area: Rect,
    lines: Vec<Line<'static>>,
    scroll: &mut u16,
) {
    if area.is_empty() {
        return;
    }
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    let max = paragraph
        .line_count(area.width)
        .saturating_sub(area.height.into());
    *scroll = (*scroll).min(u16::try_from(max).unwrap_or(u16::MAX));
    frame.render_widget(paragraph.scroll((*scroll, 0)), area);
}
