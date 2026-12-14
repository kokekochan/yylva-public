//! Single-line local helper. No daemon discovery, provider access or argv data.
use clap::Subcommand;
use serde_json::{Value, json};
use std::io::{self, BufRead, IsTerminal};
use std::process::ExitCode;
use yylva_core::chat_profile::{self, ChatProfileInput};

#[derive(Debug, Subcommand)]
pub(super) enum Action {
    /// Print the saved connection without its key.
    Show,
    /// Save a connection and optional reviewed AGENTS.md from one JSON line.
    Save,
    /// Preview the chosen project's AGENTS.md for one destination. Omit the key.
    Preview,
    /// Remove the connection, credential and instruction approval.
    Clear,
}

fn input(reader: impl BufRead) -> Result<ChatProfileInput, String> {
    const LIMIT: u64 = 16 * 1024;
    const ERROR: &str = "Expected one chat settings JSON line of at most 16 KiB on stdin.";
    let mut line = Vec::new();
    reader
        .take(LIMIT + 1)
        .read_until(b'\n', &mut line)
        .map_err(|_| ERROR)?;
    if line.len() as u64 > LIMIT {
        return Err(ERROR.into());
    }
    // A serde error can contain a field value or unknown field name.
    serde_json::from_slice(&line).map_err(|_| ERROR.into())
}

fn execute(action: Action) -> Result<Value, String> {
    if matches!(action, Action::Save | Action::Preview) && io::stdin().is_terminal() {
        return Err("Supply a JSON line on stdin through a pipe.".into());
    }
    Ok(match action {
        Action::Show => json!({"ok":true, "profile":chat_profile::load()?}),
        Action::Save => {
            json!({"ok":true, "profile":chat_profile::save(input(io::stdin().lock())?)?})
        }
        Action::Preview => {
            json!({"ok":true, "preview":chat_profile::preview(input(io::stdin().lock())?)?})
        }
        Action::Clear => {
            chat_profile::clear()?;
            json!({"ok":true, "profile":null})
        }
    })
}

pub(super) fn failure(message: &str) -> ExitCode {
    println!("{}", json!({"ok":false, "error":message}));
    ExitCode::FAILURE
}

pub(super) fn run(action: Action) -> ExitCode {
    match execute(action) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(error) => failure(&error),
    }
}
