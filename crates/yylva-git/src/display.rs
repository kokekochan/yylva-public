//! Structured diff row mapping, NUL-delimited Git metadata parsing, and
//! bounded Tree-sitter syntax highlighting for YAML and TypeScript files.

use std::sync::OnceLock;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};
use yylva_core::{Diff, DiffFile, DiffRow, DiffRowKind, SyntaxSpan};

const MAX_HIGHLIGHT_BYTES: usize = 128 * 1024;
const MAX_HIGHLIGHT_LINE_BYTES: usize = 4096;

const HIGHLIGHT_NAMES: &[&str] = &[
    "attribute",
    "boolean",
    "comment",
    "constant",
    "constant.builtin",
    "constructor",
    "escape",
    "function",
    "function.builtin",
    "function.method",
    "keyword",
    "number",
    "operator",
    "property",
    "punctuation",
    "punctuation.bracket",
    "punctuation.delimiter",
    "punctuation.special",
    "string",
    "string.special",
    "tag",
    "type",
    "type.builtin",
    "variable",
    "variable.builtin",
    "variable.parameter",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LanguageKind {
    TypeScript,
    Yaml,
}

fn detect_language(path: &str) -> Option<LanguageKind> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".mts")
        || lower.ends_with(".cts")
    {
        Some(LanguageKind::TypeScript)
    } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
        Some(LanguageKind::Yaml)
    } else {
        None
    }
}

const TS_EXTRA_HIGHLIGHTS: &str = r#"
["const" "let" "var" "function" "return" "export" "import" "from" "if" "else" "for" "while" "async" "await" "interface" "type" "class" "new"] @keyword
(string) @string
(number) @number
(comment) @comment
(true) @boolean
(false) @boolean
"#;

fn highlight_config(kind: LanguageKind) -> Option<&'static HighlightConfiguration> {
    static TYPESCRIPT: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    static YAML: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
    let cache = match kind {
        LanguageKind::TypeScript => &TYPESCRIPT,
        LanguageKind::Yaml => &YAML,
    };
    cache.get_or_init(|| compile_highlights(kind)).as_ref()
}

fn compile_highlights(kind: LanguageKind) -> Option<HighlightConfiguration> {
    let mut config = match kind {
        LanguageKind::TypeScript => {
            let query = format!(
                "{}\n{}",
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
                TS_EXTRA_HIGHLIGHTS
            );
            HighlightConfiguration::new(
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                "typescript",
                &query,
                "",
                "",
            )
            .ok()?
        }
        LanguageKind::Yaml => HighlightConfiguration::new(
            tree_sitter_yaml::LANGUAGE.into(),
            "yaml",
            tree_sitter_yaml::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok()?,
    };
    config.configure(HIGHLIGHT_NAMES);
    Some(config)
}

fn highlight_line_spans(
    highlighter: &mut Highlighter,
    config: &HighlightConfiguration,
    text: &str,
) -> Vec<SyntaxSpan> {
    if text.is_empty() || text.len() > MAX_HIGHLIGHT_LINE_BYTES {
        return Vec::new();
    }
    let Ok(events) = highlighter.highlight(config, text.as_bytes(), None, |_| None) else {
        return Vec::new();
    };

    // Map byte offsets in `text` to char indices so both Rust and QML JS can slice directly.
    let mut byte_to_char: Vec<(usize, u32)> = text
        .char_indices()
        .enumerate()
        .map(|(ci, (bi, _))| (bi, ci as u32))
        .collect();
    byte_to_char.push((text.len(), text.chars().count() as u32));
    let char_offset = |byte_idx: usize| -> u32 {
        match byte_to_char.binary_search_by_key(&byte_idx, |(b, _)| *b) {
            Ok(i) => byte_to_char[i].1,
            Err(i) => byte_to_char.get(i).map(|(_, c)| *c).unwrap_or(0),
        }
    };

    let mut stack: Vec<&'static str> = Vec::new();
    let mut spans = Vec::new();
    for event in events {
        let Ok(event) = event else {
            break;
        };
        match event {
            HighlightEvent::HighlightStart(h) => {
                if let Some(name) = HIGHLIGHT_NAMES.get(h.0) {
                    stack.push(name);
                }
            }
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                if let Some(kind) = stack.last() {
                    let s = char_offset(start);
                    let e = char_offset(end);
                    if e > s {
                        let base = kind.split('.').next().unwrap_or(kind);
                        spans.push(SyntaxSpan {
                            start: s,
                            end: e,
                            kind: base.to_owned(),
                        });
                    }
                }
            }
        }
    }
    spans
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32)> {
    // Format: @@ -old_start[,old_count] +new_start[,new_count] @@ ...
    let rest = line.strip_prefix("@@ -")?;
    let (old_part, after_old) = rest.split_once(" +")?;
    let (new_part, _) = after_old.split_once(" @@")?;
    let old_start = old_part.split(',').next()?.parse::<u32>().ok()?;
    let new_start = new_part.split(',').next()?.parse::<u32>().ok()?;
    Some((old_start, new_start))
}

/// Build numbered display rows and bounded syntax spans for a single file patch.
pub fn build_diff_rows(path: &str, patch: &str, is_binary: bool) -> Vec<DiffRow> {
    if is_binary {
        return vec![DiffRow {
            kind: DiffRowKind::Binary,
            old_line: None,
            new_line: None,
            text: "Binary file differs".to_owned(),
            spans: Vec::new(),
        }];
    }
    if patch.is_empty() {
        return Vec::new();
    }

    let config = if patch.len() <= MAX_HIGHLIGHT_BYTES {
        detect_language(path).and_then(highlight_config)
    } else {
        None
    };
    let mut highlighter = Highlighter::new();

    let mut rows = Vec::new();
    let mut old_line: u32 = 0;
    let mut new_line: u32 = 0;
    let mut in_hunk = false;

    for raw in patch.lines() {
        if raw.starts_with("Binary files ") || raw == "GIT binary patch" {
            return vec![DiffRow {
                kind: DiffRowKind::Binary,
                old_line: None,
                new_line: None,
                text: "Binary file differs".to_owned(),
                spans: Vec::new(),
            }];
        }
        if raw.starts_with("@@ ") {
            if let Some((o, n)) = parse_hunk_header(raw) {
                old_line = o;
                new_line = n;
                in_hunk = true;
            }
            rows.push(DiffRow {
                kind: DiffRowKind::Hunk,
                old_line: None,
                new_line: None,
                text: raw.to_owned(),
                spans: Vec::new(),
            });
            continue;
        }
        if !in_hunk {
            continue;
        }
        if raw.starts_with("\\ No newline at end of file") {
            rows.push(DiffRow {
                kind: DiffRowKind::Meta,
                old_line: None,
                new_line: None,
                text: raw.to_owned(),
                spans: Vec::new(),
            });
            continue;
        }
        if let Some(content) = raw.strip_prefix('+') {
            let spans = config
                .map(|c| highlight_line_spans(&mut highlighter, c, content))
                .unwrap_or_default();
            rows.push(DiffRow {
                kind: DiffRowKind::Addition,
                old_line: None,
                new_line: Some(new_line),
                text: content.to_owned(),
                spans,
            });
            new_line = new_line.saturating_add(1);
        } else if let Some(content) = raw.strip_prefix('-') {
            let spans = config
                .map(|c| highlight_line_spans(&mut highlighter, c, content))
                .unwrap_or_default();
            rows.push(DiffRow {
                kind: DiffRowKind::Deletion,
                old_line: Some(old_line),
                new_line: None,
                text: content.to_owned(),
                spans,
            });
            old_line = old_line.saturating_add(1);
        } else if let Some(content) = raw.strip_prefix(' ') {
            let spans = config
                .map(|c| highlight_line_spans(&mut highlighter, c, content))
                .unwrap_or_default();
            rows.push(DiffRow {
                kind: DiffRowKind::Context,
                old_line: Some(old_line),
                new_line: Some(new_line),
                text: content.to_owned(),
                spans,
            });
            old_line = old_line.saturating_add(1);
            new_line = new_line.saturating_add(1);
        }
    }
    rows
}

/// Decode `git diff --raw --numstat -z --patch --binary`. Git emits the
/// sections in the same order. Only the NUL-delimited metadata defines paths.
/// Binary files, empty files and mode changes can lack +++ and --- headers.
pub(crate) fn parse_git_diff(tree: &str, bytes: &[u8]) -> Result<Diff, String> {
    if bytes.is_empty() {
        return Ok(Diff {
            tree_hash: tree.into(),
            files: Vec::new(),
        });
    }
    let invalid = "inconsistent Git diff metadata";
    let boundary = bytes.windows(2).position(|w| w == [0, 0]).ok_or(invalid)?;
    let metadata = std::str::from_utf8(&bytes[..boundary]).map_err(
        |_| "Git paths cannot be represented as UTF-8. Use Git directly for this checkout.",
    )?;
    let patch = std::str::from_utf8(&bytes[boundary + 2..])
        .map_err(|_| "Git emitted a non-UTF-8 text patch. Mark binary files in .gitattributes.")?;
    let mut remaining = metadata;
    let mut names = Vec::new();
    while remaining.starts_with(':') {
        let (header, rest) = remaining.split_once('\0').ok_or(invalid)?;
        let status = header.rsplit_once(' ').ok_or(invalid)?.1;
        if status.is_empty() || header.starts_with("::") {
            return Err(invalid.into());
        }
        let (old_path, rest) = if status.starts_with(['R', 'C']) {
            let (old, rest) = rest.split_once('\0').ok_or(invalid)?;
            crate::validate_relative_path(old)?;
            (Some(old), rest)
        } else {
            (None, rest)
        };
        let (path, rest) = rest.split_once('\0').ok_or(invalid)?;
        crate::validate_relative_path(path)?;
        names.push((status, old_path, path));
        remaining = rest;
    }
    let mut offsets = patch
        .match_indices("diff --git ")
        .filter_map(|(i, _)| (i == 0 || patch.as_bytes()[i - 1] == b'\n').then_some(i))
        .collect::<Vec<_>>();
    if offsets.first() != Some(&0) || offsets.len() != names.len() {
        return Err(invalid.into());
    }
    offsets.push(patch.len());
    let mut stats = remaining.split('\0');
    let mut files = Vec::with_capacity(names.len());
    for ((status, old_path, path), span) in names.into_iter().zip(offsets.windows(2)) {
        // With -z a rename has an empty third field and two NUL-delimited
        // names. Check both against --raw before attaching any patch bytes.
        let row = stats.next().ok_or(invalid)?;
        let (plus, rest) = row.split_once('\t').ok_or(invalid)?;
        let (minus, dest) = rest.split_once('\t').ok_or(invalid)?;
        let matches_raw = match old_path {
            Some(old) => dest.is_empty() && stats.next() == Some(old) && stats.next() == Some(path),
            None => dest == path,
        };
        if !matches_raw {
            return Err(invalid.into());
        }
        let is_binary = plus == "-" && minus == "-";
        let (additions, deletions) = if is_binary {
            (0, 0)
        } else {
            (
                plus.parse().map_err(|_| invalid)?,
                minus.parse().map_err(|_| invalid)?,
            )
        };
        let file_patch = &patch[span[0]..span[1]];
        files.push(DiffFile {
            path: path.into(),
            old_path: old_path.map(str::to_owned),
            status: status.into(),
            additions,
            deletions,
            is_binary,
            patch: file_patch.into(),
            rows: build_diff_rows(path, file_patch, is_binary),
        });
    }
    if stats.next().is_some() {
        return Err(invalid.into());
    }
    Ok(Diff {
        tree_hash: tree.into(),
        files,
    })
}

/// Build a synthetic `DiffFile` for an untracked file in the working tree.
pub fn build_untracked_diff_file(path: &str, bytes: &[u8]) -> DiffFile {
    let is_binary = bytes.iter().take(8192).any(|&b| b == 0) || std::str::from_utf8(bytes).is_err();
    if is_binary {
        return DiffFile {
            path: path.to_owned(),
            old_path: None,
            status: "A".to_owned(),
            additions: 0,
            deletions: 0,
            is_binary: true,
            patch: format!(
                "diff --git a/{path} b/{path}\nnew file mode 100644\nBinary files /dev/null and b/{path} differ\n"
            ),
            rows: vec![DiffRow {
                kind: DiffRowKind::Binary,
                old_line: None,
                new_line: None,
                text: "Binary file differs".to_owned(),
                spans: Vec::new(),
            }],
        };
    }

    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().collect();
    let count = lines.len() as u32;
    let mut patch = format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n"
    );
    if count > 0 {
        patch.push_str(&format!("@@ -0,0 +1,{count} @@\n"));
        for line in &lines {
            patch.push('+');
            patch.push_str(line);
            patch.push('\n');
        }
    }
    let rows = build_diff_rows(path, &patch, false);
    DiffFile {
        path: path.to_owned(),
        old_path: None,
        status: "A".to_owned(),
        additions: count,
        deletions: 0,
        is_binary: false,
        patch,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_inconsistent_counts_paths_and_sections() {
        for stats in [
            "0\t0\t\0wrong\0new",
            "0\t0\t\0old\0other",
            "0\t0\tnew",
            "-\t0\t\0old\0new",
            "oops\t0\t\0old\0new",
            "0\t0\t\0old\0new\0extra",
        ] {
            let frame = format!(
                ":100644 100644 aaaa aaaa R100\0old\0new\0{stats}\0\0diff --git a/old b/new\n"
            );
            assert!(parse_git_diff("", frame.as_bytes()).is_err(), "{stats:?}");
        }
    }

    #[test]
    fn parses_nul_delimited_renames_spaces_and_binaries() {
        let data = concat!(
            ":100644 100644 aaaa bbbb R100\0old dir/icon old.svg\0new dir/icon new.svg\0",
            ":000000 100644 0000 cccc A\0assets/font.woff2\0",
            ":100644 000000 dddd 0000 D\0obsolete.txt\0",
            "0\t0\t\0old dir/icon old.svg\0new dir/icon new.svg\0",
            "-\t-\tassets/font.woff2\0",
            "0\t3\tobsolete.txt\0\0",
            "diff --git a/old dir/icon old.svg b/new dir/icon new.svg\n",
            "similarity index 100%\nrename from old dir/icon old.svg\nrename to new dir/icon new.svg\n",
            "diff --git a/assets/font.woff2 b/assets/font.woff2\nGIT binary patch\n",
            "diff --git a/obsolete.txt b/obsolete.txt\n--- a/obsolete.txt\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-one\n-two\n-three\n",
        );
        let diff = parse_git_diff("tree123", data.as_bytes()).unwrap();
        assert_eq!(diff.files.len(), 3);

        assert_eq!(diff.files[0].status, "R100");
        assert_eq!(
            diff.files[0].old_path.as_deref(),
            Some("old dir/icon old.svg")
        );
        assert_eq!(diff.files[0].path, "new dir/icon new.svg");
        assert!(!diff.files[0].is_binary);

        assert_eq!(diff.files[1].path, "assets/font.woff2");
        assert!(diff.files[1].is_binary);
        assert_eq!(diff.files[1].additions, 0);
        assert_eq!(diff.files[1].deletions, 0);
        assert_eq!(diff.files[1].rows[0].kind, DiffRowKind::Binary);

        assert_eq!(diff.files[2].path, "obsolete.txt");
        assert_eq!(diff.files[2].deletions, 3);
        let del_rows: Vec<&DiffRow> = diff.files[2]
            .rows
            .iter()
            .filter(|r| r.kind == DiffRowKind::Deletion)
            .collect();
        assert_eq!(del_rows.len(), 3);
        assert_eq!(del_rows[0].old_line, Some(1));
        assert_eq!(del_rows[0].new_line, None);
        assert_eq!(del_rows[2].old_line, Some(3));
    }

    #[test]
    fn maps_two_hunks_and_highlights_typescript_and_yaml() {
        let ts_patch = "\
diff --git a/src/main.ts b/src/main.ts
--- a/src/main.ts
+++ b/src/main.ts
@@ -1,3 +1,3 @@
 import { app } from './app';
-const count = 1;
+const count = 2;
 app();
@@ -10,2 +10,3 @@
 export function run(): boolean {
+  return true;
 }
";
        let rows = build_diff_rows("src/main.ts", ts_patch, false);
        let hunks: Vec<&DiffRow> = rows
            .iter()
            .filter(|r| r.kind == DiffRowKind::Hunk)
            .collect();
        assert_eq!(hunks.len(), 2);
        assert!(hunks[0].old_line.is_none() && hunks[0].new_line.is_none());

        let del = rows
            .iter()
            .find(|r| r.kind == DiffRowKind::Deletion)
            .unwrap();
        assert_eq!(del.old_line, Some(2));
        assert_eq!(del.new_line, None);
        assert!(
            !del.spans.is_empty(),
            "TypeScript should produce syntax spans"
        );

        let add2 = rows
            .iter()
            .filter(|r| r.kind == DiffRowKind::Addition)
            .nth(1)
            .unwrap();
        assert_eq!(add2.new_line, Some(11));

        let yaml_patch = "\
diff --git a/.github/workflows/deploy-pages.yml b/.github/workflows/deploy-pages.yml
--- /dev/null
+++ b/.github/workflows/deploy-pages.yml
@@ -0,0 +1,2 @@
+name: Deploy Pages
+on: push
";
        let yaml_rows = build_diff_rows(".github/workflows/deploy-pages.yml", yaml_patch, false);
        let first_add = yaml_rows
            .iter()
            .find(|r| r.kind == DiffRowKind::Addition)
            .unwrap();
        assert_eq!(first_add.new_line, Some(1));
        assert!(
            !first_add.spans.is_empty(),
            "YAML should produce syntax spans"
        );
    }

    #[test]
    fn falls_back_to_plain_text_for_long_line() {
        let long = "a".repeat(MAX_HIGHLIGHT_LINE_BYTES + 100);
        let patch = format!(
            "diff --git a/src/long.ts b/src/long.ts\n--- /dev/null\n+++ b/src/long.ts\n@@ -0,0 +1,1 @@\n+{long}\n"
        );
        let rows = build_diff_rows("src/long.ts", &patch, false);
        let add = rows
            .iter()
            .find(|r| r.kind == DiffRowKind::Addition)
            .unwrap();
        assert_eq!(add.text.len(), long.len());
        assert!(add.spans.is_empty());
    }
}
