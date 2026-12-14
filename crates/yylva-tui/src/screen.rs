//! Keep content monochrome even under a colored emulator palette. Only
//! the wordmark rune and its larger forest counterpart take the accent.
use crossterm::{
    cursor::Show,
    event::{DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange},
    execute,
    style::ResetColor,
    terminal::{
        EnterAlternateScreen, LeaveAlternateScreen, SetTitle, disable_raw_mode, enable_raw_mode,
    },
};
use ratatui::{
    DefaultTerminal,
    buffer::Buffer,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use std::{
    io::{self, Write},
    process::Command,
    sync::LazyLock,
};

const MINT: Color = Color::from_u32(0x5eea8c);

fn parse_accent(value: &str) -> Color {
    value
        .strip_prefix('#')
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|s| u32::from_str_radix(s, 16).ok())
        .map(Color::from_u32)
        .unwrap_or(MINT)
}

pub(crate) static ACCENT: LazyLock<Color> =
    LazyLock::new(|| parse_accent(&std::env::var("YYLVA_ACCENT").unwrap_or_default()));

pub(crate) fn algiz_style() -> Style {
    Style::new().fg(MINT).bg(Color::Black)
}

pub(crate) fn wordmark() -> Line<'static> {
    Line::from(vec![
        Span::styled("ᛉ", algiz_style().add_modifier(Modifier::BOLD)),
        Span::styled(
            " yylva_",
            Style::new().fg(Color::White).add_modifier(Modifier::BOLD),
        ),
    ])
}

fn gray(value: u8) -> Color {
    Color::Rgb(value, value, value)
}

fn mono(color: Color, bg: bool) -> Color {
    use Color::*;
    gray(match color {
        Rgb(r, g, b) if r == g && g == b => r,
        Black => 0,
        Reset if bg => 0,
        Reset => 236,
        White => 255,
        DarkGray => 145,
        Gray => 199,
        Green | LightGreen => 252,
        Red | LightRed => 172,
        Cyan | LightCyan => 230,
        Yellow | LightYellow => 218,
        Rgb(r, g, b) => {
            let value = ((u16::from(r) * 3 + u16::from(g) * 6 + u16::from(b)) / 10) as u8;
            if bg { value } else { value.max(145) }
        }
        _ if bg => 54,
        _ => 192,
    })
}

pub(crate) fn local_path(path: &str) -> String {
    use yylva_client::ratchet::terminal_text;
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = std::path::Path::new(path).strip_prefix(home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            terminal_text(&format!("~/{}", rest.display()))
        };
    }
    terminal_text(path)
}

pub(crate) fn too_small(area: ratatui::layout::Rect) -> bool {
    area.width < 18 || area.height < 7
}

pub(crate) fn monochrome(buf: &mut Buffer) {
    for cell in &mut buf.content {
        // A pasted rune or block character is ordinary terminal text.
        if cell.fg == MINT
            && cell.bg == Color::Black
            && matches!(cell.symbol(), "ᛉ" | "█" | "▀" | "▄")
        {
            cell.fg = *ACCENT;
            cell.bg = gray(0);
            continue;
        }
        cell.fg = mono(cell.fg, false);
        cell.bg = mono(cell.bg, true);
        // Prevent unreadable selections after reducing a colored theme.
        if cell.symbol() != " "
            && let (Color::Rgb(f, _, _), Color::Rgb(b, _, _)) = (cell.fg, cell.bg)
            && b > 48
            && f.abs_diff(b) < 85
        {
            cell.fg = gray(if b >= 128 { 0 } else { 255 });
        }
    }
}

pub(crate) fn title(waiting: usize) -> String {
    if waiting == 0 {
        "yylva_".into()
    } else {
        format!("({waiting} waiting) yylva_")
    }
}

pub(crate) struct Screen {
    pub terminal: DefaultTerminal,
    waiting: Option<usize>,
}

impl Screen {
    pub fn begin() -> io::Result<Self> {
        let mut out = io::stdout();
        // xterm saves the previous window title without reading it.
        out.write_all(b"\x1b[22;2t")?;
        let terminal = match ratatui::try_init() {
            Ok(t) => t,
            Err(error) => {
                ratatui::restore();
                let _ = out.write_all(b"\x1b[23;2t");
                return Err(error);
            }
        };
        let screen = Self {
            terminal,
            waiting: None,
        };
        execute!(out, EnableBracketedPaste, EnableFocusChange)?;
        Ok(screen)
    }

    pub fn set_waiting(&mut self, count: usize) -> io::Result<()> {
        if self.waiting != Some(count) {
            execute!(io::stdout(), SetTitle(title(count)))?;
            self.waiting = Some(count);
        }
        Ok(())
    }

    pub fn run_cli(&mut self, args: &[String], workspace: &str) -> io::Result<String> {
        let cli = std::env::current_exe()?.with_file_name("yylva");
        // Return a cooked TTY to the real CLI so its one-time plan approval
        // works unchanged. Never interpolate user text into a shell script.
        execute!(
            io::stdout(),
            DisableFocusChange,
            DisableBracketedPaste,
            ResetColor,
            Show,
            LeaveAlternateScreen
        )?;
        disable_raw_mode()?;
        let mut command = Command::new(cli);
        if !workspace.is_empty() {
            command.current_dir(workspace);
        }
        let result = command.args(args).status();
        let message = match result {
            Ok(status) if status.success() => "Yylva command finished.".into(),
            Ok(status) => format!("Yylva command returned {status}."),
            Err(error) => format!("Could not start matching CLI: {error}"),
        };
        println!("\n{message}  Press Enter to return to chat.");
        io::stdin().read_line(&mut String::new())?;
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableFocusChange
        )?;
        // The shell command may have resized the window. Reset the
        // fullscreen viewport without a cursor-position query, which
        // blocks or fails on PTYs that do not answer terminal reports.
        self.terminal.resize(self.terminal.size()?.into())?;
        self.waiting = None;
        Ok(message)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = execute!(
            out,
            DisableFocusChange,
            DisableBracketedPaste,
            ResetColor,
            Show
        );
        ratatui::restore();
        let _ = out.write_all(b"\x1b[23;2t");
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn title_only_contains_a_count_and_constant_text() {
        assert_eq!(title(0), "yylva_");
        assert_eq!(title(12), "(12 waiting) yylva_");
    }

    #[test]
    fn accent_is_six_hex_digits_and_only_applies_to_the_marks() {
        assert_eq!(parse_accent("#ab12EF"), Color::Rgb(171, 18, 239));
        for value in [
            "",
            "green",
            "#eee",
            "008811",
            "#+00a10",
            "#ff00ff00",
            "#123456\n",
        ] {
            assert_eq!(parse_accent(value), Color::Rgb(94, 234, 140));
        }
        let mut buf = Buffer::empty(Rect::new(0, 0, 9, 1));
        buf.set_string(0, 0, "ᛉ█▀▄x", algiz_style());
        buf.set_string(5, 0, "ᛉ█▀▄", Style::new().fg(Color::Green));
        monochrome(&mut buf);
        for (i, c) in buf.content.iter().enumerate() {
            assert_eq!(c.bg, gray(0));
            if i < 4 {
                assert_eq!(c.fg, *ACCENT);
            } else {
                assert!(matches!(c.fg, Color::Rgb(r,g,b) if r == g && g == b));
            }
        }
    }

    #[test]
    fn colorful_widgets_cannot_restore_the_system_palette() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 2));
        buf.set_string(0, 0, "review", Style::new().fg(Color::Green).bg(Color::Red));
        monochrome(&mut buf);
        assert_eq!(buf[(0, 1)].bg, gray(0));
        for c in buf.content {
            for color in [c.fg, c.bg] {
                assert!(matches!(color,Color::Rgb(r,g,b) if r==g && g==b));
            }
        }
    }
}
