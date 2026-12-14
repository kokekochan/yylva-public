//! Git-backed isolation, integration, and review operations.
//!
//! The user's worktree and index are never modified by integration or review
//! operations. Mutating task work happens in disposable worktrees; apply and
//! revert are explicit operations on the user's working tree.

pub mod display;
pub mod github;
mod preview;
#[cfg(test)]
mod properties;
mod review_match;
pub mod workspace;

use async_trait::async_trait;
use std::path::{Path, PathBuf};
use yylva_core::{Diff, GitBackend, RepositorySnapshot, Worktree, WorktreeSpec};

/// In-memory entry point only. Never pass fuzzed paths to Git or the filesystem.
#[cfg(any(test, feature = "fuzzing"))]
#[doc(hidden)]
pub fn fuzz_git(input: &[u8]) {
    if let Ok(diff) = display::parse_git_diff("tree", input) {
        let mut patch = Vec::new();
        for file in diff.files {
            validate_relative_path(&file.path).unwrap();
            if let Some(old) = file.old_path {
                validate_relative_path(&old).unwrap();
            }
            patch.extend_from_slice(file.patch.as_bytes());
        }
        if !input.is_empty() {
            let start = input.windows(2).position(|w| w == [0, 0]).unwrap() + 2;
            assert_eq!(patch, &input[start..]);
        }
    }
    let _ = workspace::parse_porcelain_z(input);
    if let Ok(text) = std::str::from_utf8(input) {
        if validate_relative_path(text).is_ok() {
            assert!(
                Path::new(text)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
            );
        }
        let _ = validate_patch_paths(text);
        display::build_diff_rows("file.txt", text, false);
    }
}

pub struct GitCli;

impl GitCli {
    pub fn new() -> Self {
        Self
    }
}

impl Default for GitCli {
    fn default() -> Self {
        Self::new()
    }
}

fn git_command(cwd: &Path, args: &[&str]) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("git");
    command
        .arg("-C")
        .arg(cwd)
        .args([
            "-c",
            "diff.mnemonicPrefix=false",
            "-c",
            "diff.srcPrefix=a/",
            "-c",
            "diff.dstPrefix=b/",
            "-c",
            "diff.noprefix=false",
            "-c",
            "core.quotepath=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args);
    command
}

fn git_output(args: &[&str], output: std::process::Output) -> Result<Vec<u8>, String> {
    if !output.status.success() {
        // Only report the verb. Arguments can include commit text, and Git
        // or a hook can echo credentials or an authenticated URL on stderr.
        let verb = args
            .iter()
            .find(|arg| !arg.starts_with('-'))
            .copied()
            .unwrap_or("command");
        return Err(format!("git {verb} failed ({})", output.status));
    }
    Ok(output.stdout)
}

pub(crate) async fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let bytes = git_bytes(cwd, args).await?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

pub(crate) async fn git_bytes(cwd: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    command_bytes(git_command(cwd, &[]), args).await
}

async fn command_bytes(
    mut command: tokio::process::Command,
    args: &[&str],
) -> Result<Vec<u8>, String> {
    let output = command
        .args(args)
        .output()
        .await
        .map_err(|error| error.to_string())?;
    git_output(args, output)
}

async fn git_with_input(cwd: &Path, args: &[&str], input: &str) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let mut child = git_command(cwd, args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .await
        .map_err(|error| error.to_string())?;
    git_output(args, output).map(|_| ())
}

pub(crate) fn repo_root(path: &Path) -> Result<PathBuf, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let root = git_path(&output.stdout)?;
    if yylva_core::is_home_workspace(&root) {
        return Err("home is for read-only plans. Choose a project repository".into());
    }
    Ok(root)
}

// rev-parse terminates paths with one LF. Whitespace within the name is data.
fn git_path(output: &[u8]) -> Result<PathBuf, String> {
    let path = std::str::from_utf8(output.strip_suffix(b"\n").unwrap_or(output))
        .map_err(|_| "Git path is not UTF-8")?;
    if path.is_empty() {
        return Err("Git returned an empty path".to_owned());
    }
    Ok(PathBuf::from(path))
}

pub(crate) fn validate_relative_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\0')
        || path
            .split(['/', '\\'])
            .any(|component| component == ".." || component == ".")
    {
        return Err(format!("unsafe path in patch: {path}"));
    }
    Ok(())
}

fn patch_header_path(line: &str, marker: &str) -> Result<Option<String>, String> {
    let Some(raw) = line.strip_prefix(marker) else {
        return Ok(None);
    };
    let raw = raw.split('\t').next().unwrap_or(raw);
    if raw == "/dev/null" {
        return Ok(None);
    }
    validate_relative_path(raw)?;
    if raw.starts_with('"') {
        return Err(format!("unsafe path in patch: {raw}"));
    }
    // Git permits user-configured source/destination prefixes. The first
    // component is a prefix (a/, b/, c/, w/, ...), not part of the path.
    let relative = raw.split_once('/').map(|(_, path)| path).unwrap_or(raw);
    validate_relative_path(relative)?;
    Ok(Some(relative.to_owned()))
}

fn validate_patch_paths(patch: &str) -> Result<(), String> {
    let mut in_hunk = false;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            in_hunk = false;
        } else if line.starts_with("@@ ") {
            in_hunk = true;
        } else if in_hunk {
            continue;
        } else if line.starts_with("+++ ") {
            patch_header_path(line, "+++ ")?;
        } else if line.starts_with("--- ") {
            patch_header_path(line, "--- ")?;
        } else if let Some(path) = ["rename to ", "rename from ", "copy to ", "copy from "]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix))
        {
            validate_relative_path(path)?;
        }
    }
    Ok(())
}

/// One Git snapshot supplies names, counts and patch bodies for both review
/// and interactive display. Keep the final newlines and binary patch data.
async fn tracked_diff(root: &Path, tree: &str, revisions: &[&str]) -> Result<Diff, String> {
    tracked_changes(git_command(root, &[]), tree, revisions).await
}

async fn tracked_changes(
    command: tokio::process::Command,
    tree: &str,
    revisions: &[&str],
) -> Result<Diff, String> {
    let mut args = vec![
        "diff",
        "-M",
        "--no-ext-diff",
        "--no-color",
        "--no-textconv",
        "--binary",
        "--raw",
        "--numstat",
        "-z",
        "--patch",
    ];
    args.extend(revisions);
    args.push("--");
    let bytes = command_bytes(command, &args).await?;
    display::parse_git_diff(tree, &bytes)
}

#[async_trait]
impl GitBackend for GitCli {
    async fn snapshot(&self, workspace: &Path) -> Result<RepositorySnapshot, String> {
        let root = repo_root(workspace)?;
        let branch = git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
        let head = git(&root, &["rev-parse", "HEAD"]).await?;
        let tree = git(&root, &["rev-parse", "HEAD^{tree}"]).await?;
        let status = git(&root, &["status", "--porcelain=v2", "-z"]).await?;
        let diff = git(&root, &["diff", "--binary", "HEAD"]).await?;
        let mut untracked = Vec::new();
        for entry in status.split('\0') {
            if let Some(path) = entry.strip_prefix("? ") {
                validate_relative_path(path)?;
                untracked.push(path.to_owned());
            }
        }
        Ok(RepositorySnapshot {
            root: root.to_string_lossy().into_owned(),
            branch,
            head,
            tree,
            dirty: !status.is_empty(),
            status,
            diff,
            untracked,
        })
    }

    async fn create_worktree(&self, spec: &WorktreeSpec) -> Result<Worktree, String> {
        validate_relative_path(&spec.branch)?;
        let root = repo_root(Path::new(&spec.repository))?;
        let base = if spec.base_head.is_empty() {
            "HEAD".to_owned()
        } else {
            spec.base_head.clone()
        };
        let tree = git(&root, &["rev-parse", &format!("{base}^{{tree}}")]).await?;
        let head = git(&root, &["rev-parse", &base]).await?;
        if let Some(parent) = Path::new(&spec.path).parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        git(
            &root,
            &["worktree", "add", "-b", &spec.branch, &spec.path, &base],
        )
        .await?;
        Ok(Worktree {
            id: format!("wt-{}", uuid::Uuid::new_v4().simple()),
            run_id: spec.run_id.clone(),
            task_id: spec.task_id.clone(),
            path: spec.path.clone(),
            branch: spec.branch.clone(),
            base_head: head,
            base_tree: tree,
            status: "active".to_owned(),
            created_at: 0,
        })
    }

    async fn remove_worktree(&self, worktree: &Worktree) -> Result<(), String> {
        let path = Path::new(&worktree.path);
        if path.exists() {
            let common = git(path, &["rev-parse", "--git-common-dir"]).await?;
            let common = if Path::new(&common).is_absolute() {
                PathBuf::from(common)
            } else {
                path.join(common)
            };
            let _ = tokio::process::Command::new("git")
                .arg("--git-dir")
                .arg(&common)
                .args(["worktree", "remove", "--force"])
                .arg(path)
                .output()
                .await;
        }
        Ok(())
    }

    async fn diff(&self, worktree: &Worktree) -> Result<Diff, String> {
        let path = Path::new(&worktree.path);
        git(path, &["add", "-N", "-A"]).await?;
        let tree = git(path, &["write-tree"]).await?;
        tracked_diff(path, &tree, &[&worktree.base_tree]).await
    }

    async fn tree_hash(&self, path: &Path) -> Result<String, String> {
        git(path, &["write-tree"]).await
    }

    async fn matches_worktree(
        &self,
        root: &Path,
        base_head: &str,
        expected_tree: &str,
        other_tree: &str,
    ) -> Result<bool, String> {
        review_match::matches(root, base_head, expected_tree, other_tree).await
    }

    async fn review_diff(
        &self,
        root: &Path,
        base_tree: &str,
        reviewed_tree: &str,
    ) -> Result<Diff, String> {
        review_match::diff(root, base_tree, reviewed_tree).await
    }

    async fn integrate(
        &self,
        workspace: &Path,
        base_tree: &str,
        worktrees: &[Worktree],
    ) -> Result<Diff, String> {
        if worktrees.is_empty() {
            return Err("no worktrees to integrate".to_owned());
        }
        let root = repo_root(workspace)?;
        let temporary =
            std::env::temp_dir().join(format!("yylva-integrate-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&temporary).map_err(|error| error.to_string())?;
        git(
            &root,
            &[
                "worktree",
                "add",
                "--detach",
                &temporary.to_string_lossy(),
                "HEAD",
            ],
        )
        .await?;
        let result = async {
            git(&temporary, &["read-tree", "--reset", "-u", base_tree]).await?;
            for worktree in worktrees {
                let diff = self.diff(worktree).await?;
                for file in &diff.files {
                    if file.patch.is_empty() {
                        continue;
                    }
                    git_with_input(
                        &temporary,
                        &["apply", "--3way", "--whitespace=nowarn", "-"],
                        &file.patch,
                    )
                    .await?;
                }
            }
            git(&temporary, &["add", "-N", "-A"]).await?;
            let tree = git(&temporary, &["write-tree"]).await?;
            tracked_diff(&temporary, &tree, &[base_tree]).await
        }
        .await;
        let _ = git(
            &root,
            &[
                "worktree",
                "remove",
                "--force",
                &temporary.to_string_lossy(),
            ],
        )
        .await;
        result
    }

    async fn apply_patch(
        &self,
        workspace: &Path,
        expected_tree: &str,
        patch: &str,
    ) -> Result<String, String> {
        validate_patch_paths(patch)?;
        let root = repo_root(workspace)?;
        let current = git(&root, &["rev-parse", "HEAD^{tree}"]).await?;
        if current != expected_tree {
            return Err(format!(
                "working tree base mismatch: expected {expected_tree}, current {current}"
            ));
        }
        git_with_input(
            &root,
            &["apply", "--check", "--whitespace=nowarn", "-"],
            patch,
        )
        .await?;
        git_with_input(&root, &["apply", "--whitespace=nowarn", "-"], patch).await?;
        git(&root, &["rev-parse", "HEAD^{tree}"]).await
    }

    async fn revert_patch(
        &self,
        workspace: &Path,
        expected_tree: &str,
        patch: &str,
    ) -> Result<String, String> {
        validate_patch_paths(patch)?;
        let root = repo_root(workspace)?;
        let current = git(&root, &["rev-parse", "HEAD^{tree}"]).await?;
        if current != expected_tree {
            return Err(format!(
                "working tree base mismatch: expected {expected_tree}, current {current}"
            ));
        }
        git_with_input(
            &root,
            &["apply", "--check", "--reverse", "--whitespace=nowarn", "-"],
            patch,
        )
        .await?;
        git_with_input(
            &root,
            &["apply", "--reverse", "--whitespace=nowarn", "-"],
            patch,
        )
        .await?;
        git(&root, &["rev-parse", "HEAD^{tree}"]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("repo");
        std::fs::create_dir(&path).expect("repo dir");
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(&path)
            .status()
            .expect("git init");
        Command::new("git")
            .args(["config", "user.email", "test@example.com"])
            .current_dir(&path)
            .status()
            .expect("email");
        Command::new("git")
            .args(["config", "user.name", "Test"])
            .current_dir(&path)
            .status()
            .expect("name");
        std::fs::write(path.join("README.md"), "base\n").expect("write");
        Command::new("git")
            .args(["add", "README.md"])
            .current_dir(&path)
            .status()
            .expect("add");
        Command::new("git")
            .args(["commit", "-q", "-m", "base"])
            .current_dir(&path)
            .status()
            .expect("commit");
        (directory, path)
    }

    #[tokio::test]
    async fn review_round_trips_binary_and_header_like_content_without_trimming() {
        let (_dir, root) = repo();
        let backend = GitCli::new();
        let snapshot = backend.snapshot(&root).await.unwrap();
        let worker = root.with_extension("worker");
        let tree = backend
            .create_worktree(&WorktreeSpec {
                run_id: "run-fixture".into(),
                task_id: "test".into(),
                repository: snapshot.root,
                base_head: snapshot.head,
                branch: "yylva/run-fixture/test/1".into(),
                path: worker.to_str().unwrap().into(),
            })
            .await
            .unwrap();
        let text = b"++ b/not-a-header\nGIT binary patch\ntrailing spaces  \r\n";
        std::fs::write(worker.join("README.md"), text).unwrap();
        std::fs::write(worker.join("font file"), [0, 255, 0, 3]).unwrap();
        std::fs::write(worker.join("empty"), []).unwrap();
        let review = backend
            .integrate(&root, &snapshot.tree, &[tree])
            .await
            .unwrap();
        assert_eq!(review.files.len(), 3);
        assert_ne!(review.tree_hash, snapshot.tree);
        let file = |name| review.files.iter().find(|f| f.path == name).unwrap();
        assert!(file("font file").is_binary);
        assert!(file("font file").patch.contains("GIT binary patch"));
        assert!(!file("README.md").is_binary);
        assert_eq!(file("README.md").additions, 3);
        assert!(
            file("README.md")
                .rows
                .iter()
                .any(|row| row.new_line == Some(3))
        );
        let patch: String = review.files.iter().map(|f| f.patch.as_str()).collect();
        backend
            .apply_patch(&root, &snapshot.tree, &patch)
            .await
            .unwrap();
        assert_eq!(
            std::fs::read(root.join("font file")).unwrap(),
            [0, 255, 0, 3]
        );
        assert_eq!(std::fs::read(root.join("README.md")).unwrap(), text);
        assert!(root.join("empty").is_file());
        backend
            .revert_patch(&root, &snapshot.tree, &patch)
            .await
            .unwrap();
        assert!(!backend.snapshot(&root).await.unwrap().dirty);
    }

    #[tokio::test]
    async fn rename_uses_raw_paths_and_keeps_patch_order() {
        let (_dir, root) = repo();
        git(&root, &["mv", "README.md", "after\tname"])
            .await
            .unwrap();
        std::fs::write(root.join("another"), "hi\n").unwrap();
        git(&root, &["add", "another"]).await.unwrap();
        let diff = workspace::diff(&root, "staged").await.unwrap().diff;
        assert_eq!(diff.files.len(), 2);
        let renamed = &diff.files[0];
        assert_eq!(renamed.path, "after\tname");
        assert_eq!(renamed.old_path.as_deref(), Some("README.md"));
        assert!(renamed.patch.contains("rename from README.md"));
        assert!(diff.files[1].patch.contains("+hi"));
    }

    #[tokio::test]
    async fn worktree_diff_integrate_and_apply_are_isolated() {
        let (_directory, repo_path) = repo();
        let git = GitCli::new();
        let snapshot = git.snapshot(&repo_path).await.expect("snapshot");
        assert!(!snapshot.dirty);

        let worktree_path = repo_path.with_extension("wt");
        let worktree = git
            .create_worktree(&WorktreeSpec {
                run_id: "run-1".to_owned(),
                task_id: "task-1".to_owned(),
                repository: repo_path.to_string_lossy().into_owned(),
                base_head: snapshot.head.clone(),
                branch: "yylva/test/task-1".to_owned(),
                path: worktree_path.to_string_lossy().into_owned(),
            })
            .await
            .expect("worktree");
        std::fs::write(worktree_path.join("feature.txt"), "feature\n").expect("feature");
        let diff = git.diff(&worktree).await.expect("diff");
        assert!(diff.files.iter().any(|file| file.path == "feature.txt"));

        let integrated = git
            .integrate(&repo_path, &snapshot.tree, std::slice::from_ref(&worktree))
            .await
            .expect("integrate");
        assert!(
            integrated
                .files
                .iter()
                .any(|file| file.path == "feature.txt")
        );

        let patch = integrated.files[0].patch.clone();
        let applied = git
            .apply_patch(&repo_path, &snapshot.tree, &patch)
            .await
            .expect("apply");
        assert_eq!(applied, snapshot.tree);
        assert_eq!(
            std::fs::read_to_string(repo_path.join("feature.txt")).expect("read"),
            "feature\n"
        );
        git.revert_patch(&repo_path, &snapshot.tree, &patch)
            .await
            .expect("revert");
        assert!(!repo_path.join("feature.txt").exists());

        git.remove_worktree(&worktree).await.expect("remove");
    }

    #[tokio::test]
    async fn dirty_snapshot_records_untracked_files() {
        let (_directory, repo_path) = repo();
        std::fs::write(repo_path.join("untracked.txt"), "x").expect("write");
        let snapshot = GitCli::new().snapshot(&repo_path).await.expect("snapshot");
        assert!(snapshot.dirty);
        assert!(snapshot.untracked.contains(&"untracked.txt".to_owned()));
    }

    #[test]
    fn patch_path_validation_rejects_traversal() {
        assert!(validate_patch_paths("+++ b/../escape").is_err());
        assert!(validate_patch_paths("+++ c/../escape").is_err());
        assert!(validate_patch_paths("+++ w/src/main.rs").is_ok());
        assert!(validate_patch_paths("+++ b/src/main.rs").is_ok());
    }
}
