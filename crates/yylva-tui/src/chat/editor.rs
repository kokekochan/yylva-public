//! Keep input local until an explicit Enter. A paste event is data, even when
//! it contains newlines, terminal control sequences or a slash command.
use super::tone;
use crate::clipboard::{Image, MAX_BYTES, Paste};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::{Modifier, Style};
use ratatui_textarea::{CursorMove, TextArea, WrapMode};
use yylva_client::ratchet::terminal_text;

pub(super) const TEXT_LIMIT: usize = 64 * 1024;
const IMAGE_LIMIT: usize = 3;

pub(super) struct Editor {
    pub field: TextArea<'static>,
    pub images: Vec<Image>,
}

impl Default for Editor {
    fn default() -> Self {
        let mut field = TextArea::default();
        field.set_wrap_mode(WrapMode::WordOrGlyph);
        field.set_style(Style::new().fg(tone(250)).bg(tone(22)));
        field.set_cursor_line_style(Style::new());
        field.set_cursor_style(Style::new().fg(tone(0)).bg(tone(250)));
        field.set_selection_style(Style::new().add_modifier(Modifier::REVERSED));
        field.set_placeholder_text("Ask Yylva anything…");
        field.set_placeholder_style(Style::new().fg(tone(154)));
        Self {
            field,
            images: vec![],
        }
    }
}

impl Editor {
    pub fn text(&self) -> String {
        self.field.lines().join("\n")
    }

    pub fn empty(&self) -> bool {
        self.field.is_empty() && self.images.is_empty()
    }

    fn length(&self) -> usize {
        let lines = self.field.lines();
        lines.iter().map(String::len).sum::<usize>() + lines.len().saturating_sub(1)
    }

    pub fn replace(&mut self, value: &str) {
        self.field = Self::default().field;
        if !value.is_empty() {
            self.field.insert_str(value);
            self.field.move_cursor(CursorMove::Bottom);
            self.field.move_cursor(CursorMove::End);
        }
    }

    pub fn input(&mut self, key: KeyEvent) -> Result<(), String> {
        let before = self.length();
        if key.code == KeyCode::Backspace && self.field.is_empty() && !self.images.is_empty() {
            self.images.pop();
            return Ok(());
        }
        if key.code == KeyCode::Enter {
            self.field.insert_newline();
        } else if matches!(key.code, KeyCode::Char(c) if c.is_control()) {
            return Ok(());
        } else {
            self.field.input(key);
        }
        if self.length() > TEXT_LIMIT && self.length() > before {
            self.field.undo();
            return Err("Prompt limit is 64 KiB.".into());
        }
        Ok(())
    }

    pub fn paste(&mut self, value: Paste) -> Result<String, String> {
        match value {
            Paste::Text(text) => {
                if text.len() + self.length() > TEXT_LIMIT {
                    return Err("Paste too large. Prompt limit is 64 KiB.".into());
                }
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
                {
                    return Err("Paste contains terminal control characters.".into());
                }
                self.field.insert_str(&text);
                Ok(String::new())
            }
            Paste::Image(image) => {
                if self.images.len() >= IMAGE_LIMIT {
                    return Err("Three images maximum. Use /detach NUMBER to remove one.".into());
                }
                if self.images.iter().map(|i| i.bytes).sum::<usize>() + image.bytes > MAX_BYTES {
                    return Err("Images exceed 1 MiB total. Use a smaller image or /detach.".into());
                }
                let message = format!(
                    "Attached {} · {} · {} KiB   /detach {} to remove",
                    terminal_text(&image.name),
                    image.mime,
                    image.bytes.div_ceil(1024),
                    self.images.len() + 1
                );
                self.images.push(image);
                Ok(message)
            }
        }
    }

    pub fn detach(&mut self, which: &str) -> Result<(), String> {
        if which.is_empty() || which == "all" {
            self.images.clear();
            return Ok(());
        }
        let n = which
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=self.images.len()).contains(n))
            .ok_or("Use /detach NUMBER or /detach all.")?;
        self.images.remove(n - 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn image(bytes: usize) -> Paste {
        Paste::Image(Image {
            name: "screen.png".into(),
            mime: "image/png".into(),
            bytes,
            file: serde_json::Value::Null,
        })
    }

    #[test]
    fn paste_never_submits_and_never_injects_terminal_controls() {
        let mut e = Editor::default();
        e.paste(Paste::Text("/stop\r\n不要\n🙂".into())).unwrap();
        assert_eq!(e.text(), "/stop\n不要\n🙂");
        assert!(e.paste(Paste::Text("\u{1b}]2;Title\u{7}".into())).is_err());
        assert!(e.paste(Paste::Text("x".repeat(TEXT_LIMIT))).is_err());
        assert_eq!(e.text(), "/stop\n不要\n🙂");
    }

    #[test]
    fn paste_caps_and_backspace_preserve_the_other_draft_content() {
        let mut e = Editor::default();
        e.paste(image(MAX_BYTES)).unwrap();
        assert!(e.paste(image(1)).is_err());
        e.detach("1").unwrap();
        for _ in 0..3 {
            e.paste(image(1)).unwrap();
        }
        assert!(e.paste(image(1)).is_err());
        assert!(e.detach("0").is_err());
        e.replace("x");
        let backspace = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
        e.input(backspace).unwrap();
        assert_eq!(e.images.len(), 3);
        e.input(backspace).unwrap();
        assert_eq!(e.images.len(), 2);
        e.detach("").unwrap();
        assert!(e.empty());
    }
}
