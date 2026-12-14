//! `yylva opencode` subcommands for O3.

use clap::Subcommand;
use std::time::Duration;
use yylva_client::Client;

#[derive(Debug, Subcommand)]
pub enum OpenCodeCommand {
    /// Show supported and unsupported OpenCode capabilities.
    Capabilities {
        #[arg(long)]
        json: bool,
    },
    /// Reply to a pending session permission request.
    Permission {
        session_id: String,
        #[arg(long)]
        permission_id: String,
        #[arg(long, value_parser = ["once", "reject", "deny"])]
        decision: String,
        #[arg(long)]
        json: bool,
    },
    /// Fetch session diff.
    Diff {
        session_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Interrupt an active session turn.
    Interrupt {
        session_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Attempt to share a session (returns typed unsupported when disabled).
    Share {
        session_id: String,
        #[arg(long)]
        json: bool,
    },
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), String> {
    let out = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    println!("{out}");
    Ok(())
}

pub fn run(command: OpenCodeCommand) -> Result<(), String> {
    let client = Client::discover(Duration::from_secs(30))?;
    match command {
        OpenCodeCommand::Capabilities { json } => {
            let res = client.opencode_capabilities()?;
            if json {
                print_json(&res)?;
            } else {
                println!(
                    "backend={} supported={} unsupported={}",
                    res.backend,
                    res.supported.join(","),
                    res.unsupported
                        .iter()
                        .map(|u| u.operation.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                );
            }
        }
        OpenCodeCommand::Permission {
            session_id,
            permission_id,
            decision,
            json,
        } => {
            let res = client.opencode_permission_reply(&session_id, &permission_id, &decision)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        OpenCodeCommand::Diff { session_id, json } => {
            let res = client.opencode_session_diff(&session_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{res}");
            }
        }
        OpenCodeCommand::Interrupt { session_id, json } => {
            let res = client.opencode_interrupt(&session_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{}", res.detail);
            }
        }
        OpenCodeCommand::Share { session_id, json } => {
            let res = client.opencode_share(&session_id)?;
            if json {
                print_json(&res)?;
            } else {
                println!("{res}");
            }
        }
    }
    Ok(())
}
