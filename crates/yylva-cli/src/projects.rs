//! `yylva projects` subcommands for P2.

use clap::Subcommand;
use std::time::Duration;
use yylva_client::Client;

#[derive(Debug, Subcommand)]
pub enum ProjectsCommand {
    /// List registered projects with fresh Git status.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Register or open a project by workspace path.
    Register {
        #[arg(long)]
        workspace: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Resume a project and fetch its fresh summary.
    Resume {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Update revisioned project notes.
    Notes {
        id: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        expected_revision: i64,
        #[arg(long)]
        json: bool,
    },
    /// Update project preferences or last selected session/run IDs.
    Update {
        id: String,
        #[arg(long)]
        last_session_id: Option<String>,
        #[arg(long)]
        last_run_id: Option<String>,
        #[arg(long)]
        preferred_backend: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), String> {
    let out = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    println!("{out}");
    Ok(())
}

pub fn run(command: ProjectsCommand) -> Result<(), String> {
    let client = Client::discover(Duration::from_secs(30))?;
    match command {
        ProjectsCommand::List { json } => {
            let res = client.projects_list()?;
            if json {
                print_json(&res)?;
            } else {
                for p in &res.projects {
                    println!(
                        "{}  {}  {}",
                        p.project.id, p.summary, p.project.canonical_root
                    );
                }
            }
        }
        ProjectsCommand::Register {
            workspace,
            name,
            json,
        } => {
            let res = client.projects_register(&workspace, name.as_deref())?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}  {}", res.project.id, res.summary);
            }
        }
        ProjectsCommand::Resume { id, json } => {
            let res = client.projects_resume(&id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}  {}", res.project.id, res.summary);
            }
        }
        ProjectsCommand::Notes {
            id,
            text,
            expected_revision,
            json,
        } => {
            let res = client.projects_update_notes(&id, &text, expected_revision)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{} note rev={}", res.project.id, res.project.note_revision);
            }
        }
        ProjectsCommand::Update {
            id,
            last_session_id,
            last_run_id,
            preferred_backend,
            json,
        } => {
            let res = client.projects_update(
                &id,
                last_session_id.as_deref(),
                last_run_id.as_deref(),
                preferred_backend.as_deref(),
            )?;
            if json {
                print_json(&res)?;
            } else {
                println!("{} updated", res.project.id);
            }
        }
    }
    Ok(())
}
