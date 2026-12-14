//! An applied review belongs in the worktree only. Comparing against HEAD
//! misses new files, and writing the real index would stage user changes.

use crate::{command_bytes, git_command, git_output, repo_root, tracked_changes};
use std::path::Path;
use tokio::process::Command;

fn readonly(root: &Path) -> Command {
    let mut command = git_command(root, &[]);
    command
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.splitIndex=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "core.sparseCheckout=false",
            "-c",
            "core.fileMode=true",
        ]);
    command
}

// Even a quiet diff can invoke a configured clean or process filter. Only
// inspect the setting names, never the command values. Filter-dependent files
// that cannot be compared locally must fail closed.
async fn without_filters(root: &Path) -> Result<Command, String> {
    let args = [
        "config",
        "--null",
        "--name-only",
        "--get-regexp",
        r"^filter\..+\.(clean|process)$",
    ];
    let result = readonly(root)
        .args(args)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    let mut diff = readonly(root);
    if result.status.code() != Some(1) {
        let names = git_output(&args, result)?;
        for name in names.split(|c| *c == 0).filter(|s| !s.is_empty()) {
            let name = std::str::from_utf8(name)
                .ok()
                .filter(|s| !s.contains('=') && !s.chars().any(char::is_control))
                .ok_or("invalid Git filter name")?;
            diff.arg("-c").arg(format!("{name}="));
        }
    }
    Ok(diff)
}

async fn clean(mut command: Command) -> Result<bool, String> {
    let output = command
        .args([
            "--quiet",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=none",
            "--",
        ])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("Git could not verify the review checkout".into()),
    }
}

async fn validate(root: &Path, trees: &[&str]) -> Result<(), String> {
    if repo_root(root)? != root {
        return Err("review requires the original repository root".into());
    }
    for tree in trees {
        if !matches!(tree.len(), 40 | 64)
            || !tree.bytes().all(|c| c.is_ascii_hexdigit())
            || command_bytes(readonly(root), &["cat-file", "-t", tree]).await? != b"tree\n"
        {
            return Err("invalid review tree".into());
        }
    }
    Ok(())
}

pub(super) async fn diff(
    root: &Path,
    base: &str,
    reviewed: &str,
) -> Result<yylva_core::Diff, String> {
    let trees = [base, reviewed];
    validate(root, &trees).await?;
    tracked_changes(readonly(root), reviewed, &trees).await
}

pub(super) async fn matches(
    root: &Path,
    base_head: &str,
    expected_tree: &str,
    other_tree: &str,
) -> Result<bool, String> {
    validate(root, &[expected_tree, other_tree]).await?;
    let head = crate::git(root, &["rev-parse", "HEAD"]).await?;
    if head != base_head {
        return Ok(false);
    }
    let mut index = readonly(root);
    index.args(["diff", "--cached", "--ita-visible-in-index"]);
    if !clean(index).await? {
        return Ok(false);
    }

    // Reading the expected tree into a fresh *private* index lets Git check
    // mode changes, renames, deletions and new files like ordinary entries.
    // No add, object creation or worktree update is involved.
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let index = scratch.path().join("index");
    let run = async |args: &[&str]| {
        let mut command = readonly(root);
        command.env("GIT_INDEX_FILE", &index);
        command_bytes(command, args).await
    };
    run(&["read-tree", expected_tree]).await?;
    let mut diff = without_filters(root).await?;
    diff.env("GIT_INDEX_FILE", &index).arg("diff");
    if !clean(diff).await? {
        return Ok(false);
    }
    // Ordinary untracked-file checks skip ignored files. A path removed
    // by this review must be absent even when a new .gitignore hides it.
    // Ask Git for names only and keep them literal, including brackets.
    let deleted = run(&[
        "diff",
        "--cached",
        "--name-only",
        "--no-renames",
        "--diff-filter=D",
        "--no-ext-diff",
        "--no-textconv",
        "-z",
        other_tree,
        "--",
    ])
    .await?;
    let paths = std::str::from_utf8(&deleted)
        .map_err(|_| "invalid review deletion path")?
        .split_terminator('\0')
        .collect::<Vec<_>>();
    for batch in paths.chunks(32) {
        let mut args = vec!["--literal-pathspecs", "ls-files", "--others", "-z", "--"];
        args.extend_from_slice(batch);
        if !run(&args).await?.is_empty() {
            return Ok(false);
        }
    }
    Ok(run(&[
        "ls-files",
        "-z",
        "--others",
        "--directory",
        "--no-empty-directory",
        "--exclude-standard",
    ])
    .await?
    .is_empty())
}

#[cfg(test)]
mod tests {
    use crate::{GitCli, git};
    use std::{fs, path::Path};
    use yylva_core::GitBackend;

    async fn repo() -> (tempfile::TempDir, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "Test"],
            &["config", "user.email", "test@example.com"],
        ] {
            git(root, args).await.unwrap();
        }
        fs::write(root.join("a"), "same\n").unwrap();
        fs::write(root.join("b"), "remove\n").unwrap();
        fs::write(root.join(".gitignore"), "/build/\n").unwrap();
        git(root, &["add", "--all"]).await.unwrap();
        git(root, &["commit", "-qm", "base"]).await.unwrap();
        let head = git(root, &["rev-parse", "HEAD"]).await.unwrap();
        let tree = git(root, &["rev-parse", "HEAD^{tree}"]).await.unwrap();
        (dir, head, tree)
    }

    fn index(root: &Path) -> Vec<u8> {
        fs::read(root.join(".git/index")).unwrap()
    }

    #[tokio::test]
    async fn exact_unstaged_tree_includes_new_files_and_preserves_index() {
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        let git_cli = GitCli::new();
        assert!(
            git_cli
                .matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
        fs::write(root.join("a"), "edit\n").unwrap();
        fs::rename(root.join("b"), root.join("renamed")).unwrap();
        fs::write(root.join("binary"), b"\0binary\xff").unwrap();
        git(root, &["add", "--all"]).await.unwrap();
        let target = git(root, &["write-tree"]).await.unwrap();
        let diff = git_cli.review_diff(root, &tree, &target).await.unwrap();
        assert_eq!(diff.tree_hash, target);
        assert!(diff.files.iter().any(|file| file.is_binary));
        assert!(diff.files.iter().any(|file| file.path == "renamed"));
        let staged = index(root);
        assert!(
            !git_cli
                .matches_worktree(root, &head, &target, &tree)
                .await
                .unwrap()
        );
        assert_eq!(staged, index(root));
        git(root, &["read-tree", "HEAD"]).await.unwrap();
        let untouched = index(root);
        assert!(
            !git_cli
                .matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
        assert!(
            git_cli
                .matches_worktree(root, &head, &target, &tree)
                .await
                .unwrap()
        );
        fs::create_dir(root.join("build")).unwrap();
        fs::write(root.join("build/ignored"), "build").unwrap();
        assert!(
            git_cli
                .matches_worktree(root, &head, &target, &tree)
                .await
                .unwrap()
        );
        fs::write(root.join("binary"), b"\0binary\xfe").unwrap();
        assert!(
            !git_cli
                .matches_worktree(root, &head, &target, &tree)
                .await
                .unwrap()
        );
        fs::write(root.join("binary"), b"\0binary\xff").unwrap();
        fs::write(root.join("unrelated"), "user edit").unwrap();
        assert!(
            !git_cli
                .matches_worktree(root, &head, &target, &tree)
                .await
                .unwrap()
        );
        assert_eq!(untouched, index(root));
        assert_eq!(fs::read(root.join("unrelated")).unwrap(), b"user edit");
    }

    #[tokio::test]
    async fn ignores_unrelated_build_outputs_but_proves_reviewed_paths_are_gone() {
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        let generated = root.join("generated-[x].tmp");
        fs::write(&generated, "artifact").unwrap();
        git(root, &["add", "--all"]).await.unwrap();
        let reviewed = git(root, &["write-tree"]).await.unwrap();
        git(root, &["read-tree", "HEAD"]).await.unwrap();
        fs::write(root.join(".git/info/exclude"), "generated-*.tmp\n").unwrap();
        fs::write(root.join("generated-x.tmp"), "unrelated").unwrap();
        let untouched = index(root);
        let backend = GitCli::new();
        assert!(
            !backend
                .matches_worktree(root, &head, &tree, &reviewed)
                .await
                .unwrap()
        );
        fs::remove_file(generated).unwrap();
        assert!(
            backend
                .matches_worktree(root, &head, &tree, &reviewed)
                .await
                .unwrap()
        );
        assert_eq!(untouched, index(root));
    }

    #[tokio::test]
    async fn ignores_empty_directories_but_rejects_an_intent_to_add_index() {
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        let git = GitCli::new();
        fs::create_dir(root.join("empty")).unwrap();
        assert!(
            git.matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
        fs::write(root.join("new"), "new").unwrap();
        crate::git(root, &["add", "new"]).await.unwrap();
        let reviewed = crate::git(root, &["write-tree"]).await.unwrap();
        crate::git(root, &["read-tree", "HEAD"]).await.unwrap();
        assert!(
            git.matches_worktree(root, &head, &reviewed, &tree)
                .await
                .unwrap()
        );
        crate::git(root, &["add", "-N", "new"]).await.unwrap();
        let staged = index(root);
        assert!(
            !git.matches_worktree(root, &head, &reviewed, &tree)
                .await
                .unwrap()
        );
        assert_eq!(staged, index(root));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn proof_detects_an_unreviewed_executable_bit() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        git(root, &["config", "core.filemode", "false"])
            .await
            .unwrap();
        fs::set_permissions(root.join("a"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            !GitCli::new()
                .matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn review_proof_uses_original_tree_objects_not_local_replace_refs() {
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        fs::write(root.join("a"), "real change\n").unwrap();
        git(root, &["add", "a"]).await.unwrap();
        let target = git(root, &["write-tree"]).await.unwrap();
        git(root, &["read-tree", "HEAD"]).await.unwrap();
        git(
            root,
            &["update-ref", &format!("refs/replace/{target}"), &tree],
        )
        .await
        .unwrap();
        let backend = GitCli::new();
        let diff = backend.review_diff(root, &tree, &target).await.unwrap();
        assert_eq!(diff.files.len(), 1);
        assert!(diff.files[0].patch.contains("+real change"));
        assert!(
            backend
                .matches_worktree(root, &head, &target, &tree)
                .await
                .unwrap()
        );
        assert!(backend.review_diff(root, &tree, &head).await.is_err());
        assert!(
            backend
                .matches_worktree(root, &head, &head, &tree)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn stale_heads_malformed_trees_and_nested_directories_are_not_matches() {
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        git(root, &["commit", "--allow-empty", "-qm", "same tree"])
            .await
            .unwrap();
        let git_cli = GitCli::new();
        assert!(
            git_cli
                .review_diff(root, &tree, &"1".repeat(40))
                .await
                .is_err()
        );
        assert!(
            git_cli
                .review_diff(root, "--output=oops", &tree)
                .await
                .is_err()
        );
        assert!(!root.join("oops").exists());
        assert!(
            !git_cli
                .matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
        assert!(
            git_cli
                .matches_worktree(root, &head, "--reset", &tree)
                .await
                .is_err()
        );
        assert!(
            git_cli
                .matches_worktree(root, &head, &"x".repeat(40), &tree)
                .await
                .is_err()
        );
        fs::create_dir(root.join("nested")).unwrap();
        assert!(
            git_cli
                .matches_worktree(&root.join("nested"), &head, &tree, &tree)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn checkout_proof_does_not_run_clean_filters_external_diffs_or_index_hooks() {
        let (dir, head, tree) = repo().await;
        let root = dir.path();
        fs::write(root.join(".git/info/attributes"), "a filter=check\n").unwrap();
        git(
            root,
            &["config", "filter.check.clean", "touch invoked; cat"],
        )
        .await
        .unwrap();
        git(root, &["config", "diff.external", "touch invoked"])
            .await
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let hook = root.join(".git/hooks/post-index-change");
            fs::write(&hook, "#!/bin/sh\ntouch invoked\n").unwrap();
            fs::set_permissions(hook, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let untouched = index(root);
        let git_cli = GitCli::new();
        assert!(
            git_cli
                .matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
        fs::write(root.join("a"), "edit\n").unwrap();
        assert!(
            !git_cli
                .matches_worktree(root, &head, &tree, &tree)
                .await
                .unwrap()
        );
        assert!(!root.join("invoked").exists());
        assert_eq!(untouched, index(root));
    }
}
