//! Independence boundaries used by the daemon, CLI, TUI, and tests.

use crate::domain::*;
use async_trait::async_trait;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct BackendError {
    pub message: String,
    pub unavailable: bool,
    pub session_id: Option<Id>,
}

impl BackendError {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unavailable: false,
            session_id: None,
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unavailable: true,
            session_id: None,
        }
    }

    pub fn unsupported(capability: &str) -> Self {
        Self::failed(format!("backend does not support {capability}"))
    }
}

#[derive(Debug, Clone)]
pub struct BackendPlan {
    pub session_id: Id,
}

#[async_trait]
pub trait ExecutionBackend: Send + Sync {
    fn id(&self) -> &str;

    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability {
            name: self.id().to_owned(),
            version: 1,
            enabled: true,
        }]
    }

    async fn start_plan(&self, goal: &str, workspace: &Path) -> Result<BackendPlan, BackendError>;

    /// Start a planning session with a mode-specific prompt. Backends that do
    /// not distinguish plan/pair/team may keep the default implementation.
    async fn start_plan_with_prompt(
        &self,
        goal: &str,
        workspace: &Path,
        _prompt: &str,
    ) -> Result<BackendPlan, BackendError> {
        self.start_plan(goal, workspace).await
    }

    /// Start planning with an optional prompt and model selection. The default
    /// preserves backends that do not expose model selection.
    async fn start_plan_with_model(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: Option<&str>,
        _model: Option<Value>,
    ) -> Result<BackendPlan, BackendError> {
        match prompt {
            Some(prompt) => self.start_plan_with_prompt(goal, workspace, prompt).await,
            None => self.start_plan(goal, workspace).await,
        }
    }

    async fn list_sessions(
        &self,
        device_id: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<crate::SessionListResponse, BackendError>;

    async fn session_messages(
        &self,
        device_id: &str,
        session_id: &str,
        limit: u32,
        order: &str,
    ) -> Result<crate::SessionMessagesResponse, BackendError>;

    async fn create_session(
        &self,
        device_id: &str,
        request: &crate::CreateSessionRequest,
    ) -> Result<crate::CreateSessionResponse, BackendError>;

    async fn continue_session(
        &self,
        device_id: &str,
        request: &crate::ContinueSessionRequest,
    ) -> Result<crate::ContinueSessionResponse, BackendError>;

    /// Local managed chat only. Context is transport data and must not be
    /// persisted in a conversation or returned as user-authored text.
    async fn continue_with_guidance(
        &self,
        _device_id: &str,
        _request: &crate::ContinueSessionRequest,
        _guidance: String,
    ) -> Result<crate::ContinueSessionResponse, BackendError> {
        Err(BackendError::unsupported("managed chat guidance"))
    }

    async fn session_action(
        &self,
        device_id: &str,
        session_id: &str,
        action: &crate::SessionAction,
    ) -> Result<Value, BackendError>;

    async fn catalog(
        &self,
        device_id: &str,
        kind: &str,
        directory: Option<&str>,
    ) -> Result<Value, BackendError>;

    async fn server_info(&self, device_id: &str) -> Result<Value, BackendError>;

    async fn opencode_operation(
        &self,
        _device_id: &str,
        _operation: &crate::OpenCodeOperation,
    ) -> Result<Value, BackendError> {
        Err(BackendError::unsupported("OpenCode operation"))
    }

    async fn execute_task(
        &self,
        _run: &Run,
        _task: &Task,
        _worktree: &Worktree,
        _prompt: &str,
    ) -> Result<RunSession, BackendError> {
        Err(BackendError::unsupported("task execution"))
    }

    async fn cancel_session(
        &self,
        _device_id: &str,
        _session_id: &str,
    ) -> Result<(), BackendError> {
        Err(BackendError::unsupported("session cancellation"))
    }
}

#[async_trait]
pub trait UsageSource: Send + Sync {
    fn id(&self) -> &str;

    fn supports(&self, provider_id: &str) -> bool;

    async fn collect(&self, config: &Value) -> Result<Vec<UsageSnapshot>, String>;
}

#[async_trait]
pub trait GitBackend: Send + Sync {
    async fn snapshot(&self, workspace: &Path) -> Result<RepositorySnapshot, String>;

    async fn create_worktree(&self, spec: &WorktreeSpec) -> Result<Worktree, String>;

    async fn remove_worktree(&self, worktree: &Worktree) -> Result<(), String>;

    async fn diff(&self, worktree: &Worktree) -> Result<Diff, String>;

    async fn tree_hash(&self, path: &Path) -> Result<String, String>;

    /// Compare the entire checkout, including newly added files, without
    /// staging it. Both HEAD and the real index must still match base_head.
    /// Also verify removals from the opposite side of the reviewed diff,
    /// even when the deleted file now matches an ignore pattern.
    async fn matches_worktree(
        &self,
        _root: &Path,
        _base_head: &str,
        _expected_tree: &str,
        _other_tree: &str,
    ) -> Result<bool, String> {
        Err("this backend cannot verify the review checkout".into())
    }

    /// Reconstruct the approved change from immutable Git objects.
    async fn review_diff(
        &self,
        _root: &Path,
        _base_tree: &str,
        _reviewed_tree: &str,
    ) -> Result<Diff, String> {
        Err("this backend cannot verify the review patch".into())
    }

    async fn integrate(
        &self,
        workspace: &Path,
        base_tree: &str,
        worktrees: &[Worktree],
    ) -> Result<Diff, String>;

    async fn apply_patch(
        &self,
        workspace: &Path,
        expected_tree: &str,
        patch: &str,
    ) -> Result<String, String>;

    async fn revert_patch(
        &self,
        workspace: &Path,
        expected_tree: &str,
        patch: &str,
    ) -> Result<String, String>;
}

pub trait Clock: Send + Sync {
    fn now_millis(&self) -> Timestamp;
}

#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<String>, String>;

    async fn set(&self, key: &str, value: &str) -> Result<(), String>;

    async fn delete(&self, key: &str) -> Result<(), String>;
}

/// A test clock whose time only moves when told to.
#[derive(Debug, Default)]
pub struct ManualClock {
    now: std::sync::atomic::AtomicI64,
}

impl ManualClock {
    pub fn new(now: Timestamp) -> Self {
        Self {
            now: std::sync::atomic::AtomicI64::new(now),
        }
    }

    pub fn advance(&self, millis: i64) {
        self.now
            .fetch_add(millis, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_millis(&self) -> Timestamp {
        self.now.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_millis(&self) -> Timestamp {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .try_into()
            .unwrap_or(i64::MAX)
    }
}

#[derive(Debug, Clone)]
pub struct InMemorySecretStore {
    values: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
}

impl Default for InMemorySecretStore {
    fn default() -> Self {
        Self {
            values: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        }
    }
}

#[async_trait]
impl SecretStore for InMemorySecretStore {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self
            .values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_owned())?
            .get(key)
            .cloned())
    }

    async fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_owned())?
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    async fn delete(&self, key: &str) -> Result<(), String> {
        self.values
            .lock()
            .map_err(|_| "secret store lock poisoned".to_owned())?
            .remove(key);
        Ok(())
    }
}

/// Private file-backed secret store used when an OS keyring is unavailable.
/// The file is mode 0600 and writes are atomic; it is never exported by
/// diagnostics or the public device API.
#[derive(Debug, Clone)]
pub struct FileSecretStore {
    path: PathBuf,
}

impl FileSecretStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn read_values(&self) -> Result<std::collections::HashMap<String, String>, String> {
        let contents = match std::fs::read_to_string(&self.path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(std::collections::HashMap::new());
            }
            Err(_) => return Err("secret store unavailable".into()),
        };
        Self::decode_values(&contents)
    }

    pub(crate) fn decode_values(
        contents: &str,
    ) -> Result<std::collections::HashMap<String, String>, String> {
        serde_json::from_str(contents).map_err(|error| format!("invalid secret store: {error}"))
    }

    pub(crate) fn write_values(
        &self,
        values: &std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if !parent
                    .symlink_metadata()
                    .map_err(|e| e.to_string())?
                    .is_dir()
                {
                    return Err("invalid secret store directory".into());
                }
                std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                    .map_err(|e| e.to_string())?;
            }
        }
        let contents = serde_json::to_vec(values).map_err(|error| error.to_string())?;
        crate::replace_private_file(&self.path, &contents).map_err(|e| e.to_string())
    }
}

#[async_trait]
impl SecretStore for FileSecretStore {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.read_values()?.get(key).cloned())
    }

    async fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let mut values = self.read_values()?;
        values.insert(key.to_owned(), value.to_owned());
        self.write_values(&values)
    }

    async fn delete(&self, key: &str) -> Result<(), String> {
        let mut values = self.read_values()?;
        if values.remove(key).is_some() {
            self.write_values(&values)?;
        }
        Ok(())
    }
}

pub fn unsupported_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_secret_store_round_trips() {
        let store = InMemorySecretStore::default();
        assert_eq!(store.get("missing").await.expect("get"), None);
        store.set("token", "secret").await.expect("set");
        assert_eq!(
            store.get("token").await.expect("get").as_deref(),
            Some("secret")
        );
        store.delete("token").await.expect("delete");
        assert_eq!(store.get("token").await.expect("get"), None);
    }

    #[tokio::test]
    async fn file_secret_store_is_private_and_round_trips() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("secrets.json");
        let store = FileSecretStore::new(path.clone());
        store.set("device:one", "secret").await.expect("set");
        assert_eq!(
            store.get("device:one").await.expect("get").as_deref(),
            Some("secret")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        store.delete("device:one").await.expect("delete");
        assert_eq!(store.get("device:one").await.expect("get"), None);
    }

    #[tokio::test]
    async fn damaged_secret_file_is_never_treated_as_an_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keys");
        let store = FileSecretStore::new(path.clone());
        for bytes in [&[0xff][..], b"{"] {
            std::fs::write(&path, bytes).unwrap();
            assert!(store.set("key", "value").await.is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn manual_clock_advances() {
        let clock = ManualClock::new(10);
        clock.advance(5);
        assert_eq!(clock.now_millis(), 15);
    }
}
