//! `yylva git` subcommands for G2.

use clap::Subcommand;
use std::time::Duration;
use yylva_client::Client;

#[derive(Debug, Subcommand)]
pub enum GitCommand {
    /// Show repository status.
    Status {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show structured repository diff.
    Diff {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long, default_value = "working")]
        mode: String,
        #[arg(long)]
        json: bool,
    },
    /// List local branches.
    Branches {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List git worktrees.
    Worktrees {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Stage explicit relative paths.
    Stage {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(required = true)]
        paths: Vec<String>,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long)]
        expected_index_hash: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Unstage explicit relative paths.
    Unstage {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(required = true)]
        paths: Vec<String>,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long)]
        expected_index_hash: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Commit staged changes.
    Commit {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(short, long)]
        message: String,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long)]
        expected_index_hash: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Switch to or create a branch.
    Switch {
        #[arg(long)]
        workspace: Option<String>,
        branch: String,
        #[arg(short = 'c', long)]
        create: bool,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Push current non-default branch to origin.
    Push {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Fast-forward pull current branch.
    Pull {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Add a scratch worktree.
    WorktreeAdd {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        path: String,
        #[arg(long)]
        branch: String,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Remove a scratch worktree.
    WorktreeRemove {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        path: String,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Create a pull request (draft by default).
    PrCreate {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        body: String,
        #[arg(long, default_value_t = true)]
        draft: bool,
        #[arg(long)]
        expected_head: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Edit an existing pull request.
    PrEdit {
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        number: u64,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        expected_repo: Option<String>,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
}

fn resolve_workspace(workspace: Option<String>) -> Result<String, String> {
    if let Some(ws) = workspace {
        return Ok(ws);
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), String> {
    let out = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    println!("{out}");
    Ok(())
}

pub fn run(command: GitCommand) -> Result<(), String> {
    let client = Client::discover(Duration::from_secs(30))?;
    match command {
        GitCommand::Status { workspace, json } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_status(&ws)?;
            if json {
                print_json(&res)?;
            } else {
                println!(
                    "{} ({}) dirty={} entries={}",
                    res.branch,
                    &res.head[..res.head.len().min(8)],
                    res.dirty,
                    res.entries.len()
                );
                for entry in &res.entries {
                    println!(
                        "  {}{} {}",
                        entry.index_status, entry.worktree_status, entry.path
                    );
                }
            }
        }
        GitCommand::Diff {
            workspace,
            mode,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_diff(&ws, &mode)?;
            if json {
                print_json(&res)?;
            } else {
                println!(
                    "{} ({}) files={}",
                    res.branch,
                    res.mode,
                    res.diff.files.len()
                );
                for f in &res.diff.files {
                    if f.is_binary {
                        println!("  {} {} Binary", f.status, f.path);
                    } else {
                        println!(
                            "  {} {} +{} -{}",
                            f.status, f.path, f.additions, f.deletions
                        );
                    }
                }
            }
        }
        GitCommand::Branches { workspace, json } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_branches(&ws)?;
            if json {
                print_json(&res)?;
            } else {
                for b in &res.branches {
                    let marker = if b.current { "*" } else { " " };
                    println!("{marker} {}", b.name);
                }
            }
        }
        GitCommand::Worktrees { workspace, json } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_worktrees(&ws)?;
            if json {
                print_json(&res)?;
            } else {
                for w in &res.worktrees {
                    println!(
                        "{} [{}]{}",
                        w.path,
                        w.branch.as_deref().unwrap_or("detached"),
                        if w.worker { " (worker)" } else { "" }
                    );
                }
            }
        }
        GitCommand::Stage {
            workspace,
            paths,
            expected_head,
            expected_index_hash,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_stage(
                &ws,
                &paths,
                expected_head.as_deref(),
                expected_index_hash.as_deref(),
                &request_id,
            )?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::Unstage {
            workspace,
            paths,
            expected_head,
            expected_index_hash,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_unstage(
                &ws,
                &paths,
                expected_head.as_deref(),
                expected_index_hash.as_deref(),
                &request_id,
            )?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::Commit {
            workspace,
            message,
            expected_head,
            expected_index_hash,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_commit(
                &ws,
                &message,
                expected_head.as_deref(),
                expected_index_hash.as_deref(),
                &request_id,
            )?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::Switch {
            workspace,
            branch,
            create,
            expected_head,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res =
                client.git_switch(&ws, &branch, create, expected_head.as_deref(), &request_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::Push {
            workspace,
            expected_head,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_push(&ws, expected_head.as_deref(), &request_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::Pull {
            workspace,
            expected_head,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_pull(&ws, expected_head.as_deref(), &request_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::WorktreeAdd {
            workspace,
            path,
            branch,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_worktree_add(&ws, &path, &branch, &request_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::WorktreeRemove {
            workspace,
            path,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_worktree_remove(&ws, &path, &request_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::PrCreate {
            workspace,
            title,
            body,
            draft,
            expected_head,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_pr_create(
                &ws,
                &title,
                &body,
                draft,
                expected_head.as_deref(),
                &request_id,
            )?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        GitCommand::PrEdit {
            workspace,
            number,
            title,
            body,
            expected_repo,
            request_id,
            json,
        } => {
            let ws = resolve_workspace(workspace)?;
            let res = client.git_pr_edit(
                &ws,
                number,
                title.as_deref(),
                body.as_deref(),
                expected_repo.as_deref(),
                &request_id,
            )?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
    }
    Ok(())
}
