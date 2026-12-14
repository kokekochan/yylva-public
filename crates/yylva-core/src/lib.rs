use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

pub mod chat_profile;
pub mod domain;
pub mod operations;
mod private_file;
pub use private_file::replace_private_file;
pub mod traits;

pub use domain::*;
pub use operations::{
    ModelRef, OpenCodeOperation, OpenCodeRequest, PermissionDecision, PermissionRule,
    SessionAction, valid_resource_id,
};
pub use traits::{
    BackendError, BackendPlan, Clock, ExecutionBackend, FileSecretStore, GitBackend, ManualClock,
    SecretStore, SystemClock, UsageSource,
};

pub const PRODUCT_NAME: &str = "yylva_";
pub const PROTOCOL_VERSION: u32 = 10;
pub const RUNTIME_FILE: &str = "daemon.json";
pub const DATABASE_FILE: &str = "yylva.db";

/// RFC 3986 component encoding for daemon and upstream request paths.
/// Keep unreserved bytes only. Spaces must not become form-encoded pluses.
pub fn encode_component(value: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(value, ESCAPE).to_string()
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub protocol: u32,
}

impl std::fmt::Debug for RuntimeInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimeInfo")
            .field("pid", &self.pid)
            .field("port", &self.port)
            .field("token", &"[redacted]")
            .field("protocol", &self.protocol)
            .finish()
    }
}

impl RuntimeInfo {
    pub fn new(port: u16) -> Self {
        Self {
            pid: std::process::id(),
            port,
            token: format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ),
            protocol: PROTOCOL_VERSION,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResponse {
    pub product: String,
    pub version: String,
    pub protocol: u32,
    pub status: String,
    pub database: String,
    pub backend: String,
    pub pid: u32,
}

impl HealthResponse {
    pub fn ok(database: impl Into<String>, backend: impl Into<String>) -> Self {
        Self {
            product: PRODUCT_NAME.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            protocol: PROTOCOL_VERSION,
            status: "ok".to_owned(),
            database: database.into(),
            backend: backend.into(),
            pid: std::process::id(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
}

impl Check {
    pub fn new(name: impl Into<String>, status: CheckStatus, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status,
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanRequest {
    pub goal: String,
    pub workspace: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanResponse {
    pub run_id: String,
    pub session_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub device_id: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionListResponse {
    pub sessions: Vec<SessionSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionMessage {
    pub id: String,
    pub session_id: String,
    pub role: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub parts: Value,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionMessagesResponse {
    pub messages: Vec<SessionMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CreateSessionRequest {
    pub workspace: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default)]
    pub request_id: String,
    /// OpenCode-style permission rules (`action`, `resource`, `effect`).
    /// Empty means the daemon's safe default (`* / * -> ask`).
    #[serde(default)]
    pub permissions: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CreateSessionResponse {
    pub session_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContinueSessionRequest {
    pub session_id: String,
    pub text: String,
    #[serde(default)]
    pub files: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default)]
    pub request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContinueSessionResponse {
    pub session_id: String,
    pub message_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UiState {
    pub revision: u64,
    pub state: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UiStateUpdate {
    pub revision: u64,
    pub state: Value,
    #[serde(default)]
    pub request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Draft {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub files: Vec<Value>,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceListResponse {
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DoctorReport {
    pub product: String,
    pub version: String,
    pub protocol: u32,
    pub os: String,
    pub arch: String,
    pub daemon: Option<HealthResponse>,
    pub checks: Vec<Check>,
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("yylva")
}

/// Call after resolving the workspace or Git top-level to its real path.
pub fn is_home_workspace(canonical: &std::path::Path) -> bool {
    dirs::home_dir()
        .and_then(|path| path.canonicalize().ok())
        .is_some_and(|home| home == canonical)
}

pub fn state_dir() -> PathBuf {
    dirs::state_dir()
        .unwrap_or_else(|| PathBuf::from(".local/state"))
        .join("yylva")
}

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("yylva")
}

pub fn runtime_dir() -> PathBuf {
    dirs::runtime_dir()
        .map(|path| path.join("yylva"))
        .unwrap_or_else(|| state_dir().join("run"))
}

pub fn runtime_file() -> PathBuf {
    runtime_dir().join(RUNTIME_FILE)
}

pub fn database_file() -> PathBuf {
    state_dir().join(DATABASE_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_components_keep_only_rfc3986_unreserved_bytes() {
        assert_eq!(encode_component("aZ0-._~"), "aZ0-._~");
        assert_eq!(
            encode_component("/ +?%#&=🐦"),
            "%2F%20%2B%3F%25%23%26%3D%F0%9F%90%A6"
        );
    }

    #[test]
    fn runtime_info_has_a_strong_token_and_current_protocol() {
        let info = RuntimeInfo::new(4242);
        let debug = format!("{info:?}");
        assert!(!debug.contains(&info.token));
        assert!(debug.contains("redacted"));
        assert_eq!(info.port, 4242);
        assert_eq!(info.protocol, PROTOCOL_VERSION);
        assert_eq!(info.token.len(), 64);
        assert!(info.token.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn health_response_identifies_yylva() {
        let health = HealthResponse::ok("ok", "none");
        assert_eq!(health.product, PRODUCT_NAME);
        assert_eq!(health.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(health.protocol, PROTOCOL_VERSION);
        assert_eq!(health.status, "ok");
    }

    #[test]
    fn protocol_fixture_v4_matches_rust_types() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v4.json"))
                .expect("protocol fixture parses");
        assert_eq!(fixture["protocol"].as_u64(), Some(4));

        let runtime: RuntimeInfo =
            serde_json::from_value(fixture["runtime"].clone()).expect("runtime fixture");
        assert_eq!(runtime.protocol, 4);
        assert_eq!(runtime.token.len(), 64);

        let health: HealthResponse =
            serde_json::from_value(fixture["health"].clone()).expect("health fixture");
        assert_eq!(health.product, PRODUCT_NAME);
        assert_eq!(health.protocol, 4);

        let request: PlanRequest =
            serde_json::from_value(fixture["plan_request"].clone()).expect("plan request fixture");
        assert!(!request.goal.is_empty());
        assert!(!request.workspace.is_empty());

        let response: PlanResponse = serde_json::from_value(fixture["plan_response"].clone())
            .expect("plan response fixture");
        assert_eq!(response.status, "planning");

        let session: SessionSummary =
            serde_json::from_value(fixture["session"].clone()).expect("session fixture");
        assert_eq!(session.id, "ses-test");
        let sessions: SessionListResponse =
            serde_json::from_value(fixture["session_list"].clone()).expect("session list fixture");
        assert_eq!(sessions.sessions, vec![session]);

        let message: SessionMessage =
            serde_json::from_value(fixture["session_message"].clone()).expect("message fixture");
        let messages: SessionMessagesResponse =
            serde_json::from_value(fixture["session_messages"].clone()).expect("messages fixture");
        assert_eq!(messages.messages, vec![message]);

        let create: CreateSessionRequest =
            serde_json::from_value(fixture["create_session_request"].clone())
                .expect("create request fixture");
        assert_eq!(create.request_id, "req-create");
        let created: CreateSessionResponse =
            serde_json::from_value(fixture["create_session_response"].clone())
                .expect("create response fixture");
        assert_eq!(created.session_id, "ses-test");

        let continued: ContinueSessionResponse =
            serde_json::from_value(fixture["continue_response"].clone())
                .expect("continue response fixture");
        assert_eq!(continued.status, "queued");

        let state: UiState =
            serde_json::from_value(fixture["ui_state"].clone()).expect("state fixture");
        assert_eq!(state.revision, 9);
        let update: UiStateUpdate = serde_json::from_value(fixture["ui_state_update"].clone())
            .expect("state update fixture");
        assert_eq!(update.request_id, "req-state");

        let draft: Draft = serde_json::from_value(fixture["draft"].clone()).expect("draft fixture");
        assert_eq!(draft.session_id, "ses-test");
        let devices: DeviceListResponse =
            serde_json::from_value(fixture["device_list"].clone()).expect("device fixture");
        assert!(devices.devices[0].local);
    }

    #[test]
    fn roadmap_domain_fixture_round_trips() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v4.json"))
                .expect("protocol fixture parses");
        let run: Run = serde_json::from_value(fixture["run"].clone()).expect("run fixture");
        assert_eq!(run.status, RunStatus::Planning);
        let tasks: Vec<TaskSpec> =
            serde_json::from_value(fixture["task_graph"].clone()).expect("task graph fixture");
        assert!(validate_task_graph(&tasks).is_ok());
        let attention: AttentionItem =
            serde_json::from_value(fixture["attention_item"].clone()).expect("attention fixture");
        assert_eq!(attention.status, AttentionStatus::Open);
        let usage: UsageSnapshot =
            serde_json::from_value(fixture["usage_snapshot"].clone()).expect("usage fixture");
        assert_eq!(usage.provider_id, "anthropic");
        let request: RpcRequest =
            serde_json::from_value(fixture["rpc_request"].clone()).expect("rpc request fixture");
        assert_eq!(request.method, "system.capabilities");
        let response: RpcResponse =
            serde_json::from_value(fixture["rpc_response"].clone()).expect("rpc response fixture");
        assert!(response.error.is_none());
        let event: EventEnvelope =
            serde_json::from_value(fixture["event"].clone()).expect("event fixture");
        assert_eq!(event.sequence, 1);
        let automation: AutomationRequest =
            serde_json::from_value(fixture["automation_request"].clone())
                .expect("automation request fixture");
        assert_eq!(automation.action, "runs.create");
        let response: AutomationResponse =
            serde_json::from_value(fixture["automation_response"].clone())
                .expect("automation response fixture");
        assert_eq!(response.status, "ok");
        let review: Review =
            serde_json::from_value(fixture["review"].clone()).expect("review fixture");
        assert_eq!(review.status, ReviewStatus::Open);
        let diff: Diff =
            serde_json::from_value(fixture["review_diff"].clone()).expect("review diff fixture");
        assert_eq!(diff.files[0].path, "a.txt");
    }

    #[test]
    fn protocol_fixture_v5_matches_rust_types() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v5.json"))
                .expect("protocol v5 fixture parses");
        assert_eq!(fixture["protocol"].as_u64(), Some(5));

        let runtime: RuntimeInfo =
            serde_json::from_value(fixture["runtime"].clone()).expect("runtime v5 fixture");
        assert_eq!(runtime.protocol, 5);
        let health: HealthResponse =
            serde_json::from_value(fixture["health"].clone()).expect("health v5 fixture");
        assert_eq!(health.protocol, 5);

        let status: GitStatusResponse =
            serde_json::from_value(fixture["git_status"].clone()).expect("git status fixture");
        assert!(status.dirty);
        assert_eq!(status.entries.len(), 1);

        let diff: GitDiffResponse =
            serde_json::from_value(fixture["git_diff"].clone()).expect("git diff fixture");
        assert_eq!(diff.mode, "working");
        assert_eq!(diff.diff.files.len(), 1);
        assert_eq!(diff.diff.files[0].rows.len(), 2);

        let branches: GitBranchesResponse =
            serde_json::from_value(fixture["git_branches"].clone()).expect("git branches fixture");
        assert_eq!(branches.current, "feat/demo");

        let worktrees: GitWorktreesResponse =
            serde_json::from_value(fixture["git_worktrees"].clone())
                .expect("git worktrees fixture");
        assert_eq!(worktrees.worktrees.len(), 1);

        let mutation: GitMutationResponse =
            serde_json::from_value(fixture["git_mutation"].clone()).expect("git mutation fixture");
        assert!(mutation.ok);
        assert_eq!(mutation.pr.as_ref().map(|p| p.number), Some(42));

        assert_eq!(fixture["git_error"]["error"].as_str(), Some("stale head"));
        assert_eq!(fixture["git_replay"]["replayed"].as_bool(), Some(true));
    }

    #[test]
    fn protocol_fixture_v6_matches_rust_types() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v6.json"))
                .expect("protocol v6 fixture parses");
        assert_eq!(fixture["protocol"].as_u64(), Some(6));
        let caps: OpenCodeCapabilitiesResponse =
            serde_json::from_value(fixture["opencode_capabilities"].clone())
                .expect("opencode capabilities fixture");
        assert!(caps.supported.iter().any(|s| s == "interrupt"));
        assert!(caps.unsupported.iter().any(|u| u.operation == "share"));
        let action: OpenCodeActionResponse =
            serde_json::from_value(fixture["opencode_action"].clone())
                .expect("opencode action fixture");
        assert!(action.ok);
    }

    #[test]
    fn protocol_fixture_v7_matches_rust_types() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v7.json"))
                .expect("protocol v7 fixture parses");
        assert_eq!(fixture["protocol"].as_u64(), Some(7));
        let resume: ProjectResumeResponse =
            serde_json::from_value(fixture["project_resume"].clone())
                .expect("project resume fixture");
        assert_eq!(resume.project.name, "alpha");
        assert_eq!(resume.project.note_revision, 2);
    }

    #[test]
    fn protocol_fixture_v8_matches_rust_types() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v8.json"))
                .expect("protocol v8 fixture parses");
        assert_eq!(fixture["protocol"].as_u64(), Some(8));
        let list: ManagerListResponse =
            serde_json::from_value(fixture["manager_list"].clone()).expect("manager list fixture");
        assert_eq!(list.active.len(), 1);
        let steer: ManagerSteerResponse = serde_json::from_value(fixture["manager_steer"].clone())
            .expect("manager steer fixture");
        assert!(steer.ok);
    }

    #[test]
    fn protocol_round_trips_through_json() {
        let info = RuntimeInfo::new(1234);
        let encoded = serde_json::to_string(&info).expect("serialize runtime info");
        let decoded: RuntimeInfo =
            serde_json::from_str(&encoded).expect("deserialize runtime info");
        assert_eq!(decoded, info);
    }
}
