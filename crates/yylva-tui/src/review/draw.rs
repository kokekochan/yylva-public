use super::{Browser, Decision, Overlay, Status, editable, terminal_text};
use ratatui::{
    prelude::*,
    widgets::{Block, List, ListState, Paragraph, Wrap},
};
use yylva_core::Review;

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Open => "Open",
        Status::Approved => "Approved",
        Status::ChangesRequested => "Changes requested",
        Status::Applied => "Applied",
        Status::Declined => "Declined",
        Status::Superseded => "Superseded",
    }
}

impl Browser {
    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>) {
        use Constraint::{Length, Min};
        let area = frame.area();
        if area.is_empty() {
            return;
        }
        let error = terminal_text(&self.error);
        let footer = match self.overlay {
            Overlay::Editor(_) => 5,
            Overlay::Confirm(_) => 4,
            _ if !error.is_empty() => 3,
            _ if self.diff.is_some() => 2,
            _ => 1,
        };
        let [body, footer] = Layout::vertical([Min(1), Length(footer)]).areas(area);
        let Some(diff) = &mut self.diff else {
            self.draw_history(frame, body);
            let hint = if error.is_empty() {
                " ↑↓ select · Enter inspect · n new review · r reload · Esc runs"
            } else {
                &error
            };
            frame.render_widget(Paragraph::new(hint).wrap(Wrap { trim: false }), footer);
            return;
        };
        let review = &self.reviews[self.index];
        let [header, panes] = Layout::vertical([Length(2), Min(1)]).areas(body);
        let files = diff.diff().files.len();
        let comments = review.comments.len();
        let file_unit = if files == 1 { "file" } else { "files" };
        let comment_unit = if comments == 1 { "comment" } else { "comments" };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(vec![
                    format!(" {}  ", status_label(review.status)).white().bold(),
                    terminal_text(&review.title).gray(),
                    format!("  ·  {}", review.id).dark_gray(),
                ]),
                Line::from(format!(
                    " {files} {file_unit} · {comments} {comment_unit} · tree {}",
                    review.tree_hash
                ))
                .gray(),
            ]),
            header,
        );
        if let Overlay::Comments(scroll) = &mut self.overlay {
            draw_comments(frame, panes, review, scroll);
        } else {
            diff.draw(frame, panes);
        }

        let hint = match &mut self.overlay {
            Overlay::Editor(editor) => {
                let Some((file, line)) = diff.comment_target() else {
                    return;
                };
                let help = if error.is_empty() {
                    " Enter post · Shift+Enter newline · Esc cancel "
                } else {
                    &error
                };
                editor.set_block(
                    Block::bordered()
                        .title(format!(" Comment · {} ", location(file, line)))
                        .title_bottom(help.to_owned()),
                );
                frame.render_widget(&**editor, footer);
                return;
            }
            Overlay::Confirm(decision) => {
                let action = match decision {
                    Decision::Approve => "Approve",
                    Decision::RequestChanges => "Request changes",
                    Decision::Apply => "Apply to workspace",
                    Decision::Undo => "Undo in workspace",
                    Decision::Decline => "Decline",
                };
                // A filter never narrows the reviewed tree.
                let scope = if files == 1 { "" } else { "all " };
                let text = format!(
                    " {action} · {scope}{files} {file_unit}?  Enter confirm · Esc cancel\n Run {}",
                    self.run_id
                );
                frame.render_widget(
                    Paragraph::new(text)
                        .wrap(Wrap { trim: false })
                        .block(Block::bordered().title(" Confirm review ").white().bold()),
                    footer,
                );
                return;
            }
            Overlay::Comments(_) => " ↑↓ scroll · PgUp/PgDn page · c or Esc diff".into(),
            Overlay::None if !error.is_empty() => error,
            Overlay::None if diff.filter_active => {
                " Type a filename · Enter select · Esc clear".into()
            }
            Overlay::None => {
                let actions = match review.status {
                    Status::Approved => "A apply · x request changes · d decline",
                    Status::Applied => "u undo",
                    Status::Open => "a approve · x request changes · d decline",
                    Status::ChangesRequested => "a approve · d decline",
                    _ => "Read only",
                };
                let comment = if editable(review.status) {
                    " · m comment"
                } else {
                    ""
                };
                let escape = if diff.filter.is_empty() {
                    "history"
                } else {
                    "clear"
                };
                format!(
                    " {actions}{comment} · c comments\n ↑↓ move · Tab pane · / filter · t tree · Esc {escape}"
                )
            }
        };
        frame.render_widget(
            Paragraph::new(hint).wrap(Wrap { trim: false }).gray(),
            footer,
        );
    }

    fn draw_history(&self, frame: &mut Frame<'_>, area: Rect) {
        let block = Block::bordered().title(format!(" Reviews · {} ", terminal_text(&self.run_id)));
        if self.reviews.is_empty() {
            frame.render_widget(
                Paragraph::new("No reviews. Press n to review the integrated changes.")
                    .wrap(Wrap { trim: false })
                    .block(block),
                area,
            );
            return;
        }
        let items = self.reviews.iter().map(|r| {
            Line::from(vec![
                format!("{}  ", status_label(r.status)).bold(),
                terminal_text(&r.title).white(),
                format!("  ·  {}  ·  {}", terminal_text(&r.summary), r.id).gray(),
            ])
        });
        let list = List::new(items)
            .highlight_symbol("› ")
            .highlight_style(Style::new().bold().underlined())
            .block(block);
        frame.render_stateful_widget(
            list,
            area,
            &mut ListState::default().with_selected(Some(self.index)),
        );
    }
}

fn location(path: &str, line: u32) -> String {
    if line == 0 {
        terminal_text(path)
    } else {
        format!("{}:{line}", terminal_text(path))
    }
}

fn draw_comments(frame: &mut Frame<'_>, area: Rect, review: &Review, scroll: &mut u16) {
    let block = Block::bordered().title(" Comments ");
    let inner = block.inner(area);
    let mut lines = Vec::new();
    if review.comments.is_empty() {
        lines.push(Line::raw("No comments on this review."));
    }
    for comment in &review.comments {
        lines.push(Line::from(vec![
            location(&comment.path, comment.line).white().bold(),
            format!("  ·  {}", terminal_text(&comment.status)).gray(),
        ]));
        lines.extend(
            comment
                .body
                .lines()
                .map(|s| Line::raw(format!("  {}", terminal_text(s)))),
        );
        lines.push(Line::raw(""));
    }
    let text = Paragraph::new(lines).wrap(Wrap { trim: false });
    let max = text
        .line_count(inner.width.max(1))
        .saturating_sub(inner.height.into());
    *scroll = (*scroll).min(u16::try_from(max).unwrap_or(u16::MAX));
    frame.render_widget(text.block(block).scroll((*scroll, 0)), area);
}
