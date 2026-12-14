//! Drill down from a lightweight manager card. Approval covers the exact
//! reviewed revision and graph, while applying a review remains independent.

use super::{draw::report, valid_id};
use ratatui::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use yylva_client::{Client, encode_component, ratchet::terminal_text};
use yylva_core::{CheckResult, Run, RunStatus, TaskStatus, validate_run_plan};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Approve,
    Pause,
    Resume,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Graph,
    Plan,
    Checks,
}

impl Page {
    pub(super) fn next(self) -> Self {
        match self {
            Self::Graph => Self::Plan,
            Self::Plan => Self::Checks,
            Self::Checks => Self::Graph,
        }
    }
}

pub(super) struct Detail {
    pub(super) run: Run,
    pub(super) page: Page,
    pub(super) scroll: u16,
    pub(super) back: usize,
    checks: Option<Vec<CheckResult>>,
}

fn fetch(client: &Client, id: &str) -> Result<Run, String> {
    if !valid_id(id) {
        return Err("Invalid run ID".into());
    }
    let run: Run = client
        .get(&format!("/v1/runs/{}", encode_component(id)))
        .map_err(|_| "Run unavailable. Refresh the list and select a run.")?;
    if run.id != id {
        return Err("The daemon returned a different run".into());
    }
    Ok(run)
}

impl Detail {
    pub(super) fn open(client: &Client, id: &str, back: usize) -> Result<Self, String> {
        Ok(Self::new(fetch(client, id)?, back))
    }

    pub(super) fn new(run: Run, back: usize) -> Self {
        let page = if run.status == RunStatus::AwaitingApproval && run.plan.is_some() {
            Page::Plan
        } else {
            Page::Graph
        };
        Self {
            run,
            page,
            back,
            scroll: 0,
            checks: None,
        }
    }

    pub(super) fn show(&mut self, page: Page, client: &Client) {
        self.page = page;
        self.scroll = 0;
        self.checks = None;
        if page == Page::Checks {
            self.load_checks(client);
        }
    }

    fn load_checks(&mut self, client: &Client) {
        #[derive(Deserialize)]
        struct Checks {
            checks: Vec<CheckResult>,
        }
        let url = format!("/v1/runs/{}/checks", encode_component(&self.run.id));
        self.checks = client
            .get::<Checks>(&url)
            .ok()
            .map(|result| result.checks)
            .filter(|checks| checks.iter().all(|check| check.run_id == self.run.id));
    }

    pub(super) fn refresh(&mut self, client: &Client) -> Result<bool, String> {
        let next = fetch(client, &self.run.id)?;
        let invalidated = self.replace(next);
        if self.page == Page::Checks {
            self.load_checks(client);
        }
        Ok(invalidated)
    }

    pub(super) fn replace(&mut self, next: Run) -> bool {
        let changed = self.page == Page::Plan && next != self.run;
        if changed {
            self.page = Page::Graph;
            self.scroll = 0;
        }
        self.run = next;
        changed
    }

    // validate_run_plan checks the entire task scope. The hash alone only
    // covers node IDs and dependencies and is insufficient for a preview.
    fn approval(&self) -> Result<(String, Value), String> {
        let run = &self.run;
        let plan = run.plan.as_ref().ok_or("No plan available")?;
        if self.page != Page::Plan
            || run.status != RunStatus::AwaitingApproval
            || run.approved_revision.is_some()
            || !matches!(run.mode.as_str(), "team" | "pair" | "boost")
            || !run.tasks.iter().any(|t| t.status == TaskStatus::Pending)
            || run.tasks.iter().any(|t| {
                t.status != TaskStatus::Pending && (run.generation == 0 || !t.status.terminal())
            })
            || validate_run_plan(run)? != plan.graph_hash
        {
            return Err("No valid pending plan. Refresh and inspect the plan.".into());
        }
        Ok((
            format!("/v1/runs/{}/approve", encode_component(&run.id)),
            json!({"revision": run.revision, "graph_hash": plan.graph_hash, "generation": run.generation}),
        ))
    }

    pub(super) fn available(&self, action: Action) -> Result<(), String> {
        if action == Action::Approve {
            return self.approval().map(|_| ());
        }
        let status = self.run.status;
        if status.terminal()
            || self.page == Page::Plan
            || action == Action::Pause && status == RunStatus::Paused
            || action == Action::Resume && status != RunStatus::Paused
        {
            return Err(format!("{action:?} is unavailable here"));
        }
        Ok(())
    }

    pub(super) fn perform(&mut self, client: &Client, action: Action) -> Result<(), String> {
        self.available(action)?;
        let id = &self.run.id;
        if fetch(client, id)? != self.run {
            return Err("Run changed. Inspect it again before confirming.".into());
        }
        let read_run = |value| serde_json::from_value(value).map_err(|_| "Invalid run response");
        let updated: Run = match action {
            Action::Approve => {
                let (url, body) = self.approval()?;
                client.post(&url, &body)?
            }
            Action::Pause => read_run(client.manager_pause(id)?)?,
            Action::Resume => read_run(client.manager_resume(id)?)?,
            Action::Cancel => read_run(client.manager_cancel(id)?)?,
        };
        if updated.id != *id
            || updated.workspace != self.run.workspace
            || (action == Action::Approve
                && (updated.generation != self.run.generation
                    || updated.approved_revision != self.run.plan.as_ref().map(|p| p.revision)))
        {
            return Err("Unexpected action result. Refresh before continuing.".into());
        }
        self.replace(updated);
        // Resuming an interrupted Codex worker can produce a fresh generation.
        // Show its new plan without authorizing another execution.
        if self.run.status == RunStatus::AwaitingApproval {
            self.show(Page::Plan, client);
        }
        Ok(())
    }

    pub(super) fn hint(&self) -> &'static str {
        match self.page {
            Page::Plan if self.run.status == RunStatus::AwaitingApproval => {
                "a approve execution · v review changes"
            }
            Page::Plan => "Plan read only · v review changes",
            _ if self.run.status.terminal() => "v review changes",
            _ if self.run.status == RunStatus::Paused => "u resume · c cancel · v review changes",
            _ => "p pause · c cancel · v review changes",
        }
    }

    pub(super) fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let [header, body] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(area);
        let mut tabs = vec![];
        for (page, title) in [
            (Page::Graph, "Task graph"),
            (Page::Plan, "Plan"),
            (Page::Checks, "Verification"),
        ] {
            tabs.push(if page == self.page {
                title.white().bold().underlined()
            } else {
                title.gray()
            });
            tabs.push(Span::raw("   "));
        }
        let run = &self.run;
        let status = match run.status {
            RunStatus::Planning => "Planning",
            RunStatus::AwaitingApproval => "Awaiting approval",
            RunStatus::Running => "Running",
            RunStatus::Verifying => "Verifying",
            RunStatus::Synthesizing => "Synthesizing",
            RunStatus::Paused => "Paused",
            RunStatus::Done => "Done",
            RunStatus::Failed => "Failed",
            RunStatus::Cancelled => "Cancelled",
        };
        let title = Line::from(vec![
            format!("{status}  ").white().bold(),
            terminal_text(&run.goal).white(),
            format!("  ·  {}", run.id).dark_gray(),
        ]);
        frame.render_widget(
            ratatui::widgets::Paragraph::new(vec![title, tabs.into()]),
            header,
        );
        let lines = match self.page {
            Page::Graph => graph(run),
            Page::Plan => plan(run),
            Page::Checks => verification(run, self.checks.as_deref()),
        };
        report(frame, body, lines, &mut self.scroll);
    }
}

fn field(label: &'static str, value: impl AsRef<str>) -> Line<'static> {
    Line::from(vec![
        format!("  {label}  ").gray(),
        terminal_text(value.as_ref()).white(),
    ])
}

fn graph(run: &Run) -> Vec<Line<'static>> {
    let mut lines = vec![
        field("Workspace", &run.workspace),
        field(
            "Phase",
            format!(
                "{} · revision {} · generation {}",
                run.phase, run.revision, run.generation
            ),
        ),
    ];
    if run.tasks.is_empty() {
        lines.push(Line::raw("  No tasks yet."));
    }
    for task in &run.tasks {
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            format!("  {}  ", terminal_text(&task.id)).white().bold(),
            format!("{:?}  ", task.status).gray(),
            terminal_text(&task.title).white(),
        ]));
        if !task.depends.is_empty() {
            lines.push(field("  ← after", task.depends.join(" + ")));
        }
        lines.push(field(
            "  Attempts",
            format!(
                "{} work · {} verification",
                task.attempts, task.verify_attempts
            ),
        ));
        if !task.role.is_empty() {
            lines.push(field("  Role", &task.role));
        }
        if !task.files.is_empty() {
            lines.push(field("  Files", task.files.join(", ")));
        }
        if !task.result.is_empty() {
            lines.push(field("  Result", &task.result));
        }
        if !task.error.is_empty() {
            lines.push(field("  Error", &task.error));
        }
    }
    if !run.result.is_empty() {
        lines.push(field("Result", &run.result));
    }
    if !run.error.is_empty() {
        lines.push(field("Error", &run.error));
    }
    lines
}

fn plan(run: &Run) -> Vec<Line<'static>> {
    let Some(plan) = &run.plan else {
        return vec![Line::raw("  No plan available for this run.")];
    };
    let mut lines = vec![
        field("Workspace", format!("{:?}", run.workspace)),
        field(
            "Repository",
            format!("{:?} at {}", run.repository_root, run.base_head),
        ),
        field(
            "Run",
            format!(
                "{} · revision {} · generation {}",
                run.id, run.revision, run.generation
            ),
        ),
        field(
            "Graph",
            format!("revision {} · {}", plan.revision, plan.graph_hash),
        ),
        field("Goal", &plan.goal),
        field(
            "Execution",
            format!(
                "{} · {} concurrent · {} attempts per task",
                run.mode, run.concurrency, run.max_attempts
            ),
        ),
    ];
    for (label, value) in [
        ("Planner", &run.roles.orchestrator),
        ("Executor", &run.roles.executor),
        ("Verifier", &run.roles.verifier),
    ] {
        if !value.is_empty() {
            lines.push(field(label, value));
        }
    }
    if !run.roles.workers.is_empty() {
        lines.push(field("Workers", run.roles.workers.join(", ")));
    }
    if !run.dirty_snapshot.is_empty() {
        lines.push(field("Workspace changes", &run.dirty_snapshot));
    }
    if !plan.notes.is_empty() {
        lines.push(field("Notes", &plan.notes));
    }
    for criterion in &plan.acceptance {
        lines.push(field("Accept", criterion));
    }
    for (index, spec) in plan.tasks.iter().enumerate() {
        lines.push(Line::raw(""));
        lines.push(
            Line::raw(terminal_text(&format!(
                "  {} · {} · {}",
                spec.id, spec.title, spec.role
            )))
            .white()
            .bold(),
        );
        if let Some(task) = run.tasks.get(index) {
            lines.push(field(
                "  State",
                format!(
                    "{:?} · {} prior {}",
                    task.status,
                    task.attempts,
                    if task.attempts == 1 {
                        "attempt"
                    } else {
                        "attempts"
                    }
                ),
            ));
        }
        lines.push(field("  Work", &spec.description));
        if !spec.depends.is_empty() {
            lines.push(field("  After", spec.depends.join(", ")));
        }
        if !spec.files.is_empty() {
            lines.push(field("  Files", format!("{:?}", spec.files)));
        }
        for criterion in &spec.acceptance {
            lines.push(field("  Check", criterion));
        }
    }
    if run.status == RunStatus::AwaitingApproval {
        lines.push(Line::raw(""));
        lines.push(Line::raw("  Approval starts work in isolated Git worktrees. Tasks can change files outside the list. Applying changes requires a separate review decision.").gray());
    }
    lines
}

fn verification(run: &Run, checks: Option<&[CheckResult]>) -> Vec<Line<'static>> {
    let mut lines = vec![];
    for task in &run.tasks {
        let verdict = if task.verdict.is_empty() {
            "No verdict"
        } else {
            &task.verdict
        };
        lines.push(field(
            "Task",
            format!(
                "{} · {} attempts · {}",
                task.id, task.verify_attempts, verdict
            ),
        ));
    }
    match checks {
        None => lines.push(Line::raw("  Checks unavailable. Press r to retry.")),
        Some([]) => lines.push(Line::raw("  No checks recorded yet.")),
        Some(checks) => {
            for check in checks {
                lines.push(Line::raw(""));
                lines.push(
                    Line::raw(terminal_text(&format!(
                        "  {:?}  {}  {}",
                        check.status, check.task_id, check.command
                    )))
                    .white()
                    .bold(),
                );
                lines.push(field("Tree", &check.tree_hash));
                lines.extend(
                    check
                        .output
                        .lines()
                        .map(|row| Line::raw(format!("    {}", terminal_text(row))).gray()),
                );
            }
        }
    }
    lines
}
