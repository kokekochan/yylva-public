//! Bound untracked previews and never dereference symlinks. A name from
//! ls-files can be replaced while the user or a worker edits the checkout.

use crate::{display::build_untracked_diff_file, validate_relative_path};
use rustix::fs::{Mode, OFlags, open, openat, readlinkat};
use std::{fs::File, io::Read, path::Path};
use yylva_core::{DiffFile, DiffRow, DiffRowKind};

const PER_FILE: usize = 1024 * 1024;
const MAX_LINES: usize = 20_000;
pub(crate) const TOTAL: usize = 8 * PER_FILE;

fn omitted(path: &str, detail: &str) -> DiffFile {
    DiffFile {
        path: path.into(),
        old_path: None,
        status: "A".into(),
        additions: 0,
        deletions: 0,
        is_binary: false,
        patch: String::new(),
        rows: vec![DiffRow {
            kind: DiffRowKind::Meta,
            old_line: None,
            new_line: None,
            text: detail.into(),
            spans: vec![],
        }],
    }
}

fn read_file(root: &Path, path: &str, limit: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let dirs = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW;
    let mut parent = open(root, dirs, Mode::empty())?;
    let mut components = path.split('/');
    let leaf = components.next_back().unwrap_or_default();
    for component in components {
        parent = openat(&parent, component, dirs, Mode::empty())?;
    }
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let fd = match openat(&parent, leaf, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::LOOP) => {
            let link = readlinkat(&parent, leaf, Vec::new())?;
            return Ok((link.into_bytes(), true));
        }
        Err(error) => return Err(error.into()),
    };
    let file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let mut bytes = vec![];
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    Ok((bytes, false))
}

pub(crate) fn untracked(root: &Path, path: &str, remaining: &mut usize) -> DiffFile {
    if validate_relative_path(path).is_err() || path.ends_with('/') {
        return omitted(path, "No regular file preview");
    }
    let limit = (*remaining).min(PER_FILE);
    if limit == 0 {
        return omitted(path, "Untracked preview limit reached");
    }
    let Ok((bytes, symlink)) = read_file(root, path, limit) else {
        return omitted(path, "File unavailable for preview");
    };
    *remaining = remaining.saturating_sub(bytes.len());
    if bytes.len() > limit || bytes.iter().filter(|&&b| b == b'\n').count() > MAX_LINES {
        return omitted(path, "File exceeds preview limit");
    }
    let mut file = build_untracked_diff_file(path, &bytes);
    if symlink {
        file.patch = file
            .patch
            .replacen("\nnew file mode 100644\n", "\nnew file mode 120000\n", 1);
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn preview_shows_link_text_only_and_does_not_traverse_parent_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        fs::create_dir(&root).unwrap();
        fs::write(dir.path().join("outside"), "private fixture").unwrap();
        symlink("../outside", root.join("link")).unwrap();
        symlink("..", root.join("replaced")).unwrap();
        let mut budget = TOTAL;
        let link = untracked(&root, "link", &mut budget);
        assert!(link.patch.contains("new file mode 120000"));
        assert!(link.patch.contains("+../outside"));
        assert!(!link.patch.contains("private fixture"));
        for path in [
            "replaced/outside",
            "../outside",
            "/outside",
            "replaced/../outside",
        ] {
            assert!(untracked(&root, path, &mut budget).patch.is_empty());
        }
    }

    #[test]
    fn over_limit_previews_keep_a_file_row_without_a_partial_patch() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("file"), b"01234").unwrap();
        let mut budget = 4;
        let file = untracked(dir.path(), "file", &mut budget);
        assert_eq!(budget, 0);
        assert_eq!(file.path, "file");
        assert!(file.patch.is_empty());
        assert_eq!(file.rows[0].kind, DiffRowKind::Meta);
        fs::write(dir.path().join("large"), vec![b'x'; PER_FILE + 1]).unwrap();
        let mut budget = TOTAL;
        assert!(untracked(dir.path(), "large", &mut budget).patch.is_empty());
        assert_eq!(budget, TOTAL - PER_FILE - 1);
    }
}
