use super::*;
use crate::forest;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Wrap},
};
use unicode_width::UnicodeWidthStr;

fn ink(t: u8) -> Style {
    Style::new().fg(tone(t))
}
fn bold(t: u8) -> Style {
    ink(t).add_modifier(Modifier::BOLD)
}

fn inset(rect: Rect, amount: u16) -> Rect {
    let d = amount.min(rect.width / 2);
    Rect::new(rect.x + d, rect.y, rect.width - 2 * d, rect.height)
}

fn split(frame: &mut Frame<'_>, area: Rect, left: Line<'_>, right: &str) {
    if area.is_empty() {
        return;
    }
    let width = right.width().min(area.width as usize) as u16;
    let reserved = if left.width() + 3 + width as usize <= area.width as usize {
        width
    } else {
        0
    };
    frame.render_widget(
        left,
        Rect {
            width: area.width - reserved,
            ..area
        },
    );
    if reserved > 0 {
        frame.render_widget(
            Line::styled(right, ink(157)),
            Rect::new(area.right() - reserved, area.y, reserved, 1),
        );
    }
}

fn add_lines(lines: &mut Vec<Line<'static>>, text: &str, style: Style) {
    for line in text.lines().take(800) {
        lines.push(Line::styled(
            terminal_text(line).chars().take(4096).collect::<String>(),
            style,
        ));
    }
}

pub(super) fn message_text(message: &SessionMessage) -> String {
    let body = message
        .parts
        .get("content")
        .or_else(|| message.parts.get("parts"))
        .unwrap_or(&message.parts);
    let mut parts = vec![];
    for part in body.as_array().into_iter().flatten() {
        match part["type"].as_str() {
            Some("text") => {
                if let Some(value) = part["text"].as_str() {
                    parts.push(value.to_owned());
                }
            }
            Some("file" | "image") => {
                parts.push(format!("[{}]", part["name"].as_str().unwrap_or("image")))
            }
            Some("tool") => parts.push(format!(
                "· {}  {}",
                part["tool"].as_str().unwrap_or("tool"),
                part["state"]["status"].as_str().unwrap_or("")
            )),
            _ => {}
        }
    }
    if !message.text.is_empty() && !parts.iter().any(|p| p == &message.text) {
        parts.insert(0, message.text.clone());
    }
    parts.join("\n")
}

impl Chat {
    fn planning(&self) -> bool {
        let Some(command) = self
            .editor
            .field
            .lines()
            .first()
            .and_then(|line| line.trim_start().strip_prefix('/'))
            .and_then(|line| line.split_whitespace().next())
        else {
            return false;
        };
        matches!(
            commands::resolve(&command.to_ascii_lowercase()),
            "orchestrator.plan" | "orchestrator.team" | "orchestrator.boost" | "orchestrator.open"
        )
    }

    fn greeting(&self, width: u16) -> Option<String> {
        if self.target.id.is_some() || !self.is_local() || self.hidden {
            return None;
        }
        let (question, compact) = if self.target.home || self.workspace().is_empty() {
            (
                "What repo are we working in today?".to_owned(),
                "Which repo?",
            )
        } else if self.planning() {
            (
                "What should change? What should stay as it is?".to_owned(),
                "What’s the goal?",
            )
        } else {
            let name = std::path::Path::new(self.workspace())
                .file_name()
                .and_then(|s| s.to_str())
                .map(terminal_text)?;
            (format!("What should change in {name}?"), "What’s the goal?")
        };
        Some(if question.width() <= usize::from(width) {
            question
        } else {
            compact.into()
        })
    }

    pub fn draw(&self, frame: &mut Frame<'_>, time: Duration) {
        let size = frame.area();
        if size.is_empty() {
            return;
        }
        if crate::screen::too_small(size) {
            let hint = if size.width >= 15 {
                let mut hint = crate::screen::wordmark();
                hint.push_span(Span::styled(" resize", bold(255)));
                hint
            } else {
                Line::styled("resize", bold(255))
            };
            frame.render_widget(hint, size);
            return;
        }
        let page = inset(
            size,
            if size.width >= 60 {
                3
            } else if size.width > 8 {
                1
            } else {
                0
            },
        );
        let [top, middle, bottom] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(page);
        let count = if self.waiting > 0 {
            format!("{} waiting   F3 inbox", self.waiting)
        } else if self.client.is_none() {
            "Offline · /connect".to_owned()
        } else {
            "Ctrl+O sessions    F2 runs".to_owned()
        };
        let title = if self.target.id.is_none() {
            String::new()
        } else {
            terminal_text(&self.target.title)
        };
        let mut name = crate::screen::wordmark();
        name.push_span(Span::styled(format!(" {title}"), ink(168)));
        split(frame, top, name, &count);

        let hint = if self.client.is_none() {
            "offline  ·  /connect".to_string()
        } else {
            format!(
                "{}  ·  {}",
                terminal_text(&self.target.device),
                self.target.location
            )
        };
        split(frame, bottom, Line::styled(hint, ink(147)), "F1  Help");

        let region = inset(middle, middle.width.saturating_sub(104) / 2);
        if let Some(menu) = &self.menu {
            let h = region.height.min(21);
            menu.draw(
                frame,
                Rect {
                    y: region.y + (region.height - h) / 2,
                    height: h,
                    ..region
                },
            );
            return;
        }
        let content = inset(
            region,
            if self.forest_visible() {
                region.width.saturating_sub(88) / 2
            } else {
                0
            },
        );
        let editor_width = usize::from(content.width.saturating_sub(7).max(1));
        let row_count = self
            .editor
            .field
            .lines()
            .iter()
            .map(|line| line.width().div_ceil(editor_width).max(1))
            .sum::<usize>();
        let room = middle.height.saturating_sub(6).clamp(1, 7);
        let rows = row_count.min(usize::from(room)) as u16;
        let chips = u16::from(!self.editor.images.is_empty());
        let compact = middle.height < 10;
        let compose_h = rows + if compact { 1 } else { 3 } + chips;
        let footer_h = if middle.height > 6 { 2 } else { 1 };
        let mut space = content;
        let question = self
            .forest_visible()
            .then(|| self.greeting(space.width))
            .flatten();
        if self.forest_visible() && space.height > compose_h + footer_h + 5 {
            let h = (compose_h + footer_h + 17 + u16::from(question.is_some())).min(space.height);
            space.y += (space.height - h) / 2;
            space.height = h;
        }
        let [above, compose, hints] = Layout::vertical([
            Constraint::Min(0),
            Constraint::Length(compose_h),
            Constraint::Length(footer_h),
        ])
        .areas(space);

        if self.forest_visible() {
            let gap = if let Some(question) = question
                && !above.is_empty()
            {
                frame.render_widget(
                    Line::styled(question, bold(220)).centered(),
                    Rect::new(above.x, above.bottom() - 1, above.width, 1),
                );
                if above.height > 4 { 2 } else { 1 }
            } else {
                1
            };
            let grove = Rect {
                height: above.height.saturating_sub(gap),
                ..above
            };
            if grove.height >= 3 {
                forest::draw(
                    frame,
                    grove,
                    if self.animated { time } else { Duration::ZERO },
                );
            }
        } else if !above.is_empty() {
            self.draw_messages(frame, above);
        }
        self.draw_editor(frame, compose, compact, rows, chips);
        self.draw_hints(frame, hints, time);
    }

    fn draw_editor(&self, frame: &mut Frame<'_>, rect: Rect, compact: bool, rows: u16, chips: u16) {
        if rect.is_empty() {
            return;
        }
        let style = Style::new().bg(tone(22));
        frame.render_widget(Block::new().style(style), rect);
        for y in rect.y..rect.bottom() {
            frame.render_widget(Span::styled("▎", ink(238)), Rect::new(rect.x, y, 1, 1));
        }
        let inner = inset(rect, 2);
        let top = rect.y + u16::from(!compact);
        if chips > 0 && top < rect.bottom() {
            let labels = self
                .editor
                .images
                .iter()
                .enumerate()
                .map(|(i, image)| {
                    Span::styled(
                        format!(
                            " {} {} · {}K ",
                            i + 1,
                            terminal_text(&image.name),
                            image.bytes.div_ceil(1024)
                        ),
                        ink(237).bg(tone(54)),
                    )
                })
                .collect::<Vec<_>>();
            frame.render_widget(Line::from(labels), Rect::new(inner.x, top, inner.width, 1));
        }
        let y = top + chips;
        if y < rect.bottom() {
            frame.render_widget(Span::styled("›", bold(245)), Rect::new(inner.x, y, 1, 1));
            let input = Rect::new(
                inner.x + 2,
                y,
                inner.width.saturating_sub(2),
                rows.min(rect.bottom() - y),
            );
            if !input.is_empty() {
                frame.render_widget(&self.editor.field, input);
            }
        }
        if rect.height < 2 {
            return;
        }
        let agent = if self.target.route.gateway() {
            "Chat only".into()
        } else if self.target.plan() {
            "Plan · read-only".into()
        } else {
            terminal_text(self.target.agent.as_deref().unwrap_or("Default agent"))
        };
        let label = self.target.model_label();
        let mode = if self.target.route != Route::Ordinary
            && agent.width() + label.width() + 3 > usize::from(inner.width)
        {
            Line::styled(label, ink(220))
        } else {
            Line::from(vec![
                Span::styled(agent, bold(248)),
                Span::styled(format!("   {label}"), ink(181)),
            ])
        };
        split(
            frame,
            Rect::new(inner.x, rect.bottom() - 1, inner.width, 1),
            mode,
            "Ctrl+K model",
        );
    }

    fn draw_hints(&self, frame: &mut Frame<'_>, area: Rect, time: Duration) {
        if area.is_empty() {
            return;
        }
        let prompt = self.editor.text();
        let hint = if let Some(pending) = &self.pending {
            let label = match &pending.work {
                Work::Clipboard(_) | Work::Image(_) => "Reading attachment",
                Work::Choices(..) => "Loading catalog",
                Work::Sessions(_) | Work::Jobs(_) => "Loading sessions",
                Work::Inspect(_) => "Reading workspace",
                Work::Action(..) => "Waiting for confirmation",
                Work::Prompt(_) => "Sending",
            };
            let phase = if self.animated {
                ["·  ", "·· ", "···", " ··"][(time.as_millis() / 250 % 4) as usize]
            } else {
                "…"
            };
            format!("{label} {phase}")
        } else if !self.notice.is_empty() {
            terminal_text(&self.notice)
        } else if self.info.is_some() {
            "PgUp / PgDn scroll   Esc back".into()
        } else if self.planning() {
            if self.target.home || !self.is_local() {
                "Choose a local project first with /workspace PATH".into()
            } else if area.width < 46 {
                "Goal? Limits? Checks? Who owns what?".into()
            } else {
                "Who owns each part? How will we check the result?   Esc cancel".into()
            }
        } else if let Some(filter) = prompt
            .strip_prefix('/')
            .filter(|q| !q.contains(char::is_whitespace))
        {
            let names = commands::completions(filter);
            let choices = names
                .iter()
                .take(4)
                .map(|name| format!("/{name}"))
                .collect::<Vec<_>>()
                .join("   ");
            if choices.is_empty() {
                "/help commands    /commands OpenCode".into()
            } else {
                format!("Tab   {choices}")
            }
        } else if !self.editor.images.is_empty() {
            if area.width < 60 {
                "Alt+Bksp remove".into()
            } else {
                "Alt+Backspace remove last   /detach all".into()
            }
        } else if self.target.id.is_none() && self.is_local() && self.editor.empty() && !self.hidden
        {
            let start = if self.target.home || self.workspace().is_empty() {
                "/workspace PATH"
            } else {
                "/plan GOAL"
            };
            if area.width < 48 {
                format!("{start}   /setup")
            } else {
                format!("{start}    /setup    Ctrl+V paste image")
            }
        } else if area.width < 56 {
            "/ commands   Ctrl+V paste".into()
        } else {
            "/ commands    Ctrl+V paste image    Ctrl+J newline".into()
        };
        if hint.width() > area.width as usize {
            frame.render_widget(
                Paragraph::new(hint)
                    .style(ink(183))
                    .wrap(Wrap { trim: true }),
                area,
            );
        } else {
            let action = if self.pending.is_some() || self.info.is_some() || !self.notice.is_empty()
            {
                ""
            } else if prompt.starts_with('/') {
                "Enter run"
            } else {
                "Enter send"
            };
            split(frame, area, Line::styled(hint, ink(169)), action);
        }
    }

    fn draw_messages(&self, frame: &mut Frame<'_>, area: Rect) {
        let mut lines = vec![];
        if let Some(info) = &self.info {
            add_lines(&mut lines, info, ink(222));
        } else {
            for msg in &self.messages {
                let (name, color) = match msg.role.as_str() {
                    "user" => ("You", 186),
                    "assistant" => ("Yylva", 253),
                    _ => ("System", 153),
                };
                lines.push(Line::from(Span::styled(name, bold(color))));
                add_lines(&mut lines, &message_text(msg), ink(color));
                lines.push(Line::default());
            }
            if let Some(sent) = &self.last_input {
                lines.push(Line::styled("You · queued", bold(194)));
                add_lines(&mut lines, sent, ink(194));
                lines.push(Line::default());
            }
        }
        let text = Paragraph::new(lines).wrap(Wrap { trim: false });
        let end = text
            .line_count(area.width)
            .saturating_sub(area.height as usize)
            .min(u16::MAX as usize) as u16;
        let offset = if self.info.is_some() {
            self.scroll.min(end)
        } else {
            end.saturating_sub(self.scroll)
        };
        frame.render_widget(text.scroll((offset, 0)), area);
    }
}
