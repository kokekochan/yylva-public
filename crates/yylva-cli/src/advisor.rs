//! Offline advisory view. Never use session, catalog, refresh or discovery
//! endpoints that can trigger an upstream request.

use serde::Deserialize;
use std::process::ExitCode;
use std::time::Duration;
use yylva_client::Client;
use yylva_core::{Run, UsageSnapshot};
use yylva_usage::advisor::{Advice, advise};

#[derive(Deserialize)]
struct Usage {
    snapshots: Vec<UsageSnapshot>,
    collected_at: i64,
}

#[derive(Deserialize)]
struct History {
    runs: Vec<Run>,
}

fn read() -> Result<Advice, &'static str> {
    let client = Client::discover(Duration::from_secs(3))
        .map_err(|_| "Cannot reach a matching local daemon.")?;
    // The v10 server returns up to 100 complete runs, including their sessions.
    // Avoid loading an unbounded history into the desktop's helper process.
    let usage = client
        .get_bounded::<Usage>("/v1/usage", 4 * 1024 * 1024)
        .ok();
    let history = client
        .get_bounded::<History>("/v1/runs", 8 * 1024 * 1024)
        .ok();
    if usage.is_none() && history.is_none() {
        return Err("Both local snapshots are unavailable or too large.");
    }
    Ok(advise(
        history.as_ref().map(|h| h.runs.as_slice()),
        usage
            .as_ref()
            .map(|u| (u.snapshots.as_slice(), u.collected_at)),
    ))
}

pub fn run(json: bool) -> ExitCode {
    let advice = match read() {
        Ok(advice) => advice,
        Err(message) => {
            eprintln!("yylva usage advise: {message}");
            return ExitCode::FAILURE;
        }
    };
    if json {
        println!(
            "{}",
            serde_json::to_string(&advice).expect("advice serializes")
        );
    } else {
        println!("{}", advice.summary);
        for item in advice.recommendations {
            println!("\n{}\n  {}\n  {}", item.title, item.evidence, item.action);
        }
        println!();
        for note in advice.limitations {
            println!("{note}");
        }
    }
    ExitCode::SUCCESS
}
