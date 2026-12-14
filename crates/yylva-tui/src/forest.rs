//! A still Algiz in a clearing between moving firs.
use crate::screen;
use ratatui::{Frame, buffer::Buffer, layout::Rect, style::Color};
use std::time::Duration;

const FIR: &[&str] = &[
    "^",
    r"/|\",
    r"./|\.",
    r"/'|'\",
    r"./ | \.",
    r"/^/|\^\",
    r"./'|'\.",
    r"/ /|\ \",
    r"/^./|\.^\",
    r",/' | `\.",
    r"/.' /|\ `.\",
    r"./. /'|`\ .\.",
    r"/^`./`|`\.'^\",
    "|||",
    "/|\\",
];
const PINE: &[&str] = &[
    "^",
    r"/|\",
    r"./|\.",
    r"/'|`\",
    r"./ | \.",
    r"/`/|\`\",
    r". /'|`\ .",
    r"./ /|\ \.",
    r"/`./ | \.'\",
    r"./^`.|.'^\.",
    "||",
    "||",
];
const LARCH: &[&str] = &[
    "^",
    r"/|\",
    r"/'|`\",
    r"./|\.",
    r"/' | `\",
    r"/^/|\^\",
    r"./'|`\.",
    r"/ /|\ \",
    r".`^/ | \^`.",
    "|",
];
const SPRUCE: &[&str] = &[
    "^",
    r"/|\",
    r"./|\.",
    r"/'|`\",
    r"./ | \.",
    r"/`/|\`\",
    r"./ | \.",
    r"/^`.|.'^\",
    "|",
];
const SAPLING: &[&str] = &["^", r"/|\", r"/'|`\", r"./|\.", r"/ | \", r"/^.|.^\", "|"];
const YOUNG: &[&str] = &["^", r"/|\", r"./|\.", r"/'|`\", "|"];
const DISTANT: &[&str] = &["^", r"/|\", "|"];
const TREES: &[&[&str]] = &[FIR, PINE, LARCH, SPRUCE, SAPLING, YOUNG, DISTANT];

// Two vertical pixels per cell keep the arms at 45 degrees in a terminal.
// Each line is centred on the stem, just like the rows of the firs.
const ALGIZ: &[&str] = &[
    "▄█▄     ████     ▄█▄",
    "▀████▄   ████   ▄████▀",
    "▀████▄ ████ ▄████▀",
    "▀████████████▀",
    "▀████████▀",
    "▀████▀",
    "████",
    "████",
    "████",
    "████",
    "████",
];
const MEDIUM: &[&str] = &[
    "▄█▄    ██    ▄█▄",
    "▀██▄  ██  ▄██▀",
    "▀██▄██▄██▀",
    "▀████▀",
    "██",
    "██",
    "██",
    "██",
];
const SMALL: &[&str] = &["▄█▄  ██  ▄█▄", "▀██▄██▄██▀", "▀████▀", "██", "██", "██"];
const TINY: &[&str] = &["▀▄ █ ▄▀", "▀█▀", "█"];

struct Grove<'a> {
    buf: &'a mut Buffer,
    area: Rect,
    time: f64,
    clearing: std::ops::Range<i32>,
}

impl Grove<'_> {
    fn ink(&mut self, x: i32, y: i32, ch: char, tone: u8) {
        if x >= 0 && x < i32::from(self.area.width) && y >= 0 && y < i32::from(self.area.height) {
            self.buf[(self.area.x + x as u16, self.area.y + y as u16)]
                .set_char(ch)
                .set_fg(Color::Rgb(tone, tone, tone))
                .set_bg(Color::Black);
        }
    }

    fn tree(&mut self, x: i32, ground: i32, height: i32, tone: u8) {
        // Pick a shorter tree beside the mark instead of clipping branches
        // as they sway. Trees in the clearing itself have no room.
        let height = if self.clearing.is_empty() {
            height
        } else {
            let room = (self.clearing.start - x).max(x + 1 - self.clearing.end);
            height.min((room - 1) * 2)
        };
        let Some(tree) = TREES.iter().find(|t| t.len() as i32 <= height) else {
            return;
        };
        // A gust travels across the clearing. A shorter, faster ripple
        // breaks synchrony. Quadratic deflection keeps the roots still.
        let phase = self.time * 1.28 - f64::from(x) * 0.097 + f64::from(tone) * 0.004;
        let gust = phase.sin() + 0.39 * (phase * 1.76 + self.time * 0.39).sin();
        for (row, line) in tree.iter().rev().enumerate() {
            let z = row as f64 / (tree.len() - 1) as f64;
            let bend = (z * z * gust * tree.len() as f64 * 0.108).round() as i32;
            let start = x + bend - line.len() as i32 / 2;
            if row > 0 {
                self.ink(start - 1, ground - row as i32, ' ', tone);
                self.ink(start + line.len() as i32, ground - row as i32, ' ', tone);
            }
            for (i, c) in line.chars().enumerate() {
                let light = match c {
                    '|' => tone.saturating_sub(24),
                    '.' | ',' => tone.saturating_sub(34),
                    _ if i > line.len() / 2 => tone.saturating_sub(29),
                    _ => tone,
                };
                self.ink(start + i as i32, ground - row as i32, c, light);
            }
        }
    }

    fn algiz(&mut self, rows: &[&str]) {
        let top = self.area.y + (self.area.height - rows.len() as u16) / 2;
        for (y, line) in rows.iter().enumerate() {
            let left = self.area.x + (self.area.width - line.chars().count() as u16) / 2;
            for (x, ch) in line.chars().enumerate() {
                if ch != ' ' {
                    self.buf[(left + x as u16, top + y as u16)]
                        .set_char(ch)
                        .set_style(screen::algiz_style());
                }
            }
        }
    }
}

pub(crate) fn draw(frame: &mut Frame<'_>, area: Rect, elapsed: Duration) {
    let area = area.intersection(frame.area());
    if area.is_empty() {
        return;
    }
    frame.render_widget(ratatui::widgets::Clear, area);
    frame
        .buffer_mut()
        .set_style(area, ratatui::style::Style::new().bg(Color::Black));
    let w = i32::from(area.width);
    let h = i32::from(area.height);
    let mark = match (w, h) {
        (58.., 13..) => ALGIZ,
        (42.., 10..) => MEDIUM,
        (26.., 7..) => SMALL,
        (16.., 3..) => TINY,
        _ => &[],
    };
    let span = mark
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as i32;
    let edge = (w - span) / 2;
    let mut scene = Grove {
        buf: frame.buffer_mut(),
        area,
        time: elapsed.as_secs_f64(),
        clearing: edge..edge + span,
    };
    let floor = h - 1;
    let ground = b"  .__..    _    ,_  .  __ ";
    for x in 0..w {
        let ch = ground[x as usize % ground.len()];
        scene.ink(x, floor, ch as char, 116);
    }
    // A few needles caught in the breeze, behind the branches.
    if h >= 8 {
        for i in 0..(w + 14) / 15 {
            let t = scene.time * (1.0 + f64::from(i % 3) * 0.13) + f64::from(i * 7);
            let x = (f64::from(i * 17) + t * 1.7).rem_euclid(f64::from(w));
            let y = f64::from(h) - 5.0 - f64::from(i * 7 % (h - 5).min(10)) + t.sin() * 0.7;
            if !scene.clearing.contains(&(x as i32)) {
                scene.ink(x as i32, y as i32, '.', 103);
            }
        }
    }
    let panels = ((w + 49) / 100).max(1);
    for panel in 0..panels {
        let length = w / panels;
        let start = panel * length;
        if length < 26 {
            if mark.is_empty() {
                scene.tree(start + length / 2, floor, h.min(length.max(3)), 231);
            } else {
                let anchor = (edge - 1) / 2;
                scene.tree(anchor, floor, h, 231);
                scene.tree(w - 1 - anchor, floor, h, 205);
            }
            continue;
        }
        let middle = length / 2;
        for side in [0, 1] {
            let at = |x| {
                if side == 0 {
                    start + x
                } else {
                    start + length - 1 - x
                }
            };
            let anchor = (middle / 3 + side * 2).min(middle - 5).min(edge / 2);
            let peak = if side == 0 {
                h.min(15)
            } else {
                h.saturating_sub(2).max(3).min(h)
            };
            let mut x: i32 = 2 + side;
            while x < middle - 7 {
                let far_height = if x < middle * 2 / 3 { 5 } else { 3 };
                if (x - anchor).abs() > 1 {
                    scene.tree(at(x), floor - 1, far_height.min(h - 1), 80);
                }
                x += 5 + (x * 7 + side) % 4;
            }
            if middle >= 26 {
                scene.tree(
                    at(middle - 3 - side),
                    floor - 1,
                    3.min(h - 1),
                    if side == 0 { 114 } else { 92 },
                );
            }
            if anchor >= 12 {
                scene.tree(at(anchor - 10), floor, (7 + side * 2).min(h), 163);
            }
            if anchor >= 19 {
                scene.tree(at(anchor - 17), floor, 5.min(h), 122);
            }
            if anchor + 10 < middle - 5 {
                scene.tree(at(anchor + 10), floor, (9 - 2 * side).min(h), 182);
            }
            if anchor + 18 < middle - 4 {
                scene.tree(at(anchor + 18), floor, 5.min(h), 150);
            }
            scene.tree(at(anchor), floor, peak, 245);
        }
    }
    scene.algiz(mark);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn render(w: u16, h: u16, area: Rect, tick: u64) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| {
                for cell in &mut frame.buffer_mut().content {
                    cell.set_char('#');
                }
                draw(frame, area, Duration::from_millis(tick));
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn trees_stay_ascii_on_black_and_clip_at_every_edge() {
        for (w, h) in [
            (0, 0),
            (1, 1),
            (3, 2),
            (5, 5),
            (21, 9),
            (30, 12),
            (84, 13),
            (100, 16),
            (301, 23),
        ] {
            let rect = Rect::new(1, 1, w, h);
            let image = render(w + 2, h + 2, rect, 1320);
            for y in 0..h + 2 {
                for x in 0..w + 2 {
                    let cell = &image[(x, y)];
                    if x == 0 || x > w || y == 0 || y > h {
                        assert_eq!(cell.symbol(), "#");
                    } else {
                        if matches!(cell.symbol(), "█" | "▀" | "▄") {
                            assert_eq!(cell.fg, Color::Rgb(94, 234, 140));
                        } else {
                            assert!(cell.symbol().is_ascii());
                            assert_ne!(cell.fg, Color::Rgb(94, 234, 140));
                        }
                        assert_ne!(cell.symbol(), "#");
                        assert_eq!(cell.bg, Color::Black);
                    }
                }
            }
        }
        let clipped = render(11, 7, Rect::new(4, 4, 50, 20), 0);
        assert_eq!(clipped[(3, 6)].symbol(), "#");
        assert_eq!(clipped[(10, 6)].bg, Color::Black);
    }

    #[test]
    fn algiz_is_centred_and_still_at_each_scale() {
        let mint = Color::Rgb(94, 234, 140);
        for (w, h, width, height) in [
            (16, 3, 7, 3),
            (21, 9, 7, 3),
            (26, 7, 12, 6),
            (41, 12, 12, 6),
            (42, 10, 16, 8),
            (87, 12, 16, 8),
            (58, 13, 22, 11),
            (88, 16, 22, 11),
            (301, 23, 22, 11),
        ] {
            let area = Rect::new(0, 0, w, h);
            let first = render(w, h, area, 0);
            let gust = render(w, h, area, 1600);
            let left = (w - width) / 2;
            let top = (h - height) / 2;
            let mut bounds = Rect::ZERO;
            for y in 0..h {
                for x in 0..w {
                    if first[(x, y)].fg == mint || gust[(x, y)].fg == mint {
                        assert_eq!(first[(x, y)], gust[(x, y)]);
                        let point = Rect::new(x, y, 1, 1);
                        bounds = if bounds.is_empty() {
                            point
                        } else {
                            bounds.union(point)
                        };
                    }
                }
            }
            assert_eq!(bounds, Rect::new(left, top, width, height));
            for y in top..top + height {
                let stem = &first[(left + width / 2, y)];
                assert_eq!(stem.fg, mint);
                assert_eq!(stem.symbol(), "█");
            }
        }
    }

    #[test]
    fn wind_moves_the_canopy_but_not_the_roots() {
        for (w, h) in [(84, 13), (100, 16)] {
            let area = Rect::new(0, 0, w, h);
            let first = render(w, h, area, 0);
            let gust = render(w, h, area, 1600);
            assert_eq!(first, render(w, h, area, 0));
            let (mut moved, mut roots) = (0, 0);
            for x in 0..w {
                let base = (x, h - 1);
                assert_eq!(first[base], gust[base]);
                roots += usize::from(first[base].symbol() == "|");
                for y in 0..h - 1 {
                    let cell = &first[(x, y)];
                    if cell.symbol() == "^" && gust[(x, y)].symbol() != "^" {
                        moved += 1
                    }
                }
            }
            assert!(roots >= 6 && moved >= 2);
        }
    }
}
