//! Workspace-level Git operations for G1/G3: status, structured diffs,
//! selective staging, commits, branch switching, ff-only pull, safe push,
//! worktree management, and PR create/edit.

use crate::{git, git_bytes, git_path, preview, repo_root, tracked_diff, validate_relative_path};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use yylva_core::{
    GitBranchInfo, GitBranchesResponse, GitDiffResponse, GitMutationResponse, GitPrInfo,
    GitStatusEntry, GitStatusResponse, GitWorktreeInfo, GitWorktreesResponse, Worktree,
};

fn validate_branch_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains("..")
        || name.contains(' ')
        || name.contains('\0')
        || name.contains('\n')
    {
        return Err(format!("invalid branch name: {name}"));
    }
    Ok(())
}

async fn head_oid(root: &Path) -> Result<String, String> {
    git(root, &["rev-parse", "HEAD"]).await
}

async fn current_branch(root: &Path) -> Result<String, String> {
    git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).await
}

async fn default_branch(root: &Path) -> String {
    if let Ok(sym) = git(root, &["symbolic-ref", "refs/remotes/origin/HEAD"]).await
        && let Some(name) = sym.strip_prefix("refs/remotes/origin/")
        && !name.is_empty()
    {
        return name.to_owned();
    }
    for candidate in ["main", "master"] {
        if git(
            root,
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{candidate}"),
            ],
        )
        .await
        .is_ok()
        {
            return candidate.to_owned();
        }
    }
    "main".to_owned()
}

async fn index_tree_hash(root: &Path) -> Result<String, String> {
    git(root, &["write-tree"]).await
}

async fn check_expected_state(
    root: &Path,
    expected_head: Option<&str>,
    expected_index_hash: Option<&str>,
) -> Result<(String, String), String> {
    let head = head_oid(root).await?;
    if let Some(expected) = expected_head
        && !expected.is_empty()
        && expected != head
    {
        return Err(format!(
            "stale head: expected {expected}, current is {head}"
        ));
    }
    let idx = index_tree_hash(root).await?;
    if let Some(expected) = expected_index_hash
        && !expected.is_empty()
        && expected != idx
    {
        return Err(format!(
            "stale index: expected {expected}, current is {idx}"
        ));
    }
    Ok((head, idx))
}

fn git_paths(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|_| {
        "Git paths cannot be represented as UTF-8. Use Git directly for this checkout.".to_owned()
    })
}

pub(crate) fn parse_porcelain_z(raw: &[u8]) -> Result<(u32, u32, Vec<GitStatusEntry>), String> {
    let mut ahead = 0u32;
    let mut behind = 0u32;
    let mut entries = Vec::new();
    let invalid = "malformed Git porcelain status";
    let text = git_paths(raw)?;
    if !text.is_empty() && !text.ends_with('\0') {
        return Err(invalid.into());
    }
    let mut tokens = text.split_terminator('\0');

    while let Some(s) = tokens.next() {
        if let Some(branch_line) = s.strip_prefix("## ") {
            if let Some(bracket_start) = branch_line.find('[')
                && let Some(bracket_end) = branch_line[bracket_start..].find(']')
            {
                let info = &branch_line[bracket_start + 1..bracket_start + bracket_end];
                for part in info.split(',') {
                    let part = part.trim();
                    if let Some(n) = part.strip_prefix("ahead ") {
                        ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix("behind ") {
                        behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        let bytes = s.as_bytes();
        if bytes.len() < 4 || !bytes[..2].is_ascii() || bytes[2] != b' ' {
            return Err(invalid.into());
        }
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let path = s[3..].to_owned();
        let old_path = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            let old = tokens.next().filter(|p| !p.is_empty()).ok_or(invalid)?;
            Some(old.to_owned())
        } else {
            None
        };
        let untracked = x == '?' && y == '?';
        let conflicted = matches!((x, y), ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D'));
        let staged = !untracked && x != ' ' && x != '?';
        let unstaged = untracked || (y != ' ' && y != '?');
        entries.push(GitStatusEntry {
            path,
            old_path,
            index_status: x.to_string(),
            worktree_status: y.to_string(),
            staged,
            unstaged,
            untracked,
            conflicted,
        });
    }
    Ok((ahead, behind, entries))
}

pub async fn status(workspace: &Path) -> Result<GitStatusResponse, String> {
    let root = repo_root(workspace)?;
    let branch = current_branch(&root).await?;
    let def_branch = default_branch(&root).await;
    let head = head_oid(&root).await?;
    let index_hash = index_tree_hash(&root).await?;
    let raw = git_bytes(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "-b",
            "--untracked-files=all",
        ],
    )
    .await?;
    let (ahead, behind, entries) = parse_porcelain_z(&raw)?;
    let dirty = !entries.is_empty();
    Ok(GitStatusResponse {
        root: root.to_string_lossy().into_owned(),
        branch,
        default_branch: def_branch,
        head,
        index_hash,
        dirty,
        ahead,
        behind,
        entries,
    })
}

pub async fn diff(workspace: &Path, mode: &str) -> Result<GitDiffResponse, String> {
    let root = repo_root(workspace)?;
    let branch = current_branch(&root).await?;
    let head = head_oid(&root).await?;

    let (revisions, include_untracked): (&[&str], bool) = match mode {
        "staged" => (&["--cached"], false),
        "all" => (&["HEAD"], true),
        "working" | "" => (&[], true),
        other => return Err(format!("unsupported diff mode: {other}")),
    };
    let tree_hash = index_tree_hash(&root).await?;
    let mut assembled = tracked_diff(&root, &tree_hash, revisions).await?;

    if include_untracked {
        let untracked_raw =
            git_bytes(&root, &["ls-files", "--others", "--exclude-standard", "-z"]).await?;
        let directory = root.clone();
        let tracked: HashSet<_> = assembled.files.iter().map(|f| f.path.clone()).collect();
        let untracked = tokio::task::spawn_blocking(move || {
            let mut budget = preview::TOTAL;
            Ok::<_, String>(
                git_paths(&untracked_raw)?
                    .split_terminator('\0')
                    .filter(|path| !path.is_empty() && !tracked.contains(*path))
                    .map(|path| preview::untracked(&directory, path, &mut budget))
                    .collect::<Vec<_>>(),
            )
        })
        .await
        .map_err(|_| "untracked preview failed")??;
        assembled.files.extend(untracked);
    }

    assembled.files.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(GitDiffResponse {
        root: root.to_string_lossy().into_owned(),
        mode: if mode.is_empty() {
            "working".to_owned()
        } else {
            mode.to_owned()
        },
        branch,
        head,
        diff: assembled,
    })
}

pub async fn branches(workspace: &Path) -> Result<GitBranchesResponse, String> {
    let root = repo_root(workspace)?;
    let current = current_branch(&root).await?;
    let def_branch = default_branch(&root).await;
    let out = git(
        &root,
        &[
            "for-each-ref",
            "--format=%(refname:short)\t%(upstream:short)",
            "refs/heads",
        ],
    )
    .await?;
    let mut list = Vec::new();
    for line in out.lines() {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, '\t');
        let name = parts.next().unwrap_or_default().to_owned();
        let upstream = parts.next().filter(|s| !s.is_empty()).map(str::to_owned);
        if !name.is_empty() {
            list.push(GitBranchInfo {
                current: name == current,
                is_default: name == def_branch,
                name,
                upstream,
            });
        }
    }
    Ok(GitBranchesResponse {
        root: root.to_string_lossy().into_owned(),
        current,
        default_branch: def_branch,
        branches: list,
    })
}

pub async fn worktrees(workspace: &Path) -> Result<GitWorktreesResponse, String> {
    let root = repo_root(workspace)?;
    let raw = git_bytes(&root, &["worktree", "list", "--porcelain", "-z"]).await?;
    let out = git_paths(&raw)?;
    let mut list = Vec::new();
    for record in out.split("\0\0").filter(|r| !r.is_empty()) {
        let mut fields = record.split('\0');
        let path = fields
            .next()
            .and_then(|f| f.strip_prefix("worktree "))
            .filter(|p| !p.is_empty())
            .ok_or("missing Git worktree path")?;
        let mut head = "";
        let mut branch = None;
        for field in fields {
            if let Some(oid) = field.strip_prefix("HEAD ") {
                head = oid;
            } else if let Some(name) = field.strip_prefix("branch refs/heads/") {
                branch = Some(name);
            }
        }
        list.push(GitWorktreeInfo {
            path: path.to_owned(),
            branch: branch.map(str::to_owned),
            head: head.to_owned(),
            main: list.is_empty(),
            worker: branch.is_some_and(|name| name.starts_with("yylva/run-"))
                || path.contains("/worktrees/run-"),
        });
    }
    Ok(GitWorktreesResponse {
        root: root
            .into_os_string()
            .into_string()
            .map_err(|_| "repository path is not UTF-8")?,
        worktrees: list,
    })
}

// Even after "--", Git normally expands wildcards, pathspec magic and
// directories. Only accept exact file names from the index or working tree.
async fn selected_files(root: &Path, paths: &[String], unstage: bool) -> Result<(), String> {
    let mut args = vec!["--literal-pathspecs", "ls-files", "-z", "--cached"];
    if unstage {
        args.push("--with-tree=HEAD");
    } else {
        args.extend(["--others", "--exclude-standard"]);
    }
    args.push("--");
    for path in paths {
        validate_relative_path(path)?;
        args.push(path);
    }
    let raw = git_bytes(root, &args).await?;
    let actual: HashSet<_> = git_paths(&raw)?.split_terminator('\0').collect();
    let expected: HashSet<_> = paths.iter().map(String::as_str).collect();
    if actual != expected {
        return Err("select individual files by their exact repository paths".to_owned());
    }
    Ok(())
}

async fn git_directory(root: &Path, option: &str) -> Result<PathBuf, String> {
    let bytes = git_bytes(root, &["rev-parse", "--path-format=absolute", option]).await?;
    git_path(&bytes)?.canonicalize().map_err(|e| e.to_string())
}

/// Check the registered checkout and the live checkout before dispatch.
/// The scheduler remains responsible for authorization and run/task ownership.
pub async fn verify_linked_worktree(repository: &Path, worktree: &Worktree) -> Result<(), String> {
    let path = Path::new(&worktree.path);
    let primary = repository.canonicalize().map_err(|e| e.to_string())?;
    if path.canonicalize().map_err(|e| e.to_string())?.as_os_str() != path.as_os_str()
        || path == primary
        || !path
            .join(".git")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file())
        || worktree.base_head.is_empty()
    {
        return Err("expected a canonical isolated checkout with a base commit".into());
    }
    let listing = worktrees(&primary).await?;
    let entry = listing
        .worktrees
        .iter()
        .find(|entry| !entry.main && entry.path == worktree.path)
        .ok_or("checkout is not registered as a linked worktree")?;
    if Path::new(&listing.root) != primary
        || entry.head != worktree.base_head
        || (!worktree.branch.is_empty() && entry.branch.as_ref() != Some(&worktree.branch))
    {
        return Err(
            "registered Git worktree does not match the expected repository, HEAD or branch".into(),
        );
    }

    // A stale registration can outlive a removed or replaced checkout.
    let common = git_directory(&primary, "--git-common-dir").await?;
    let admin = git_directory(path, "--absolute-git-dir").await?;
    let expected_ref = entry
        .branch
        .as_ref()
        .map_or_else(|| "HEAD\n".to_owned(), |b| format!("refs/heads/{b}\n"));
    if repo_root(path)? != path
        || git_directory(path, "--git-common-dir").await? != common
        || admin.parent() != Some(common.join("worktrees").as_path())
        || head_oid(path).await? != entry.head
        || git_bytes(path, &["rev-parse", "--symbolic-full-name", "HEAD"]).await?
            != expected_ref.as_bytes()
    {
        return Err("live Git checkout does not match the registered worktree".into());
    }
    Ok(())
}

pub async fn stage(
    workspace: &Path,
    paths: &[String],
    expected_head: Option<&str>,
    expected_index_hash: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    if paths.is_empty() {
        return Err("at least one path is required to stage".to_owned());
    }
    selected_files(&root, paths, false).await?;
    check_expected_state(&root, expected_head, expected_index_hash).await?;
    let mut args = vec!["--literal-pathspecs", "add", "--"];
    for p in paths {
        args.push(p.as_str());
    }
    git(&root, &args).await?;
    let head = head_oid(&root).await?;
    let branch = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "stage".to_owned(),
        head,
        branch,
        detail: format!("staged {} path(s)", paths.len()),
        pr: None,
    })
}

pub async fn unstage(
    workspace: &Path,
    paths: &[String],
    expected_head: Option<&str>,
    expected_index_hash: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    if paths.is_empty() {
        return Err("at least one path is required to unstage".to_owned());
    }
    selected_files(&root, paths, true).await?;
    check_expected_state(&root, expected_head, expected_index_hash).await?;
    let mut args = vec!["--literal-pathspecs", "reset", "HEAD", "--"];
    for p in paths {
        args.push(p.as_str());
    }
    git(&root, &args).await?;
    let head = head_oid(&root).await?;
    let branch = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "unstage".to_owned(),
        head,
        branch,
        detail: format!("unstaged {} path(s)", paths.len()),
        pr: None,
    })
}

pub async fn commit(
    workspace: &Path,
    message: &str,
    expected_head: Option<&str>,
    expected_index_hash: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    let msg = message.trim();
    if msg.is_empty() {
        return Err("commit message must not be empty".to_owned());
    }
    check_expected_state(&root, expected_head, expected_index_hash).await?;
    let staged = git(&root, &["diff", "--cached", "--name-only"]).await?;
    if staged.is_empty() {
        return Err("nothing staged to commit".to_owned());
    }
    git(&root, &["commit", "-m", msg]).await?;
    let head = head_oid(&root).await?;
    let branch = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "commit".to_owned(),
        head,
        branch,
        detail: format!("committed: {msg}"),
        pr: None,
    })
}

pub async fn switch_branch(
    workspace: &Path,
    branch: &str,
    create: bool,
    expected_head: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    validate_branch_name(branch)?;
    check_expected_state(&root, expected_head, None).await?;
    let st = status(&root).await?;
    if st.dirty {
        return Err("refusing to switch branches with uncommitted changes".to_owned());
    }
    if create {
        git(&root, &["switch", "-c", branch]).await?;
    } else {
        git(&root, &["switch", branch]).await?;
    }
    let head = head_oid(&root).await?;
    let cur = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "switch".to_owned(),
        head,
        branch: cur,
        detail: if create {
            format!("created and switched to {branch}")
        } else {
            format!("switched to {branch}")
        },
        pr: None,
    })
}

pub async fn push(
    workspace: &Path,
    expected_head: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    check_expected_state(&root, expected_head, None).await?;
    let branch = current_branch(&root).await?;
    let def_branch = default_branch(&root).await;
    if branch == def_branch || branch == "HEAD" {
        return Err(format!(
            "refusing to push default or detached branch '{branch}'"
        ));
    }
    git(&root, &["push", "-u", "origin", &branch]).await?;
    let head = head_oid(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "push".to_owned(),
        head,
        branch: branch.clone(),
        detail: format!("pushed {branch} to origin"),
        pr: None,
    })
}

pub async fn pull(
    workspace: &Path,
    expected_head: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    check_expected_state(&root, expected_head, None).await?;
    git(&root, &["pull", "--ff-only"]).await?;
    let head = head_oid(&root).await?;
    let branch = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "pull".to_owned(),
        head,
        branch,
        detail: "fast-forward pull complete".to_owned(),
        pr: None,
    })
}

pub async fn add_worktree(
    workspace: &Path,
    path: &Path,
    branch: &str,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    validate_branch_name(branch)?;
    if !path.is_absolute() {
        return Err("worktree paths must be absolute".into());
    }
    if path.symlink_metadata().is_ok() {
        return Err(format!("worktree path already exists: {}", path.display()));
    }
    let path_str = path.to_str().ok_or("invalid worktree path")?;
    git(&root, &["worktree", "add", "-b", branch, "--", path_str]).await?;
    let head = head_oid(&root).await?;
    let cur = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "worktree.add".to_owned(),
        head,
        branch: cur,
        detail: format!("added worktree at {path_str} on {branch}"),
        pr: None,
    })
}

pub async fn remove_worktree(workspace: &Path, path: &Path) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    let list = worktrees(&root).await?;
    if !path.is_absolute() {
        return Err("worktree paths must be absolute".into());
    }
    let canonical_target = std::fs::canonicalize(path).map_err(|_| "worktree path unavailable")?;
    let entry = list
        .worktrees
        .iter()
        .find(|w| Path::new(&w.path) == canonical_target)
        .ok_or_else(|| format!("worktree not found: {}", path.display()))?;
    if entry.main {
        return Err("refusing to remove the main worktree".to_owned());
    }
    if entry.worker {
        return Err("refusing to remove a worker worktree".to_owned());
    }
    if canonical_target == root {
        return Err("refusing to remove the current worktree".to_owned());
    }
    let path_str = &entry.path;
    git(&root, &["worktree", "remove", "--", path_str]).await?;
    let head = head_oid(&root).await?;
    let cur = current_branch(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "worktree.remove".to_owned(),
        head,
        branch: cur,
        detail: format!("removed worktree {path_str}"),
        pr: None,
    })
}

fn origin_repo_slug(remote_url: &str) -> String {
    if let Some(slug) = crate::github::github_slug(remote_url) {
        return slug.to_owned();
    }
    let trimmed = remote_url.trim().trim_end_matches(".git");
    Path::new(trimmed)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub async fn create_pr(
    workspace: &Path,
    title: &str,
    body: &str,
    draft: bool,
    expected_head: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    check_expected_state(&root, expected_head, None).await?;
    let branch = current_branch(&root).await?;
    let def_branch = default_branch(&root).await;
    if branch == def_branch || branch == "HEAD" {
        return Err(format!(
            "refusing to create PR from default or detached branch '{branch}'"
        ));
    }
    let title = title.trim();
    if title.is_empty() {
        return Err("PR title must not be empty".to_owned());
    }
    let remote = git(&root, &["remote", "get-url", "origin"])
        .await
        .unwrap_or_default();
    let repo = origin_repo_slug(&remote);

    let mut args = vec![
        "pr",
        "create",
        "--base",
        &def_branch,
        "--head",
        &branch,
        "--title",
        title,
        "--body",
        body,
    ];
    if draft {
        args.push("--draft");
    }
    let url = crate::github::GitHub::from_env().gh(&root, &args).await?;
    let number = url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|number| *number > 0)
        .ok_or("could not identify the created PR. Check the repository before retrying")?;
    let head = head_oid(&root).await?;
    Ok(GitMutationResponse {
        ok: true,
        action: "pr.create".to_owned(),
        head,
        branch: branch.clone(),
        detail: format!("created PR #{number}"),
        pr: Some(GitPrInfo {
            number,
            url,
            title: title.to_owned(),
            draft,
            branch,
            base: def_branch,
            repo,
        }),
    })
}

pub async fn edit_pr(
    workspace: &Path,
    number: u64,
    title: Option<&str>,
    body: Option<&str>,
    expected_repo: Option<&str>,
) -> Result<GitMutationResponse, String> {
    let root = repo_root(workspace)?;
    let remote = git(&root, &["remote", "get-url", "origin"])
        .await
        .unwrap_or_default();
    let repo = origin_repo_slug(&remote);
    if let Some(exp) = expected_repo
        && !exp.is_empty()
        && exp != repo
    {
        return Err(format!(
            "wrong-repo PR edit refused: expected {exp}, current repo is {repo}"
        ));
    }
    let num_str = number.to_string();
    let mut args = vec!["pr", "edit", &num_str];
    if let Some(t) = title
        && !t.trim().is_empty()
    {
        args.push("--title");
        args.push(t.trim());
    }
    if let Some(b) = body {
        args.push("--body");
        args.push(b);
    }
    let url = crate::github::GitHub::from_env().gh(&root, &args).await?;
    let head = head_oid(&root).await?;
    let branch = current_branch(&root).await?;
    let def_branch = default_branch(&root).await;
    Ok(GitMutationResponse {
        ok: true,
        action: "pr.edit".to_owned(),
        head,
        branch: branch.clone(),
        detail: format!("edited PR #{number}"),
        pr: Some(GitPrInfo {
            number,
            url,
            title: title.unwrap_or_default().trim().to_owned(),
            draft: true,
            branch,
            base: def_branch,
            repo,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    async fn init_repo(dir: &Path) {
        git(dir, &["init", "-b", "main"]).await.unwrap();
        git(dir, &["config", "user.name", "Test"]).await.unwrap();
        git(dir, &["config", "user.email", "test@example.com"])
            .await
            .unwrap();
        std::fs::write(dir.join("README.md"), "hello\n").unwrap();
        git(dir, &["add", "README.md"]).await.unwrap();
        git(dir, &["commit", "-m", "initial"]).await.unwrap();
    }

    async fn linked(repo: &Path, path: &Path) -> Worktree {
        use yylva_core::{GitBackend, WorktreeSpec};
        crate::GitCli::new()
            .create_worktree(&WorktreeSpec {
                run_id: "run-test".into(),
                task_id: "edit".into(),
                repository: repo.to_str().unwrap().into(),
                base_head: head_oid(repo).await.unwrap(),
                branch: "yylva/run-test/edit/2".into(),
                path: path.to_str().unwrap().into(),
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn checks_registered_branch_head_and_detached_checkout_with_newlines() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let repo = root.join("primary ");
        std::fs::create_dir(&repo).unwrap();
        init_repo(&repo).await;
        let path = root.join("folder\nworktree fake/attempt-2");
        let mut wt = linked(&repo, &path).await;
        let list = worktrees(&repo).await.unwrap();
        assert_eq!(list.worktrees.len(), 2);
        assert!(list.worktrees[0].main);
        assert_eq!(list.worktrees[1].path, wt.path);
        assert!(list.worktrees[1].worker);
        verify_linked_worktree(&repo, &wt).await.unwrap();

        let mut other = wt.clone();
        #[cfg(unix)]
        {
            let alias = root.join("alias");
            std::os::unix::fs::symlink(&path, &alias).unwrap();
            let mut aliased = wt.clone();
            aliased.path = alias.to_str().unwrap().into();
            assert!(verify_linked_worktree(&repo, &aliased).await.is_err());
        }
        other.branch = "yylva/run-test/edit/1".into();
        assert!(verify_linked_worktree(&repo, &other).await.is_err());
        other.path = repo.to_str().unwrap().into();
        other.branch = "main".into();
        assert!(verify_linked_worktree(&repo, &other).await.is_err());
        git(&path, &["switch", "--detach"]).await.unwrap();
        assert!(verify_linked_worktree(&repo, &wt).await.is_err());
        wt.branch.clear();
        verify_linked_worktree(&repo, &wt).await.unwrap();
        git(&path, &["commit", "--allow-empty", "-m", "changed HEAD"])
            .await
            .unwrap();
        assert!(verify_linked_worktree(&repo, &wt).await.is_err());
    }

    #[tokio::test]
    async fn refuses_unregistered_and_replaced_checkout_even_at_the_same_commit() {
        let tmp = tempdir().unwrap();
        let repo = tmp.path().canonicalize().unwrap().join("primary");
        std::fs::create_dir(&repo).unwrap();
        init_repo(&repo).await;
        let path = repo.with_extension("worker");
        let wt = linked(&repo, &path).await;
        let spoof = repo.with_extension("copied");
        std::fs::create_dir(&spoof).unwrap();
        std::fs::copy(path.join(".git"), spoof.join(".git")).unwrap();
        let mut fake = wt.clone();
        fake.path = spoof.to_str().unwrap().into();
        assert!(verify_linked_worktree(&repo, &fake).await.is_err());

        let other = repo.with_extension("other");
        git(&repo, &["clone", "--local", ".", other.to_str().unwrap()])
            .await
            .unwrap();
        let foreign = linked(&other, &other.with_extension("foreign")).await;
        assert_eq!(wt.base_head, foreign.base_head);
        assert_eq!(wt.branch, foreign.branch);
        assert!(verify_linked_worktree(&other, &wt).await.is_err());
        std::fs::copy(Path::new(&foreign.path).join(".git"), path.join(".git")).unwrap();
        assert!(verify_linked_worktree(&repo, &wt).await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rejects_non_utf8_worktree_names_instead_of_substituting_characters() {
        use std::os::unix::ffi::OsStrExt;
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("primary");
        std::fs::create_dir(&repo).unwrap();
        init_repo(&repo).await;
        let path = tmp.path().join(std::ffi::OsStr::from_bytes(b"bad-\xff"));
        let output = tokio::process::Command::new("git")
            .current_dir(&repo)
            .args(["worktree", "add", "--detach"])
            .arg(path)
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        assert!(worktrees(&repo).await.unwrap_err().contains("UTF-8"));
    }

    #[tokio::test]
    async fn literal_paths_never_stage_or_reset_siblings() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        init_repo(root).await;
        std::fs::create_dir(root.join("src")).unwrap();
        for path in ["src/*.ts", "src/other.ts", ":(glob)**", "-a"] {
            std::fs::write(root.join(path), "fixture\n").unwrap();
        }
        assert!(stage(root, &["src".into()], None, None).await.is_err());
        assert!(stage(root, &[".".into()], None, None).await.is_err());
        let chosen = ["src/*.ts".into(), ":(glob)**".into(), "-a".into()];
        stage(root, &chosen, None, None).await.unwrap();
        let staged = status(root).await.unwrap().entries;
        assert_eq!(staged.iter().filter(|e| e.staged).count(), 3);
        assert!(
            staged
                .iter()
                .any(|e| e.path == "src/other.ts" && e.untracked)
        );
        stage(root, &["src/other.ts".into()], None, None)
            .await
            .unwrap();
        unstage(root, &chosen, None, None).await.unwrap();
        assert_eq!(
            git(root, &["diff", "--cached", "--name-only"])
                .await
                .unwrap(),
            "src/other.ts"
        );
        std::fs::remove_file(root.join("README.md")).unwrap();
        stage(root, &["README.md".into()], None, None)
            .await
            .unwrap();
        unstage(root, &["README.md".into()], None, None)
            .await
            .unwrap();
        assert_eq!(
            git(root, &["diff", "--cached", "--name-only"])
                .await
                .unwrap(),
            "src/other.ts"
        );
    }

    #[tokio::test]
    async fn non_utf8_names_cannot_alias_a_different_file() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        init_repo(root).await;
        std::fs::write(root.join(OsStr::from_bytes(b"bad-\xff")), "one").unwrap();
        std::fs::write(root.join("bad-\u{fffd}"), "two").unwrap();
        assert!(status(root).await.unwrap_err().contains("UTF-8"));
        assert!(diff(root, "working").await.unwrap_err().contains("UTF-8"));
        assert!(git(root, &["diff", "--cached"]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn protect_current_and_run_worktrees_even_via_aliases() {
        use std::os::unix::fs::symlink;
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("repo ");
        std::fs::create_dir(&root).unwrap();
        init_repo(&root).await;
        let worker = tmp.path().join("worker\nwith newline");
        let alias = tmp.path().join("alias");
        add_worktree(&root, &worker, "yylva/run-fixture/task/1")
            .await
            .unwrap();
        symlink(&worker, &alias).unwrap();
        assert!(
            remove_worktree(&root, &alias)
                .await
                .unwrap_err()
                .contains("worker")
        );
        assert!(remove_worktree(&root, Path::new("--force")).await.is_err());
        assert!(worker.exists());
        let other = tmp.path().join("other");
        add_worktree(&root, &other, "other").await.unwrap();
        assert!(
            remove_worktree(&other, &other)
                .await
                .unwrap_err()
                .contains("current")
        );
        remove_worktree(&root, &other).await.unwrap();
        assert!(!other.exists());
    }

    #[tokio::test]
    async fn stage_commit_switch_and_refuse_guards() {
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("alpha");
        std::fs::create_dir_all(&repo).unwrap();
        init_repo(&repo).await;

        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        std::fs::write(repo.join("b.txt"), "two\n").unwrap();

        let st = status(&repo).await.unwrap();
        assert!(st.dirty);
        assert_eq!(st.entries.len(), 2);

        // Refuse dirty switch
        assert!(
            switch_branch(&repo, "feat/x", true, Some(&st.head))
                .await
                .is_err()
        );

        // Refuse stale head
        assert!(
            stage(&repo, &["a.txt".to_owned()], Some("deadbeef"), None)
                .await
                .is_err()
        );

        // Selective stage preserves unrelated b.txt
        stage(
            &repo,
            &["a.txt".to_owned()],
            Some(&st.head),
            Some(&st.index_hash),
        )
        .await
        .unwrap();
        let st2 = status(&repo).await.unwrap();
        assert!(st2.entries.iter().any(|e| e.path == "a.txt" && e.staged));
        assert!(st2.entries.iter().any(|e| e.path == "b.txt" && e.untracked));

        commit(&repo, "add a", Some(&st2.head), Some(&st2.index_hash))
            .await
            .unwrap();

        // Refuse default branch push
        assert!(push(&repo, None).await.is_err());

        // Refuse removing main worktree
        assert!(remove_worktree(&repo, &repo).await.is_err());
    }
}
