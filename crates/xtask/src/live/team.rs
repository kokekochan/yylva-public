use super::{Outcome, Profile, server::Identity};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use uuid::Uuid;
use yylva_client::Client;
use yylva_core::{
    Diff, Review, ReviewStatus, RoleAssignment, Run, RunStatus, SessionPurpose, TaskSpec,
    TaskStatus, valid_resource_id, validate_run_plan, validate_task_graph,
};

const GOAL: &str = "Verify two independent changes in a disposable repository.";
const NAMES: [&str; 2] = ["alpha", "beta"];
const APPROVAL: &str = "refused unexpected task graph";
const REVIEW: &str = "review must match the expected Git tree";

pub(super) struct Fixture {
    head: String,
    tree: String,
    tasks: Vec<TaskSpec>,
}

fn git_text(p: &Profile, args: &[&str]) -> Outcome<String> {
    Ok(String::from_utf8(p.git(args)?)
        .map_err(|_| "read Git hash")?
        .trim()
        .to_owned())
}

// Ask Git itself to compute the expected tree *before* any agent starts.
// The seed commit has two different files with deliberately wrong contents.
pub(super) fn seed(p: &Profile) -> Outcome<Fixture> {
    p.git(&["init", "--template=", "-b", "main", "."])?;
    let mut tasks = vec![];
    for name in NAMES {
        let file = format!("{name}.txt");
        let text = format!("{name}-{}", Uuid::new_v4().simple());
        std::fs::write(p.workspace.join(&file), format!("{text}\n")).map_err(|_| "seed fixture")?;
        tasks.push(TaskSpec {
            id: name.into(),
            title: format!("Update {file}"),
            description: format!("Replace only {file} with one line containing exactly {text} followed by one LF. Use the edit tool. Do not commit, stage or run shell commands."),
            depends: vec![], files: vec![file],
            acceptance: vec![format!("One UTF-8 line containing {text} with a trailing LF.")],
            role: "executor".into(),
        });
    }
    p.git(&["add", "--", "alpha.txt", "beta.txt"])?;
    let tree = git_text(p, &["write-tree"])?;
    for task in &tasks {
        std::fs::write(p.workspace.join(&task.files[0]), "before\n").map_err(|_| "seed fixture")?;
    }
    p.git(&["add", "--", "alpha.txt", "beta.txt"])?;
    p.git(&[
        "-c",
        "user.name=yylva-dev",
        "-c",
        "user.email=dev@example.invalid",
        "commit",
        "-m",
        "Seed disposable verification",
    ])?;
    Ok(Fixture {
        head: git_text(p, &["rev-parse", "HEAD"])?,
        tree,
        tasks,
    })
}

pub(super) fn free_model(catalog: &Value, model: &str) -> bool {
    let Some(id) = model.strip_prefix("opencode/") else {
        return false;
    };
    let Some(models) = catalog["data"].as_array() else {
        return false;
    };
    let mut entries = models
        .iter()
        .filter(|m| m["providerID"] == "opencode" && m["id"] == id);
    let Some(entry) = entries.next() else {
        return false;
    };
    entries.next().is_none()
        && entry["enabled"] == true
        && entry["cost"].as_array().is_some_and(|tiers| {
            !tiers.is_empty()
                && tiers.iter().all(|t| {
                    [
                        &t["input"],
                        &t["output"],
                        &t["cache"]["read"],
                        &t["cache"]["write"],
                    ]
                    .iter()
                    .all(|cost| cost.as_f64() == Some(0.0))
                })
        })
}

fn preflight(p: &Profile, client: &Client, expected: &Identity, model: &str) -> Outcome<()> {
    let startup = Instant::now();
    loop {
        p.timer.check()?;
        match client.get::<Value>("/v1/info") {
            Ok(info) if expected.matches(&info) => break,
            Ok(_) => return Err("unexpected OpenCode identity"),
            Err(_) if startup.elapsed() < Duration::from_secs(30) => p.timer.poll()?,
            _ => return Err("OpenCode did not become ready"),
        }
    }
    let pricing = "free model missing, not enabled or price not zero";
    for _ in 0..15 {
        p.timer.check()?;
        let catalog: Value = client.get("/v1/catalog/models").map_err(|_| pricing)?;
        if catalog["location"]["directory"].as_str() != p.workspace.to_str() {
            return Err("unexpected catalog workspace");
        }
        if free_model(&catalog, model) {
            return Ok(());
        }
        p.timer.poll()?;
    }
    Err(pricing)
}

fn approve(p: &Profile, client: &Client, model: &str, fixture: &Fixture) -> Outcome<String> {
    let roles = RoleAssignment {
        orchestrator: model.into(),
        executor: model.into(),
        verifier: model.into(),
        workers: vec![],
    };
    let created: Run = client
        .post(
            "/v1/runs",
            &json!({
                "goal": GOAL, "mode":"team", "workspace":p.workspace,
                "max_attempts":1, "concurrency":2, "roles":roles,
            }),
        )
        .map_err(|_| "create disposable run")?;
    if !valid_resource_id(&created.id) || created.status != RunStatus::Planning {
        return Err(APPROVAL);
    }
    let id = created.id;
    let text = json!({"goal":GOAL, "tasks":fixture.tasks}).to_string();
    let run: Run = client
        .post(&format!("/v1/runs/{id}/plan/submit"), &json!({"text":text}))
        .map_err(|_| "submit fixed graph")?;
    let plan = run.plan.as_ref().ok_or(APPROVAL)?;
    let graph = validate_task_graph(&fixture.tasks).map_err(|_| APPROVAL)?;
    if run.id != id
        || run.mode != "team"
        || run.status != RunStatus::AwaitingApproval
        || run.goal != GOAL
        || run.roles != roles
        || run.generation != created.generation
        || run.workspace != p.workspace.to_string_lossy()
        || run.repository_root != run.workspace
        || run.base_head != fixture.head
        || run.base_tree != created.base_tree
        || run.concurrency != 2
        || run.max_attempts != 1
        || !run.sessions.is_empty()
        || run.approved_revision.is_some()
        || plan.tasks != fixture.tasks
        || plan.goal != GOAL
        || plan.graph_hash != graph
        || validate_run_plan(&run).as_ref() != Ok(&graph)
        || run
            .tasks
            .iter()
            .any(|t| t.status != TaskStatus::Pending || t.attempts != 0)
    {
        return Err(APPROVAL);
    }
    p.timer.check()?;
    let _: Run = client
        .post(
            &format!("/v1/runs/{id}/approve"),
            &json!({
                "revision":run.revision, "graph_hash":graph, "generation":run.generation
            }),
        )
        .map_err(|_| "approve fixed graph")?;
    Ok(id)
}

pub(super) fn pass_line(line: &str) -> bool {
    let line = line.trim();
    line.get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("PASS"))
        && line
            .chars()
            .nth(4)
            .is_none_or(|ch| !ch.is_ascii_alphanumeric())
}

fn completed(run: &Run) -> bool {
    let unique = run
        .sessions
        .iter()
        .map(|s| &s.session_id)
        .collect::<HashSet<_>>();
    run.status == RunStatus::Done
        && !run.result.trim().is_empty()
        && run.tasks.len() == 2
        && run.sessions.len() == 5
        && unique.len() == 5
        && unique.iter().all(|id| valid_resource_id(id))
        && run
            .sessions
            .iter()
            .any(|s| s.purpose == SessionPurpose::Synthesize)
        && NAMES.iter().all(|id| {
            run.tasks.iter().any(|t| {
                t.id == *id
                    && t.status == TaskStatus::Done
                    && t.attempts == 1
                    && t.verdict.trim().lines().last().is_some_and(pass_line)
            }) && [SessionPurpose::Execute, SessionPurpose::Verify]
                .iter()
                .all(|purpose| {
                    run.sessions
                        .iter()
                        .any(|s| s.task_id == *id && s.purpose == *purpose)
                })
        })
}

pub(super) fn verify(
    p: &Profile,
    client: &Client,
    model: &str,
    expected: &Identity,
    fixture: &Fixture,
) -> Outcome<()> {
    preflight(p, client, expected, model)?;
    let id = approve(p, client, model, fixture)?;
    loop {
        p.timer.poll()?;
        let run: Run = client
            .get(&format!("/v1/runs/{id}"))
            .map_err(|_| "poll team run")?;
        if run.id != id || run.status == RunStatus::Paused {
            return Err("unexpected team state");
        }
        if run.status.terminal() {
            if !completed(&run) {
                return Err("incomplete execution, verification or synthesis");
            }
            break;
        }
    }
    p.timer.check()?;
    let review: Review = client
        .post(
            &format!("/v1/runs/{id}/reviews"),
            &json!({"request_id":Uuid::new_v4()}),
        )
        .map_err(|_| "create integrated review")?;
    if !valid_resource_id(&review.id)
        || review.status != ReviewStatus::Open
        || review.run_id != id
        || review.tree_hash != fixture.tree
    {
        return Err(REVIEW);
    }
    let diff: Diff = client
        .get(&format!("/v1/reviews/{}/diff", review.id))
        .map_err(|_| REVIEW)?;
    if diff.tree_hash != fixture.tree
        || diff.files.len() != 2
        || !NAMES.iter().all(|name| {
            diff.files.iter().any(|f| {
                f.path == format!("{name}.txt")
                    && f.additions == 1
                    && f.deletions == 1
                    && !f.is_binary
            })
        })
    {
        return Err(REVIEW);
    }
    if git_text(p, &["rev-parse", "HEAD"])? != fixture.head
        || !p
            .git(&[
                "status",
                "--porcelain",
                "--ignored",
                "--untracked-files=all",
            ])?
            .is_empty()
    {
        return Err("primary fixture changed");
    }
    Ok(())
}
