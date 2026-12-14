//! Views over the existing Ratchet gateway. All authorization stays in the daemon.

use clap::Subcommand;
use serde_json::Value;
use std::io::{self, Write};
use std::time::Duration;
use yylva_client::{Client, ratchet::terminal_text};

#[derive(Debug, Subcommand)]
pub enum RatchetCommand {
    /// Summarize conversations, running work and pending decisions.
    Status,
    /// List recent Ratchet runs.
    Runs,
    /// Inspect a single run.
    Show { id: String },
    /// Follow events until the run settles. Interrupting the viewer does not stop the run.
    Watch {
        id: String,
        /// Fetch a single event page without polling run status.
        #[arg(long)]
        once: bool,
        /// Resume after this event ID (exclusive).
        #[arg(long, default_value_t = 0)]
        after: u64,
    },
    /// List pending remote requests and paused workflows.
    Decisions,
}

fn field(row: &Value, key: &str) -> String {
    terminal_text(row[key].as_str().unwrap_or("—"))
}

fn items<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], String> {
    value[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("Missing Ratchet {key} list"))
}

fn run_line(run: &Value) -> String {
    format!(
        "{}  {}  {}  {}",
        field(run, "run_id"),
        field(run, "status"),
        field(run, "mode"),
        field(run, "brief")
    )
}

fn human(command: &RatchetCommand, value: &Value) -> Result<String, String> {
    use RatchetCommand::*;
    let mut lines = Vec::new();
    match command {
        Status => {
            let active = items(value, "active_runs")?;
            lines.push(format!(
                "{} conversations · {} active runs · {} pending decisions · {} paused workflows",
                items(value, "projects")?.len(),
                active.len(),
                value["pending_decisions"]
                    .as_u64()
                    .ok_or("Missing decision count")?,
                value["waiting_workflows"]
                    .as_u64()
                    .ok_or("Missing workflow count")?
            ));
            for run in active {
                lines.push(format!("{}  {}", field(run, "run_id"), field(run, "brief")));
            }
        }
        Runs => {
            lines.extend(items(value, "runs")?.iter().map(run_line));
            if lines.is_empty() {
                lines.push("No recent Ratchet runs.".into());
            }
        }
        Show { .. } => {
            let run = &value["run"];
            lines.push(run_line(run));
            if let Some(message) = run["error"].as_str() {
                lines.push(format!("Error: {}", terminal_text(message)));
            }
            for file in run["current_attempt"]["files_changed"]
                .as_array()
                .into_iter()
                .flatten()
            {
                lines.push(format!("Changed: {}", field(file, "path")));
            }
        }
        Watch { .. } => {
            for event in items(value, "events")? {
                let payload = &event["payload"];
                let detail = ["text", "summary", "reason", "error"]
                    .iter()
                    .find_map(|k| payload[k].as_str())
                    .unwrap_or("");
                lines.push(format!(
                    "#{}  {}  {}  {}",
                    event["id"],
                    field(event, "source"),
                    field(event, "event_type"),
                    terminal_text(detail)
                ));
            }
            lines.push(format!("Resume with --after {}", value["last_event_id"]));
        }
        Decisions => {
            for request in items(value, "commands")? {
                lines.push(format!(
                    "Request {}  {}  {}",
                    field(request, "approval_id"),
                    field(request, "action"),
                    field(request, "requested_by")
                ));
            }
            for workflow in items(value, "workflows")? {
                lines.push(format!(
                    "Workflow {}  run {}",
                    field(workflow, "workflow_id"),
                    field(workflow, "run_id")
                ));
            }
            if lines.is_empty() {
                lines.push("No pending Ratchet decisions.".into());
            }
        }
    }
    Ok(lines.join("\n"))
}

// A cursor is only safe to persist if it accounts for every returned row.
fn page_cursor(page: &Value, after: u64) -> Result<(u64, bool), String> {
    let mut cursor = after;
    for event in items(page, "events")? {
        cursor = event["id"]
            .as_u64()
            .filter(|id| *id > cursor)
            .ok_or("Ratchet event IDs did not advance")?;
    }
    let more = page["has_more"]
        .as_bool()
        .ok_or("Missing Ratchet pagination flag")?;
    if page["last_event_id"].as_u64() != Some(cursor) || (more && cursor == after) {
        return Err("Inconsistent Ratchet event cursor".into());
    }
    Ok((cursor, more))
}

fn emit(command: &RatchetCommand, value: &Value, json: bool) -> Result<(), String> {
    let output = if json {
        value.to_string()
    } else {
        human(command, value)?
    };
    let mut out = io::stdout().lock();
    writeln!(out, "{output}")
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

pub fn run(command: RatchetCommand, json: bool) -> Result<(), String> {
    use RatchetCommand::*;
    let client = Client::discover(Duration::from_secs(30))?;
    let value = match &command {
        Status => client.ratchet_status()?,
        Runs => client.ratchet_runs()?,
        Show { id } => client.ratchet_run(id)?,
        Decisions => client.ratchet_decisions()?,
        Watch { id, once, after } => {
            let mut cursor = *after;
            loop {
                // Check status before reading events so we don't miss the final transition.
                let following = if *once {
                    false
                } else {
                    let detail = client.ratchet_run(id)?;
                    matches!(
                        detail["run"]["status"]
                            .as_str()
                            .ok_or("Missing Ratchet run status")?,
                        "queued" | "running"
                    )
                };
                let page = client.ratchet_events(id, cursor)?;
                let (next, more) = page_cursor(&page, cursor)?;
                if *once || next != cursor || !following {
                    emit(&command, &page, json)?;
                }
                if *once || (!following && !more) {
                    return Ok(());
                }
                cursor = next;
                if !more {
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        }
    };
    emit(&command, &value, json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::json;

    #[test]
    fn ratchet_commands_parse_with_json() {
        for sub in [
            "status",
            "runs",
            "show abc",
            "watch abc --once --after 42",
            "decisions",
        ] {
            let cli = crate::Cli::try_parse_from(
                ["yylva", "ratchet"]
                    .into_iter()
                    .chain(sub.split_whitespace())
                    .chain(["--json"]),
            )
            .unwrap();
            assert!(matches!(
                cli.command,
                crate::Command::Ratchet { json: true, .. }
            ));
        }
    }

    #[test]
    fn cursor_is_exclusive_and_cannot_skip_or_repeat_events() {
        let mut page =
            json!({"ok":true,"events":[{"id":7},{"id":9}],"last_event_id":9,"has_more":true});
        assert_eq!(page_cursor(&page, 4), Ok((9, true)));
        assert!(page_cursor(&page, 7).is_err());
        page["last_event_id"] = json!(11);
        assert!(page_cursor(&page, 4).is_err());
        page["events"] = json!([]);
        assert!(page_cursor(&page, 11).is_err());
        page["has_more"] = json!(false);
        assert_eq!(page_cursor(&page, 11), Ok((11, false)));
    }

    #[test]
    fn ratchet_briefs_cannot_insert_terminal_commands_or_extra_rows() {
        let response = json!({"runs":[{"run_id":"job","status":"queued","mode":"direct","brief":"hello\n\u{001b}[2J"}]});
        let text = human(&RatchetCommand::Runs, &response).unwrap();
        assert_eq!(text, "job  queued  direct  hello  [2J");
        assert!(
            response["runs"][0]["brief"]
                .as_str()
                .unwrap()
                .contains('\n')
        );
    }
}
