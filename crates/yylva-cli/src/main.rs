use clap::{Parser, Subcommand};
mod advisor;
mod approval;
mod chat_profile;
mod git;
mod icons;
mod install;
mod manager;
mod opencode;
mod projects;
mod ratchet;
mod terminal;

use serde::de::DeserializeOwned;
use std::time::Duration;
use yylva_client::{Client, encode_component};
use yylva_core::{
    AutomationRequest, AutomationResponse, Check, CheckStatus, ContinueSessionRequest,
    ContinueSessionResponse, DeviceListResponse, DoctorReport, HealthResponse, PRODUCT_NAME,
    PROTOCOL_VERSION, PlanRequest, PlanResponse, ReviewStatus, RpcRequest, RpcResponse, Run,
    RunSpec, SessionListResponse, SessionMessagesResponse, UiState, UiStateUpdate, cache_dir,
    config_dir, runtime_dir, state_dir,
};

#[derive(Debug, Parser)]
#[command(
    name = "yylva",
    bin_name = "yylva",
    version,
    about = "yylva_ — independent native AI agent suite"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Manage local chat settings. Save and preview read one JSON line from stdin.
    ChatProfile {
        #[command(subcommand)]
        command: chat_profile::Action,
    },
    /// Open the interactive chat here. Bare yylva does the same on a terminal.
    Tui {
        /// Start on the run dashboard.
        #[arg(long)]
        dashboard: bool,
        // The matched Qt controller uses the same bounded image reader as the TUI.
        #[arg(long, hide = true, conflicts_with_all = ["dashboard", "image_file"])]
        clipboard_image: bool,
        #[arg(long, hide = true, conflicts_with = "dashboard")]
        image_file: Option<std::path::PathBuf>,
    },
    /// Open Yylva chat in its own green-rimmed terminal.
    Terminal,
    /// Check local configuration, runtime directories and daemon health.
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Show the running daemon's health.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Start and inspect agent runs.
    Run {
        #[command(subcommand)]
        command: RunCommand,
    },
    /// Inspect Rozenregen through the daemon's read-only Ratchet bridge.
    Ratchet {
        #[command(subcommand)]
        command: ratchet::RatchetCommand,
        /// Emit the gateway response as JSON (one page per line while watching).
        #[arg(long, global = true)]
        json: bool,
    },
    /// Manage concurrent agent runs, steering, pause/resume/cancel and inbox.
    Manager {
        #[command(subcommand)]
        command: manager::ManagerCommand,
    },
    /// Manage persistent projects, notes, preferences and resume context.
    Projects {
        #[command(subcommand)]
        command: projects::ProjectsCommand,
    },
    /// Inspect and control OpenCode capabilities and sessions.
    Opencode {
        #[command(subcommand)]
        command: opencode::OpenCodeCommand,
    },
    /// Inspect and operate on Git workspaces, diffs, branches, worktrees and PRs.
    Git {
        #[command(subcommand)]
        command: git::GitCommand,
    },
    /// Review isolated changes, comment, apply, or undo them.
    Review {
        #[command(subcommand)]
        command: ReviewCommand,
    },
    /// Inspect and refresh native/external usage sources.
    Usage {
        #[command(subcommand)]
        command: UsageCommand,
    },
    /// List and act on daemon attention items.
    Attention {
        #[command(subcommand)]
        command: AttentionCommand,
    },
    /// Submit idempotent automation requests or JSON-RPC calls.
    Automation {
        #[command(subcommand)]
        command: AutomationCommand,
    },
    /// Export a redacted diagnostic report.
    Diagnostics {
        #[command(subcommand)]
        command: DiagnosticsCommand,
    },
    /// List sessions known to the local daemon.
    Sessions {
        #[arg(long, default_value_t = 100)]
        limit: u32,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show the messages of a session.
    Messages {
        session_id: String,
        #[arg(long, default_value_t = 200)]
        limit: u32,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Continue a session through the daemon.
    Continue {
        session_id: String,
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect the daemon-owned shared UI state.
    State {
        #[command(subcommand)]
        command: StateCommand,
    },
    /// List execution devices known to the daemon.
    Devices {
        #[arg(long)]
        json: bool,
    },
    /// Apply the saved Yylva theme to launcher, borders and provider marks.
    Icons {
        /// Override only the provider marks (RRGGBB).
        #[arg(long)]
        color: Option<String>,
        /// Apply the resolved live desktop accent (RRGGBB).
        #[arg(long)]
        theme_accent: Option<String>,
    },
    /// Install a staged development profile or migrate production from Holmgang.
    Install {
        #[arg(long, default_value = "development")]
        profile: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        migrate: bool,
    },
    /// Migrate the live desktop from Holmgang to yylva_.
    Migrate {
        #[arg(long)]
        dry_run: bool,
    },
    /// Restore a Holmgang rollback backup created by `yylva migrate`.
    Rollback { backup: std::path::PathBuf },
    /// Launch the installed yylva_ desktop window.
    Gui,
}

#[derive(Debug, Subcommand)]
enum StateCommand {
    /// Print the current shared UI state and revision.
    Get {
        #[arg(long)]
        json: bool,
    },
    /// Replace the shared UI state from a JSON file.
    Set {
        path: std::path::PathBuf,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum RunCommand {
    /// Create a read-only plan in an explicit workspace.
    Plan {
        goal: String,
        #[arg(long)]
        workspace: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Create a daemon-owned run without starting it.
    Create {
        goal: String,
        #[arg(long)]
        workspace: std::path::PathBuf,
        #[arg(long, default_value = "team")]
        mode: String,
        #[arg(long, default_value_t = 2)]
        concurrency: u32,
        #[arg(long, default_value_t = 2)]
        max_attempts: u32,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Create a run and start its planning session.
    Start {
        goal: String,
        #[arg(long)]
        workspace: std::path::PathBuf,
        #[arg(long, default_value = "team")]
        mode: String,
        #[arg(long)]
        model: Option<String>,
        /// Wait for a plan and ask once before executing it in isolated worktrees.
        #[arg(long, conflicts_with = "json")]
        interactive: bool,
        #[arg(long)]
        json: bool,
    },
    /// List recent runs.
    List {
        #[arg(long, default_value_t = 100)]
        limit: u32,
        #[arg(long)]
        json: bool,
    },
    /// Show one run.
    Show {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Start the planning session for a run.
    StartPlan {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Submit plan text (or an executor plan document) to a run.
    Submit {
        run_id: String,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        file: Option<std::path::PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Review and approve once. Supply both revision and graph hash for scripted approval.
    Approve {
        run_id: String,
        #[arg(long, requires = "graph_hash")]
        revision: Option<u64>,
        #[arg(long, requires = "revision")]
        graph_hash: Option<String>,
        /// Expected generation for scripted approval (defaults to zero).
        #[arg(long, requires = "revision")]
        generation: Option<u64>,
        #[arg(long, requires = "revision")]
        json: bool,
    },
    /// Schedule ready tasks.
    Schedule {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Mark a task execution complete.
    Complete {
        run_id: String,
        task_id: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        json: bool,
    },
    /// Submit an independent verification verdict.
    Verify {
        run_id: String,
        task_id: String,
        #[arg(long)]
        verdict: String,
        #[arg(long)]
        json: bool,
    },
    /// Complete team synthesis.
    Synthesize {
        run_id: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        json: bool,
    },
    /// Pause a run and interrupt active sessions.
    Pause {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Resume a paused run.
    Resume {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Cancel a run and its sessions.
    Cancel {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Read the run event journal.
    Events {
        run_id: String,
        #[arg(long, default_value_t = 0)]
        after: u64,
        #[arg(long)]
        json: bool,
    },
    /// List integration checks.
    Checks {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// List run artifacts.
    Artifacts {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// List isolated worktrees.
    Worktrees {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ReviewCommand {
    /// Create a review for a run.
    Create {
        #[arg(long)]
        request_id: Option<String>,
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// List reviews for a run.
    List {
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Show a review.
    Show {
        review_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Show the exact integrated diff.
    Diff {
        review_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Add a review comment.
    Comment {
        #[arg(long)]
        request_id: Option<String>,
        review_id: String,
        path: String,
        #[arg(long, default_value_t = 0)]
        line: u32,
        body: String,
        #[arg(long)]
        json: bool,
    },
    /// Request a scoped fix for a comment.
    Fix {
        #[arg(long)]
        request_id: Option<String>,
        review_id: String,
        comment_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Approve a review.
    Approve {
        #[arg(long)]
        request_id: Option<String>,
        review_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Request changes on a review.
    RequestChanges {
        #[arg(long)]
        request_id: Option<String>,
        review_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Apply the reviewed tree to a clean workspace.
    Apply {
        review_id: String,
        #[arg(long)]
        tree_hash: String,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Undo a previously applied review.
    Undo {
        review_id: String,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Decline a review.
    Decline {
        review_id: String,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum UsageCommand {
    /// Compare recent runs and cached usage locally, without refreshing providers.
    Advise {
        #[arg(long)]
        json: bool,
    },
    /// List cached usage and aggregate statistics.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Show configured usage sources (without secrets).
    Sources {
        #[arg(long)]
        json: bool,
    },
    /// Refresh usage through the daemon single-flight collector.
    Refresh {
        #[arg(long)]
        config: Option<std::path::PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Export the legacy QML-compatible record view.
    Legacy {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AttentionCommand {
    /// List open attention items.
    List {
        #[arg(long)]
        include_resolved: bool,
        #[arg(long)]
        json: bool,
    },
    /// Acknowledge an item.
    Ack {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Resolve an item.
    Resolve {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Snooze an item.
    Snooze {
        id: String,
        #[arg(long)]
        until: Option<i64>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AutomationCommand {
    /// Execute an idempotent automation action.
    Run {
        action: String,
        #[arg(long)]
        payload: Option<std::path::PathBuf>,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Call a JSON-RPC method.
    Rpc {
        method: String,
        #[arg(long)]
        params: Option<std::path::PathBuf>,
        /// Use the same ID to retry a write after losing a response.
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

fn daemon_request<T: DeserializeOwned>(
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<T, String> {
    Client::discover(Duration::from_secs(60))?.request(method, path, body)
}

fn daemon_health() -> Result<HealthResponse, String> {
    Client::discover(Duration::from_millis(800))?.health()
}

fn start_plan(goal: &str, workspace: &std::path::Path) -> Result<PlanResponse, String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|error| format!("invalid workspace: {error}"))?;
    let request = PlanRequest {
        goal: goal.to_owned(),
        workspace: workspace.to_string_lossy().into_owned(),
    };
    Client::discover(Duration::from_secs(60))?.post("/v1/plan", &request)
}

fn list_sessions_command(limit: u32, device: Option<&str>) -> Result<SessionListResponse, String> {
    Client::discover(Duration::from_secs(60))?.sessions(limit, device)
}

fn session_messages_command(
    session_id: &str,
    limit: u32,
    device: Option<&str>,
) -> Result<SessionMessagesResponse, String> {
    Client::discover(Duration::from_secs(60))?.session_messages(session_id, limit, device)
}

fn continue_session_command(
    session_id: &str,
    text: &str,
    device: Option<&str>,
    model: Option<&str>,
    request_id: Option<String>,
) -> Result<ContinueSessionResponse, String> {
    let request = ContinueSessionRequest {
        session_id: session_id.to_owned(),
        text: text.to_owned(),
        files: Vec::new(),
        model: model.map(|value| serde_json::Value::String(value.to_owned())),
        agent: None,
        device_id: device.map(str::to_owned),
        request_id: write_id(request_id),
    };
    Client::discover(Duration::from_secs(60))?.continue_session(&request)
}

fn state_get_command() -> Result<UiState, String> {
    daemon_request(reqwest::Method::GET, "/v1/state", None)
}

fn state_set_command(path: &std::path::Path, revision: u64) -> Result<UiState, String> {
    let contents = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let state: serde_json::Value =
        serde_json::from_str(&contents).map_err(|error| error.to_string())?;
    let update = UiStateUpdate {
        revision,
        state,
        request_id: format!("req-{}", uuid::Uuid::new_v4().simple()),
    };
    daemon_request(
        reqwest::Method::PUT,
        "/v1/state",
        Some(serde_json::to_value(update).map_err(|error| error.to_string())?),
    )
}

fn devices_command() -> Result<DeviceListResponse, String> {
    daemon_request(reqwest::Method::GET, "/v1/devices", None)
}

fn directory_check(name: &str, path: std::path::PathBuf) -> Check {
    match std::fs::metadata(&path) {
        Ok(metadata) if metadata.is_dir() => {
            Check::new(name, CheckStatus::Ok, path.display().to_string())
        }
        Ok(_) => Check::new(
            name,
            CheckStatus::Fail,
            format!("{} is not a directory", path.display()),
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Check::new(
            name,
            CheckStatus::Warn,
            format!("{} will be created on first run", path.display()),
        ),
        Err(error) => Check::new(
            name,
            CheckStatus::Fail,
            format!("{}: {error}", path.display()),
        ),
    }
}

fn doctor() -> DoctorReport {
    let mut checks = vec![
        directory_check("config_dir", config_dir()),
        directory_check("state_dir", state_dir()),
        directory_check("cache_dir", cache_dir()),
        directory_check("runtime_dir", runtime_dir()),
    ];
    let daemon = match daemon_health() {
        Ok(health) => {
            checks.push(Check::new("daemon", CheckStatus::Ok, health.status.clone()));
            Some(health)
        }
        Err(error) => {
            checks.push(Check::new("daemon", CheckStatus::Warn, error));
            None
        }
    };
    DoctorReport {
        product: PRODUCT_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol: PROTOCOL_VERSION,
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        daemon,
        checks,
    }
}

#[derive(Debug, Subcommand)]
enum DiagnosticsCommand {
    /// Write an allowlisted, redacted diagnostic report.
    Export {
        #[arg(long)]
        output: std::path::PathBuf,
        #[arg(long)]
        include_logs: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
}

fn load_json(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let contents = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&contents).map_err(|error| error.to_string())
}

fn request_value(
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    daemon_request(method, path, body)
}

fn create_run_value(
    goal: &str,
    workspace: &std::path::Path,
    mode: String,
    concurrency: u32,
    max_attempts: u32,
    model: Option<String>,
) -> Result<Run, String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|error| format!("invalid workspace: {error}"))?;
    let spec = RunSpec {
        goal: goal.to_owned(),
        mode,
        workspace: workspace.to_string_lossy().into_owned(),
        repository_root: String::new(),
        base_head: String::new(),
        base_tree: String::new(),
        dirty_snapshot: String::new(),
        roles: yylva_core::RoleAssignment {
            orchestrator: model.clone().unwrap_or_default(),
            executor: model.clone().unwrap_or_default(),
            verifier: model.unwrap_or_default(),
            workers: Vec::new(),
        },
        budget: 0,
        concurrency,
        max_attempts,
    };
    request_value(
        reqwest::Method::POST,
        "/v1/runs",
        Some(serde_json::to_value(spec).map_err(|error| error.to_string())?),
    )
    .and_then(|value| serde_json::from_value(value).map_err(|error| error.to_string()))
}

fn run_api_command(command: RunCommand) -> (bool, Result<serde_json::Value, String>) {
    match command {
        RunCommand::Plan { .. } => unreachable!("plan is handled by the legacy path"),
        RunCommand::Create {
            goal,
            workspace,
            mode,
            concurrency,
            max_attempts,
            model,
            json,
        } => (
            json,
            create_run_value(&goal, &workspace, mode, concurrency, max_attempts, model)
                .and_then(|run| serde_json::to_value(run).map_err(|error| error.to_string())),
        ),
        RunCommand::Start {
            interactive: true,
            goal,
            workspace,
            mode,
            model,
            ..
        } => (false, approval::start(&goal, &workspace, mode, model)),
        RunCommand::Start {
            interactive: false,
            goal,
            workspace,
            mode,
            model,
            json,
        } => (
            json,
            create_run_value(&goal, &workspace, mode, 2, 2, model).and_then(|run| {
                request_value(
                    reqwest::Method::POST,
                    &format!("/v1/runs/{}/plan", encode_component(&run.id)),
                    None,
                )
            }),
        ),
        RunCommand::List { limit, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/runs?limit={}", limit.clamp(1, 500)),
                None,
            ),
        ),
        RunCommand::Show { run_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/runs/{}", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::StartPlan { run_id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/plan", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Submit {
            run_id,
            text,
            file,
            json,
        } => {
            let text = text
                .or_else(|| {
                    file.as_ref()
                        .and_then(|path| std::fs::read_to_string(path).ok())
                })
                .ok_or_else(|| "provide --text or --file".to_owned());
            (
                json,
                text.and_then(|text| {
                    request_value(
                        reqwest::Method::POST,
                        &format!("/v1/runs/{}/plan/submit", encode_component(&run_id)),
                        Some(serde_json::json!({"text": text})),
                    )
                }),
            )
        }
        RunCommand::Approve {
            run_id,
            revision,
            graph_hash,
            generation,
            json,
        } => (
            json,
            match (revision, graph_hash) {
                (Some(revision), Some(hash)) => {
                    approval::post(&run_id, revision, &hash, generation.unwrap_or(0))
                }
                (None, None) if !json && generation.is_none() => approval::review(&run_id),
                _ => Err("scripted approval requires both --revision and --graph-hash".into()),
            },
        ),
        RunCommand::Schedule { run_id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/schedule", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Complete {
            run_id,
            task_id,
            text,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!(
                    "/v1/runs/{}/tasks/{}/complete",
                    encode_component(&run_id),
                    encode_component(&task_id)
                ),
                Some(serde_json::json!({"text": text})),
            ),
        ),
        RunCommand::Verify {
            run_id,
            task_id,
            verdict,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!(
                    "/v1/runs/{}/tasks/{}/verify",
                    encode_component(&run_id),
                    encode_component(&task_id)
                ),
                Some(serde_json::json!({"verdict": verdict})),
            ),
        ),
        RunCommand::Synthesize { run_id, text, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/synthesis", encode_component(&run_id)),
                Some(serde_json::json!({"text": text})),
            ),
        ),
        RunCommand::Pause { run_id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/pause", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Resume { run_id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/resume", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Cancel { run_id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/cancel", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Events {
            run_id,
            after,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!(
                    "/v1/runs/{}/events?after={after}",
                    encode_component(&run_id)
                ),
                None,
            ),
        ),
        RunCommand::Checks { run_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/runs/{}/checks", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Artifacts { run_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/runs/{}/artifacts", encode_component(&run_id)),
                None,
            ),
        ),
        RunCommand::Worktrees { run_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/runs/{}/worktrees", encode_component(&run_id)),
                None,
            ),
        ),
    }
}

fn write_id(key: Option<String>) -> String {
    key.unwrap_or_else(|| format!("req-{}", uuid::Uuid::new_v4().simple()))
}

fn review_api_command(command: ReviewCommand) -> (bool, Result<serde_json::Value, String>) {
    match command {
        ReviewCommand::Create {
            run_id,
            request_id,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/runs/{}/reviews", encode_component(&run_id)),
                Some(serde_json::json!({"request_id":write_id(request_id)})),
            ),
        ),
        ReviewCommand::List { run_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/runs/{}/reviews", encode_component(&run_id)),
                None,
            ),
        ),
        ReviewCommand::Show { review_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/reviews/{}", encode_component(&review_id)),
                None,
            ),
        ),
        ReviewCommand::Diff { review_id, json } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/reviews/{}/diff", encode_component(&review_id)),
                None,
            ),
        ),
        ReviewCommand::Comment {
            review_id,
            request_id,
            path,
            line,
            body,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/reviews/{}/comments", encode_component(&review_id)),
                Some(
                    serde_json::json!({"path": path, "line": line, "body": body, "request_id":write_id(request_id)}),
                ),
            ),
        ),
        ReviewCommand::Fix {
            review_id,
            request_id,
            comment_id,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!(
                    "/v1/reviews/{}/comments/{}/fix",
                    encode_component(&review_id),
                    encode_component(&comment_id)
                ),
                Some(serde_json::json!({"request_id":write_id(request_id)})),
            ),
        ),
        ReviewCommand::Approve {
            review_id,
            request_id,
            json,
        } => (
            json,
            review_status(review_id, ReviewStatus::Approved, request_id),
        ),
        ReviewCommand::RequestChanges {
            review_id,
            request_id,
            json,
        } => (
            json,
            review_status(review_id, ReviewStatus::ChangesRequested, request_id),
        ),
        ReviewCommand::Apply {
            review_id,
            tree_hash,
            request_id,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/reviews/{}/apply", encode_component(&review_id)),
                Some(serde_json::json!({
                    "tree_hash": tree_hash,
                    "request_id": write_id(request_id),
                })),
            ),
        ),
        ReviewCommand::Undo {
            review_id,
            request_id,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/reviews/{}/undo", encode_component(&review_id)),
                Some(serde_json::json!({
                    "request_id": write_id(request_id),
                })),
            ),
        ),
        ReviewCommand::Decline {
            review_id,
            request_id,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/reviews/{}/decline", encode_component(&review_id)),
                Some(serde_json::json!({
                    "request_id": write_id(request_id),
                })),
            ),
        ),
    }
}

fn review_status(
    review_id: String,
    status: ReviewStatus,
    request_id: Option<String>,
) -> Result<serde_json::Value, String> {
    request_value(
        reqwest::Method::POST,
        &format!("/v1/reviews/{}/status", encode_component(&review_id)),
        Some(serde_json::json!({"status": status,"request_id":write_id(request_id)})),
    )
}

fn usage_command(command: UsageCommand) -> std::process::ExitCode {
    let (json, result) = match command {
        UsageCommand::Advise { json } => return advisor::run(json),
        UsageCommand::List { json } => {
            (json, request_value(reqwest::Method::GET, "/v1/usage", None))
        }
        UsageCommand::Sources { json } => (
            json,
            request_value(reqwest::Method::GET, "/v1/usage/sources", None),
        ),
        UsageCommand::Legacy { json } => (
            json,
            request_value(reqwest::Method::GET, "/v1/usage/legacy", None),
        ),
        UsageCommand::Refresh { config, json } => {
            let body = match config {
                Some(path) => load_json(&path).map(|config| serde_json::json!({"config": config})),
                None => Ok(serde_json::json!({})),
            };
            (
                json,
                body.and_then(|body| {
                    request_value(reqwest::Method::POST, "/v1/usage/refresh", Some(body))
                }),
            )
        }
    };
    finish_command(result, json, "usage")
}

fn attention_api_command(command: AttentionCommand) -> (bool, Result<serde_json::Value, String>) {
    match command {
        AttentionCommand::List {
            include_resolved,
            json,
        } => (
            json,
            request_value(
                reqwest::Method::GET,
                &format!("/v1/attention?include_resolved={include_resolved}"),
                None,
            ),
        ),
        AttentionCommand::Ack { id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/attention/{}/ack", encode_component(&id)),
                Some(serde_json::json!({})),
            ),
        ),
        AttentionCommand::Resolve { id, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/attention/{}/resolve", encode_component(&id)),
                Some(serde_json::json!({})),
            ),
        ),
        AttentionCommand::Snooze { id, until, json } => (
            json,
            request_value(
                reqwest::Method::POST,
                &format!("/v1/attention/{}/snooze", encode_component(&id)),
                Some(serde_json::json!({"until": until})),
            ),
        ),
    }
}

// CLI flags and saved JSON can both carry the original write ID. Never
// silently discard an ID when switching between automation and JSON-RPC.
fn automation_key(payload: &serde_json::Value, flag: Option<String>) -> Result<String, String> {
    let saved = payload
        .get("request_id")
        .map(|value| value.as_str().ok_or("request_id must be a string"))
        .transpose()?;
    if let (Some(key), Some(existing)) = (&flag, saved)
        && key != existing
    {
        return Err("conflicting request IDs".into());
    }
    Ok(write_id(flag.or_else(|| saved.map(str::to_owned))))
}

fn automation_api_command(command: AutomationCommand) -> (bool, Result<serde_json::Value, String>) {
    match command {
        AutomationCommand::Run {
            action,
            payload,
            request_id,
            json,
        } => {
            let payload = match payload {
                Some(path) => load_json(&path),
                None => Ok(serde_json::json!({})),
            };
            let result = payload.and_then(|payload| {
                let request_id = automation_key(&payload, request_id)?;
                let request = AutomationRequest {
                    request_id,
                    action,
                    payload,
                };
                let response: AutomationResponse = serde_json::from_value(request_value(
                    reqwest::Method::POST,
                    "/v1/automation",
                    Some(serde_json::to_value(request).map_err(|error| error.to_string())?),
                )?)
                .map_err(|error| error.to_string())?;
                if response.status == "error" {
                    Err(response
                        .result
                        .get("error")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("automation failed")
                        .to_owned())
                } else {
                    Ok(response.result)
                }
            });
            (json, result)
        }
        AutomationCommand::Rpc {
            method,
            params,
            request_id,
            json,
        } => {
            let params = match params {
                Some(path) => load_json(&path),
                None => Ok(serde_json::json!({})),
            };
            let result = params.and_then(|mut params| {
                let key = automation_key(&params, request_id)?;
                if let Some(fields) = params.as_object_mut() {
                    fields.insert("request_id".into(), serde_json::json!(key));
                }
                let request = RpcRequest {
                    jsonrpc: "2.0".to_owned(),
                    id: serde_json::json!(1),
                    method,
                    params,
                };
                let response: RpcResponse = serde_json::from_value(request_value(
                    reqwest::Method::POST,
                    "/v1/rpc",
                    Some(serde_json::to_value(request).map_err(|error| error.to_string())?),
                )?)
                .map_err(|error| error.to_string())?;
                if let Some(error) = response.error {
                    Err(error.message)
                } else {
                    Ok(response.result.unwrap_or(serde_json::Value::Null))
                }
            });
            (json, result)
        }
    }
}

fn finish_command(
    result: Result<serde_json::Value, String>,
    json: bool,
    noun: &str,
) -> std::process::ExitCode {
    match result {
        Ok(value) => {
            emit(&value, json);
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("yylva: {noun} failed: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn emit(value: &serde_json::Value, json: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(value).expect("JSON output serializes")
        );
        return;
    }
    if let Some(runs) = value.get("runs").and_then(serde_json::Value::as_array) {
        for run in runs {
            println!(
                "{}\t{}\t{}\t{}",
                run.get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                run.get("status")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                run.get("mode")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                run.get("goal")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            );
        }
        return;
    }
    if let Some(items) = value.get("items").and_then(serde_json::Value::as_array) {
        for item in items {
            println!(
                "{}\t{}\t{}",
                item.get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                item.get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                item.get("title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            );
        }
        return;
    }
    if let Some(id) = value.get("id").and_then(serde_json::Value::as_str) {
        let status = value
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let phase = value
            .get("phase")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !status.is_empty() {
            println!("{id}\t{status}\t{phase}");
            return;
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON output serializes")
    );
}

fn main() -> std::process::ExitCode {
    use std::io::{self, IsTerminal};
    let command = if std::env::args_os().len() == 1
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
    {
        Command::Tui {
            dashboard: false,
            clipboard_image: false,
            image_file: None,
        }
    } else if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("chat-profile")) {
        // Clap normally quotes unexpected arguments. Never echo a misplaced key.
        match Cli::try_parse() {
            Ok(cli) => cli.command,
            Err(error) if error.use_stderr() => {
                return chat_profile::failure(
                    "Use chat-profile show, save, preview or clear. Data goes on stdin.",
                );
            }
            Err(error) => error.exit(),
        }
    } else {
        Cli::parse().command
    };
    match command {
        Command::Tui {
            dashboard,
            clipboard_image,
            image_file,
        } => terminal_result(terminal::tui(
            dashboard,
            clipboard_image,
            image_file.as_deref(),
        )),
        Command::Terminal => terminal_result(terminal::launch()),
        Command::ChatProfile { command } => chat_profile::run(command),
        Command::Doctor { json } => {
            let report = doctor();
            let failed = report
                .checks
                .iter()
                .any(|check| check.status == CheckStatus::Fail);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("doctor report serializes")
                );
            } else {
                println!(
                    "{} {} ({}/{})",
                    report.product, report.version, report.os, report.arch
                );
                for check in &report.checks {
                    println!("{:?}: {} — {}", check.status, check.name, check.detail);
                }
            }
            if failed {
                std::process::ExitCode::FAILURE
            } else {
                std::process::ExitCode::SUCCESS
            }
        }
        Command::Status { json } => match daemon_health() {
            Ok(health) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&health).expect("health serializes")
                    );
                } else {
                    println!(
                        "{}: {} (protocol {}, database {}, backend {})",
                        health.product,
                        health.status,
                        health.protocol,
                        health.database,
                        health.backend
                    );
                }
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: daemon unavailable: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Run { command } => match command {
            RunCommand::Plan {
                goal,
                workspace,
                json,
            } => match start_plan(&goal, &workspace) {
                Ok(response) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&response)
                                .expect("plan response serializes")
                        );
                    } else {
                        println!(
                            "plan {} started on session {} ({})",
                            response.run_id, response.session_id, response.status
                        );
                    }
                    std::process::ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("yylva: could not start plan: {error}");
                    std::process::ExitCode::FAILURE
                }
            },
            other => {
                let (json, result) = run_api_command(other);
                finish_command(result, json, "run")
            }
        },
        Command::Ratchet { command, json } => match ratchet::run(command, json) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!(
                    "yylva ratchet: {}",
                    yylva_client::ratchet::terminal_text(&error)
                );
                std::process::ExitCode::FAILURE
            }
        },
        Command::Manager { command } => match manager::run(command) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Projects { command } => match projects::run(command) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Opencode { command } => match opencode::run(command) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Git { command } => match git::run(command) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Review { command } => {
            let (json, result) = review_api_command(command);
            finish_command(result, json, "review")
        }
        Command::Usage { command } => usage_command(command),
        Command::Attention { command } => {
            let (json, result) = attention_api_command(command);
            finish_command(result, json, "attention")
        }
        Command::Automation { command } => {
            let (json, result) = automation_api_command(command);
            finish_command(result, json, "automation")
        }
        Command::Diagnostics { command } => match command {
            DiagnosticsCommand::Export {
                output,
                include_logs,
                force,
                json,
            } => {
                let health = daemon_health().ok();
                let backend = health
                    .as_ref()
                    .map(|health| health.backend.clone())
                    .unwrap_or_else(|| "unknown".to_owned());
                let mut report = yylva_diagnostics::collect(health, &backend);
                if include_logs && let Err(error) = yylva_diagnostics::attach_logs(&mut report) {
                    eprintln!("yylva: could not collect logs: {error}");
                }
                match yylva_diagnostics::export(&report, &output, force) {
                    Ok(()) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&report)
                                    .expect("diagnostic report serializes")
                            );
                        } else {
                            println!("redacted diagnostics written to {}", output.display());
                        }
                        std::process::ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("yylva: diagnostics export failed: {error}");
                        std::process::ExitCode::FAILURE
                    }
                }
            }
        },
        Command::Sessions {
            limit,
            device,
            json,
        } => match list_sessions_command(limit, device.as_deref()) {
            Ok(response) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&response).expect("session list serializes")
                    );
                } else {
                    for session in response.sessions {
                        println!(
                            "{}\t{}\t{}\t{}",
                            session.id,
                            session.device_id,
                            session.updated_at,
                            if session.title.is_empty() {
                                "(untitled)"
                            } else {
                                &session.title
                            }
                        );
                    }
                }
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: could not list sessions: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Messages {
            session_id,
            limit,
            device,
            json,
        } => match session_messages_command(&session_id, limit, device.as_deref()) {
            Ok(response) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&response).expect("messages serialize")
                    );
                } else {
                    for message in response.messages {
                        println!("{}: {}", message.role, message.text);
                    }
                }
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: could not read messages: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Continue {
            session_id,
            text,
            device,
            model,
            request_id,
            json,
        } => match continue_session_command(
            &session_id,
            &text.join(" "),
            device.as_deref(),
            model.as_deref(),
            request_id,
        ) {
            Ok(response) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&response)
                            .expect("continue response serializes")
                    );
                } else {
                    println!(
                        "session {} queued message {} ({})",
                        response.session_id, response.message_id, response.status
                    );
                }
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: could not continue session: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::State { command } => match command {
            StateCommand::Get { json } => match state_get_command() {
                Ok(state) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&state).expect("state serializes")
                        );
                    } else {
                        println!("revision {}\n{}", state.revision, state.state);
                    }
                    std::process::ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("yylva: could not read state: {error}");
                    std::process::ExitCode::FAILURE
                }
            },
            StateCommand::Set {
                path,
                revision,
                json,
            } => match state_set_command(&path, revision) {
                Ok(state) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&state).expect("state serializes")
                        );
                    } else {
                        println!("state revision is now {}", state.revision);
                    }
                    std::process::ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("yylva: could not update state: {error}");
                    std::process::ExitCode::FAILURE
                }
            },
        },
        Command::Devices { json } => match devices_command() {
            Ok(response) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&response).expect("devices serialize")
                    );
                } else {
                    for device in response.devices {
                        println!(
                            "{}\t{}\t{}{}",
                            device.id,
                            device.kind,
                            if device.online { "online" } else { "offline" },
                            if device.local { " (local)" } else { "" }
                        );
                    }
                }
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: could not list devices: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Icons {
            color,
            theme_accent,
        } => {
            let development = std::env::var("YYLVA_PROFILE").as_deref() == Ok("development");
            let result = icons::apply(
                color.as_deref(),
                theme_accent.as_deref(),
                if development { "yylva-dev" } else { "yylva" },
                !development,
            );
            match result {
                Ok(message) => {
                    println!("{message}");
                    std::process::ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("yylva: could not apply icons: {error}");
                    std::process::ExitCode::FAILURE
                }
            }
        }
        Command::Install {
            profile,
            dry_run,
            migrate,
        } => match install::install(&profile, dry_run, migrate) {
            Ok(message) => {
                println!("{message}");
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: install failed: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Migrate { dry_run } => match install::install("production", dry_run, true) {
            Ok(message) => {
                println!("{message}");
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: migration failed: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Rollback { backup } => match install::rollback(&backup) {
            Ok(message) => {
                println!("{message}");
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("yylva: rollback failed: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Command::Gui => match install::gui() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("yylva: could not launch GUI: {error}");
                std::process::ExitCode::FAILURE
            }
        },
    }
}

fn terminal_result(result: Result<(), String>) -> std::process::ExitCode {
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("yylva: could not open terminal client: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automation_write_ids_survive_transport_changes() {
        let saved = serde_json::json!({"request_id":"saved"});
        assert_eq!(automation_key(&saved, None).unwrap(), "saved");
        assert_eq!(
            automation_key(&saved, Some("saved".into())).unwrap(),
            "saved"
        );
        assert!(automation_key(&saved, Some("new".into())).is_err());
        assert!(automation_key(&serde_json::json!({"request_id":7}), None).is_err());
        let empty = serde_json::json!({});
        assert_eq!(automation_key(&empty, Some("flag".into())).unwrap(), "flag");
        assert_ne!(
            automation_key(&empty, None).unwrap(),
            automation_key(&empty, None).unwrap()
        );
    }

    #[test]
    fn all_review_writers_accept_an_explicit_retry_id() {
        for args in [
            &["create", "run"][..],
            &["comment", "r", "a.txt", "please fix"],
            &["fix", "r", "comment"],
            &["approve", "r"],
            &["request-changes", "r"],
            &["apply", "r", "--tree-hash", "tree"],
            &["undo", "r"],
            &["decline", "r"],
        ] {
            let args = ["yylva", "review"]
                .iter()
                .chain(args)
                .chain(&["--request-id", "key"]);
            Cli::try_parse_from(args).unwrap();
        }
    }

    #[test]
    fn roadmap_commands_parse() {
        for args in [
            &["yylva", "run", "list"][..],
            &[
                "yylva",
                "run",
                "create",
                "goal",
                "--workspace",
                "/tmp",
                "--model",
                "anthropic/claude",
            ][..],
            &[
                "yylva",
                "run",
                "start",
                "goal",
                "--workspace",
                "/tmp",
                "--model",
                "openai/gpt",
            ][..],
            &["yylva", "review", "diff", "rev-1"][..],
            &["yylva", "review", "apply", "rev-1", "--tree-hash", "tree"][..],
            &["yylva", "usage", "refresh"][..],
            &["yylva", "attention", "list"][..],
            &["yylva", "automation", "run", "system.capabilities"][..],
            &["yylva", "automation", "rpc", "system.capabilities"][..],
            &[
                "yylva",
                "diagnostics",
                "export",
                "--output",
                "/tmp/diag.json",
            ][..],
        ] {
            assert!(
                Cli::try_parse_from(args).is_ok(),
                "failed to parse {args:?}"
            );
        }
    }

    #[test]
    fn run_create_accepts_a_model_override() {
        let cli = Cli::try_parse_from([
            "yylva",
            "run",
            "create",
            "goal",
            "--workspace",
            "/tmp",
            "--model",
            "anthropic/claude-opus",
        ])
        .expect("parse");
        let Command::Run {
            command: RunCommand::Create {
                model, mode, json, ..
            },
        } = cli.command
        else {
            panic!("expected run create");
        };
        assert_eq!(model.as_deref(), Some("anthropic/claude-opus"));
        assert_eq!(mode, "team");
        assert!(!json);
    }

    #[test]
    fn directory_check_reports_existing_and_missing_paths() {
        let directory = tempfile::tempdir().expect("tempdir");
        let existing = directory_check("existing", directory.path().to_path_buf());
        assert_eq!(existing.status, CheckStatus::Ok);
        let missing = directory_check("missing", directory.path().join("not-created"));
        assert_eq!(missing.status, CheckStatus::Warn);
        assert!(!directory.path().join("not-created").exists());
    }
}
