//! Shared domain model for yylva_.
//!
//! These types are deliberately independent of QML, OpenCode, Git, and
//! provider-specific response shapes. Clients render view models; the daemon
//! owns the state machines and side effects.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Id = String;
pub type Revision = u64;
pub type Timestamp = i64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionPurpose {
    Plan,
    Execute,
    Review,
    Verify,
    Synthesize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Planning,
    AwaitingApproval,
    Running,
    Verifying,
    Synthesizing,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Running,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

impl TaskStatus {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttemptStatus {
    Pending,
    Running,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatusKind {
    Pending,
    Running,
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Open,
    Approved,
    ChangesRequested,
    Applied,
    Declined,
    Superseded,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttentionStatus {
    Open,
    Acknowledged,
    Snoozed,
    Resolved,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoleAssignment {
    #[serde(default)]
    pub orchestrator: String,
    #[serde(default)]
    pub executor: String,
    #[serde(default)]
    pub verifier: String,
    #[serde(default)]
    pub workers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunSpec {
    pub goal: String,
    pub mode: String,
    pub workspace: String,
    #[serde(default)]
    pub repository_root: String,
    #[serde(default)]
    pub base_head: String,
    #[serde(default)]
    pub base_tree: String,
    #[serde(default)]
    pub dirty_snapshot: String,
    #[serde(default)]
    pub roles: RoleAssignment,
    #[serde(default)]
    pub budget: u64,
    #[serde(default = "default_concurrency")]
    pub concurrency: u32,
    #[serde(default = "default_attempts")]
    pub max_attempts: u32,
}

fn default_concurrency() -> u32 {
    2
}

fn default_attempts() -> u32 {
    2
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskSpec {
    pub id: Id,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub depends: Vec<Id>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub goal: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub acceptance: Vec<String>,
    pub tasks: Vec<TaskSpec>,
    pub revision: Revision,
    pub graph_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Task {
    pub id: Id,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub depends: Vec<Id>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub role: String,
    pub status: TaskStatus,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub verify_attempts: u32,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub worktree_id: String,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub verdict: String,
    #[serde(default)]
    pub error: String,
}

impl Task {
    pub fn from_spec(spec: TaskSpec) -> Self {
        Self {
            id: spec.id,
            title: spec.title,
            description: spec.description,
            depends: spec.depends,
            files: spec.files,
            acceptance: spec.acceptance,
            role: spec.role,
            status: TaskStatus::Pending,
            attempts: 0,
            verify_attempts: 0,
            session_id: String::new(),
            worktree_id: String::new(),
            result: String::new(),
            verdict: String::new(),
            error: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Run {
    pub id: Id,
    pub goal: String,
    pub mode: String,
    pub status: RunStatus,
    pub phase: String,
    pub revision: Revision,
    pub generation: u64,
    pub workspace: String,
    pub repository_root: String,
    pub base_head: String,
    pub base_tree: String,
    pub dirty_snapshot: String,
    #[serde(default)]
    pub roles: RoleAssignment,
    #[serde(default)]
    pub budget: u64,
    #[serde(default = "default_concurrency")]
    pub concurrency: u32,
    #[serde(default = "default_attempts")]
    pub max_attempts: u32,
    #[serde(default)]
    pub plan: Option<Plan>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub sessions: Vec<RunSession>,
    #[serde(default)]
    pub approved_revision: Option<Revision>,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub created_at: Timestamp,
    #[serde(default)]
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunSession {
    pub session_id: Id,
    pub purpose: SessionPurpose,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub attempt: u32,
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Approval {
    pub run_id: Id,
    pub plan_revision: Revision,
    pub graph_hash: String,
    pub generation: u64,
    pub approved_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attempt {
    pub id: Id,
    pub run_id: Id,
    pub task_id: Id,
    pub generation: u64,
    pub session_id: Id,
    pub worktree_id: Id,
    pub base_tree: String,
    pub status: AttemptStatus,
    pub started_at: Timestamp,
    #[serde(default)]
    pub finished_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Worktree {
    pub id: Id,
    pub run_id: Id,
    pub task_id: Id,
    pub path: String,
    pub branch: String,
    pub base_head: String,
    pub base_tree: String,
    pub status: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckResult {
    pub id: Id,
    pub run_id: Id,
    #[serde(default)]
    pub task_id: String,
    pub tree_hash: String,
    pub command: String,
    pub status: CheckStatusKind,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub started_at: Timestamp,
    #[serde(default)]
    pub finished_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Artifact {
    pub id: Id,
    pub run_id: Id,
    #[serde(default)]
    pub task_id: String,
    pub kind: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub metadata: Value,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Review {
    pub id: Id,
    pub run_id: Id,
    pub tree_hash: String,
    pub status: ReviewStatus,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub comments: Vec<ReviewComment>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReviewComment {
    pub id: Id,
    pub review_id: Id,
    pub path: String,
    #[serde(default)]
    pub line: u32,
    pub body: String,
    pub status: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DiffRowKind {
    Context,
    Addition,
    Deletion,
    Hunk,
    Binary,
    Meta,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub start: u32,
    pub end: u32,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: DiffRowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_line: Option<u32>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<SyntaxSpan>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    #[serde(default)]
    pub is_binary: bool,
    #[serde(default)]
    pub patch: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<DiffRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diff {
    pub tree_hash: String,
    pub files: Vec<DiffFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitStatusEntry {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub index_status: String,
    pub worktree_status: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflicted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitStatusResponse {
    pub root: String,
    pub branch: String,
    pub default_branch: String,
    pub head: String,
    pub index_hash: String,
    pub dirty: bool,
    pub ahead: u32,
    pub behind: u32,
    pub entries: Vec<GitStatusEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitBranchInfo {
    pub name: String,
    pub current: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitBranchesResponse {
    pub root: String,
    pub current: String,
    pub default_branch: String,
    pub branches: Vec<GitBranchInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitWorktreeInfo {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub head: String,
    pub main: bool,
    pub worker: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitWorktreesResponse {
    pub root: String,
    pub worktrees: Vec<GitWorktreeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitDiffResponse {
    pub root: String,
    pub mode: String,
    pub branch: String,
    pub head: String,
    pub diff: Diff,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitPrInfo {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub draft: bool,
    pub branch: String,
    pub base: String,
    pub repo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitMutationResponse {
    pub ok: bool,
    pub action: String,
    pub head: String,
    pub branch: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<GitPrInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenCodeOperationStatus {
    pub operation: String,
    pub state: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenCodeCapabilitiesResponse {
    pub backend: String,
    pub supported: Vec<String>,
    pub unsupported: Vec<OpenCodeOperationStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenCodeActionResponse {
    pub ok: bool,
    pub session_id: String,
    pub action: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub device_id: String,
    pub canonical_root: String,
    #[serde(default)]
    pub remote_url: String,
    #[serde(default)]
    pub default_branch: String,
    #[serde(default)]
    pub preferred_backend: String,
    #[serde(default)]
    pub preferred_model: String,
    #[serde(default)]
    pub note_text: String,
    #[serde(default)]
    pub note_revision: i64,
    #[serde(default)]
    pub handoff_text: String,
    #[serde(default)]
    pub last_session_id: String,
    #[serde(default)]
    pub last_run_id: String,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectResumeResponse {
    pub project: ProjectRecord,
    pub active_backend: String,
    pub current_branch: String,
    pub dirty: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectListResponse {
    pub projects: Vec<ProjectResumeResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagerRunCard {
    pub id: String,
    pub mode: String,
    pub workspace: String,
    pub status: String,
    pub revision: u64,
    pub generation: u64,
    pub goal: String,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagerListResponse {
    pub active: Vec<ManagerRunCard>,
    pub completed: Vec<ManagerRunCard>,
    pub inbox_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagerSteerResponse {
    pub ok: bool,
    pub run_id: String,
    pub generation: u64,
    pub message: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttentionItem {
    pub id: Id,
    pub kind: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub task_id: String,
    pub status: AttentionStatus,
    #[serde(default)]
    pub snoozed_until: Timestamp,
    pub created_at: Timestamp,
    #[serde(default)]
    pub resolved_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageLimit {
    pub name: String,
    #[serde(default)]
    pub used: f64,
    #[serde(default)]
    pub limit: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub resets_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageSnapshot {
    pub source: String,
    pub provider_id: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub limits: Vec<UsageLimit>,
    #[serde(default)]
    pub balance: Option<Value>,
    #[serde(default)]
    pub spend: Option<Value>,
    #[serde(default)]
    pub tokens: Value,
    #[serde(default)]
    pub metadata: Value,
    pub collected_at: Timestamp,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EventEnvelope {
    pub sequence: u64,
    pub kind: String,
    pub data: Value,
    pub at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Capability {
    pub name: String,
    pub version: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepositorySnapshot {
    pub root: String,
    pub branch: String,
    pub head: String,
    pub tree: String,
    pub dirty: bool,
    pub status: String,
    pub diff: String,
    pub untracked: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorktreeSpec {
    pub run_id: Id,
    pub task_id: Id,
    pub repository: String,
    pub base_head: String,
    pub branch: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApplyRequest {
    pub review_id: Id,
    pub tree_hash: String,
    #[serde(default)]
    pub patch: String,
    #[serde(default)]
    pub request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutomationRequest {
    pub request_id: String,
    pub action: String,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AutomationResponse {
    pub request_id: String,
    pub status: String,
    #[serde(default)]
    pub result: Value,
}

/// Completed work can share a file with a later review fix. Keep all nodes
/// and edges in the graph hash, checking file ownership among live tasks.
pub fn validate_run_plan(run: &Run) -> Result<String, String> {
    let plan = run.plan.as_ref().ok_or("run has no plan")?;
    if run.mode == "plan" || run.repository_root.is_empty() || plan.tasks.len() != run.tasks.len() {
        return Err("executable plan mismatch".into());
    }
    let mut specs = plan.tasks.clone();
    for (spec, task) in specs.iter_mut().zip(&run.tasks) {
        if spec.id != task.id
            || spec.role != task.role
            || spec.title != task.title
            || spec.description != task.description
            || spec.depends != task.depends
            || spec.files != task.files
            || spec.acceptance != task.acceptance
        {
            return Err("task scope mismatch with reviewed plan".into());
        }
        if task.status.terminal() {
            spec.files.clear();
        }
    }
    validate_task_graph(&specs)
}

/// Validate a task graph: unique IDs, existing dependencies, no cycles, and no
/// overlapping ownership between tasks that could run in parallel.
pub fn validate_task_graph(tasks: &[TaskSpec]) -> Result<String, String> {
    use std::collections::{HashMap, HashSet};

    if tasks.is_empty() {
        return Err("plan has no tasks".to_owned());
    }
    let mut by_id = HashMap::new();
    for task in tasks {
        if task.id.trim().is_empty() {
            return Err("task id is empty".to_owned());
        }
        if by_id.insert(task.id.clone(), task).is_some() {
            return Err(format!("duplicate task id: {}", task.id));
        }
    }
    for task in tasks {
        for dependency in &task.depends {
            if !by_id.contains_key(dependency) {
                return Err(format!(
                    "task {} depends on unknown task {dependency}",
                    task.id
                ));
            }
        }
    }

    fn visit(
        id: &str,
        by_id: &HashMap<String, &TaskSpec>,
        visiting: &mut HashSet<String>,
        visited: &mut HashSet<String>,
    ) -> Result<(), String> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.to_owned()) {
            return Err(format!("task graph contains a cycle at {id}"));
        }
        if let Some(task) = by_id.get(id) {
            for dependency in &task.depends {
                visit(dependency, by_id, visiting, visited)?;
            }
        }
        visiting.remove(id);
        visited.insert(id.to_owned());
        Ok(())
    }

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    for task in tasks {
        visit(&task.id, &by_id, &mut visiting, &mut visited)?;
    }

    let mut owners = Vec::new();
    for task in tasks {
        for file in &task.files {
            let path = std::path::Path::new(file);
            if file.trim().is_empty()
                || file.contains('\0')
                || file.starts_with('\\')
                || !path
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
            {
                return Err(format!("invalid file ownership scope for task {}", task.id));
            }
            owners.push((path, &task.id));
        }
    }
    // Path ordering groups every directory with its descendants, using the
    // same component boundaries as the runtime's write permission check.
    owners.sort_unstable();
    for pair in owners.windows(2) {
        let (parent, first) = pair[0];
        let (child, second) = pair[1];
        if child.starts_with(parent) {
            return Err(format!(
                "file ownership overlap for {}: {first} and {second}",
                child.display()
            ));
        }
    }
    let mut hash_input = String::new();
    for task in tasks {
        hash_input.push_str(&task.id);
        hash_input.push('\u{1f}');
        for dependency in &task.depends {
            hash_input.push_str(dependency);
            hash_input.push(',');
        }
        hash_input.push('\u{1e}');
    }
    Ok(format!("graph-{:x}", fnv1a(&hash_input)))
}

fn fnv1a(value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, depends: &[&str], files: &[&str]) -> TaskSpec {
        TaskSpec {
            id: id.to_owned(),
            title: id.to_owned(),
            description: String::new(),
            depends: depends.iter().map(|value| (*value).to_owned()).collect(),
            files: files.iter().map(|value| (*value).to_owned()).collect(),
            acceptance: Vec::new(),
            role: "executor".to_owned(),
        }
    }

    #[test]
    fn task_graph_validation_rejects_cycles_and_unknown_dependencies() {
        assert!(validate_task_graph(&[task("a", &["b"], &[]), task("b", &["a"], &[])]).is_err());
        assert!(validate_task_graph(&[task("a", &["missing"], &[])]).is_err());
        assert!(
            validate_task_graph(&[
                task("a", &[], &["src/lib.rs"]),
                task("b", &[], &["src/lib.rs"])
            ])
            .is_err()
        );
    }

    #[test]
    fn task_ownership_rejects_empty_ambiguous_and_overlapping_scopes() {
        for invalid in [
            "",
            " ",
            ".",
            "./src",
            "..",
            "src/../file",
            "/root",
            "\\root",
            "a\0b",
        ] {
            assert!(
                validate_task_graph(&[task("a", &[], &[invalid])]).is_err(),
                "{invalid:?}"
            );
        }
        for (first, second) in [
            ("src/", "src/lib.rs"),
            ("src/bin/main.rs", "src"),
            ("src//file", "src/./file"),
            ("src", "src"),
        ] {
            assert!(validate_task_graph(&[task("a", &[], &[first, second])]).is_err());
            assert!(
                validate_task_graph(&[task("a", &[], &[first]), task("b", &[], &[second])])
                    .is_err()
            );
        }
        assert!(
            validate_task_graph(&[
                task("a", &[], &["src/", "test/lib.rs"]),
                task("b", &[], &["src2", "test/bin.rs"]),
                task("c", &[], &[]),
            ])
            .is_ok()
        );
    }

    #[test]
    fn task_graph_validation_accepts_diamond_and_hashes() {
        let tasks = vec![
            task("plan", &[], &[]),
            task("a", &["plan"], &["a.rs"]),
            task("b", &["plan"], &["b.rs"]),
            task("integrate", &["a", "b"], &[]),
        ];
        let hash = validate_task_graph(&tasks).expect("valid graph");
        assert!(hash.starts_with("graph-"));
        assert_eq!(hash, validate_task_graph(&tasks).expect("stable hash"));
    }
}
