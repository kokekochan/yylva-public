//! GitHub repositories through the user's `gh` login.
//!
//! This lets a session start from any repository the user can reach: list it,
//! clone it, work in the checkout, then publish the work as a branch and a
//! pull request. Nothing here stores credentials; `gh` owns authentication.
//! The binary can be overridden with `YYLVA_GH` (used by tests).

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What `publish` should do with a workspace.
#[derive(Debug, Clone, Default)]
pub struct PublishSpec {
    pub workspace: PathBuf,
    /// Branch to publish on. Empty: keep the current branch, or create a
    /// `yylva/…` branch when the current branch is the default branch.
    pub branch: String,
    /// Commit message used when the workspace has uncommitted changes.
    pub message: String,
    /// Pull request title; defaults to the commit message.
    pub title: String,
    pub body: String,
    pub draft: bool,
    pub open_pr: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishResult {
    pub branch: String,
    pub base: String,
    pub commit: String,
    pub committed: bool,
    pub pr_url: Option<String>,
}

impl PublishResult {
    pub fn to_json(&self) -> Value {
        json!({
            "branch": self.branch,
            "base": self.base,
            "commit": self.commit,
            "committed": self.committed,
            "pr_url": self.pr_url,
        })
    }
}

pub struct GitHub {
    gh: PathBuf,
}

impl Default for GitHub {
    fn default() -> Self {
        Self::from_env()
    }
}

/// The user's own config home for `gh` and `git`. The development profile
/// moves `XDG_CONFIG_HOME` to an isolated `…/yylva-dev` namespace, which would
/// hide the user's GitHub login and Git identity (`gh/hosts.yml`,
/// `git/config`). `YYLVA_USER_CONFIG_HOME` wins when set.
fn user_config_home(
    explicit: Option<std::ffi::OsString>,
    xdg: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    if let Some(path) = explicit.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let xdg = PathBuf::from(xdg.filter(|value| !value.is_empty())?);
    if xdg.file_name().is_some_and(|name| name == "yylva-dev") {
        return xdg.parent().map(Path::to_path_buf);
    }
    None
}

async fn run(program: &Path, cwd: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = tokio::process::Command::new(program);
    if let Some(config) = user_config_home(
        std::env::var_os("YYLVA_USER_CONFIG_HOME"),
        std::env::var_os("XDG_CONFIG_HOME"),
    ) {
        command.env("XDG_CONFIG_HOME", config);
    }
    let output = command
        .current_dir(cwd)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .map_err(|error| format!("{}: {error}", program.display()))?;
    if !output.status.success() {
        return Err(format!(
            "{} {} failed ({})",
            program.display(),
            args.first().copied().unwrap_or_default(),
            output.status
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

async fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    run(Path::new("git"), cwd, args).await
}

/// `owner/name`, each part made of the characters GitHub allows. Rejects
/// anything that could be read as an option or a path.
pub fn validate_repo_name(repo: &str) -> Result<(), String> {
    let valid_part = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['-', '.'])
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if valid_part(owner) && valid_part(name) && !name.contains('/') => {
            Ok(())
        }
        _ => Err(format!(
            "invalid repository name {repo:?}: expected owner/name"
        )),
    }
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "work".to_owned()
    } else {
        out.to_owned()
    }
}

impl GitHub {
    pub fn from_env() -> Self {
        let gh = std::env::var_os("YYLVA_GH")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("gh"));
        Self { gh }
    }

    pub fn with_binary(gh: impl Into<PathBuf>) -> Self {
        Self { gh: gh.into() }
    }

    pub(crate) async fn gh(&self, cwd: &Path, args: &[&str]) -> Result<String, String> {
        run(&self.gh, cwd, args).await
    }

    /// True when `gh` is installed and logged in.
    pub async fn available(&self) -> bool {
        self.gh(&std::env::temp_dir(), &["auth", "status"])
            .await
            .is_ok()
    }

    /// Repositories of `owner` (the logged-in user when empty), most recently
    /// updated first.
    pub async fn list_repos(&self, owner: &str, limit: u32) -> Result<Value, String> {
        let limit = limit.clamp(1, 1000).to_string();
        let mut args = vec!["repo", "list"];
        if !owner.is_empty() {
            if owner.starts_with('-') {
                return Err("invalid owner".to_owned());
            }
            args.push(owner);
        }
        args.extend([
            "--limit",
            &limit,
            "--json",
            "nameWithOwner,description,isPrivate,updatedAt,url,defaultBranchRef",
        ]);
        let output = self.gh(&std::env::temp_dir(), &args).await?;
        let repos: Value = serde_json::from_str(&output)
            .map_err(|error| format!("gh repo list returned invalid JSON: {error}"))?;
        let Value::Array(items) = repos else {
            return Err("gh repo list did not return a list".to_owned());
        };
        Ok(Value::Array(
            items
                .into_iter()
                .map(|item| {
                    json!({
                        "repo": item["nameWithOwner"],
                        "description": item["description"],
                        "private": item["isPrivate"],
                        "updated_at": item["updatedAt"],
                        "url": item["url"],
                        "default_branch": item["defaultBranchRef"]["name"],
                    })
                })
                .collect(),
        ))
    }

    /// Clone `owner/name` into `root/name` and return the checkout. An
    /// existing checkout of the same repository is reused, never overwritten.
    pub async fn clone_repo(&self, repo: &str, root: &Path) -> Result<PathBuf, String> {
        validate_repo_name(repo)?;
        let name = repo.rsplit('/').next().unwrap_or(repo);
        let destination = root.join(name);
        if let Ok(metadata) = destination.symlink_metadata() {
            if !metadata.is_dir()
                || crate::repo_root(&destination)?
                    != destination.canonicalize().map_err(|e| e.to_string())?
            {
                return Err("clone destination exists and is not a standalone checkout".into());
            }
            let origin = git(&destination, &["remote", "get-url", "origin"])
                .await
                .map_err(|_| {
                    format!(
                        "{} exists and is not a clone of {repo}",
                        destination.display()
                    )
                })?;
            if !github_slug(&origin).is_some_and(|slug| slug.eq_ignore_ascii_case(repo)) {
                return Err(format!(
                    "{} exists with a different origin than {repo}",
                    destination.display()
                ));
            }
            return Ok(destination);
        }
        std::fs::create_dir_all(root).map_err(|error| format!("{}: {error}", root.display()))?;
        let destination_text = destination.to_string_lossy().into_owned();
        self.gh(root, &["repo", "clone", repo, &destination_text])
            .await?;
        Ok(destination)
    }

    /// Commit any changes, push to `origin` on a working branch and (when
    /// asked) open or reuse a pull request against the default branch.
    pub async fn publish(&self, spec: &PublishSpec) -> Result<PublishResult, String> {
        let root = crate::repo_root(&spec.workspace)?;
        let current = git(&root, &["branch", "--show-current"]).await?;
        let base = git(
            &root,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        )
        .await
        .ok()
        .and_then(|value| value.strip_prefix("origin/").map(str::to_owned))
        .ok_or("cannot identify the default branch. Check origin/HEAD before publishing")?;
        let message = spec.message.trim();

        let branch = if !spec.branch.trim().is_empty() {
            spec.branch.trim().to_owned()
        } else if current.is_empty() || current == base {
            let suffix = uuid::Uuid::new_v4().simple().to_string();
            format!("yylva/{}-{}", slug(message), &suffix[..6])
        } else {
            current.clone()
        };
        git(&root, &["check-ref-format", "--branch", &branch])
            .await
            .map_err(|_| format!("invalid branch name {branch:?}"))?;
        if branch == base {
            return Err(format!("refusing to publish directly to {base}"));
        }
        if branch != current {
            let exists = git(
                &root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{branch}"),
                ],
            )
            .await
            .is_ok();
            if exists {
                git(&root, &["switch", &branch]).await?;
            } else {
                git(&root, &["switch", "-c", &branch]).await?;
            }
        }

        let dirty = !git(&root, &["status", "--porcelain"]).await?.is_empty();
        if dirty {
            if message.is_empty() {
                return Err("a commit message is required for uncommitted changes".to_owned());
            }
            git(&root, &["add", "-A"]).await?;
            git(&root, &["commit", "-q", "-m", message]).await?;
        }
        let ahead = git(
            &root,
            &["rev-list", "--count", &format!("origin/{base}..HEAD")],
        )
        .await?
        .parse::<u64>()
        .map_err(|_| "could not compare with the default branch")?;
        if ahead == 0 {
            return Err(format!(
                "nothing to publish: {branch} has no commits beyond {base}"
            ));
        }
        let commit = git(&root, &["rev-parse", "HEAD"]).await?;
        git(&root, &["push", "-q", "-u", "origin", &branch]).await?;

        let pr_url = if spec.open_pr {
            match self
                .gh(
                    &root,
                    &["pr", "view", &branch, "--json", "url", "-q", ".url"],
                )
                .await
            {
                Ok(url) if !url.is_empty() => Some(url),
                _ => {
                    let title = if spec.title.trim().is_empty() {
                        if message.is_empty() {
                            branch.as_str()
                        } else {
                            message
                        }
                    } else {
                        spec.title.trim()
                    };
                    let mut args = vec![
                        "pr", "create", "--head", &branch, "--base", &base, "--title", title,
                        "--body", &spec.body,
                    ];
                    if spec.draft {
                        args.push("--draft");
                    }
                    let output = self.gh(&root, &args).await?;
                    output.lines().last().map(str::to_owned)
                }
            }
        } else {
            None
        };

        Ok(PublishResult {
            branch,
            base,
            commit,
            committed: dirty,
            pr_url,
        })
    }
}

pub(crate) fn github_slug(origin: &str) -> Option<&str> {
    let url = origin.trim().trim_end_matches('/');
    let name = [
        "https://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    let slug = name.strip_suffix(".git").unwrap_or(name);
    validate_repo_name(slug).ok()?;
    Some(slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn sh(cwd: &Path, script: &str) {
        let status = std::process::Command::new("sh")
            .current_dir(cwd)
            .args(["-c", script])
            .status()
            .expect("sh");
        assert!(status.success(), "{script}");
    }

    /// A stand-in for `gh` that records its arguments and answers the
    /// subcommands used here without network access.
    fn fake_gh(dir: &Path, remote: &Path) -> PathBuf {
        let path = dir.join("gh");
        let script = format!(
            r#"#!/bin/sh
echo "$*" >> "{log}"
case "$1 $2" in
  "auth status") exit 0 ;;
  "repo list") echo '[{{"nameWithOwner":"o/r","description":"d","isPrivate":true,"updatedAt":"2026-12-13T00:00:00Z","url":"https://github.com/o/r","defaultBranchRef":{{"name":"main"}}}}]' ;;
  "repo clone") git clone -q "{remote}" "$4" ;;
  "pr view") exit 1 ;;
  "pr create") echo "Creating pull request"; echo "https://github.com/o/r/pull/7" ;;
  *) exit 2 ;;
esac
"#,
            log = dir.join("gh.log").display(),
            remote = remote.display()
        );
        std::fs::write(&path, script).expect("write gh");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        path
    }

    fn remote(dir: &Path) -> PathBuf {
        let remote = dir.join("remote.git");
        sh(
            dir,
            "git init -q --bare -b main remote.git && git init -q -b main seed && cd seed \
             && git -c user.name=t -c user.email=t@t commit -q --allow-empty -m init \
             && git push -q ../remote.git main",
        );
        remote
    }

    #[test]
    fn checkout_reuse_requires_the_exact_github_origin() {
        for origin in [
            "https://github.com/owner/project.git",
            "git@github.com:owner/project",
            "ssh://git@github.com/owner/project.git",
        ] {
            assert_eq!(github_slug(origin), Some("owner/project"));
        }
        for origin in [
            "https://invalid.example/owner/project",
            "/foo/owner/project",
            "git@github.com:fake/owner/project",
            "https://github.com/owner/project?x",
        ] {
            assert!(github_slug(origin).is_none());
        }
    }

    #[test]
    fn repo_names_are_validated() {
        assert!(validate_repo_name("kokekochan/yylva_").is_ok());
        assert!(validate_repo_name("o/r.js").is_ok());
        for bad in [
            "", "o", "o/", "/r", "-o/r", "o/-r", "o/r/x", "o/../r", "o/r;ls", "o/.r",
        ] {
            assert!(validate_repo_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn user_config_home_escapes_only_the_dev_namespace() {
        let os = |s: &str| Some(std::ffi::OsString::from(s));
        assert_eq!(
            user_config_home(None, os("/home/u/.config/yylva-dev")),
            Some(PathBuf::from("/home/u/.config"))
        );
        assert_eq!(user_config_home(None, os("/home/u/.config")), None);
        assert_eq!(user_config_home(None, None), None);
        assert_eq!(
            user_config_home(os("/custom"), os("/home/u/.config/yylva-dev")),
            Some(PathBuf::from("/custom"))
        );
    }

    #[test]
    fn slugs_are_branch_safe() {
        assert_eq!(slug("Fix the bar: icons!"), "fix-the-bar-icons");
        assert_eq!(slug("   "), "work");
    }

    #[tokio::test]
    async fn lists_clones_and_reuses_checkouts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let remote = remote(dir.path());
        let github = GitHub::with_binary(fake_gh(dir.path(), &remote));
        assert!(github.available().await);

        let repos = github.list_repos("", 5).await.expect("list");
        assert_eq!(repos[0]["repo"], "o/r");
        assert_eq!(repos[0]["default_branch"], "main");

        let root = dir.path().join("Projects");
        let checkout = github.clone_repo("o/r", &root).await.expect("clone");
        assert_eq!(checkout, root.join("r"));
        assert!(checkout.join(".git").exists());

        // The fake clone's origin is a local path, so a second clone of the
        // same name is refused rather than silently reused.
        assert!(github.clone_repo("o/r", &root).await.is_err());
        assert!(github.clone_repo("-o/r", &root).await.is_err());
    }

    #[tokio::test]
    async fn publish_branches_commits_pushes_and_opens_a_pr() {
        let dir = tempfile::tempdir().expect("tempdir");
        let remote = remote(dir.path());
        let github = GitHub::with_binary(fake_gh(dir.path(), &remote));
        sh(
            dir.path(),
            "git clone -q remote.git work && cd work && git remote set-head origin main \
             && git config user.name t && git config user.email t@t && echo hi > a.txt",
        );
        let work = dir.path().join("work");

        let result = github
            .publish(&PublishSpec {
                workspace: work.clone(),
                message: "Add greeting".to_owned(),
                open_pr: true,
                ..PublishSpec::default()
            })
            .await
            .expect("publish");
        assert!(
            result.branch.starts_with("yylva/add-greeting-"),
            "{}",
            result.branch
        );
        assert_eq!(result.base, "main");
        assert!(result.committed);
        assert_eq!(
            result.pr_url.as_deref(),
            Some("https://github.com/o/r/pull/7")
        );

        let pushed = git(
            &remote,
            &["rev-parse", &format!("refs/heads/{}", result.branch)],
        )
        .await
        .expect("pushed branch");
        assert_eq!(pushed, result.commit);
        let main = git(&remote, &["rev-parse", "refs/heads/main"])
            .await
            .expect("main");
        assert_ne!(main, result.commit, "main must not move");

        let log = std::fs::read_to_string(dir.path().join("gh.log")).expect("log");
        assert!(
            log.contains("pr create --head yylva/add-greeting-"),
            "{log}"
        );
        assert!(log.contains("--base main"), "{log}");

        // Clean and already pushed: nothing new, but publishing again on the
        // same branch is fine.
        let again = github
            .publish(&PublishSpec {
                workspace: work.clone(),
                ..PublishSpec::default()
            })
            .await
            .expect("republish");
        assert_eq!(again.branch, result.branch);
        assert!(!again.committed);
        assert_eq!(again.pr_url, None);
    }

    #[tokio::test]
    async fn publish_refuses_the_default_branch_and_empty_work() {
        let dir = tempfile::tempdir().expect("tempdir");
        let remote = remote(dir.path());
        let github = GitHub::with_binary(fake_gh(dir.path(), &remote));
        sh(
            dir.path(),
            "git clone -q remote.git work && cd work && git remote set-head origin main",
        );
        let work = dir.path().join("work");
        let error = github
            .publish(&PublishSpec {
                workspace: work.clone(),
                branch: "main".to_owned(),
                ..PublishSpec::default()
            })
            .await
            .expect_err("main");
        assert!(error.contains("refusing"), "{error}");
        let error = github
            .publish(&PublishSpec {
                workspace: work,
                ..PublishSpec::default()
            })
            .await
            .expect_err("empty");
        assert!(error.contains("nothing to publish"), "{error}");
    }
}
