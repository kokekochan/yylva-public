//! G3 Changed-files view for `yylva-tui`: numbered unified diff on the left
//! (~2/3) and filterable nested file tree on the right (~1/3) using
//! `tui-tree-widget`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use std::collections::BTreeMap;
use tui_tree_widget::{Tree, TreeItem, TreeState};
use yylva_client::{Client, ratchet::terminal_text};
use yylva_core::{Diff, DiffFile, DiffRowKind, GitDiffResponse, GitStatusResponse};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Diff,
    Tree,
}

pub struct GitView {
    workspace: String,
    mode: String,
    status: Option<GitStatusResponse>,
    diff: Diff,
    pub filter: String,
    pub filter_active: bool,
    pub focus: Pane,
    pub tree_visible: bool,
    pub tree_state: TreeState<String>,
    active_path: Option<String>,
    pub scroll_y: usize,
    pub scroll_x: u16,
    pub notice: String,
}

impl Default for GitView {
    fn default() -> Self {
        Self::new(
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| ".".to_owned()),
        )
    }
}

const HINT: &str = "Tab pane · / filter · Esc clear · t toggle tree · s stage · m mode";

impl GitView {
    pub fn new(workspace: String) -> Self {
        Self {
            workspace,
            mode: "working".to_owned(),
            status: None,
            diff: Diff {
                tree_hash: String::new(),
                files: Vec::new(),
            },
            filter: String::new(),
            filter_active: false,
            focus: Pane::Tree,
            tree_visible: true,
            tree_state: TreeState::default(),
            active_path: None,
            scroll_y: 0,
            scroll_x: 0,
            notice: HINT.to_owned(),
        }
    }

    /// An integrated review has no workspace or index snapshot to stage against.
    pub(crate) fn for_review(diff: Diff) -> Self {
        let mut view = Self {
            mode: "review".into(),
            focus: Pane::Diff,
            active_path: diff.files.first().map(|file| file.path.clone()),
            diff,
            ..Self::new(String::new())
        };
        view.expand_matches();
        view.restore_selection();
        view
    }

    pub(crate) fn diff(&self) -> &Diff {
        &self.diff
    }

    /// The API uses zero for file comments. Never infer a line from a hunk
    /// header or a file hidden by a filter or collapsed directory.
    pub(crate) fn comment_target(&self) -> Option<(&str, u32)> {
        let file = self.target_file()?;
        let line = (self.focus == Pane::Diff)
            .then(|| file.rows.get(self.scroll_y))
            .flatten()
            .and_then(|row| row.new_line.or(row.old_line))
            .unwrap_or_default();
        Some((&file.path, line))
    }

    pub fn open(&mut self, client: &Client) {
        self.reload(client, true);
    }

    pub fn refresh(&mut self, client: &Client) {
        self.reload(client, false);
    }

    fn reload(&mut self, client: &Client, initial: bool) {
        let snapshot = client.git_status(&self.workspace).and_then(|status| {
            client
                .git_diff(&self.workspace, &self.mode)
                .map(|diff| (status, diff))
        });
        self.install_snapshot(snapshot, initial);
    }

    // Treat status and diff as a single snapshot. Never combine a successful
    // request with the previous response from the other endpoint.
    fn install_snapshot(
        &mut self,
        snapshot: Result<(GitStatusResponse, GitDiffResponse), String>,
        initial: bool,
    ) {
        let snapshot = snapshot.and_then(|(status, response)| {
            if status.root.is_empty()
                || status.head.is_empty()
                || status.index_hash.is_empty()
                || status.root != response.root
                || status.head != response.head
                || status.branch != response.branch
                || status.index_hash != response.diff.tree_hash
                || self.mode != response.mode
            {
                return Err("Snapshot changed during refresh".to_owned());
            }
            Ok((status, response.diff))
        });

        match snapshot {
            Ok((status, diff)) => {
                self.status = Some(status);
                self.diff = diff;
                self.notice = HINT.to_owned();
                if initial {
                    self.expand_matches();
                    self.active_path = self.diff.files.first().map(|f| f.path.clone());
                    self.restore_selection();
                } else if let Some(path) = &self.active_path
                    && !self.diff.files.iter().any(|file| file.path == *path)
                {
                    self.active_path = None;
                    self.tree_state.select(Vec::new());
                    self.notice = "File disappeared. Select another file.".to_owned();
                }
            }
            Err(error) => {
                self.status = None;
                self.diff.files.clear();
                self.diff.tree_hash.clear();
                self.active_path = None;
                self.tree_state.select(Vec::new());
                self.notice = format!("Git unavailable: {error}");
            }
        }
    }

    pub fn toggle_mode(&mut self, client: &Client) {
        self.mode = match self.mode.as_str() {
            "working" => "staged".to_owned(),
            "staged" => "all".to_owned(),
            _ => "working".to_owned(),
        };
        self.scroll_y = 0;
        self.scroll_x = 0;
        self.open(client);
    }

    fn stage_target(&self) -> Option<(&DiffFile, &GitStatusResponse)> {
        if self.mode == "staged" {
            return None;
        }
        Some((self.target_file()?, self.status.as_ref()?))
    }

    fn target_file(&self) -> Option<&DiffFile> {
        let file = self.active_file()?;
        if self.filter_active
            || file.path.is_empty()
            || file.path.contains(char::REPLACEMENT_CHARACTER)
            || file.path.chars().any(|c| {
                c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        {
            return None;
        }
        Some(file)
    }

    pub fn stage_active(&mut self, client: &Client) {
        let Some((file, status)) = self.stage_target() else {
            self.notice = "Select a file in Working or All to stage".to_owned();
            return;
        };
        let path = file.path.clone();
        let result = client.git_stage(
            &status.root,
            std::slice::from_ref(&path),
            Some(&status.head),
            Some(&status.index_hash),
            "",
        );
        self.refresh(client);
        if self.status.is_some() {
            self.notice = match result {
                Ok(res) => format!("staged {path}: {}", res.detail),
                Err(err) => format!("stage failed: {err}"),
            };
        }
    }

    fn expand_matches(&mut self) {
        // A search should expose the matching leaves without turning one
        // of them into a new stage target. Bound the initial expansion of
        // large trees. Selection always opens its own ancestors separately.
        let query = self.filter.trim().to_lowercase();
        for file in self
            .diff
            .files
            .iter()
            .filter(|f| query.is_empty() || f.path.to_lowercase().contains(&query))
            .take(128)
        {
            let mut parents = Vec::new();
            if let Some((dir, _)) = file.path.rsplit_once('/') {
                for name in dir.split('/') {
                    parents.push(name.to_owned());
                    self.tree_state.open(parents.clone());
                }
            }
        }
    }

    fn restore_selection(&mut self) {
        if let Some(ref path) = self.active_path {
            let ident = path_identifier(path);
            for prefix_len in 1..ident.len() {
                self.tree_state.open(ident[..prefix_len].to_vec());
            }
            self.tree_state.select(ident);
        } else {
            self.tree_state.select(Vec::new());
        }
    }

    pub fn filtered_files(&self) -> Vec<&DiffFile> {
        let q = self.filter.trim().to_lowercase();
        if q.is_empty() {
            self.diff.files.iter().collect()
        } else {
            self.diff
                .files
                .iter()
                .filter(|f| f.path.to_lowercase().contains(&q))
                .collect()
        }
    }

    pub fn build_tree_items(&self) -> Vec<TreeItem<'static, String>> {
        let files = self.filtered_files();
        build_nested_tree(&files)
    }

    fn active_file(&self) -> Option<&DiffFile> {
        let path = self.active_path.as_ref()?;
        let selected = self.tree_state.selected();
        if selected != path_identifier(path)
            || !(1..selected.len()).all(|i| self.tree_state.opened().contains(&selected[..i]))
        {
            return None;
        }
        self.filtered_files().into_iter().find(|f| &f.path == path)
    }

    pub fn select_from_tree(&mut self) {
        let selected = self.tree_state.selected();
        self.active_path = selected.split_last().and_then(|(leaf, parents)| {
            let name = leaf.strip_prefix('/')?;
            let mut path = parents.join("/");
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(name);
            self.filtered_files()
                .iter()
                .any(|f| f.path == path)
                .then_some(path)
        });
        self.scroll_y = 0;
        self.scroll_x = 0;
    }

    pub fn clear_filter(&mut self) {
        self.filter.clear();
        self.filter_active = false;
        self.restore_selection();
    }

    pub(crate) fn paste(&mut self, text: &str) {
        if self.filter_active {
            self.filter.push_str(&terminal_text(text));
            self.expand_matches();
        }
    }

    /// Shared, read-only navigation. The caller handles mutations and app shortcuts.
    pub(crate) fn browse_key(&mut self, key: KeyEvent) -> bool {
        use KeyCode::*;
        if self.filter_active {
            match key.code {
                Esc => self.clear_filter(),
                Enter => {
                    self.filter_active = false;
                    if self.mode == "review" && self.active_file().is_none() {
                        self.active_path = self.filtered_files().first().map(|f| f.path.clone());
                        self.restore_selection();
                        self.scroll_y = 0;
                        self.scroll_x = 0;
                    }
                }
                Backspace => {
                    self.filter.pop();
                    self.expand_matches();
                }
                Char(c)
                    if !c.is_control()
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.filter.push(c);
                    self.expand_matches();
                }
                _ => {}
            }
            return true;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return false;
        }
        match key.code {
            Tab | BackTab => {
                self.focus = if self.focus == Pane::Tree && self.tree_visible {
                    Pane::Diff
                } else {
                    self.tree_visible = true;
                    Pane::Tree
                };
            }
            Char('/') => {
                self.focus = Pane::Tree;
                self.tree_visible = true;
                self.filter_active = true;
            }
            Esc if !self.filter.is_empty() => self.clear_filter(),
            Char('t') => {
                self.tree_visible = !self.tree_visible;
                self.focus = if self.tree_visible {
                    Pane::Tree
                } else {
                    Pane::Diff
                };
            }
            code if self.focus == Pane::Tree => {
                match code {
                    Enter | Right if self.active_file().is_some() => {
                        self.focus = Pane::Diff;
                        return true;
                    }
                    Enter => self.tree_state.toggle_selected(),
                    Left => self.tree_state.key_left(),
                    Right => self.tree_state.key_right(),
                    Up | Char('k') => self.tree_state.key_up(),
                    Down | Char('j') => self.tree_state.key_down(),
                    Home => self.tree_state.select_first(),
                    End => self.tree_state.select_last(),
                    PageUp => self
                        .tree_state
                        .select_relative(|i| i.unwrap_or_default().saturating_sub(10)),
                    PageDown => self
                        .tree_state
                        .select_relative(|i| i.unwrap_or_default().saturating_add(10)),
                    _ => return false,
                };
                self.select_from_tree();
            }
            Left => self.scroll_x = self.scroll_x.saturating_sub(4),
            Right => self.scroll_x = self.scroll_x.saturating_add(4),
            code => {
                let last = self
                    .active_file()
                    .map_or(0, |f| row_count(f).saturating_sub(1));
                self.scroll_y = match code {
                    Up | Char('k') => self.scroll_y.saturating_sub(1),
                    Down | Char('j') => self.scroll_y.saturating_add(1),
                    PageUp => self.scroll_y.saturating_sub(10),
                    PageDown => self.scroll_y.saturating_add(10),
                    Home => 0,
                    End => last,
                    _ => return false,
                }
                .min(last);
            }
        }
        true
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let wide = area.width >= 90;
        let show_tree = self.tree_visible && (wide || self.focus == Pane::Tree);
        let show_diff = wide || !show_tree;

        if show_diff && show_tree {
            let panes = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(67), Constraint::Percentage(33)])
                .split(area);
            self.draw_diff_pane(frame, panes[0]);
            self.draw_tree_pane(frame, panes[1]);
        } else if show_diff {
            self.draw_diff_pane(frame, area);
        } else {
            self.draw_tree_pane(frame, area);
        }
    }

    fn draw_diff_pane(&self, frame: &mut Frame<'_>, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(3)])
            .split(area);

        let border_style = if self.focus == Pane::Diff {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };

        if let Some(file) = self.active_file() {
            let path = terminal_text(&file.path);
            let (parent, name) = split_parent_name(&path);
            let mut header_spans = vec![
                Span::styled(file_icon(&file.path), Style::default().fg(Color::Cyan)),
                Span::raw(" "),
            ];
            if !parent.is_empty() {
                header_spans.push(Span::styled(
                    format!("{parent}/"),
                    Style::default().fg(Color::DarkGray),
                ));
            }
            header_spans.push(Span::styled(
                name.to_owned(),
                Style::default().add_modifier(Modifier::BOLD),
            ));
            header_spans.push(Span::raw("  "));
            if file.is_binary {
                header_spans.push(Span::styled("Binary", Style::default().fg(Color::Yellow)));
            } else {
                header_spans.push(Span::styled(
                    format!("+{}", file.additions),
                    Style::default().fg(Color::Green),
                ));
                header_spans.push(Span::raw(" "));
                header_spans.push(Span::styled(
                    format!("-{}", file.deletions),
                    Style::default().fg(Color::Red),
                ));
            }
            let header = Paragraph::new(Line::from(header_spans)).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(border_style)
                    .title(format!("Diff ({})", self.mode)),
            );
            frame.render_widget(header, chunks[0]);

            // Only style visible rows, even in a very large integrated patch.
            let height = usize::from(chunks[1].height.saturating_sub(2));
            let review = self.mode == "review";
            let top = self
                .scroll_y
                .saturating_sub(if review { height / 2 } else { 0 })
                .min(row_count(file).saturating_sub(height));
            let mut gutter = Vec::with_capacity(height);
            let mut backgrounds = Vec::with_capacity(height);
            let mut lines: Vec<Line<'static>> = file
                .rows
                .iter()
                .enumerate()
                .skip(top)
                .take(height)
                .map(|(index, row)| {
                    let old_num = row
                        .old_line
                        .map(|n| format!("{n:>4}"))
                        .unwrap_or_else(|| "    ".to_owned());
                    let new_num = row
                        .new_line
                        .map(|n| format!("{n:>4}"))
                        .unwrap_or_else(|| "    ".to_owned());
                    let (marker, bg, fg) = match row.kind {
                        DiffRowKind::Addition => ("+", Color::Rgb(42, 42, 42), Color::White),
                        DiffRowKind::Deletion => ("-", Color::Rgb(24, 24, 24), Color::Gray),
                        DiffRowKind::Hunk => (" ", Color::Rgb(17, 17, 17), Color::DarkGray),
                        DiffRowKind::Binary => ("!", Color::Reset, Color::Yellow),
                        DiffRowKind::Meta => ("\\", Color::Reset, Color::DarkGray),
                        DiffRowKind::Context => (" ", Color::Reset, Color::Gray),
                    };
                    let mut spans = Vec::new();
                    if review {
                        spans.push(if index == self.scroll_y && self.focus == Pane::Diff {
                            Span::raw("› ").bold()
                        } else {
                            Span::raw("  ")
                        });
                    }
                    spans.extend([
                        Span::styled(
                            format!("{old_num} {new_num} "),
                            Style::default().fg(Color::DarkGray).bg(bg),
                        ),
                        Span::styled(format!("{marker} "), Style::default().fg(fg).bg(bg)),
                    ]);
                    gutter.push(Line::from(spans));
                    backgrounds.push(bg);
                    let mut spans = Vec::new();
                    let text = terminal_text(&row.text);
                    if row.spans.is_empty() {
                        spans.push(Span::styled(
                            text,
                            Style::default()
                                .fg(if matches!(row.kind, DiffRowKind::Hunk) {
                                    Color::Cyan
                                } else {
                                    Color::White
                                })
                                .bg(bg),
                        ));
                    } else {
                        let chars: Vec<char> = text.chars().collect();
                        let mut cursor = 0usize;
                        for s in &row.spans {
                            let start = (s.start as usize).min(chars.len());
                            let end = (s.end as usize).min(chars.len());
                            if start > cursor {
                                let plain: String = chars[cursor..start].iter().collect();
                                spans.push(Span::styled(
                                    plain,
                                    Style::default().fg(Color::White).bg(bg),
                                ));
                            }
                            if end > start {
                                let seg: String = chars[start..end].iter().collect();
                                spans.push(Span::styled(
                                    seg,
                                    Style::default().fg(syntax_color(&s.kind)).bg(bg),
                                ));
                                cursor = end;
                            }
                        }
                        if cursor < chars.len() {
                            let tail: String = chars[cursor..].iter().collect();
                            spans
                                .push(Span::styled(tail, Style::default().fg(Color::White).bg(bg)));
                        }
                    }
                    Line::from(spans)
                })
                .collect();

            // Mode changes, pure renames and older artifacts can have a patch
            // without hunk rows. Keep this evidence visible during review.
            if file.rows.is_empty() {
                if file.is_binary {
                    lines.push(Line::raw("Binary file differs"));
                } else if file.patch.is_empty() {
                    lines.push(Line::raw("No text hunks"));
                } else {
                    lines.extend(
                        file.patch
                            .lines()
                            .skip(top)
                            .take(height)
                            .map(|s| Line::raw(terminal_text(s))),
                    );
                }
            }
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(border_style);
            let inner = block.inner(chunks[1]);
            frame.render_widget(block, chunks[1]);
            // Keep signs and old/new line numbers in place on long lines.
            // Tint the whole row so empty additions and deletions are visible.
            let width = gutter.iter().map(Line::width).max().unwrap_or(0) as u16;
            let [numbers, code] =
                Layout::horizontal([Constraint::Length(width), Constraint::Min(0)]).areas(inner);
            frame.render_widget(Paragraph::new(gutter), numbers);
            frame.render_widget(Paragraph::new(lines).scroll((0, self.scroll_x)), code);
            for (row, bg) in backgrounds.into_iter().enumerate() {
                if bg != Color::Reset {
                    frame.buffer_mut().set_style(
                        Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
                        Style::default().bg(bg),
                    );
                }
            }
        } else {
            let empty_msg = if self.diff.files.is_empty() {
                "No changed files in this workspace."
            } else {
                "Select a file from Changed files."
            };
            let header = Paragraph::new("Changed files").block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(border_style),
            );
            let body = Paragraph::new(empty_msg).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(border_style),
            );
            frame.render_widget(header, chunks[0]);
            frame.render_widget(body, chunks[1]);
        }
    }

    fn draw_tree_pane(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(3)])
            .split(area);

        let border_style = if self.focus == Pane::Tree {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };

        let filter_text = if self.filter.is_empty() && !self.filter_active {
            "Filter files…".to_owned()
        } else if self.filter_active {
            format!("{}▏", self.filter)
        } else {
            self.filter.clone()
        };
        let filter_box = Paragraph::new(filter_text)
            .style(if self.filter.is_empty() && !self.filter_active {
                Style::default().fg(Color::DarkGray)
            } else {
                Style::default().fg(Color::White)
            })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(if self.filter_active {
                        Style::default().fg(Color::Yellow)
                    } else {
                        border_style
                    })
                    .title("Filter"),
            );
        frame.render_widget(filter_box, chunks[0]);

        let items = self.build_tree_items();
        if items.is_empty() {
            let msg = if self.diff.files.is_empty() {
                "No changes"
            } else {
                "No files match filter"
            };
            let empty = Paragraph::new(msg).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(border_style)
                    .title("Changed files"),
            );
            frame.render_widget(empty, chunks[1]);
            return;
        }

        if let Ok(tree) = Tree::new(&items) {
            let widget = tree
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(border_style)
                        .title(format!("Changed files ({})", self.filtered_files().len())),
                )
                .highlight_symbol("› ")
                .highlight_style(
                    Style::default()
                        .bg(Color::Rgb(36, 46, 62))
                        .add_modifier(Modifier::BOLD),
                );
            frame.render_stateful_widget(widget, chunks[1], &mut self.tree_state);
        }
    }
}

fn row_count(file: &DiffFile) -> usize {
    if file.rows.is_empty() && !file.is_binary {
        file.patch.lines().count()
    } else {
        file.rows.len()
    }
}

fn syntax_color(kind: &str) -> Color {
    match kind {
        "keyword" => Color::Magenta,
        "string" => Color::LightGreen,
        "number" | "boolean" | "constant" => Color::Yellow,
        "comment" => Color::DarkGray,
        "type" | "constructor" => Color::Cyan,
        "function" | "property" | "attribute" => Color::LightBlue,
        _ => Color::White,
    }
}

fn file_icon(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        "[TS]"
    } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
        "[YML]"
    } else if lower.ends_with(".rs") {
        "[RS]"
    } else if lower.ends_with(".svg") || lower.ends_with(".png") {
        "[IMG]"
    } else {
        "[F]"
    }
}

fn split_parent_name(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", path),
    }
}

fn path_identifier(path: &str) -> Vec<String> {
    let mut parts: Vec<_> = path.split('/').map(str::to_owned).collect();
    if let Some(name) = parts.last_mut() {
        *name = leaf_id(name);
    }
    parts
}

// Replacing a file with a directory can put both "src" and "src/main"
// in the same diff. A slash cannot occur inside a path component.
fn leaf_id(name: &str) -> String {
    format!("/{name}")
}

#[derive(Default)]
struct FolderNode<'a> {
    folders: BTreeMap<String, FolderNode<'a>>,
    files: Vec<(String, &'a DiffFile)>,
}

fn build_nested_tree(files: &[&DiffFile]) -> Vec<TreeItem<'static, String>> {
    let mut root = FolderNode::default();
    for file in files {
        let parts: Vec<&str> = file.path.split('/').collect();
        let mut node = &mut root;
        for dir in &parts[..parts.len().saturating_sub(1)] {
            node = node.folders.entry((*dir).to_owned()).or_default();
        }
        let name = parts
            .last()
            .copied()
            .unwrap_or(file.path.as_str())
            .to_owned();
        node.files.push((name, *file));
    }
    folder_to_items(&root)
}

fn folder_to_items(node: &FolderNode<'_>) -> Vec<TreeItem<'static, String>> {
    let mut out = Vec::new();
    for (dir_name, child) in &node.folders {
        let children = folder_to_items(child);
        if let Ok(item) = TreeItem::new(
            dir_name.clone(),
            Line::styled(terminal_text(dir_name), Style::default().fg(Color::Blue)),
            children,
        ) {
            out.push(item);
        }
    }
    for (file_name, file) in &node.files {
        let badge = terminal_text(&file.status).chars().next().unwrap_or('M');
        let badge_color = match badge {
            'A' => Color::Green,
            'D' => Color::Red,
            'R' => Color::Cyan,
            _ => Color::Yellow,
        };
        let mut spans = vec![
            Span::styled(format!("[{badge}] "), Style::default().fg(badge_color)),
            Span::raw(terminal_text(file_name)),
            Span::raw(" "),
        ];
        if file.is_binary {
            spans.push(Span::styled("Binary", Style::default().fg(Color::Yellow)));
        } else {
            spans.push(Span::styled(
                format!("+{}", file.additions),
                Style::default().fg(Color::Green),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                format!("-{}", file.deletions),
                Style::default().fg(Color::Red),
            ));
        }
        out.push(TreeItem::new_leaf(leaf_id(file_name), Line::from(spans)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use yylva_core::DiffRow;

    fn snapshot() -> (GitStatusResponse, GitDiffResponse) {
        let status = GitStatusResponse {
            root: "/repo".into(),
            branch: "feature".into(),
            default_branch: "main".into(),
            head: "head".into(),
            index_hash: "abc".into(),
            dirty: true,
            ahead: 0,
            behind: 0,
            entries: vec![],
        };
        let response = GitDiffResponse {
            root: status.root.clone(),
            branch: status.branch.clone(),
            head: status.head.clone(),
            mode: "working".into(),
            diff: sample_diff(),
        };
        (status, response)
    }

    #[test]
    fn unavailable_or_inconsistent_snapshot_disables_stage() {
        let mut view = GitView::new("/repo".into());
        let (status, mut response) = snapshot();
        view.install_snapshot(Ok(snapshot()), true);
        assert!(view.stage_target().is_some());
        response.diff.tree_hash = "stale".into();
        view.install_snapshot(Ok((status, response)), false);
        assert!(view.stage_target().is_none());
        assert!(view.diff.files.is_empty());
        view.install_snapshot(Ok(snapshot()), true);
        view.install_snapshot(Err("offline".into()), false);
        assert!(view.stage_target().is_none());
        assert!(view.active_path.is_none());
        view.mode = "staged".into();
        view.install_snapshot(Ok(snapshot()), true);
        assert!(view.status.is_none());
    }

    #[test]
    fn ambiguous_names_and_staged_view_are_not_stage_targets() {
        let mut view = GitView::new("/repo".into());
        for path in ["bad\u{fffd}name", "bad\u{202e}name", "bad\nname"] {
            let (status, mut response) = snapshot();
            response.diff.files[0].path = path.into();
            view.install_snapshot(Ok((status, response)), true);
            assert!(view.stage_target().is_none());
        }
        let (status, mut response) = snapshot();
        view.mode = "staged".into();
        response.mode = view.mode.clone();
        view.install_snapshot(Ok((status, response)), true);
        assert!(view.active_file().is_some());
        assert!(view.stage_target().is_none());
    }

    #[test]
    fn vanished_selection_never_targets_its_neighbour() {
        let mut view = GitView::new("/repo".into());
        view.install_snapshot(Ok(snapshot()), true);
        let (status, mut response) = snapshot();
        response.diff.files.remove(0);
        view.install_snapshot(Ok((status, response)), false);
        view.install_snapshot(Ok(snapshot()), false);
        assert!(view.stage_target().is_none());
        assert!(view.tree_state.selected().is_empty());
    }

    #[test]
    fn staging_tracks_the_visible_file_and_never_a_folder() {
        let mut view = GitView::new("/repo".into());
        let (status, mut response) = snapshot();
        response.diff.files[0].path = "src/🐦.ts".into();
        view.install_snapshot(Ok((status, response)), true);
        assert_eq!(view.stage_target().unwrap().0.path, "src/🐦.ts");
        view.filter = "main".into();
        assert!(view.stage_target().is_none());
        view.clear_filter();
        assert!(view.stage_target().is_some());
        view.tree_state.key_left();
        assert!(view.stage_target().is_none());
        view.select_from_tree();
        assert!(view.active_file().is_none());
    }

    fn sample_diff() -> Diff {
        Diff {
            tree_hash: "abc".to_owned(),
            files: vec![
                DiffFile {
                    path: ".github/workflows/deploy-pages.yml".to_owned(),
                    old_path: None,
                    status: "A".to_owned(),
                    additions: 60,
                    deletions: 0,
                    is_binary: false,
                    patch: String::new(),
                    rows: vec![DiffRow {
                        kind: DiffRowKind::Addition,
                        old_line: None,
                        new_line: Some(1),
                        text: "name: Deploy".to_owned(),
                        spans: Vec::new(),
                    }],
                },
                DiffFile {
                    path: "src/main.ts".to_owned(),
                    old_path: None,
                    status: "M".to_owned(),
                    additions: 3,
                    deletions: 1,
                    is_binary: false,
                    patch: String::new(),
                    rows: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn filter_preserves_ancestor_folders_and_restores_selection() {
        let mut view = GitView::new("/tmp/alpha".to_owned());
        view.install_snapshot(Ok(snapshot()), true);
        assert_eq!(
            view.active_path.as_deref(),
            Some(".github/workflows/deploy-pages.yml")
        );

        view.filter = "deploy".to_owned();
        let items = view.build_tree_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].identifier(), ".github");
        assert_eq!(items[0].children().len(), 1);
        assert_eq!(items[0].children()[0].identifier(), "workflows");
        assert_eq!(
            items[0].children()[0].children()[0].identifier(),
            &leaf_id("deploy-pages.yml")
        );

        view.filter = "nomatch".to_owned();
        assert!(view.build_tree_items().is_empty());

        view.clear_filter();
        assert_eq!(
            view.active_path.as_deref(),
            Some(".github/workflows/deploy-pages.yml")
        );
    }

    #[test]
    fn review_uses_numbered_rows_and_never_targets_hidden_files() {
        use KeyCode::*;
        let mut view = GitView::for_review(sample_diff());
        assert_eq!(view.diff().tree_hash, "abc");
        assert_eq!(
            view.comment_target(),
            Some((".github/workflows/deploy-pages.yml", 1))
        );
        assert!(view.stage_target().is_none());
        assert!(!view.browse_key(Char('s').into()));
        assert!(view.browse_key(Char('/').into()));
        view.paste("main");
        assert!(view.comment_target().is_none());
        view.browse_key(Enter.into());
        assert_eq!(view.comment_target(), Some(("src/main.ts", 0)));
        view.browse_key(Left.into());
        assert!(view.comment_target().is_none());
        view.browse_key(Esc.into());
        assert!(view.filter.is_empty());
        assert!(!view.browse_key(Esc.into()));
    }

    #[test]
    fn file_to_directory_replacement_keeps_both_paths_inspectable() {
        let mut diff = sample_diff();
        diff.files[0].path = "src".into();
        let mut view = GitView::for_review(diff);
        assert!(Tree::new(&view.build_tree_items()).is_ok());
        assert_eq!(view.comment_target(), Some(("src", 1)));
        view.tree_state.select(vec!["src".into()]);
        view.select_from_tree();
        assert!(view.comment_target().is_none());
        view.tree_state.open(vec!["src".into()]);
        view.tree_state.select(path_identifier("src/main.ts"));
        view.select_from_tree();
        assert_eq!(view.comment_target(), Some(("src/main.ts", 0)));
    }

    #[test]
    fn numbered_gutter_survives_horizontal_scrolling_and_tint_fills_the_row() {
        let mut view = GitView::for_review(sample_diff());
        view.scroll_x = 5;
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(64, 12)).unwrap();
        let result = terminal
            .draw(|frame| view.draw(frame, frame.area()))
            .unwrap();
        let row = (0..64)
            .map(|x| result.buffer[(x, 4)].symbol())
            .collect::<String>();
        assert!(row.contains("1 + ") && row.contains("Deploy") && !row.contains("name:"));
        assert_eq!(result.buffer[(61, 4)].bg, Color::Rgb(42, 42, 42));
    }

    #[test]
    fn opening_a_filter_reveals_matching_leaves_without_retargeting_writes() {
        let mut view = GitView::new("/repo".into());
        view.install_snapshot(Ok(snapshot()), true);
        assert!(view.tree_state.opened().contains(&vec!["src".to_owned()]));
        view.tree_state.close(&["src".to_owned()]);
        view.browse_key(KeyCode::Char('/').into());
        view.paste("main.ts");
        assert!(view.tree_state.opened().contains(&vec!["src".to_owned()]));
        view.browse_key(KeyCode::Enter.into());
        assert!(view.stage_target().is_none());
        view.tree_state.select(path_identifier("src/main.ts"));
        view.select_from_tree();
        assert_eq!(view.stage_target().unwrap().0.path, "src/main.ts");
    }

    #[test]
    fn applying_a_filter_never_retargets_a_stage() {
        let mut view = GitView::new("/repo".into());
        view.install_snapshot(Ok(snapshot()), true);
        view.browse_key(KeyCode::Char('/').into());
        view.paste("main");
        view.browse_key(KeyCode::Enter.into());
        assert!(view.stage_target().is_none());
        view.browse_key(KeyCode::Esc.into());
        assert_eq!(
            view.stage_target().unwrap().0.path,
            ".github/workflows/deploy-pages.yml"
        );
    }
}
