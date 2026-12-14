//! Native agent runtime behind the `ExecutionBackend` boundary.
//!
//! The runtime supports OpenAI-compatible chat-completions endpoints and the
//! Anthropic messages API. Plan sessions are read-only by construction;
//! mutating tools are scoped to the task worktree. Shell execution is disabled
//! unless the operator explicitly opts in.

mod chat;
pub use chat::GUIDANCE as CHAT_GUIDANCE;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{RwLock, watch};
use yylva_core::*;

const MAX_TOOL_OUTPUT: usize = 64 * 1024;
const MAX_TURNS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    OpenAi,
    Anthropic,
}

#[derive(Clone)]
pub struct ProviderConfig {
    pub provider: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    pub allow_shell: bool,
}

impl ProviderConfig {
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let base_url = get("YYLVA_NATIVE_BASE_URL")
            .ok_or_else(|| "YYLVA_NATIVE_BASE_URL is required for the native backend".to_owned())?;
        let configured_provider = get("YYLVA_NATIVE_PROVIDER")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let provider = match configured_provider.as_str() {
            "anthropic" => ProviderKind::Anthropic,
            "openai" | "openai-compatible" => ProviderKind::OpenAi,
            "" if base_url.contains("anthropic") => ProviderKind::Anthropic,
            "" => ProviderKind::OpenAi,
            other => return Err(format!("unknown native provider: {other}")),
        };
        let model = get("YYLVA_NATIVE_MODEL")
            .ok_or_else(|| "YYLVA_NATIVE_MODEL is required for the native backend".to_owned())?;
        let api_key = get("YYLVA_NATIVE_API_KEY").filter(|key| !key.is_empty());
        let allow_shell = get("YYLVA_NATIVE_ALLOW_SHELL").as_deref() == Some("1");
        Ok(Self {
            provider,
            base_url,
            api_key,
            model,
            allow_shell,
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        let url = reqwest::Url::parse(&self.base_url).map_err(|error| error.to_string())?;
        let loopback = url
            .host_str()
            .is_some_and(|host| matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]"));
        if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
            return Err("remote native providers require HTTPS".to_owned());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("native provider URL must not contain credentials".to_owned());
        }
        if url.query().is_some()
            || url.fragment().is_some()
            || self
                .base_url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        {
            return Err("invalid native provider base URL".into());
        }
        if self.model.trim().is_empty() {
            return Err("native provider model is required".to_owned());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NativeMessage {
    id: String,
    role: String,
    text: String,
    parts: Value,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NativeSession {
    id: String,
    title: String,
    workspace: String,
    model: String,
    status: String,
    read_only: bool,
    purpose: SessionPurpose,
    task_id: String,
    attempt: u32,
    generation: u64,
    // Immutable snapshots share the history. Serde keeps the existing JSON
    // arrays, and a concurrent append detaches only the affected vector.
    provider_messages: Arc<Vec<Value>>,
    messages: Arc<Vec<NativeMessage>>,
    error: String,
    created_at: i64,
    updated_at: i64,
    #[serde(default)]
    request_id: String,
    #[serde(default)]
    allowed_files: Vec<String>,
    #[serde(skip)]
    cancel: Option<watch::Sender<bool>>,
    // In-memory ordering only. Restart loads a single snapshot per session.
    #[serde(skip)]
    save_order: u64,
    #[serde(skip)]
    latest_save: Arc<std::sync::Mutex<u64>>,
}

impl NativeSession {
    // Called under the sessions write lock. Disk I/O follows after release.
    fn snapshot(&mut self) -> Self {
        self.save_order += 1;
        self.clone()
    }
}

struct Inner {
    config: ProviderConfig,
    chat: Option<String>,
    http: reqwest::Client,
    store_dir: PathBuf,
    sessions: RwLock<HashMap<String, NativeSession>>,
}

#[derive(Clone)]
pub struct NativeRuntime {
    inner: Arc<Inner>,
}

impl NativeRuntime {
    pub fn new(config: ProviderConfig, store_dir: PathBuf) -> Result<Self, String> {
        Self::open(config, store_dir, None)
    }

    fn open(
        config: ProviderConfig,
        store_dir: PathBuf,
        chat: Option<String>,
    ) -> Result<Self, String> {
        config.validate()?;
        std::fs::create_dir_all(&store_dir).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !store_dir
                .symlink_metadata()
                .map_err(|e| e.to_string())?
                .is_dir()
            {
                return Err("invalid session store directory".into());
            }
            std::fs::set_permissions(&store_dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| error.to_string())?;
        let mut sessions = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&store_dir) {
            for entry in entries.filter_map(|entry| entry.ok()) {
                let path = entry.path();
                if !entry.file_type().is_ok_and(|t| t.is_file())
                    || path.extension().and_then(|value| value.to_str()) != Some("json")
                {
                    continue;
                }
                if let Ok(contents) = std::fs::read_to_string(&path)
                    && let Ok(mut session) = serde_json::from_str::<NativeSession>(&contents)
                {
                    if !valid_resource_id(&session.id)
                        || path.file_stem() != Some(std::ffi::OsStr::new(&session.id))
                        || chat.is_some() != session.id.starts_with("ses-ychat-")
                    {
                        continue;
                    }
                    if session.status == "running" {
                        session.status = "failed".to_owned();
                        session.error = "native runtime restarted before completion".to_owned();
                    }
                    sessions.insert(session.id.clone(), session);
                }
            }
        }
        Ok(Self {
            inner: Arc::new(Inner {
                config,
                http,
                chat,
                store_dir,
                sessions: RwLock::new(sessions),
            }),
        })
    }

    fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
    }

    fn session_path(&self, session_id: &str) -> PathBuf {
        let mut safe = session_id
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                    character
                } else {
                    '-'
                }
            })
            .collect::<String>();
        safe.truncate(160);
        self.inner.store_dir.join(format!("{safe}.json"))
    }

    fn persist(&self, session: &NativeSession) -> Result<(), BackendError> {
        // A delayed tool or provider result must not overwrite cancellation.
        let mut latest = session
            .latest_save
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if session.save_order < *latest {
            return Ok(());
        }
        *latest = session.save_order;
        let path = self.session_path(&session.id);
        let contents = serde_json::to_vec_pretty(session)
            .map_err(|_| BackendError::failed("session encoding failed"))?;
        replace_private_file(&path, &contents)
            .map_err(|_| BackendError::failed("native session storage unavailable"))
    }

    // A provider or tool could already have acted. Stop the turn and surface
    // uncertainty instead of publishing a successful in-memory completion.
    async fn save_turn(&self, snapshot: &NativeSession) -> Result<(), BackendError> {
        if let Err(error) = self.persist(snapshot) {
            let mut sessions = self.inner.sessions.write().await;
            if let Some(session) = sessions.get_mut(&snapshot.id)
                && session.save_order == snapshot.save_order
            {
                session.status = "failed".into();
                session.error = error.message.clone();
                session.cancel = None;
            }
            return Err(error);
        }
        Ok(())
    }

    fn provider_id(&self) -> &str {
        if let Some(id) = self.chat_provider() {
            return id;
        }
        match self.inner.config.provider {
            ProviderKind::OpenAi => "openai-compatible",
            ProviderKind::Anthropic => "anthropic",
        }
    }

    fn model_name(&self, requested: Option<&Value>, fallback: &str) -> String {
        if self.chat_provider().is_some() {
            return self.inner.config.model.clone();
        }
        if let Some(id) = requested
            .filter(|v| v["providerID"].as_str() == Some(self.provider_id()))
            .and_then(|v| v["id"].as_str())
        {
            return id.to_owned();
        }
        let requested = requested
            .and_then(Value::as_str)
            .filter(|model| !model.is_empty())
            .unwrap_or(fallback);
        if requested.is_empty() {
            self.inner.config.model.clone()
        } else if let Some((provider, model)) = requested.split_once('/') {
            if provider == self.provider_id() {
                model.to_owned()
            } else {
                requested.to_owned()
            }
        } else {
            requested.to_owned()
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_native_session(
        &self,
        workspace: String,
        title: String,
        model: String,
        read_only: bool,
        purpose: SessionPurpose,
        task_id: String,
        attempt: u32,
        generation: u64,
        request_id: String,
        system: String,
        allowed_files: Vec<String>,
    ) -> Result<NativeSession, BackendError> {
        let now = Self::now();
        let mut sessions = self.inner.sessions.write().await;
        // A caller-supplied retry key may contain separators, Unicode or
        // hundreds of bytes. It is never a filename or session identifier.
        if !request_id.is_empty()
            && let Some(existing) = sessions.values().find(|s| s.request_id == request_id)
        {
            if existing.workspace != workspace
                || existing.read_only != read_only
                || existing.allowed_files != allowed_files
                || existing.purpose != purpose
            {
                return Err(BackendError::failed("native session request conflict"));
            }
            return Ok(existing.clone());
        }
        let prefix = if self.chat_provider().is_some() {
            "ses-ychat"
        } else {
            "ses-native"
        };
        let id = format!("{prefix}-{}", uuid::Uuid::new_v4().simple());
        let session = NativeSession {
            id: id.clone(),
            title,
            workspace,
            model,
            status: "idle".to_owned(),
            read_only,
            purpose,
            task_id,
            attempt,
            generation,
            provider_messages: Arc::new(vec![json!({"role": "system", "content": system})]),
            messages: Arc::default(),
            error: String::new(),
            created_at: now,
            updated_at: now,
            request_id,
            allowed_files,
            cancel: None,
            save_order: 0,
            latest_save: Arc::default(),
        };
        self.persist(&session)?;
        sessions.insert(id, session.clone());
        Ok(session)
    }

    async fn start_prompt_session(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: &str,
        purpose: SessionPurpose,
        model: Option<Value>,
    ) -> Result<BackendPlan, BackendError> {
        let model = self.model_name(model.as_ref(), "");
        let session = self
            .create_native_session(
                workspace.to_string_lossy().into_owned(),
                format!("yylva_ {purpose:?}"),
                model,
                true,
                purpose,
                String::new(),
                0,
                0,
                String::new(),
                plan_system_prompt(),
                Vec::new(),
            )
            .await?;
        self.enqueue_prompt(
            &session.id,
            prompt.to_owned(),
            format!("plan-{}", uuid::Uuid::new_v4().simple()),
            None,
        )
        .await?;
        let _ = goal;
        Ok(BackendPlan {
            session_id: session.id,
        })
    }

    async fn enqueue_prompt(
        &self,
        session_id: &str,
        text: String,
        request_id: String,
        model: Option<&Value>,
    ) -> Result<(), BackendError> {
        self.enqueue_files(session_id, text, request_id, model, &[], String::new())
            .await
    }

    async fn enqueue_files(
        &self,
        session_id: &str,
        text: String,
        request_id: String,
        model: Option<&Value>,
        files: &[Value],
        guidance: String,
    ) -> Result<(), BackendError> {
        if self.chat_provider().is_some() {
            // Validate before persisting the user message, and recheck in
            // chat_request in case approval changes after this call.
            self.preflight_chat(session_id).await?;
        }
        let content = chat::content(self.inner.config.provider, &text, files)?;
        let mut sessions = self.inner.sessions.write().await;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| BackendError::failed("session not found"))?;
        if session
            .messages
            .iter()
            .any(|message| message.id == request_id)
        {
            return Ok(());
        }
        if session.status == "running" {
            return Err(BackendError::failed("session is already running"));
        }
        if let Some(model) = model {
            session.model = self.model_name(Some(model), &session.model);
        }
        let now = Self::now();
        Arc::make_mut(&mut session.messages).push(NativeMessage {
            id: request_id.clone(),
            role: "user".to_owned(),
            text,
            parts: if files.is_empty() {
                json!({})
            } else {
                json!({"files":files})
            },
            created_at: now,
        });
        let history = Arc::make_mut(&mut session.provider_messages);
        if self.chat_provider().is_some() {
            chat::discard_incomplete(history);
        }
        history.push(json!({"role": "user", "content": content}));
        session.status = "running".to_owned();
        session.error.clear();
        session.updated_at = now;
        let (sender, cancel) = watch::channel(false);
        session.cancel = Some(sender);
        let snapshot = session.snapshot();
        drop(sessions);
        self.save_turn(&snapshot).await?;
        drop(snapshot);
        let runtime = self.clone();
        let session_id = session_id.to_owned();
        tokio::spawn(async move {
            runtime.run_agent(session_id, cancel, guidance).await;
        });
        Ok(())
    }

    async fn run_agent(
        &self,
        session_id: String,
        mut cancel: watch::Receiver<bool>,
        guidance: String,
    ) {
        let mut turns = 0;
        loop {
            turns += 1;
            if turns > MAX_TURNS {
                self.finish(
                    &session_id,
                    &cancel,
                    "failed",
                    "agent exceeded the maximum tool turns".to_owned(),
                )
                .await;
                return;
            }
            let Some(session) = self.inner.sessions.read().await.get(&session_id).cloned() else {
                return;
            };
            let turn = tokio::select! {
                biased;
                _ = cancel.changed() => return,
                result = self.complete_turn(&session, &guidance) => result,
            };
            let turn = match turn {
                Ok(turn) => turn,
                Err(error) => {
                    self.finish(&session_id, &cancel, "failed", error).await;
                    return;
                }
            };
            if self.chat_provider().is_some() && !turn.tool_calls.is_empty() {
                self.finish(
                    &session_id,
                    &cancel,
                    "failed",
                    "This chat connection cannot run local tools.".into(),
                )
                .await;
                return;
            }
            if turn.tool_calls.is_empty() {
                // Release the provider view before appending to the same history.
                drop(session);
                let mut sessions = self.inner.sessions.write().await;
                if let Some(session) = sessions.get_mut(&session_id)
                    && !*cancel.borrow()
                {
                    let now = Self::now();
                    let message = NativeMessage {
                        id: format!("msg-{}", uuid::Uuid::new_v4().simple()),
                        role: "assistant".to_owned(),
                        text: turn.text.clone(),
                        parts: turn.raw.clone(),
                        created_at: now,
                    };
                    Arc::make_mut(&mut session.messages).push(message);
                    Arc::make_mut(&mut session.provider_messages).push(json!({
                        "role": "assistant",
                        "content": turn.text,
                    }));
                    session.status = "done".to_owned();
                    session.updated_at = now;
                    let snapshot = session.snapshot();
                    drop(sessions);
                    let _ = self.save_turn(&snapshot).await;
                }
                return;
            }

            // Tool I/O must not hold the global sessions write lock: interrupt
            // and status requests need to remain responsive during a command.
            let mut messages = vec![turn.assistant_message];
            for call in &turn.tool_calls {
                let result = tokio::select! {
                    biased;
                    _ = cancel.changed() => return,
                    result = self.execute_tool(&session, &call.name, &call.arguments) => result,
                };
                messages.push(match self.inner.config.provider {
                    ProviderKind::OpenAi => json!({
                        "role": "tool",
                        "tool_call_id": call.id,
                        "content": result,
                    }),
                    ProviderKind::Anthropic => json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": call.id,
                            "content": result,
                        }],
                    }),
                });
            }
            drop(session);
            let mut sessions = self.inner.sessions.write().await;
            let Some(session) = sessions.get_mut(&session_id) else {
                return;
            };
            if *cancel.borrow() {
                return;
            }
            Arc::make_mut(&mut session.provider_messages).extend(messages);
            session.updated_at = Self::now();
            let snapshot = session.snapshot();
            drop(sessions);
            if self.save_turn(&snapshot).await.is_err() {
                return;
            }
        }
    }

    async fn finish(
        &self,
        session_id: &str,
        cancel: &watch::Receiver<bool>,
        status: &str,
        error: String,
    ) {
        let mut sessions = self.inner.sessions.write().await;
        if let Some(session) = sessions.get_mut(session_id)
            && !*cancel.borrow()
        {
            session.status = status.to_owned();
            session.error = error;
            session.updated_at = Self::now();
            let snapshot = session.snapshot();
            drop(sessions);
            let _ = self.save_turn(&snapshot).await;
        }
    }

    async fn complete_turn(
        &self,
        session: &NativeSession,
        guidance: &str,
    ) -> Result<ProviderTurn, String> {
        let endpoint = match self.inner.config.provider {
            ProviderKind::OpenAi => format!(
                "{}/chat/completions",
                self.inner.config.base_url.trim_end_matches('/')
            ),
            ProviderKind::Anthropic => {
                format!(
                    "{}/messages",
                    self.inner.config.base_url.trim_end_matches('/')
                )
            }
        };
        let request = self.inner.http.post(endpoint);
        let builder = if self.chat_provider().is_some() {
            self.chat_request(request, session).await?
        } else {
            self.authorize(
                request.json(&provider_request(&self.inner.config, session, guidance)),
                self.inner.config.api_key.as_deref(),
            )
        };
        let response = builder
            .send()
            .await
            .map_err(|_| "provider request failed".to_owned())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("provider returned HTTP {status}"));
        }
        let value = provider_json(response).await?;
        parse_provider_turn(self.inner.config.provider, &value)
    }

    async fn execute_tool(&self, session: &NativeSession, name: &str, arguments: &Value) -> String {
        let result = match name {
            "read_file" => self.read_file(session, arguments),
            "write_file" => {
                if session.read_only {
                    Err("write_file is disabled in read-only mode".to_owned())
                } else {
                    self.write_file(session, arguments)
                }
            }
            "run_command" => {
                if session.read_only {
                    Err("run_command is disabled in read-only mode".to_owned())
                } else if !self.inner.config.allow_shell {
                    Err(
                        "shell execution is disabled; set YYLVA_NATIVE_ALLOW_SHELL=1 to opt in"
                            .to_owned(),
                    )
                } else {
                    self.run_command(session, arguments).await
                }
            }
            _ => Err(format!("unknown tool: {name}")),
        };
        match result {
            Ok(value) => serde_json::to_string(&json!({"ok": true, "result": value}))
                .unwrap_or_else(|_| "{\"ok\":true}".to_owned()),
            Err(error) => serde_json::to_string(&json!({"ok": false, "error": error}))
                .unwrap_or_else(|_| "{\"ok\":false}".to_owned()),
        }
    }

    fn check_name(relative: &Path) -> Result<(), String> {
        let name = relative
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name == ".env"
            || name.ends_with(".secrets.json")
            || matches!(
                name.as_str(),
                "secret.json" | "secrets.json" | "daemon.json"
            )
            || (name.starts_with(".env.") && name != ".env.example")
            || matches!(
                name.as_str(),
                "credentials" | "credentials.json" | "auth.json" | "id_rsa" | "id_ed25519"
            )
        {
            return Err("sensitive files are not exposed to the native runtime".to_owned());
        }
        Ok(())
    }

    fn safe_path(
        &self,
        session: &NativeSession,
        requested: &str,
    ) -> Result<(PathBuf, PathBuf), String> {
        if requested.is_empty() || requested.starts_with('/') || requested.starts_with('\\') {
            return Err("path must be relative to the workspace".to_owned());
        }
        let relative = Path::new(requested);
        if relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            return Err("path escapes the workspace".to_owned());
        }
        Self::check_name(relative)?;
        let workspace = Path::new(&session.workspace)
            .canonicalize()
            .map_err(|error| format!("workspace unavailable: {error}"))?;
        let candidate = workspace.join(relative);
        let resolved = if candidate.symlink_metadata().is_ok() {
            candidate
                .canonicalize()
                .map_err(|error| error.to_string())?
        } else {
            let parent = candidate
                .parent()
                .ok_or_else(|| "invalid path".to_owned())?
                .canonicalize()
                .map_err(|error| format!("parent directory unavailable: {error}"))?;
            parent.join(
                candidate
                    .file_name()
                    .ok_or_else(|| "invalid path".to_owned())?,
            )
        };
        let relative = resolved
            .strip_prefix(&workspace)
            .map_err(|_| "path escapes the workspace".to_owned())?;
        Self::check_name(relative)?;
        Ok((workspace, relative.to_owned()))
    }

    // Re-open canonical components relative to pinned directories. A concurrent
    // checkout must not turn a validated path into a symlink traversal.
    fn open_file(workspace: &Path, relative: &Path, write: bool) -> std::io::Result<std::fs::File> {
        use rustix::fs::{Mode, OFlags, open, openat};
        use std::os::unix::fs::MetadataExt;

        let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let dirs = flags | OFlags::DIRECTORY | OFlags::RDONLY;
        let mut parent = open(workspace, dirs, Mode::empty())?;
        let mut parts = relative.iter();
        let leaf = parts
            .next_back()
            .ok_or_else(|| std::io::Error::other("missing file name"))?;
        for component in parts {
            parent = openat(&parent, component, dirs, Mode::empty())?;
        }
        let access = if write {
            OFlags::WRONLY | OFlags::CREATE
        } else {
            OFlags::RDONLY
        };
        let file = std::fs::File::from(openat(
            &parent,
            leaf,
            flags | OFlags::NONBLOCK | access,
            Mode::from_raw_mode(0o666),
        )?);
        let metadata = file.metadata()?;
        // Never truncate before ruling out a hard link to an unowned file.
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(std::io::Error::other("expected an unaliased regular file"));
        }
        Ok(file)
    }

    fn read_file(&self, session: &NativeSession, arguments: &Value) -> Result<Value, String> {
        let path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| "path is required".to_owned())?;
        let (workspace, path) = self.safe_path(session, path)?;
        let file = Self::open_file(&workspace, &path, false).map_err(|error| error.to_string())?;
        const LIMIT: u64 = 256 * 1024;
        let mut contents = String::new();
        file.take(LIMIT + 1)
            .read_to_string(&mut contents)
            .map_err(|error| error.to_string())?;
        if contents.len() > LIMIT as usize {
            return Err("file is too large to read".to_owned());
        }
        Ok(json!({"path": path, "content": contents}))
    }

    fn write_file(&self, session: &NativeSession, arguments: &Value) -> Result<Value, String> {
        if session.read_only {
            return Err("write_file is disabled in read-only mode".to_owned());
        }
        let path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| "path is required".to_owned())?;
        let contents = arguments
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| "content is required".to_owned())?;
        if contents.len() > 1024 * 1024 {
            return Err("file content is too large".to_owned());
        }
        let (workspace, resolved) = self.safe_path(session, path)?;
        let owned = |relative: &Path| {
            session
                .allowed_files
                .iter()
                // Old session snapshots can predate graph scope validation.
                .any(|allowed| !allowed.trim().is_empty() && relative.starts_with(allowed))
        };
        if !session.allowed_files.is_empty() && (!owned(Path::new(path)) || !owned(&resolved)) {
            return Err(format!(
                "path is outside the task's owned files: {}",
                session.allowed_files.join(", ")
            ));
        }
        let mut file =
            Self::open_file(&workspace, &resolved, true).map_err(|error| error.to_string())?;
        file.set_len(0)
            .and_then(|_| file.write_all(contents.as_bytes()))
            .map_err(|error| error.to_string())?;
        Ok(json!({"path": resolved, "bytes": contents.len()}))
    }

    async fn run_command(
        &self,
        session: &NativeSession,
        arguments: &Value,
    ) -> Result<Value, String> {
        let command = arguments
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| "command is required".to_owned())?;
        shell::execute(&session.workspace, command, Duration::from_secs(30)).await
    }
}

mod shell;

const MAX_PROVIDER_RESPONSE: usize = 8 * 1024 * 1024;

// Limit the decoded stream. Chunked responses may have no Content-Length.
// Neither a transport error containing the URL nor a response body is safe
// to put into session history.
async fn provider_json(response: reqwest::Response) -> Result<Value, String> {
    use http_body_util::{BodyExt, Limited};
    let body = Limited::new(reqwest::Body::from(response), MAX_PROVIDER_RESPONSE)
        .collect()
        .await
        .map_err(|_| "invalid or oversized provider response")?
        .to_bytes();
    serde_json::from_slice(&body).map_err(|_| "invalid provider response".into())
}

// Serialize directly into the HTTP body's byte buffer. Building a JSON
// value tree first used to copy the entire provider history on every turn.
#[derive(Serialize)]
#[serde(untagged)]
enum ProviderRequest<'a> {
    OpenAi {
        messages: RequestMessages<'a>,
        model: &'a str,
        tool_choice: &'static str,
        tools: Value,
    },
    Anthropic {
        max_tokens: u32,
        messages: Vec<&'a Value>,
        model: &'a str,
        system: String,
        tools: Value,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum RequestMessages<'a> {
    Ordinary(&'a [Value]),
    Guided(Vec<std::borrow::Cow<'a, Value>>),
}

fn provider_request<'a>(
    config: &ProviderConfig,
    session: &'a NativeSession,
    guidance: &str,
) -> ProviderRequest<'a> {
    let instructions = || {
        let mut text = plan_system_prompt_if(session.read_only);
        if !guidance.is_empty() {
            text.push('\n');
            text.push_str(guidance);
        }
        text
    };
    match config.provider {
        ProviderKind::OpenAi => ProviderRequest::OpenAi {
            messages: if guidance.is_empty() {
                RequestMessages::Ordinary(&session.provider_messages)
            } else {
                use std::borrow::Cow;
                let mut messages = vec![Cow::Owned(
                    json!({"role":"system","content":instructions()}),
                )];
                messages.extend(
                    session
                        .provider_messages
                        .iter()
                        .filter(|v| v["role"] != "system")
                        .map(Cow::Borrowed),
                );
                RequestMessages::Guided(messages)
            },
            model: &session.model,
            tool_choice: "auto",
            tools: tool_definitions(session.read_only, config.allow_shell),
        },
        ProviderKind::Anthropic => ProviderRequest::Anthropic {
            max_tokens: 4096,
            messages: session
                .provider_messages
                .iter()
                .filter(|message| message.get("role").and_then(Value::as_str) != Some("system"))
                .collect(),
            model: &session.model,
            system: instructions(),
            tools: anthropic_tool_definitions(session.read_only, config.allow_shell),
        },
    }
}

fn plan_system_prompt() -> String {
    "You are a yylva_ planning agent. Inspect the workspace read-only. \
     You cannot modify files or run commands. Ask focused questions where scope, \
     constraints, responsibilities or success checks are unclear. Reuse earlier \
     answers and respect a request to skip. When planning, give actionable steps. \
     For structured output, put unresolved questions in its notes field."
        .to_owned()
}

fn plan_system_prompt_if(read_only: bool) -> String {
    if read_only {
        plan_system_prompt()
    } else {
        "You are a yylva_ execution agent. Work only inside the task worktree. \
         Use the provided tools, keep changes minimal, and run relevant checks. \
         Never read or write credentials or files outside the workspace."
            .to_owned()
    }
}

fn tool_definitions(read_only: bool, allow_shell: bool) -> Value {
    let mut tools = vec![json!({
        "type": "function",
        "function": {
            "name": "read_file",
            "description": "Read a UTF-8 file inside the workspace",
            "parameters": {
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"]
            }
        }
    })];
    if !read_only {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Write a UTF-8 file inside the task worktree",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "content": {"type": "string"}
                    },
                    "required": ["path", "content"]
                }
            }
        }));
        if allow_shell {
            tools.push(json!({
                "type": "function",
                "function": {
                    "name": "run_command",
                    "description": "Run a shell command in the task worktree",
                    "parameters": {
                        "type": "object",
                        "properties": {"command": {"type": "string"}},
                        "required": ["command"]
                    }
                }
            }));
        }
    }
    Value::Array(tools)
}

fn anthropic_tool_definitions(read_only: bool, allow_shell: bool) -> Value {
    let Value::Array(tools) = tool_definitions(read_only, allow_shell) else {
        return json!([]);
    };
    Value::Array(
        tools
            .into_iter()
            .filter_map(|tool| {
                let function = tool.get("function")?;
                Some(json!({
                    "name": function.get("name")?,
                    "description": function.get("description")?,
                    "input_schema": function.get("parameters")?,
                }))
            })
            .collect(),
    )
}

#[derive(Debug)]
struct ToolCall {
    id: String,
    name: String,
    arguments: Value,
}

#[derive(Debug)]
struct ProviderTurn {
    text: String,
    tool_calls: Vec<ToolCall>,
    assistant_message: Value,
    raw: Value,
}

fn parse_provider_turn(provider: ProviderKind, value: &Value) -> Result<ProviderTurn, String> {
    match provider {
        ProviderKind::OpenAi => {
            let message = value
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|choices| choices.first())
                .and_then(|choice| choice.get("message"))
                .ok_or_else(|| "provider response has no message".to_owned())?;
            let text = message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let tool_calls = message
                .get("tool_calls")
                .and_then(Value::as_array)
                .map(|calls| {
                    calls
                        .iter()
                        .filter_map(|call| {
                            let function = call.get("function")?;
                            let arguments = function
                                .get("arguments")
                                .and_then(Value::as_str)
                                .and_then(|arguments| serde_json::from_str::<Value>(arguments).ok())
                                .unwrap_or_else(|| json!({}));
                            Some(ToolCall {
                                id: call
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                name: function
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                arguments,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            Ok(ProviderTurn {
                text,
                tool_calls,
                assistant_message: message.clone(),
                raw: value.clone(),
            })
        }
        ProviderKind::Anthropic => {
            let content = value
                .get("content")
                .and_then(Value::as_array)
                .ok_or_else(|| "provider response has no content".to_owned())?;
            let mut text = String::new();
            let mut calls = Vec::new();
            for block in content {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(part) = block.get("text").and_then(Value::as_str) {
                            text.push_str(part);
                        }
                    }
                    Some("tool_use") => calls.push(ToolCall {
                        id: block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        name: block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        arguments: block.get("input").cloned().unwrap_or_else(|| json!({})),
                    }),
                    _ => {}
                }
            }
            Ok(ProviderTurn {
                text,
                tool_calls: calls,
                assistant_message: json!({"role": "assistant", "content": content}),
                raw: value.clone(),
            })
        }
    }
}

fn require_local(device: &str) -> Result<(), BackendError> {
    if device == "local" {
        Ok(())
    } else {
        Err(BackendError::unsupported("remote native runtime"))
    }
}

#[async_trait]
impl ExecutionBackend for NativeRuntime {
    fn id(&self) -> &str {
        "native"
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability {
                name: "native-runtime".to_owned(),
                version: 1,
                enabled: true,
            },
            Capability {
                name: self.provider_id().to_owned(),
                version: 1,
                enabled: true,
            },
        ]
    }

    async fn start_plan(&self, goal: &str, workspace: &Path) -> Result<BackendPlan, BackendError> {
        self.start_prompt_session(
            goal,
            workspace,
            &plan_prompt_for(goal),
            SessionPurpose::Plan,
            None,
        )
        .await
    }

    async fn start_plan_with_prompt(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: &str,
    ) -> Result<BackendPlan, BackendError> {
        self.start_prompt_session(goal, workspace, prompt, SessionPurpose::Plan, None)
            .await
    }

    async fn start_plan_with_model(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: Option<&str>,
        model: Option<Value>,
    ) -> Result<BackendPlan, BackendError> {
        let prompt = prompt
            .map(str::to_owned)
            .unwrap_or_else(|| plan_prompt_for(goal));
        self.start_prompt_session(goal, workspace, &prompt, SessionPurpose::Plan, model)
            .await
    }

    async fn list_sessions(
        &self,
        device_id: &str,
        limit: u32,
        _cursor: Option<&str>,
    ) -> Result<SessionListResponse, BackendError> {
        require_local(device_id)?;
        let mut sessions = self
            .inner
            .sessions
            .read()
            .await
            .values()
            .map(|session| SessionSummary {
                id: session.id.clone(),
                title: session.title.clone(),
                workspace: Some(session.workspace.clone()),
                agent: Some(if session.read_only { "plan" } else { "build" }.to_owned()),
                model: Some(if let Some(p) = self.chat_provider() {
                    format!("{p}/{}", session.model)
                } else {
                    session.model.clone()
                }),
                parent_id: None,
                device_id: "local".to_owned(),
                created_at: session.created_at,
                updated_at: session.updated_at,
                status: session.status.clone(),
            })
            .collect::<Vec<_>>();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
        sessions.truncate(limit.clamp(1, 500) as usize);
        Ok(SessionListResponse {
            sessions,
            cursor: None,
            revision: 0,
        })
    }

    async fn session_messages(
        &self,
        device_id: &str,
        session_id: &str,
        limit: u32,
        order: &str,
    ) -> Result<SessionMessagesResponse, BackendError> {
        require_local(device_id)?;
        let sessions = self.inner.sessions.read().await;
        let session = sessions
            .get(session_id)
            .ok_or_else(|| BackendError::failed("session not found"))?;
        let messages = session.messages.iter().map(|message| SessionMessage {
            id: message.id.clone(),
            session_id: session.id.clone(),
            role: message.role.clone(),
            text: message.text.clone(),
            parts: message.parts.clone(),
            created_at: message.created_at,
        });
        // Keep projection lazy. Only the requested page copies text and
        // provider parts while holding the sessions read lock.
        let count = limit.clamp(1, 500) as usize;
        let messages = if order == "desc" {
            messages.rev().take(count).collect()
        } else {
            messages.take(count).collect()
        };
        Ok(SessionMessagesResponse {
            messages,
            cursor: None,
            revision: 0,
        })
    }

    async fn create_session(
        &self,
        device_id: &str,
        request: &CreateSessionRequest,
    ) -> Result<CreateSessionResponse, BackendError> {
        require_local(device_id)?;
        let model = self.model_name(request.model.as_ref(), "");
        let read_only = self.chat_provider().is_some() || request.agent.as_deref() == Some("plan");
        let purpose = if read_only {
            SessionPurpose::Plan
        } else {
            SessionPurpose::Execute
        };
        let session = self
            .create_native_session(
                request.workspace.clone(),
                if request.title.is_empty() {
                    "Native session".to_owned()
                } else {
                    request.title.clone()
                },
                model,
                read_only,
                purpose,
                String::new(),
                0,
                0,
                request.request_id.clone(),
                plan_system_prompt_if(read_only),
                Vec::new(),
            )
            .await?;
        Ok(CreateSessionResponse {
            session_id: session.id,
            status: "created".to_owned(),
        })
    }

    async fn continue_session(
        &self,
        device_id: &str,
        request: &ContinueSessionRequest,
    ) -> Result<ContinueSessionResponse, BackendError> {
        self.continue_with_guidance(device_id, request, String::new())
            .await
    }

    async fn continue_with_guidance(
        &self,
        device_id: &str,
        request: &ContinueSessionRequest,
        guidance: String,
    ) -> Result<ContinueSessionResponse, BackendError> {
        require_local(device_id)?;
        if request.text.trim().is_empty() && request.files.is_empty() {
            return Err(BackendError::failed(
                "a prompt or attachment is required".to_owned(),
            ));
        }
        let message_id = if request.request_id.is_empty() {
            format!("msg-{}", uuid::Uuid::new_v4().simple())
        } else {
            request.request_id.clone()
        };
        self.enqueue_files(
            &request.session_id,
            request.text.clone(),
            message_id.clone(),
            request.model.as_ref(),
            &request.files,
            guidance,
        )
        .await?;
        Ok(ContinueSessionResponse {
            session_id: request.session_id.clone(),
            message_id,
            status: "queued".to_owned(),
        })
    }

    async fn session_action(
        &self,
        device_id: &str,
        session_id: &str,
        action: &yylva_core::SessionAction,
    ) -> Result<Value, BackendError> {
        require_local(device_id)?;
        match action {
            yylva_core::SessionAction::Get {} => {
                let sessions = self.inner.sessions.read().await;
                let session = sessions
                    .get(session_id)
                    .ok_or_else(|| BackendError::failed("session not found"))?;
                let outcome = match session.status.as_str() {
                    "done" => Some(json!({"status": "success"})),
                    "failed" | "cancelled" => Some(json!({
                        "status": session.status,
                        "error": session.error,
                    })),
                    _ => None,
                };
                Ok(json!({"data": {
                    "id": session.id,
                    "location": { "directory": session.workspace },
                    "model": {"providerID": self.provider_id(), "id": session.model},
                    "title": session.title,
                    "status": session.status,
                    "error": session.error,
                    "outcome": outcome,
                    "updatedAt": session.updated_at,
                }}))
            }
            yylva_core::SessionAction::Interrupt {} => self
                .cancel_session("local", session_id)
                .await
                .map(|_| json!({"ok": true})),
            _ => Err(BackendError::unsupported("session action")),
        }
    }

    async fn catalog(
        &self,
        device_id: &str,
        kind: &str,
        _directory: Option<&str>,
    ) -> Result<Value, BackendError> {
        require_local(device_id)?;
        Ok(match kind {
            "models" => json!({"data": [{
                "id": self.inner.config.model,
                "providerID": self.provider_id(),
            }]}),
            "providers" => json!({"data": [{
                "id": self.provider_id(),
                "name": self.provider_id(),
            }]}),
            "agents" => json!({"data": [{"id": "plan"}, {"id": "build"}]}),
            _ => json!({"data": []}),
        })
    }

    async fn server_info(&self, device_id: &str) -> Result<Value, BackendError> {
        require_local(device_id)?;
        Ok(json!({
            "status": "ok",
            "provider": self.provider_id(),
            "model": self.inner.config.model,
        }))
    }

    async fn execute_task(
        &self,
        run: &Run,
        task: &Task,
        worktree: &Worktree,
        prompt: &str,
    ) -> Result<RunSession, BackendError> {
        let role_model = match task.role.as_str() {
            "orchestrator" => &run.roles.orchestrator,
            "verifier" => &run.roles.verifier,
            "executor" | "" => &run.roles.executor,
            other => run
                .roles
                .workers
                .iter()
                .find(|worker| worker.as_str() == other)
                .unwrap_or(&run.roles.executor),
        };
        let requested_model = if role_model.is_empty() {
            None
        } else {
            Some(Value::String(role_model.clone()))
        };
        let model = self.model_name(requested_model.as_ref(), "");
        let read_only = matches!(task.role.as_str(), "verifier" | "orchestrator");
        let session = self
            .create_native_session(
                worktree.path.clone(),
                format!("{}: {}", run.mode, task.title),
                model,
                read_only,
                if task.role == "verifier" {
                    SessionPurpose::Verify
                } else {
                    SessionPurpose::Execute
                },
                task.id.clone(),
                task.attempts,
                run.generation,
                String::new(),
                plan_system_prompt_if(read_only),
                task.files.clone(),
            )
            .await?;
        self.enqueue_prompt(
            &session.id,
            prompt.to_owned(),
            format!("task-prompt-{}-{}-{}", run.id, task.id, task.attempts),
            None,
        )
        .await?;
        Ok(RunSession {
            session_id: session.id,
            purpose: if task.role == "verifier" {
                SessionPurpose::Verify
            } else {
                SessionPurpose::Execute
            },
            task_id: task.id.clone(),
            attempt: task.attempts,
            generation: run.generation,
            device_id: "local".to_owned(),
            model: session.model,
            created_at: session.created_at,
        })
    }

    async fn cancel_session(&self, device_id: &str, session_id: &str) -> Result<(), BackendError> {
        require_local(device_id)?;
        let mut sessions = self.inner.sessions.write().await;
        if let Some(session) = sessions.get_mut(session_id)
            && session.status == "running"
        {
            if let Some(sender) = session.cancel.take() {
                sender.send_replace(true);
            }
            session.status = "cancelled".to_owned();
            session.error = "interrupted".to_owned();
            session.updated_at = Self::now();
            let snapshot = session.snapshot();
            drop(sessions);
            self.save_turn(&snapshot).await?;
        }
        Ok(())
    }
}

fn plan_prompt_for(goal: &str) -> String {
    format!(
        "You are a senior planning agent. Produce an implementation plan only; \
         do not edit files or run mutating commands. Ask about missing goals, scope, \
         risks and acceptance criteria before making assumptions. Use prior answers.\nGoal: {goal}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::post};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn config(base_url: String) -> ProviderConfig {
        ProviderConfig {
            provider: ProviderKind::OpenAi,
            base_url,
            api_key: None,
            model: "test-model".to_owned(),
            allow_shell: false,
        }
    }

    pub(super) async fn runtime_with_response(
        response: Value,
    ) -> (NativeRuntime, tempfile::TempDir) {
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/v1/chat/completions",
            post({
                let calls = calls.clone();
                move || {
                    let calls = calls.clone();
                    let response = response.clone();
                    async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Json(response)
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let directory = tempfile::tempdir().expect("tempdir");
        let runtime = NativeRuntime::new(
            config(format!("http://{address}/v1")),
            directory.path().join("native"),
        )
        .expect("runtime");
        (runtime, directory)
    }

    pub(super) async fn wait_for_outcome(runtime: &NativeRuntime, session_id: &str) -> Value {
        for _ in 0..100 {
            let value = runtime
                .session_action("local", session_id, &yylva_core::SessionAction::Get {})
                .await
                .expect("get");
            if !value["data"]["outcome"].is_null() {
                return value;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("session did not complete");
    }

    #[tokio::test]
    async fn transcript_pages_preserve_direction_payload_and_limits() {
        let (runtime, directory) = runtime_with_response(Value::Null).await;
        let session = runtime
            .create_session(
                "local",
                &CreateSessionRequest {
                    workspace: directory.path().to_string_lossy().into_owned(),
                    title: "history".into(),
                    agent: Some("plan".into()),
                    model: None,
                    device_id: None,
                    permissions: Value::Null,
                    request_id: "fixture".into(),
                },
            )
            .await
            .expect("create session");
        let id = session.session_id;
        assert!(
            runtime
                .session_messages("local", &id, 1, "desc")
                .await
                .expect("empty history")
                .messages
                .is_empty()
        );
        let history = (0..1002)
            .map(|index| NativeMessage {
                id: format!("message-{index}"),
                text: format!("text-{index}"),
                role: "assistant".into(),
                parts: json!({"index":index}),
                created_at: index,
            })
            .collect();
        runtime
            .inner
            .sessions
            .write()
            .await
            .get_mut(&id)
            .expect("session")
            .messages = Arc::new(history);
        for (order, limit, len, first, last) in [
            ("desc", 0, 1, 1001, 1001),
            ("desc", u32::MAX, 500, 1001, 502),
            ("asc", 3, 3, 0, 2),
            ("asc", 501, 500, 0, 499),
        ] {
            let page = runtime
                .session_messages("local", &id, limit, order)
                .await
                .expect("read page");
            assert_eq!(page.messages.len(), len);
            assert_eq!(page.messages[0].id, format!("message-{first}"));
            let tail = page.messages.last().expect("nonempty page");
            assert_eq!(tail.session_id, id);
            assert_eq!(tail.role, "assistant");
            assert_eq!(tail.text, format!("text-{last}"));
            assert_eq!(tail.parts, json!({"index":last}));
            assert_eq!(tail.created_at, last);
        }
    }

    #[tokio::test]
    async fn plan_is_read_only_and_returns_assistant_text() {
        let response = json!({
            "choices": [{"message": {"role": "assistant", "content": "read-only plan"}}]
        });
        let (runtime, _directory) = runtime_with_response(response).await;
        let plan = runtime
            .start_plan("goal", Path::new("/tmp"))
            .await
            .expect("plan");
        let outcome = wait_for_outcome(&runtime, &plan.session_id).await;
        assert_eq!(outcome["data"]["status"], "done");
        let messages = runtime
            .session_messages("local", &plan.session_id, 10, "desc")
            .await
            .expect("messages");
        assert_eq!(messages.messages[0].text, "read-only plan");
        let session = runtime.inner.sessions.read().await;
        assert!(session.get(&plan.session_id).expect("session").read_only);
    }

    #[tokio::test]
    async fn plan_can_use_an_explicit_model() {
        let response = json!({
            "choices": [{"message": {"role": "assistant", "content": "read-only plan"}}]
        });
        let (runtime, _directory) = runtime_with_response(response).await;
        let plan = runtime
            .start_plan_with_model(
                "goal",
                Path::new("/tmp"),
                None,
                Some(json!("provider/selected-model")),
            )
            .await
            .expect("plan");
        let session = runtime.inner.sessions.read().await;
        assert_eq!(
            session.get(&plan.session_id).expect("session").model,
            "provider/selected-model"
        );
    }

    #[tokio::test]
    async fn execute_task_completes_with_provider_response() {
        let response = json!({
            "choices": [{"message": {"role": "assistant", "content": "implemented"}}]
        });
        let (runtime, _directory) = runtime_with_response(response).await;
        let run = Run {
            id: "run-1".to_owned(),
            goal: "goal".to_owned(),
            mode: "team".to_owned(),
            status: RunStatus::Running,
            phase: "execute".to_owned(),
            revision: 1,
            generation: 0,
            workspace: "/tmp".to_owned(),
            repository_root: "/tmp".to_owned(),
            base_head: String::new(),
            base_tree: String::new(),
            dirty_snapshot: String::new(),
            roles: RoleAssignment::default(),
            budget: 0,
            concurrency: 1,
            max_attempts: 1,
            plan: None,
            tasks: Vec::new(),
            sessions: Vec::new(),
            approved_revision: None,
            result: String::new(),
            error: String::new(),
            created_at: 0,
            updated_at: 0,
        };
        let task = Task {
            id: "task-1".to_owned(),
            title: "Task".to_owned(),
            description: String::new(),
            depends: Vec::new(),
            files: vec!["src".into()],
            acceptance: Vec::new(),
            role: "executor".to_owned(),
            status: TaskStatus::Running,
            attempts: 0,
            verify_attempts: 0,
            session_id: String::new(),
            worktree_id: String::new(),
            result: String::new(),
            verdict: String::new(),
            error: String::new(),
        };
        let worktree = Worktree {
            id: "wt".to_owned(),
            run_id: run.id.clone(),
            task_id: task.id.clone(),
            path: "/tmp".to_owned(),
            branch: String::new(),
            base_head: String::new(),
            base_tree: String::new(),
            status: "active".to_owned(),
            created_at: 0,
        };
        let session = runtime
            .execute_task(&run, &task, &worktree, "implement")
            .await
            .expect("execute");
        let outcome = wait_for_outcome(&runtime, &session.session_id).await;
        assert_eq!(outcome["data"]["status"], "done");
        let messages = runtime
            .session_messages("local", &session.session_id, 10, "desc")
            .await
            .expect("messages");
        assert_eq!(messages.messages[0].text, "implemented");
        assert_eq!(
            runtime.inner.sessions.read().await[&session.session_id].allowed_files,
            task.files
        );
    }

    #[tokio::test]
    async fn provider_failures_do_not_leak_response_bodies() {
        use axum::http::StatusCode;
        use axum::response::IntoResponse;
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                (StatusCode::INTERNAL_SERVER_ERROR, "provider-secret-body").into_response()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let directory = tempfile::tempdir().expect("tempdir");
        let runtime = NativeRuntime::new(
            config(format!("http://{address}/v1")),
            directory.path().join("native"),
        )
        .expect("runtime");
        let plan = runtime
            .start_plan("goal", Path::new("/tmp"))
            .await
            .expect("plan");
        let outcome = wait_for_outcome(&runtime, &plan.session_id).await;
        assert_eq!(outcome["data"]["status"], "failed");
        let rendered = outcome.to_string();
        assert!(!rendered.contains("provider-secret-body"));
        assert!(rendered.contains("500"));
    }

    #[test]
    fn paths_and_secrets_are_confined_to_workspace() {
        let directory = tempfile::tempdir().expect("tempdir");
        let runtime = NativeRuntime::new(
            config("http://127.0.0.1:9/v1".to_owned()),
            directory.path().join("native"),
        )
        .expect("runtime");
        let session = NativeSession {
            id: "ses".to_owned(),
            title: String::new(),
            workspace: directory.path().to_string_lossy().into_owned(),
            model: "model".to_owned(),
            status: "idle".to_owned(),
            read_only: true,
            purpose: SessionPurpose::Plan,
            task_id: String::new(),
            attempt: 0,
            generation: 0,
            provider_messages: Arc::default(),
            messages: Arc::default(),
            error: String::new(),
            created_at: 0,
            updated_at: 0,
            request_id: String::new(),
            allowed_files: Vec::new(),
            cancel: None,
            save_order: 0,
            latest_save: Arc::default(),
        };
        std::fs::write(directory.path().join("safe.txt"), "ok").expect("safe");
        assert!(runtime.safe_path(&session, "safe.txt").is_ok());
        assert!(runtime.safe_path(&session, "../escape").is_err());
        assert!(runtime.safe_path(&session, "/etc/passwd").is_err());
        assert!(runtime.safe_path(&session, ".env").is_err());
        assert!(
            runtime
                .write_file(&session, &json!({"path": "x", "content": "x"}))
                .is_err()
        );
    }
}

#[cfg(test)]
mod tool_tests;

#[cfg(test)]
mod provider_tests;
