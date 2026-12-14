//! Interactive approval of an exact daemon-owned plan. Execution and applying
//! the resulting review are separate decisions.
use crate::{create_run_value, daemon_request, encode_component, request_value};
use reqwest::Method;
use serde_json::{Value, json};
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::Path;
use std::time::{Duration, Instant};
use yylva_core::{Plan, Run, RunStatus, TaskStatus, validate_run_plan};

const WAIT: Duration = Duration::from_secs(600);
const RESPONSE: Duration = Duration::from_secs(300);

pub(super) fn post(id: &str, revision: u64, hash: &str, generation: u64) -> Result<Value, String> {
    request_value(
        Method::POST,
        &format!("/v1/runs/{}/approve", encode_component(id)),
        Some(json!({"revision":revision, "graph_hash":hash, "generation":generation})),
    )
}

fn terminal() -> Result<(), String> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("interactive approval requires a terminal on stdin and stdout".into());
    }
    Ok(())
}

fn show(text: &str) -> Result<(), String> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

fn escaped(error: String) -> String {
    error.escape_debug().to_string()
}

fn fetch(id: &str) -> Result<Run, String> {
    if id.trim().is_empty() || matches!(id, "." | "..") {
        return Err("invalid run ID".into());
    }
    let run: Run = daemon_request(
        Method::GET,
        &format!("/v1/runs/{}", encode_component(id)),
        None,
    )
    .map_err(escaped)?;
    if run.id != id {
        return Err("daemon returned a different run".into());
    }
    Ok(run)
}

pub(super) fn start(
    goal: &str,
    workspace: &Path,
    mode: String,
    model: Option<String>,
) -> Result<Value, String> {
    terminal()?;
    if !matches!(mode.as_str(), "team" | "pair" | "boost") {
        return Err("interactive execution requires team, pair or boost mode".into());
    }
    let run = create_run_value(goal, workspace, mode, 2, 2, model).map_err(escaped)?;
    show(&format!(
        "Run {}\nWaiting for the plan…\n",
        run.id.escape_debug()
    ))?;
    let deadline = Instant::now() + WAIT;
    let mut current: Run = daemon_request(
        Method::POST,
        &format!("/v1/runs/{}/plan", encode_component(&run.id)),
        None,
    )
    .map_err(escaped)?;
    loop {
        if current.id != run.id || current.generation != run.generation {
            return Err("run changed while waiting for approval".into());
        }
        if Instant::now() >= deadline {
            return Err(
                "timed out waiting for the plan. Check the run before approving it separately"
                    .into(),
            );
        }
        if current.status != RunStatus::Planning {
            return confirm(current);
        }
        std::thread::sleep(Duration::from_secs(1));
        current = fetch(&run.id)?;
    }
}

pub(super) fn review(id: &str) -> Result<Value, String> {
    terminal()?;
    confirm(fetch(id)?)
}

fn check(run: &Run) -> Result<&Plan, String> {
    if run.status != RunStatus::AwaitingApproval
        || run.approved_revision.is_some()
        || !matches!(run.mode.as_str(), "team" | "pair" | "boost")
    {
        return Err(format!("run is {:?} and cannot be approved", run.status));
    }
    let plan = run.plan.as_ref().ok_or("missing plan")?;
    if validate_run_plan(run).map_err(escaped)? != plan.graph_hash
        || !run.tasks.iter().any(|t| t.status == TaskStatus::Pending)
        || run.tasks.iter().any(|t| {
            t.status != TaskStatus::Pending && (run.generation == 0 || !t.status.terminal())
        })
    {
        return Err("task graph does not match the plan".into());
    }
    Ok(plan)
}

// Debug formatting quotes every untrusted field and escapes terminal controls,
// line breaks, directional overrides and quotes. File lists describe intent,
// not a sandbox boundary.
fn display(run: &Run, plan: &Plan) -> String {
    use std::fmt::Write as _;
    fn model(value: &str) -> &str {
        if value.is_empty() {
            "backend default"
        } else {
            value
        }
    }
    let mut text = format!(
        "\nRun {:?} · {:?} · revision {} · generation {}\n\
         Workspace {:?}\nRepository {:?} at {:?}\n\
         Goal {:?}\nPlan {:?} · revision {} · {:?}\n\
         Planner {:?} · Executor {:?} · Verifier {:?} · Workers {:?}\n\
         Concurrency {} · Attempts per task {}\n",
        run.id,
        run.mode,
        run.revision,
        run.generation,
        run.workspace,
        run.repository_root,
        run.base_head,
        run.goal,
        plan.goal,
        plan.revision,
        plan.graph_hash,
        model(&run.roles.orchestrator),
        model(&run.roles.executor),
        model(&run.roles.verifier),
        run.roles.workers,
        run.concurrency,
        run.max_attempts
    );
    if !run.dirty_snapshot.is_empty() {
        writeln!(text, "Workspace changes {:?}", run.dirty_snapshot).unwrap();
    }
    if !plan.notes.is_empty() {
        writeln!(text, "Notes {:?}", plan.notes).unwrap();
    }
    writeln!(text, "Acceptance {:?}", plan.acceptance).unwrap();
    for (task, state) in plan.tasks.iter().zip(&run.tasks) {
        writeln!(
            text,
            "\nTask {:?} · {:?} · role {:?}",
            task.id, task.title, task.role
        )
        .unwrap();
        writeln!(
            text,
            "  {:?} · previous attempts {}",
            state.status, state.attempts
        )
        .unwrap();
        writeln!(text, "  {:?}", task.description).unwrap();
        writeln!(text, "  Depends on {:?}", task.depends).unwrap();
        writeln!(text, "  Files {:?}", task.files).unwrap();
        writeln!(text, "  Acceptance {:?}", task.acceptance).unwrap();
    }
    text.push_str(
        "\nApproval lets the daemon run these tasks in isolated Git worktrees.\n\
                   The file lists are guidance. Tasks can change other files in their worktrees.\n\
                   Applying the review to your workspace requires a separate action.\n\
                   Approve execution of this plan? [y/N] ",
    );
    text
}

fn read_answer(input: impl BufRead) -> bool {
    let mut line = String::new();
    input.take(16).read_line(&mut line).is_ok()
        && line.ends_with('\n')
        && ["y", "yes"]
            .iter()
            .any(|yes| line.trim().eq_ignore_ascii_case(yes))
}

fn confirm(run: Run) -> Result<Value, String> {
    let plan = check(&run)?;
    show(&display(&run, plan))?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_answer(io::stdin().lock()));
    });
    let accepted = rx
        .recv_timeout(RESPONSE)
        .map_err(|_| "approval timed out")?;
    if !accepted {
        return Err("execution was not approved".into());
    }
    // The graph hash covers IDs and edges only. Check the entire snapshot
    // again, then let the daemon atomically verify the original revision.
    if fetch(&run.id)? != run {
        return Err("run changed during review. Inspect the new plan before approving".into());
    }
    let approved =
        post(&run.id, run.revision, &plan.graph_hash, run.generation).map_err(escaped)?;
    let result: Run = serde_json::from_value(approved).map_err(|_| "invalid approval response")?;
    if result.id != run.id || result.approved_revision != Some(plan.revision) {
        return Err("approval could not be confirmed. Check the run before retrying".into());
    }
    Ok(json!({
        "id": result.id.escape_debug().to_string(),
        "status": result.status,
        "phase": result.phase.escape_debug().to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use yylva_core::{Task, TaskSpec, validate_task_graph};

    fn fixture() -> Run {
        let task = TaskSpec {
            id: "one".into(),
            title: "Edit".into(),
            role: "worker\u{202e}".into(),
            description: "Edit\n\x1b[2Jspoof".into(),
            depends: vec![],
            files: vec!["proof.txt".into()],
            acceptance: vec!["check output".into()],
        };
        let graph = validate_task_graph(std::slice::from_ref(&task)).unwrap();
        serde_json::from_value(json!({
            "id":"run-1","goal":"test\u{2066}","mode":"team","status":"awaiting_approval","phase":"approval",
            "revision":7,"generation":2,"workspace":"/project","repository_root":"/project",
            "base_head":"abc","base_tree":"def","dirty_snapshot":"",
            "plan":{"goal":"write a file","revision":1,"graph_hash":graph,"tasks":[task]},
            "tasks":[Task::from_spec(task)]
        })).unwrap()
    }

    #[test]
    fn cli_requires_explicit_scripted_approval() {
        let parse = |line: &str| crate::Cli::try_parse_from(line.split_whitespace()).is_ok();
        for args in [
            "yylva run start goal --workspace . --interactive",
            "yylva run start goal --workspace . --json",
            "yylva run approve id",
            "yylva run approve id --revision 2 --graph-hash abc",
            "yylva run approve id --revision 2 --graph-hash abc --generation 1 --json",
        ] {
            assert!(parse(args), "{args}");
        }
        for args in [
            "yylva run start goal --workspace . --interactive --json",
            "yylva run approve id --json",
            "yylva run approve id --generation 0",
            "yylva run approve id --revision 1",
            "yylva run approve id --graph-hash hash",
        ] {
            assert!(!parse(args), "{args}");
        }
    }

    #[test]
    fn answer_requires_one_explicit_complete_yes() {
        for line in ["yes\n", "Y\n", " YES\r\n"] {
            assert!(read_answer(line.as_bytes()));
        }
        for line in [
            "",
            "yes",
            "y",
            "\n",
            "n\ny\n",
            "maybe\n",
            "yes please\n",
            "y\x1b\n",
            "yes                  \n",
        ] {
            assert!(!read_answer(line.as_bytes()));
        }
    }

    #[test]
    fn preview_shows_scope_and_escapes_control_and_directional_text() {
        let run = fixture();
        let text = display(&run, check(&run).unwrap());
        for label in [
            "proof.txt",
            "check output",
            "/project",
            "worker",
            "write a file",
            "separate action",
            "revision 7",
            "generation 2",
        ] {
            assert!(text.contains(label), "{label}");
        }
        assert!(!text.contains(['\x1b', '\u{202e}', '\u{2066}']));
        assert!(!text.contains("Edit\n"));
        assert_eq!(text.matches("[y/N]").count(), 1);
    }

    #[test]
    fn reviewed_retries_can_retain_prior_attempt_counts() {
        let mut run = fixture();
        run.tasks[0].attempts = 1;
        assert!(check(&run).is_ok());
        run.tasks[0].status = TaskStatus::Running;
        assert!(check(&run).is_err());
        run.tasks[0].status = TaskStatus::Done;
        assert!(check(&run).is_err());
    }

    #[test]
    fn cannot_approve_stale_or_mismatched_tasks() {
        let mut run = fixture();
        run.status = RunStatus::Paused;
        assert!(check(&run).is_err());
        run.status = RunStatus::AwaitingApproval;
        run.approved_revision = Some(1);
        assert!(check(&run).is_err());
        run.approved_revision = None;
        run.tasks[0].files.push("other".into());
        assert!(check(&run).is_err());
        run.tasks[0].files.pop();
        run.plan.as_mut().unwrap().graph_hash = "stale".into();
        assert!(check(&run).is_err());
    }
}
