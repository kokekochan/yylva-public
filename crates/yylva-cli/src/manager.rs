//! `yylva manager` subcommands for A3.

use clap::Subcommand;
use std::time::Duration;
use yylva_client::Client;

#[derive(Debug, Subcommand)]
pub enum ManagerCommand {
    /// List active and completed runs with inbox count.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Open detail card for a run.
    Open {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Record a message in run history only. This does not prompt the worker.
    Steer {
        id: String,
        #[arg(long)]
        message: String,
        #[arg(long)]
        expected_generation: u64,
        #[arg(long, default_value = "")]
        request_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Pause a run.
    Pause {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Resume a paused run.
    Resume {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Cancel a run.
    Cancel {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// List open attention inbox items.
    Inbox {
        #[arg(long)]
        json: bool,
    },
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), String> {
    let out = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    println!("{out}");
    Ok(())
}

pub fn run(command: ManagerCommand) -> Result<(), String> {
    let client = Client::discover(Duration::from_secs(30))?;
    match command {
        ManagerCommand::List { json } => {
            let res = client.manager_list()?;
            if json {
                print_json(&res)?;
            } else {
                println!(
                    "active={} completed={} inbox={}",
                    res.active.len(),
                    res.completed.len(),
                    res.inbox_count
                );
                for r in &res.active {
                    println!("  [active] {} ({}) {} - {}", r.id, r.mode, r.status, r.goal);
                }
            }
        }
        ManagerCommand::Open { id, json } => {
            let res = client.manager_detail(&id)?;
            if json {
                print_json(&res)?;
            } else {
                println!(
                    "{} ({}) status={} gen={}",
                    res.id, res.mode, res.status, res.generation
                );
            }
        }
        ManagerCommand::Steer {
            id,
            message,
            expected_generation,
            request_id,
            json,
        } => {
            let res = client.manager_steer(&id, &message, expected_generation, &request_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        ManagerCommand::Pause { id, json } => {
            let res = client.manager_pause(&id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("paused {id}");
            }
        }
        ManagerCommand::Resume { id, json } => {
            let res = client.manager_resume(&id)?;
            if json {
                print_json(&res)?;
            } else if res["status"] == "awaiting_approval" {
                println!("Review the interrupted work with yylva run approve {id}");
            } else {
                println!("resumed {id}");
            }
        }
        ManagerCommand::Cancel { id, json } => {
            let res = client.manager_cancel(&id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("canceled {id}");
            }
        }
        ManagerCommand::Inbox { json } => {
            let res = client.manager_inbox()?;
            if json {
                print_json(&res)?;
            } else {
                println!("{res}");
            }
        }
    }
    Ok(())
}
