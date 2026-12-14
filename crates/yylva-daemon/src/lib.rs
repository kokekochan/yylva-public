mod automation;
mod backend;
mod chat;
mod codex;
#[cfg(all(test, target_os = "linux"))]
mod crash_tests;
mod device_pin;
mod git;
mod github;
mod journal;
mod manager;
mod opencode;
#[cfg(all(test, target_os = "linux"))]
mod performance;
mod projects;
mod ratchet;
mod reviews;
mod runs;
mod sessions;
mod state;
mod store;
mod usage;
#[cfg(all(test, target_os = "linux"))]
mod wire_tests;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use backend::{BackendFailure, ExecutionBackend, OpenCodeBackend};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use subtle::ConstantTimeEq;
use yylva_core::{
    CreateSessionRequest, Device, DeviceListResponse, Draft, FileSecretStore, HealthResponse,
    PlanRequest, PlanResponse, RunSpec, RuntimeInfo, SecretStore, SessionListResponse,
    SessionMessagesResponse, SystemClock, UiStateUpdate, config_dir, database_file, runtime_dir,
    runtime_file,
};

#[derive(Clone)]
struct AppState {
    chats: Arc<chat::ChatRoutes>,
    ratchet: ratchet::Connection,
    token: Arc<String>,
    database: Arc<PathBuf>,
    health: Arc<state::HealthProbe>,
    backend: Arc<dyn ExecutionBackend>,
    run_engine: Arc<crate::runs::RunEngine>,
    review_engine: Arc<crate::reviews::ReviewEngine>,
    usage_service: Arc<crate::usage::UsageService>,
}

fn ensure_private_dir(path: &FsPath) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn set_private_file(path: &FsPath) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.exists() {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

struct InstanceLock(std::fs::File);

impl Drop for InstanceLock {
    fn drop(&mut self) {
        // A concurrent fork may keep this open file description alive until
        // exec. Release at the end of the critical section even in that gap.
        // Closing the last descriptor still releases it after a hard crash.
        let _ = self.0.unlock();
    }
}

fn acquire_instance_lock(directory: &FsPath, name: &str) -> Result<InstanceLock, String> {
    ensure_private_dir(directory)?;
    let path = directory.join(name);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|error| error.to_string())?;
    set_private_file(&path)?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => "another yylva daemon is already running".to_owned(),
        std::fs::TryLockError::Error(error) => error.to_string(),
    })?;
    Ok(InstanceLock(file))
}

fn write_runtime_info(info: &RuntimeInfo) -> Result<(), String> {
    let directory = runtime_dir();
    ensure_private_dir(&directory)?;
    let path = runtime_file();
    let json = serde_json::to_vec_pretty(info).map_err(|error| error.to_string())?;
    yylva_core::replace_private_file(&path, &json).map_err(|e| e.to_string())
}

fn remove_runtime_info() {
    let Ok(contents) = std::fs::read(runtime_file()) else {
        return;
    };
    let Ok(info) = serde_json::from_slice::<RuntimeInfo>(&contents) else {
        return;
    };
    if info.pid == std::process::id() {
        let _ = std::fs::remove_file(runtime_file());
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn authorized(headers: &HeaderMap, expected: &str) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
    else {
        return false;
    };
    value.0.eq_ignore_ascii_case("bearer")
        && bool::from(value.1.as_bytes().ct_eq(expected.as_bytes()))
}

fn error_response(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        Json(json!({ "error": "unauthorized" })),
    )
        .into_response()
}

fn backend_error(failure: BackendFailure) -> Response {
    let status = if failure.unavailable {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::BAD_GATEWAY
    };
    error_response(status, failure.message)
}

fn workspace_directory(workspace: &str) -> Result<PathBuf, String> {
    if workspace.trim().is_empty() {
        return Err("an explicit workspace is required".to_owned());
    }
    let workspace = PathBuf::from(workspace)
        .canonicalize()
        .map_err(|error| format!("invalid workspace: {error}"))?;
    if !workspace.is_dir() {
        return Err("workspace is not a directory".to_owned());
    }
    if workspace.to_str().is_none() {
        return Err("workspace path must be UTF-8".into());
    }
    Ok(workspace)
}

fn validate_workspace(workspace: &str) -> Result<PathBuf, String> {
    let workspace = workspace_directory(workspace)?;
    if yylva_core::is_home_workspace(&workspace) {
        return Err("home is for read-only plans. Choose a project directory for changes".into());
    }
    Ok(workspace)
}

async fn plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PlanRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let workspace = match workspace_directory(&request.workspace) {
        Ok(workspace) => workspace,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, error),
    };
    let spec = RunSpec {
        goal: request.goal.trim().to_owned(),
        mode: "plan".to_owned(),
        workspace: workspace.to_string_lossy().into_owned(),
        repository_root: String::new(),
        base_head: String::new(),
        base_tree: String::new(),
        dirty_snapshot: String::new(),
        roles: yylva_core::RoleAssignment::default(),
        budget: 0,
        concurrency: 1,
        max_attempts: 1,
    };
    let run = match state.run_engine.create(spec).await {
        Ok(run) => run,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, error),
    };
    match state.run_engine.start_plan(&run.id).await {
        Ok(run) => {
            let session_id = run
                .sessions
                .iter()
                .find(|session| session.purpose == yylva_core::SessionPurpose::Plan)
                .map(|session| session.session_id.clone())
                .unwrap_or_default();
            Json(PlanResponse {
                run_id: run.id,
                session_id,
                status: "planning".to_owned(),
            })
            .into_response()
        }
        Err(error) => error_response(StatusCode::BAD_GATEWAY, error),
    }
}

fn configured_backend() -> &'static str {
    if std::env::var("YYLVA_BACKEND").as_deref() == Ok("none") {
        "none"
    } else if std::env::var("YYLVA_BACKEND").as_deref() == Ok("codex") {
        "codex"
    } else if std::env::var("YYLVA_BACKEND").as_deref() == Ok("native") {
        "native"
    } else if yylva_opencode::OpenCodeClient::from_state_file().is_ok() {
        "opencode"
    } else {
        "none"
    }
}

fn active_backend(state: &AppState) -> &str {
    match state.backend.id() {
        "opencode" => configured_backend(),
        other => other,
    }
}

fn execution_backend(selected: &str) -> Result<Arc<dyn ExecutionBackend>, String> {
    if selected == "codex" {
        return Ok(Arc::new(codex::CodexBackend::from_env(
            yylva_core::state_dir(),
        )?));
    }
    if selected == "native" {
        let config = yylva_runtime::ProviderConfig::from_env()?;
        let runtime = yylva_runtime::NativeRuntime::new(
            config,
            yylva_core::state_dir().join("native-runtime"),
        )?;
        Ok(Arc::new(runtime))
    } else if matches!(selected, "" | "none" | "opencode") {
        Ok(Arc::new(OpenCodeBackend))
    } else {
        Err("Unknown YYLVA_BACKEND. Choose opencode, native, codex or none".into())
    }
}

async fn health(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let database = state.database.clone();
    let probe = state.health.clone();
    match tokio::task::spawn_blocking(move || probe.check(&database)).await {
        Ok(Ok(())) => Json(HealthResponse::ok("ok", active_backend(&state))).into_response(),
        Ok(Err(error)) => error_response(StatusCode::SERVICE_UNAVAILABLE, error),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    }
}

#[derive(Deserialize)]
struct SessionQuery {
    #[serde(default = "default_limit")]
    limit: u32,
    cursor: Option<String>,
    device: Option<String>,
}

fn default_limit() -> u32 {
    200
}

async fn list_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SessionQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let device = query.device.as_deref().unwrap_or("local");
    if let Err(denied) = sessions::device_guard(&state, device, false) {
        return denied;
    }
    let mut response = match state
        .chats(device, query.limit, query.cursor.as_deref())
        .await
    {
        Ok(response) => response,
        Err(failure) if failure.unavailable => {
            let Ok(connection) = Connection::open(&*state.database) else {
                return backend_error(failure);
            };
            let sessions = state::cached_sessions_for_device(&connection, device, query.limit)
                .unwrap_or_default();
            if sessions.is_empty() {
                return backend_error(failure);
            }
            return Json(SessionListResponse {
                sessions,
                cursor: None,
                revision: state::current_revision(&connection).unwrap_or(0),
            })
            .into_response();
        }
        Err(failure) => return backend_error(failure),
    };
    let Ok(mut connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    if response
        .sessions
        .iter()
        .any(|session| session.device_id != device)
    {
        return error_response(StatusCode::BAD_GATEWAY, "unexpected session device");
    }
    // The local Codex backend already saved the rows transactionally. A late
    // list response must not overwrite a newer completed session.
    if state.backend.id() != "codex"
        && let Err(error) = state::cache_sessions(&mut connection, &response.sessions)
    {
        tracing::warn!(%error, "could not cache sessions");
        return error_response(
            StatusCode::CONFLICT,
            "session ownership could not be verified",
        );
    }
    response.revision = state::current_revision(&connection).unwrap_or(0);
    Json(response).into_response()
}

#[derive(Deserialize)]
struct MessagesQuery {
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default = "default_order")]
    order: String,
    device: Option<String>,
}

fn default_order() -> String {
    "desc".to_owned()
}

async fn session_messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Query(query): Query<MessagesQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(mut db) = Connection::open(&*state.database) else {
        return journal::Failure::Unavailable.into_response();
    };
    let device = match sessions::owner(&db, &session_id, query.device.as_deref()) {
        Ok(device) => device,
        Err(response) => return response,
    };
    if let Err(denied) = sessions::device_guard(&state, &device, false) {
        return denied;
    }
    let backend = match state.conversation(&device, &session_id).await {
        Ok(b) => b,
        Err(e) => return backend_error(e),
    };
    let mut response = match backend
        .session_messages(&device, &session_id, query.limit, &query.order)
        .await
    {
        Ok(response) => response,
        Err(failure) if failure.unavailable => {
            let mut messages =
                state::cached_messages_for_device(&mut db, &session_id, &device, query.limit)
                    .unwrap_or_default();
            // The cache projects the most recent page in reading order.
            // Match the upstream default when falling back to it offline.
            if query.order != "asc" {
                messages.reverse();
            }
            if messages.is_empty() {
                return backend_error(failure);
            }
            return Json(SessionMessagesResponse {
                messages,
                cursor: None,
                revision: state::current_revision(&db).unwrap_or(0),
            })
            .into_response();
        }
        Err(failure) => return backend_error(failure),
    };
    if response
        .messages
        .iter()
        .any(|message| message.session_id != session_id)
    {
        return error_response(StatusCode::BAD_GATEWAY, "unexpected message session");
    }
    if state.backend.id() != "codex"
        && let Err(error) = state::cache_messages(&mut db, &session_id, &device, &response.messages)
    {
        tracing::warn!(%error, "could not cache messages");
        return error_response(
            StatusCode::CONFLICT,
            "message ownership could not be verified",
        );
    }
    response.revision = state::current_revision(&db).unwrap_or(0);
    Json(response).into_response()
}

fn prepare_session(request: &mut CreateSessionRequest) -> Result<bool, String> {
    let workspace = workspace_directory(&request.workspace)?;
    request.workspace = workspace.to_string_lossy().into_owned();
    let home = yylva_core::is_home_workspace(&workspace);
    if chat::direct(request.model.as_ref()) {
        if !matches!(request.agent.as_deref(), None | Some("" | "plan"))
            || !matches!(request.device_id.as_deref(), None | Some("local"))
        {
            return Err("Chat connections are local and cannot run project tools".into());
        }
        request.agent = Some("plan".into());
    }
    if home {
        if !matches!(request.agent.as_deref(), None | Some("" | "plan"))
            || !matches!(request.device_id.as_deref(), None | Some("local"))
        {
            return Err("only a local read-only Plan session may use home".into());
        }
        request.agent = Some("plan".into());
    }
    if request.agent.as_deref() == Some("plan") {
        request.permissions = serde_json::to_value(yylva_opencode::read_only_rules())
            .map_err(|_| "could not set Plan permissions")?;
    }
    Ok(home)
}

async fn get_state(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match state::get_ui_state(&connection) {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn put_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(update): Json<UiStateUpdate>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(mut connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match state::put_ui_state(
        &mut connection,
        update.revision,
        &update.state,
        &update.request_id,
    ) {
        Ok(value) => Json(value).into_response(),
        Err(error) if error.contains("revision conflict") => {
            error_response(StatusCode::CONFLICT, error)
        }
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn get_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match state::get_draft(&connection, &session_id) {
        Ok(Some(draft)) => Json(draft).into_response(),
        Ok(None) => error_response(StatusCode::NOT_FOUND, "draft not found"),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn put_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Json(mut draft): Json<Draft>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    draft.session_id = session_id;
    if draft.updated_at == 0 {
        draft.updated_at = state::now_millis();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match state::put_draft(&connection, &draft) {
        Ok(()) => Json(draft).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn session_owners(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match state::session_owners(&connection) {
        Ok(owners) => Json(json!({"owners": owners})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

#[derive(Deserialize)]
struct OwnerUpdate {
    session_id: String,
    device_id: String,
}

async fn set_session_owner(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(update): Json<OwnerUpdate>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    if !yylva_core::valid_resource_id(&update.session_id)
        || !yylva_core::valid_resource_id(&update.device_id)
    {
        return error_response(StatusCode::BAD_REQUEST, "invalid session or device ID");
    }
    match state::claim_session(&connection, &update.session_id, &update.device_id) {
        Ok(true) => Json(json!({"ok": true})).into_response(),
        Ok(false) => error_response(StatusCode::CONFLICT, "conflicting session owner"),
        Err(_) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "session ownership unavailable",
        ),
    }
}

fn devices_file() -> PathBuf {
    config_dir().join("devices.json")
}

fn read_device_values() -> Result<Vec<Value>, String> {
    match std::fs::read(devices_file()) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err("device registry unavailable".into()),
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "invalid device registry".into()),
    }
}

fn load_device_values() -> Vec<Value> {
    read_device_values().unwrap_or_default()
}

fn save_device_values(devices: &[Value]) -> Result<(), String> {
    let path = devices_file();
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let contents = serde_json::to_vec_pretty(devices).map_err(|error| error.to_string())?;
    yylva_core::replace_private_file(&path, &contents).map_err(|e| e.to_string())
}

fn public_device(value: &Value) -> Device {
    Device {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        kind: value
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("opencode")
            .to_owned(),
        name: value
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| value.get("id").and_then(Value::as_str))
            .unwrap_or("Device")
            .to_owned(),
        local: false,
        online: false,
    }
}

async fn list_devices(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let mut devices = vec![Device {
        id: "local".to_owned(),
        kind: state.backend.id().to_owned(),
        name: "This device".to_owned(),
        local: true,
        online: configured_backend() != "none",
    }];
    let backend = state.backend.clone();
    let mut probes = tokio::task::JoinSet::new();
    for value in load_device_values() {
        if backend.id() != "opencode" {
            devices.push(public_device(&value));
            continue;
        }
        let backend = backend.clone();
        probes.spawn(async move {
            let mut device = public_device(&value);
            device.online =
                tokio::time::timeout(Duration::from_secs(3), backend.server_info(&device.id))
                    .await
                    .is_ok_and(|result| result.is_ok());
            device
        });
    }
    while let Some(result) = probes.join_next().await {
        if let Ok(device) = result {
            devices.push(device);
        }
    }
    Json(DeviceListResponse { devices }).into_response()
}

fn secret_store() -> FileSecretStore {
    FileSecretStore::new(config_dir().join("secrets.json"))
}

// Pairing never accepts secret references or reuses a saved credential for
// another destination. The daemon generates and rotates its own reference.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PairDevice {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(alias = "url")]
    base_url: String,
    kind: String,
    password: Option<String>,
    token: Option<String>,
    #[serde(default)]
    allow_insecure_http: bool,
}

impl PairDevice {
    fn credential(&self) -> Result<&str, &'static str> {
        if self.id.is_empty()
            || self.id == "local"
            || self.id.len() > 80
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || self.id.starts_with(['-', '.', '_'])
        {
            return Err("invalid device ID");
        }
        if self
            .name
            .as_ref()
            .is_some_and(|s| s.len() > 120 || s.chars().any(char::is_control))
        {
            return Err("invalid device name");
        }
        yylva_opencode::OpenCodeClient::validate_endpoint(&self.base_url, self.allow_insecure_http)
            .map_err(|_| "invalid or insecure device URL")?;
        let secret = match (&*self.kind, &self.password, &self.token) {
            ("opencode", Some(password), None) => password,
            ("remote-harness", None, Some(token)) => token,
            _ => return Err("supply the credential for the selected transport"),
        };
        if secret.trim().is_empty() || secret.chars().any(char::is_control) {
            return Err("invalid device credential");
        }
        Ok(secret)
    }
}

static DEVICE_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn migrate_device_secrets() {
    let mut devices = load_device_values();
    let mut changed = false;
    for device in &mut devices {
        let Some(id) = device.get("id").and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let secret = device
            .get("password")
            .or_else(|| device.get("token"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(secret) = secret.filter(|secret| !secret.is_empty()) else {
            continue;
        };
        let key = device
            .get("credentialRef")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("device:{id}"));
        if let Err(error) = secret_store().set(&key, &secret).await {
            tracing::warn!(%error, "could not migrate device credential");
            return;
        }
        if let Some(object) = device.as_object_mut() {
            object.remove("password");
            object.remove("token");
            object.insert("credentialRef".to_owned(), Value::String(key));
            changed = true;
        }
    }
    if changed && let Err(error) = save_device_values(&devices) {
        tracing::warn!(%error, "could not save migrated device registry");
    }
}

async fn upsert_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(pair): Json<PairDevice>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let secret = match pair.credential() {
        Ok(value) => value,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let _guard = DEVICE_WRITES.lock().await;
    let mut devices = match read_device_values() {
        Ok(devices) => devices,
        Err(error) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    };
    match device_pin::pair(&state.database, &devices, &pair) {
        Ok(()) => (),
        Err(device_pin::Error::Conflict) => {
            return error_response(
                StatusCode::CONFLICT,
                "device ID is bound to another destination or has ambiguous history. Use a new device ID.",
            );
        }
        Err(device_pin::Error::Unavailable) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "device binding unavailable",
            );
        }
    }
    let previous = devices
        .iter()
        .find(|old| old["id"] == pair.id)
        .and_then(|v| v["credentialRef"].as_str())
        .map(str::to_owned);
    let key = format!("device:{}:{}", pair.id, uuid::Uuid::new_v4().simple());
    let store = secret_store();
    if store.set(&key, secret).await.is_err() {
        return error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "device credential storage unavailable",
        );
    }
    devices.retain(|d| d["id"] != pair.id);
    devices.push(json!({"id":pair.id,"name":pair.name.as_deref().unwrap_or(&pair.id),
        "kind":pair.kind,"baseUrl":pair.base_url,"allowInsecureHttp":pair.allow_insecure_http,"credentialRef":key}));
    if let Err(error) = save_device_values(&devices) {
        let _ = store.delete(&key).await;
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, error);
    }
    if let Some(old) = previous
        && !devices.iter().any(|d| d["credentialRef"] == old)
    {
        let _ = store.delete(&old).await;
    }
    Json(json!({"ok":true})).into_response()
}

async fn delete_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(device_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    if device_id == "local" {
        return error_response(
            StatusCode::BAD_REQUEST,
            "the local device cannot be removed",
        );
    }
    let _guard = DEVICE_WRITES.lock().await;
    let mut devices = match read_device_values() {
        Ok(values) => values,
        Err(error) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    };
    let credential_ref = devices
        .iter()
        .find(|existing| existing.get("id").and_then(Value::as_str) == Some(device_id.as_str()))
        .and_then(|device| device.get("credentialRef").and_then(Value::as_str))
        .map(str::to_owned);
    devices.retain(|existing| existing.get("id").and_then(Value::as_str) != Some(&device_id));
    match save_device_values(&devices) {
        Ok(()) => {
            if let Some(key) = credential_ref
                && !devices.iter().any(|d| d["credentialRef"] == key)
            {
                let _ = secret_store().delete(&key).await;
            }
            Json(json!({"ok": true})).into_response()
        }
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn aggregate_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SessionQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let mut ids = vec!["local".to_owned()];
    for device in load_device_values() {
        if state.backend.id() == "opencode"
            && let Some(id) = device.get("id").and_then(Value::as_str)
        {
            ids.push(id.to_owned());
        }
    }
    let mut blocks = Vec::new();
    for id in ids {
        match state.chats(&id, query.limit, None).await {
            Ok(response) => blocks.push(json!({
                "device": public_device(&json!({"id": id, "kind": "opencode", "name": id})),
                "ok": true,
                "sessions": response.sessions,
            })),
            Err(failure) => blocks.push(json!({
                "device": public_device(&json!({"id": id, "kind": "opencode", "name": id})),
                "ok": false,
                "error": failure.message,
                "sessions": [],
            })),
        }
    }
    Json(json!({"devices": blocks})).into_response()
}

#[derive(Deserialize)]
struct CatalogQuery {
    directory: Option<String>,
    device: Option<String>,
}

async fn catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(kind): Path<String>,
    Query(query): Query<CatalogQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let device = query.device.as_deref().unwrap_or("local");
    if let Err(denied) = sessions::device_guard(&state, device, false) {
        return denied;
    }
    match state
        .chat_catalog(device, &kind, query.directory.as_deref())
        .await
    {
        Ok(value) => Json(value).into_response(),
        Err(failure) => backend_error(failure),
    }
}

async fn server_info(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CatalogQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let device = query.device.as_deref().unwrap_or("local");
    if let Err(denied) = sessions::device_guard(&state, device, false) {
        return denied;
    }
    match state.chat_info(device).await {
        Ok(value) => Json(value).into_response(),
        Err(failure) => backend_error(failure),
    }
}

async fn events(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    if state.backend.id() != "opencode" {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "OpenCode events unavailable",
        );
    }
    let mut device = None;
    let mut types = Vec::new();
    for (key, value) in query {
        match key.as_str() {
            "device" if device.is_none() && yylva_core::valid_resource_id(&value) => {
                device = Some(value)
            }
            "types" if types.len() < 128 && yylva_core::valid_resource_id(&value) => {
                types.push(value)
            }
            _ => return error_response(StatusCode::BAD_REQUEST, "invalid event selector"),
        }
    }
    let client = match backend::OpenCodeBackend
        .client_for(device.as_deref().unwrap_or("local"))
        .await
    {
        Ok(client) => client,
        Err(failure) => return backend_error(failure),
    };
    match client.event_stream(&types).await {
        Ok(response) if response.status().is_success() => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from_stream(response.bytes_stream()))
            .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "stream error")),
        Ok(response) => error_response(
            StatusCode::BAD_GATEWAY,
            format!("OpenCode event stream returned {}", response.status()),
        ),
        Err(error) => error_response(StatusCode::BAD_GATEWAY, error.to_string()),
    }
}

fn spawn_supervisor() {
    if std::env::var("YYLVA_SUPERVISE_OPENCODE").as_deref() != Ok("1") {
        return;
    }
    tokio::spawn(async {
        let binary = std::env::var("OPENCODE_BIN").unwrap_or_else(|_| {
            if FsPath::new("/usr/bin/opencode").exists() {
                "/usr/bin/opencode".to_owned()
            } else {
                "opencode".to_owned()
            }
        });
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            let healthy = match yylva_opencode::OpenCodeClient::from_state_file() {
                Ok(client) => client.health().await.is_ok(),
                Err(_) => false,
            };
            if healthy {
                continue;
            }
            let mut command = tokio::process::Command::new(&binary);
            command.args(["service", "start"]);
            command.kill_on_drop(true);
            match tokio::time::timeout(Duration::from_secs(25), command.output()).await {
                Ok(Ok(output)) if output.status.success() => {
                    tracing::info!("OpenCode service started");
                }
                Ok(Ok(output)) => {
                    tracing::warn!(
                        status = ?output.status.code(),
                        stderr = %String::from_utf8_lossy(&output.stderr),
                        "OpenCode service start failed"
                    );
                }
                Ok(Err(error)) => tracing::warn!(%error, "could not start OpenCode service"),
                Err(_) => tracing::warn!("OpenCode service start timed out"),
            }
        }
    });
}

fn spawn_usage_scheduler(service: Arc<crate::usage::UsageService>) {
    tokio::spawn(async move {
        let mut last_run = std::time::Instant::now();
        loop {
            let config = crate::usage::UsageService::load_config();
            let interval = config.refresh_interval_sec;
            if interval > 0 && last_run.elapsed() >= Duration::from_secs(interval) {
                if let Err(error) = service.collect(config).await {
                    tracing::warn!(%error, "scheduled usage collection failed");
                }
                last_run = std::time::Instant::now();
            }
            let sleep = if interval == 0 {
                Duration::from_secs(300)
            } else {
                Duration::from_secs(interval.clamp(15, 60))
            };
            tokio::time::sleep(sleep).await;
        }
    });
}

fn run_error(error: String) -> Response {
    let status = if error == journal::Failure::Unavailable.message() {
        StatusCode::INTERNAL_SERVER_ERROR
    } else if error == journal::Failure::Uncertain.message()
        || error == journal::Failure::Conflict.message()
    {
        StatusCode::CONFLICT
    } else if error.contains("not found") {
        StatusCode::NOT_FOUND
    } else if error.contains("conflict")
        || error.contains("mismatch")
        || error.contains("generation")
    {
        StatusCode::CONFLICT
    } else {
        StatusCode::BAD_REQUEST
    };
    error_response(status, error)
}

async fn create_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<RunSpec>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.create(spec).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn list_runs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.list(100) {
        Ok(runs) => Json(json!({"runs": runs})).into_response(),
        Err(error) => run_error(error),
    }
}

async fn get_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.get(&run_id) {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn start_run_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.start_plan(&run_id).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize)]
struct TextBody {
    text: String,
}

async fn submit_run_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Json(body): Json<TextBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.submit_plan(&run_id, &body.text) {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize)]
struct ApproveBody {
    revision: u64,
    graph_hash: String,
    generation: u64,
}

async fn approve_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Json(body): Json<ApproveBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state
        .run_engine
        .approve(&run_id, body.revision, &body.graph_hash, body.generation)
        .await
    {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn schedule_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.schedule_ready(&run_id).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn complete_run_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((run_id, task_id)): Path<(String, String)>,
    Json(body): Json<TextBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state
        .run_engine
        .complete_task(&run_id, &task_id, &body.text)
        .await
    {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize)]
struct VerdictBody {
    verdict: String,
}

async fn verify_run_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((run_id, task_id)): Path<(String, String)>,
    Json(body): Json<VerdictBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state
        .run_engine
        .verify_task(&run_id, &task_id, &body.verdict)
        .await
    {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn retry_run_task(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((run_id, task_id)): Path<(String, String)>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.retry_task(&run_id, &task_id).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn finish_run_synthesis(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Json(body): Json<TextBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.finish_synthesis(&run_id, &body.text).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn pause_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.pause(&run_id).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn resume_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.resume(&run_id).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

async fn cancel_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.run_engine.cancel(&run_id).await {
        Ok(run) => Json(run).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize)]
struct EventQuery {
    #[serde(default)]
    after: u64,
}

async fn run_events(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Query(query): Query<EventQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match store::list_events(&connection, &run_id, query.after, 500) {
        Ok(events) => Json(json!({"events": events})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

#[derive(Deserialize)]
struct AttentionQuery {
    #[serde(default)]
    include_resolved: bool,
}

async fn list_attention(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AttentionQuery>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match store::list_attention(&connection, query.include_resolved, 200) {
        Ok(items) => Json(json!({"items": items})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn attention_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, action)): Path<(String, String)>,
    Json(payload): Json<Value>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let Ok(items) = store::list_attention(&connection, true, 500) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "attention unavailable");
    };
    let Some(mut item) = items.into_iter().find(|item| item.id == id) else {
        return error_response(StatusCode::NOT_FOUND, "attention item not found");
    };
    let now = state::now_millis();
    match action.as_str() {
        "ack" => item.status = yylva_core::AttentionStatus::Acknowledged,
        "resolve" => {
            item.status = yylva_core::AttentionStatus::Resolved;
            item.resolved_at = now;
        }
        "snooze" => {
            item.status = yylva_core::AttentionStatus::Snoozed;
            item.snoozed_until = payload
                .get("until")
                .and_then(Value::as_i64)
                .unwrap_or(now + 3_600_000);
        }
        _ => return error_response(StatusCode::BAD_REQUEST, "unknown attention action"),
    }
    match store::save_attention(&connection, &item) {
        Ok(()) => Json(json!({"ok": true, "item": item})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn capabilities(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match automation::invoke(&state, "system.capabilities", "", json!({})).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn diagnostics(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let active = active_backend(&state);
    let health = HealthResponse::ok("ok", active);
    Json(yylva_diagnostics::collect(Some(health), active)).into_response()
}

async fn restart_backend(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    if opencode::read_only() {
        return error_response(StatusCode::FORBIDDEN, "OpenCode is read-only");
    }
    if state.backend.id() != "opencode" {
        return error_response(
            StatusCode::BAD_REQUEST,
            "the active backend has no managed service to restart",
        );
    }
    let binary = std::env::var("OPENCODE_BIN").unwrap_or_else(|_| {
        if FsPath::new("/usr/bin/opencode").exists() {
            "/usr/bin/opencode".to_owned()
        } else {
            "opencode".to_owned()
        }
    });
    match tokio::process::Command::new(binary)
        .args(["service", "restart"])
        .spawn()
    {
        Ok(_) => Json(json!({"ok": true, "status": "restarting"})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    }
}

async fn automation_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<yylva_core::AutomationRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    Json(automation::execute(&state, request).await).into_response()
}

async fn rpc_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<yylva_core::RpcRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    Json(automation::rpc(&state, request).await).into_response()
}

fn spawn_run_scheduler(engine: Arc<crate::runs::RunEngine>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        loop {
            interval.tick().await;
            let runs = match engine.schedulable_ids() {
                Ok(runs) => runs,
                Err(error) => {
                    tracing::warn!(%error, "could not list runs for scheduling");
                    continue;
                }
            };
            for id in runs {
                if let Err(error) = engine.tick(&id).await {
                    tracing::warn!(run = %id, %error, "run tick failed");
                }
            }
        }
    });
}
async fn usage_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.usage_service.list() {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn usage_sources(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    Json(state.usage_service.sources()).into_response()
}

async fn usage_legacy(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.usage_service.legacy_records() {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

#[derive(Deserialize)]
struct UsageRefreshBody {
    #[serde(default)]
    config: Option<yylva_usage::UsageConfig>,
}

async fn usage_refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UsageRefreshBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let config = body
        .config
        .unwrap_or_else(crate::usage::UsageService::load_config);
    match state.usage_service.collect(config).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn create_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Json(body): Json<RequestIdBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match automation::invoke(
        &state,
        "reviews.create",
        &body.request_id,
        json!({"run_id":run_id}),
    )
    .await
    {
        Ok(review) => Json(review).into_response(),
        Err(error) => run_error(error),
    }
}

async fn list_reviews(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.review_engine.list(&run_id) {
        Ok(reviews) => Json(json!({"reviews": reviews})).into_response(),
        Err(error) => run_error(error),
    }
}

async fn get_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.review_engine.get(&review_id) {
        Ok(review) => Json(review).into_response(),
        Err(error) => run_error(error),
    }
}

async fn review_diff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match state.review_engine.diff(&review_id) {
        Ok(diff) => Json(diff).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize)]
struct ReviewCommentBody {
    request_id: String,
    path: String,
    #[serde(default)]
    line: u32,
    body: String,
}

async fn add_review_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
    Json(body): Json<ReviewCommentBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let binding = (&review_id, &body.path, body.line, &body.body);
    match journal::run(
        &state.database,
        "review-edit",
        &body.request_id,
        "reviews.comment",
        &binding,
        async {
            let comment = state
                .review_engine
                .add_comment(&review_id, &body.path, body.line, &body.body)?;
            Ok(json!(comment))
        },
    )
    .await
    {
        Ok(comment) => Json(comment).into_response(),
        Err(error) => run_error(error),
    }
}

async fn request_review_fix(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((review_id, comment_id)): Path<(String, String)>,
    Json(body): Json<RequestIdBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let binding = (&review_id, &comment_id);
    match journal::run(
        &state.database,
        "review-edit",
        &body.request_id,
        "reviews.fix",
        &binding,
        scoped_review_fix(&state, &review_id, &comment_id),
    )
    .await
    {
        Ok(value) => Json(value).into_response(),
        Err(error) => run_error(error),
    }
}

async fn scoped_review_fix(
    state: &AppState,
    review_id: &str,
    comment_id: &str,
) -> Result<Value, String> {
    let comment = state.review_engine.comment(review_id, comment_id)?;
    let review = state.review_engine.get(review_id)?;
    if matches!(
        review.status,
        yylva_core::ReviewStatus::Applied | yylva_core::ReviewStatus::Declined
    ) {
        return Err("conflict: review is closed".to_owned());
    }
    let description = format!(
        "Address this review comment on {}:{}.\n\n{}\n\nStay within the commented file/scope. Run the relevant checks and report evidence.",
        comment.path, comment.line, comment.body
    );
    let run = state
        .run_engine
        .add_scoped_fix(
            &review.run_id,
            &format!("fix-{}", comment.id),
            &format!("Fix review comment on {}", comment.path),
            &description,
            vec![comment.path.clone()],
        )
        .await?;
    let comment = state
        .review_engine
        .set_comment_status(review_id, comment_id, "fix_requested")?;
    Ok(json!({"run":run,"comment":comment}))
}

#[derive(Deserialize)]
struct ReviewStatusBody {
    request_id: String,
    status: yylva_core::ReviewStatus,
}

async fn set_review_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
    Json(body): Json<ReviewStatusBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    match automation::invoke(
        &state,
        "reviews.status",
        &body.request_id,
        json!({"review_id":review_id,"status":body.status}),
    )
    .await
    {
        Ok(review) => Json(review).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize)]
struct ReviewApplyBody {
    tree_hash: String,
    #[serde(default)]
    request_id: String,
}

async fn apply_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
    Json(body): Json<ReviewApplyBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let request_id = body.request_id;
    let request = yylva_core::ApplyRequest {
        review_id,
        tree_hash: body.tree_hash,
        patch: String::new(),
        request_id,
    };
    match state.review_engine.apply(&request).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => run_error(error),
    }
}

#[derive(Deserialize, Default)]
struct RequestIdBody {
    #[serde(default)]
    request_id: String,
}

async fn undo_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
    Json(body): Json<RequestIdBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let request_id = body.request_id;
    match state.review_engine.undo(&review_id, &request_id).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => run_error(error),
    }
}

async fn decline_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(review_id): Path<String>,
    Json(body): Json<RequestIdBody>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let request_id = body.request_id;
    match state.review_engine.decline(&review_id, &request_id).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => run_error(error),
    }
}

async fn run_checks(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match store::list_checks(&connection, &run_id) {
        Ok(checks) => Json(json!({"checks": checks})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn run_artifacts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match store::list_artifacts(&connection, &run_id) {
        Ok(artifacts) => Json(json!({"artifacts": artifacts})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

async fn run_worktrees(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let Ok(connection) = Connection::open(&*state.database) else {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    match store::list_worktrees(&connection, &run_id) {
        Ok(worktrees) => Json(json!({"worktrees": worktrees})).into_response(),
        Err(error) => error_response(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

fn router(state: AppState) -> Router {
    Router::new()
        .merge(ratchet::routes())
        .route("/v1/health", get(health))
        .route("/v1/plan", post(plan))
        .route(
            "/v1/sessions",
            get(list_sessions).post(sessions::create_session),
        )
        .route(
            "/v1/sessions/{id}",
            get(sessions::session_detail)
                .patch(sessions::patch_session)
                .delete(sessions::delete_session),
        )
        .route("/v1/sessions/{id}/messages", get(session_messages))
        .route(
            "/v1/sessions/{id}/continue",
            post(sessions::continue_session),
        )
        .route(
            "/v1/sessions/{id}/action/{action}",
            post(sessions::session_action),
        )
        .route("/v1/state", get(get_state).put(put_state))
        .route("/v1/drafts/{id}", get(get_draft).put(put_draft))
        .route(
            "/v1/session-owners",
            get(session_owners).post(set_session_owner),
        )
        .route("/v1/runs", get(list_runs).post(create_run))
        .route("/v1/runs/{id}", get(get_run))
        .route("/v1/runs/{id}/plan", post(start_run_plan))
        .route("/v1/runs/{id}/plan/submit", post(submit_run_plan))
        .route("/v1/runs/{id}/approve", post(approve_run))
        .route("/v1/runs/{id}/schedule", post(schedule_run))
        .route(
            "/v1/runs/{id}/tasks/{task}/complete",
            post(complete_run_task),
        )
        .route("/v1/runs/{id}/tasks/{task}/verify", post(verify_run_task))
        .route("/v1/runs/{id}/tasks/{task}/retry", post(retry_run_task))
        .route("/v1/runs/{id}/synthesis", post(finish_run_synthesis))
        .route("/v1/runs/{id}/pause", post(pause_run))
        .route("/v1/runs/{id}/resume", post(resume_run))
        .route("/v1/runs/{id}/cancel", post(cancel_run))
        .route("/v1/runs/{id}/events", get(run_events))
        .route("/v1/runs/{id}/checks", get(run_checks))
        .route("/v1/runs/{id}/artifacts", get(run_artifacts))
        .route("/v1/runs/{id}/worktrees", get(run_worktrees))
        .route("/v1/usage", get(usage_list))
        .route("/v1/usage/sources", get(usage_sources))
        .route("/v1/usage/legacy", get(usage_legacy))
        .route("/v1/usage/refresh", post(usage_refresh))
        .route(
            "/v1/runs/{id}/reviews",
            get(list_reviews).post(create_review),
        )
        .route("/v1/reviews/{id}", get(get_review))
        .route("/v1/reviews/{id}/diff", get(review_diff))
        .route("/v1/reviews/{id}/comments", post(add_review_comment))
        .route(
            "/v1/reviews/{id}/comments/{comment}/fix",
            post(request_review_fix),
        )
        .route("/v1/reviews/{id}/status", post(set_review_status))
        .route("/v1/reviews/{id}/apply", post(apply_review))
        .route("/v1/reviews/{id}/undo", post(undo_review))
        .route("/v1/reviews/{id}/decline", post(decline_review))
        .route("/v1/attention", get(list_attention))
        .route("/v1/attention/{id}/{action}", post(attention_action))
        .route("/v1/github/repos", get(github::repos))
        .route("/v1/github/clone", post(github::clone))
        .route("/v1/github/publish", post(github::publish))
        .route("/v1/git/status", get(git::status))
        .route("/v1/git/diff", get(git::diff))
        .route("/v1/git/branches", get(git::branches))
        .route(
            "/v1/git/worktrees",
            get(git::worktrees)
                .post(git::add_worktree)
                .delete(git::remove_worktree),
        )
        .route("/v1/git/stage", post(git::stage))
        .route("/v1/git/unstage", post(git::unstage))
        .route("/v1/git/commit", post(git::commit))
        .route("/v1/git/switch", post(git::switch))
        .route("/v1/git/push", post(git::push))
        .route("/v1/git/pull", post(git::pull))
        .route("/v1/git/pr", post(git::create_pr).patch(git::edit_pr))
        .route("/v1/opencode/capabilities", get(opencode::capabilities))
        .route(
            "/v1/opencode/sessions/{id}/permission",
            post(opencode::reply_permission),
        )
        .route(
            "/v1/opencode/sessions/{id}/diff",
            get(opencode::session_diff),
        )
        .route(
            "/v1/opencode/sessions/{id}/interrupt",
            post(opencode::interrupt),
        )
        .route("/v1/opencode/sessions/{id}/share", post(opencode::share))
        .route("/v1/projects", get(projects::list).post(projects::register))
        .route("/v1/projects/{id}", axum::routing::put(projects::update))
        .route("/v1/projects/{id}/resume", get(projects::resume))
        .route(
            "/v1/projects/{id}/notes",
            axum::routing::put(projects::update_notes),
        )
        .route("/v1/manager", get(manager::list))
        .route("/v1/manager/{id}", get(manager::detail))
        .route("/v1/manager/{id}/steer", post(manager::steer))
        .route("/v1/system/capabilities", get(capabilities))
        .route("/v1/automation", post(automation_request))
        .route("/v1/rpc", post(rpc_request))
        .route("/v1/diagnostics", get(diagnostics))
        .route("/v1/system/backend/restart", post(restart_backend))
        .route("/v1/devices", get(list_devices).post(upsert_device))
        .route("/v1/devices/{id}", axum::routing::delete(delete_device))
        .route("/v1/devices/sessions", get(aggregate_sessions))
        .route("/v1/catalog/{kind}", get(catalog))
        .route("/v1/info", get(server_info))
        .route("/v1/events", get(events))
        .route("/v1/opencode/operations", post(opencode::operation))
        .with_state(state)
}

pub async fn run() -> Result<(), String> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    #[cfg(unix)]
    {
        // Keep runtime databases, WAL files and sockets private even if the
        // caller's umask is permissive.
        rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    }

    let _instance_lock = acquire_instance_lock(&runtime_dir(), "daemon.lock")?;
    // Different runtime directories can share one database. Recovery must
    // never declare another daemon's live workers interrupted.
    let _state_lock = acquire_instance_lock(&yylva_core::state_dir(), "state.lock")?;
    let database = database_file();
    state::initialize_database(&database)?;
    let selected = std::env::var("YYLVA_BACKEND").unwrap_or_default();
    codex::check_profile(&database, selected == "codex")?;
    let backend = execution_backend(&selected)?;
    if let Ok(devices) = read_device_values()
        && !devices.is_empty()
        && device_pin::remember_existing(&database, &devices).is_err()
    {
        return Err("device bindings unavailable".into());
    }
    if backend.id() == "opencode" {
        migrate_device_secrets().await;
    }

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let info = RuntimeInfo::new(port);
    write_runtime_info(&info)?;

    let database = Arc::new(database);
    let git: Arc<dyn yylva_core::GitBackend> = Arc::new(yylva_git::GitCli::new());
    let run_engine = Arc::new(crate::runs::RunEngine::new(
        database.clone(),
        backend.clone(),
        git.clone(),
        Arc::new(SystemClock),
    ));
    let review_engine = Arc::new(crate::reviews::ReviewEngine::new(
        database.clone(),
        git,
        Arc::new(SystemClock),
    ));
    let usage_service = Arc::new(crate::usage::UsageService::new(
        database.clone(),
        Arc::new(SystemClock),
    ));
    let state = AppState {
        chats: Arc::default(),
        ratchet: ratchet::Connection::from_env(),
        token: Arc::new(info.token.clone()),
        health: Arc::default(),
        database,
        backend,
        run_engine: run_engine.clone(),
        review_engine,
        usage_service: usage_service.clone(),
    };
    if state.backend.id() == "opencode" {
        spawn_supervisor();
    }
    spawn_run_scheduler(run_engine);
    spawn_usage_scheduler(usage_service);
    let app = router(state);

    tracing::info!(pid = info.pid, port, "yylva daemon listening");
    // Event streams are long-lived; do not let graceful shutdown wait for
    // them until systemd has to send SIGKILL.
    let result = tokio::select! {
        result = axum::serve(listener, app) => result.map_err(|error| error.to_string()),
        _ = shutdown_signal() => Ok(()),
    };
    remove_runtime_info();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower::ServiceExt;
    use yylva_core::{ContinueSessionResponse, CreateSessionResponse};

    struct MockBackend {
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl ExecutionBackend for MockBackend {
        fn id(&self) -> &str {
            "mock"
        }

        async fn start_plan(
            &self,
            _goal: &str,
            _workspace: &FsPath,
        ) -> Result<backend::BackendPlan, BackendFailure> {
            Ok(backend::BackendPlan {
                session_id: "ses_mock".to_owned(),
            })
        }

        async fn list_sessions(
            &self,
            device_id: &str,
            _limit: u32,
            _cursor: Option<&str>,
        ) -> Result<SessionListResponse, BackendFailure> {
            Ok(SessionListResponse {
                sessions: vec![yylva_core::SessionSummary {
                    id: "ses_mock".to_owned(),
                    title: "Mock session".to_owned(),
                    workspace: Some("/tmp/project".to_owned()),
                    agent: Some("build".to_owned()),
                    model: Some("test/model".to_owned()),
                    parent_id: None,
                    device_id: device_id.to_owned(),
                    created_at: 1,
                    updated_at: 2,
                    status: "idle".to_owned(),
                }],
                cursor: None,
                revision: 0,
            })
        }

        async fn session_messages(
            &self,
            _device_id: &str,
            session_id: &str,
            _limit: u32,
            _order: &str,
        ) -> Result<SessionMessagesResponse, BackendFailure> {
            Ok(SessionMessagesResponse {
                messages: vec![yylva_core::SessionMessage {
                    id: "msg_mock".to_owned(),
                    session_id: session_id.to_owned(),
                    role: "assistant".to_owned(),
                    text: "hello".to_owned(),
                    parts: json!({}),
                    created_at: 3,
                }],
                cursor: None,
                revision: 0,
            })
        }

        async fn create_session(
            &self,
            _device_id: &str,
            _request: &CreateSessionRequest,
        ) -> Result<CreateSessionResponse, BackendFailure> {
            Ok(CreateSessionResponse {
                session_id: "ses_created".to_owned(),
                status: "created".to_owned(),
            })
        }

        async fn continue_session(
            &self,
            _device_id: &str,
            request: &yylva_core::ContinueSessionRequest,
        ) -> Result<ContinueSessionResponse, BackendFailure> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(ContinueSessionResponse {
                session_id: request.session_id.clone(),
                message_id: "msg_sent".to_owned(),
                status: "queued".to_owned(),
            })
        }

        async fn session_action(
            &self,
            _device_id: &str,
            _session_id: &str,
            _action: &yylva_core::SessionAction,
        ) -> Result<Value, BackendFailure> {
            Ok(json!({"data": {}}))
        }

        async fn catalog(
            &self,
            _device_id: &str,
            _kind: &str,
            _directory: Option<&str>,
        ) -> Result<Value, BackendFailure> {
            Ok(json!({"data": []}))
        }

        async fn server_info(&self, _device_id: &str) -> Result<Value, BackendFailure> {
            Ok(json!({"version": "test"}))
        }

        async fn execute_task(
            &self,
            _run: &yylva_core::Run,
            task: &yylva_core::Task,
            _worktree: &yylva_core::Worktree,
            _prompt: &str,
        ) -> Result<yylva_core::RunSession, BackendFailure> {
            let id = self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(yylva_core::RunSession {
                session_id: format!("ses-{}-{id}", task.id),
                purpose: yylva_core::SessionPurpose::Execute,
                task_id: task.id.clone(),
                attempt: task.attempts,
                generation: 0,
                device_id: "local".to_owned(),
                model: String::new(),
                created_at: 0,
            })
        }
    }

    pub(super) fn test_state() -> (tempfile::TempDir, AppState, Arc<AtomicUsize>) {
        let directory = tempfile::tempdir().expect("tempdir");
        let database = directory.path().join("yylva.db");
        state::initialize_database(&database).expect("database");
        let calls = Arc::new(AtomicUsize::new(0));
        let database = Arc::new(database);
        let backend: Arc<dyn ExecutionBackend> = Arc::new(MockBackend {
            calls: calls.clone(),
        });
        let git: Arc<dyn yylva_core::GitBackend> = Arc::new(yylva_git::GitCli::new());
        let run_engine = Arc::new(
            crate::runs::RunEngine::new(
                database.clone(),
                backend.clone(),
                git.clone(),
                Arc::new(SystemClock),
            )
            .with_worktree_root(directory.path().join("worktrees")),
        );
        let review_engine = Arc::new(crate::reviews::ReviewEngine::new(
            database.clone(),
            git,
            Arc::new(SystemClock),
        ));
        let usage_service = Arc::new(crate::usage::UsageService::new(
            database.clone(),
            Arc::new(SystemClock),
        ));
        let app_state = AppState {
            chats: Arc::default(),
            ratchet: ratchet::Connection::Disabled,
            token: Arc::new("test-token".to_owned()),
            health: Arc::default(),
            database,
            backend,
            run_engine,
            review_engine,
            usage_service,
        };
        (directory, app_state, calls)
    }

    fn request(method: &str, uri: &str, body: Value) -> axum::http::Request<Body> {
        axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, "Bearer test-token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("request")
    }

    async fn json_body(response: Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        serde_json::from_slice(&bytes).expect("json")
    }

    #[tokio::test]
    async fn session_owner_assignment_cannot_redirect_an_existing_session() {
        let (_dir, state, _) = test_state();
        let app = router(state);
        for (session, device, status) in [
            ("s", "east", StatusCode::OK),
            ("s", "east", StatusCode::OK),
            ("s", "west", StatusCode::CONFLICT),
            ("s", "", StatusCode::BAD_REQUEST),
            ("a/b", "east", StatusCode::BAD_REQUEST),
        ] {
            let response = app
                .clone()
                .oneshot(request(
                    "POST",
                    "/v1/session-owners",
                    json!({"session_id": session, "device_id": device}),
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), status);
        }
        let owners = app
            .clone()
            .oneshot(request("GET", "/v1/session-owners", Value::Null))
            .await
            .unwrap();
        assert_eq!(json_body(owners).await["owners"]["s"], "east");
        let messages = app
            .oneshot(request(
                "GET",
                "/v1/sessions/s/messages?device=west",
                Value::Null,
            ))
            .await
            .unwrap();
        assert_eq!(messages.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn session_routes_return_daemon_view_models() {
        let (_directory, state, _calls) = test_state();
        let response = router(state)
            .oneshot(request("GET", "/v1/sessions", Value::Null))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert_eq!(body["sessions"][0]["id"], "ses_mock");
        assert_eq!(body["sessions"][0]["device_id"], "local");
        assert_eq!(body["revision"], 0);
    }

    #[tokio::test]
    async fn every_git_route_checks_auth_before_the_workspace() {
        let (_directory, state, _) = test_state();
        let app = router(state);
        let invalid = json!({
            "workspace":"", "paths":["a"], "message":"m", "branch":"topic",
            "path":"/", "title":"t", "number":1
        });
        for (method, endpoint) in [
            ("GET", "status?workspace="),
            ("GET", "diff?workspace="),
            ("GET", "branches?workspace="),
            ("GET", "worktrees?workspace="),
            ("POST", "stage"),
            ("POST", "unstage"),
            ("POST", "commit"),
            ("POST", "switch"),
            ("POST", "push"),
            ("POST", "pull"),
            ("POST", "worktrees"),
            ("DELETE", "worktrees"),
            ("POST", "pr"),
            ("PATCH", "pr"),
        ] {
            let uri = format!("/v1/git/{endpoint}");
            let mut anonymous = request(method, &uri, invalid.clone());
            anonymous.headers_mut().remove(header::AUTHORIZATION);
            let response = app.clone().oneshot(anonymous).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
            let authenticated = request(method, &uri, invalid.clone());
            let response = app.clone().oneshot(authenticated).await.unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        }
    }

    #[tokio::test]
    async fn github_routes_are_authenticated_and_validate_input() {
        let (_directory, state, _calls) = test_state();
        let app = router(state);
        let anonymous = axum::http::Request::builder()
            .method("GET")
            .uri("/v1/github/repos")
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(anonymous).await.expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let response = app
            .clone()
            .oneshot(request("POST", "/v1/github/clone", json!({"repo": "-x/y"})))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            json_body(response).await["error"]
                .as_str()
                .unwrap_or_default()
                .contains("invalid repository name")
        );

        let response = app
            .clone()
            .oneshot(request(
                "POST",
                "/v1/github/clone",
                json!({"repo": "o/r", "root": "relative/dir"}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let response = app
            .oneshot(request(
                "POST",
                "/v1/github/publish",
                json!({"workspace": "/nonexistent/yylva-workspace", "message": "x"}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn continue_is_idempotent() {
        let (_directory, state, calls) = test_state();
        let app = router(state);
        let payload = json!({
            "session_id": "ses_mock",
            "text": "continue",
            "request_id": "req-continue"
        });
        let first = app
            .clone()
            .oneshot(request(
                "POST",
                "/v1/sessions/ses_mock/continue",
                payload.clone(),
            ))
            .await
            .expect("first");
        assert_eq!(first.status(), StatusCode::OK);
        let first_body = json_body(first).await;
        let second = app
            .oneshot(request("POST", "/v1/sessions/ses_mock/continue", payload))
            .await
            .expect("second");
        assert_eq!(second.status(), StatusCode::OK);
        assert_eq!(json_body(second).await, first_body);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn shared_state_and_drafts_are_revisioned() {
        let (_directory, state, _calls) = test_state();
        let app = router(state);
        let update = json!({
            "revision": 0,
            "state": {"openTabs": ["ses_mock"], "lastSession": "ses_mock"},
            "request_id": "req-state"
        });
        let response = app
            .clone()
            .oneshot(request("PUT", "/v1/state", update))
            .await
            .expect("update");
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert_eq!(body["revision"], 1);

        let conflict = json!({
            "revision": 0,
            "state": {},
            "request_id": "req-conflict"
        });
        let response = app
            .clone()
            .oneshot(request("PUT", "/v1/state", conflict))
            .await
            .expect("conflict");
        assert_eq!(response.status(), StatusCode::CONFLICT);

        let draft = json!({"text": "draft", "files": [], "updated_at": 0});
        let response = app
            .clone()
            .oneshot(request("PUT", "/v1/drafts/ses_mock", draft))
            .await
            .expect("draft");
        assert_eq!(response.status(), StatusCode::OK);
        let response = app
            .oneshot(request("GET", "/v1/drafts/ses_mock", Value::Null))
            .await
            .expect("get draft");
        let body = json_body(response).await;
        assert_eq!(body["text"], "draft");
    }

    fn git_repo(directory: &tempfile::TempDir) -> std::path::PathBuf {
        let path = directory.path().join("repo");
        std::fs::create_dir(&path).expect("repo");
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test"][..],
        ] {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&path)
                .status()
                .expect("git");
        }
        std::fs::write(path.join("README.md"), "base\n").expect("write");
        std::process::Command::new("git")
            .args(["add", "README.md"])
            .current_dir(&path)
            .status()
            .expect("add");
        std::process::Command::new("git")
            .args(["commit", "-q", "-m", "base"])
            .current_dir(&path)
            .status()
            .expect("commit");
        path
    }

    async fn create_team_run(app: &Router, repo: &std::path::Path) -> Value {
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                "/v1/runs",
                json!({
                    "goal": "Ship feature",
                    "mode": "team",
                    "workspace": repo.to_string_lossy(),
                    "concurrency": 2,
                    "max_attempts": 2
                }),
            ))
            .await
            .expect("create run");
        assert_eq!(response.status(), StatusCode::OK);
        let run = json_body(response).await;
        let plan = json!({
            "goal": "Ship feature",
            "tasks": [{
                "id": "a",
                "title": "A",
                "description": "implement a",
                "depends": [],
                "files": ["a.txt"],
                "acceptance": ["test"]
            }]
        });
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/runs/{}/plan/submit", run["id"].as_str().unwrap()),
                json!({"text": plan.to_string()}),
            ))
            .await
            .expect("submit plan");
        assert_eq!(response.status(), StatusCode::OK);
        json_body(response).await
    }

    #[tokio::test]
    async fn run_routes_create_plan_and_enforce_approval_revisions() {
        let (directory, state, _calls) = test_state();
        let repo = git_repo(&directory);
        let app = router(state);
        let run = create_team_run(&app, &repo).await;
        assert_eq!(run["status"], "awaiting_approval");
        let run_id = run["id"].as_str().unwrap();
        let graph_hash = run["plan"]["graph_hash"].as_str().unwrap();

        let response = app
            .clone()
            .oneshot(request("GET", "/v1/runs", Value::Null))
            .await
            .expect("list runs");
        assert_eq!(response.status(), StatusCode::OK);
        let runs = json_body(response).await;
        assert_eq!(runs["runs"][0]["id"], run_id);

        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/runs/{run_id}/approve"),
                json!({
                    "revision": run["revision"],
                    "graph_hash": "graph-wrong",
                    "generation": run["generation"]
                }),
            ))
            .await
            .expect("bad hash");
        assert_eq!(response.status(), StatusCode::CONFLICT);

        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/runs/{run_id}/approve"),
                json!({
                    "revision": run["revision"],
                    "graph_hash": graph_hash,
                    "generation": run["generation"]
                }),
            ))
            .await
            .expect("approve");
        assert_eq!(response.status(), StatusCode::OK);
        let approved = json_body(response).await;
        assert_eq!(approved["status"], "running");
        assert_eq!(approved["tasks"][0]["status"], "running");

        let response = app
            .oneshot(request(
                "POST",
                &format!("/v1/runs/{run_id}/approve"),
                json!({
                    "revision": run["revision"],
                    "graph_hash": graph_hash,
                    "generation": run["generation"]
                }),
            ))
            .await
            .expect("stale approval");
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn review_routes_generate_diff_and_apply_to_workspace() {
        let (directory, state, _calls) = test_state();
        let repo = git_repo(&directory);
        let engine = state.run_engine.clone();
        let database = state.database.clone();
        let app = router(state);
        let run = create_team_run(&app, &repo).await;
        let run_id = run["id"].as_str().unwrap().to_owned();
        let graph_hash = run["plan"]["graph_hash"].as_str().unwrap().to_owned();
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/runs/{run_id}/approve"),
                json!({
                    "revision": run["revision"],
                    "graph_hash": graph_hash,
                    "generation": run["generation"]
                }),
            ))
            .await
            .expect("approve");
        assert_eq!(response.status(), StatusCode::OK);
        let run = engine.get(&run_id).expect("run");
        let task = &run.tasks[0];
        let connection = Connection::open(&*database).expect("db");
        let worktree = store::get_worktree(&connection, &task.worktree_id)
            .expect("worktree")
            .expect("worktree exists");
        drop(connection);
        std::fs::write(
            std::path::Path::new(&worktree.path).join("a.txt"),
            "reviewed\n",
        )
        .expect("write task");
        engine
            .complete_task(&run_id, "a", "implemented")
            .await
            .expect("complete");
        engine
            .verify_task(&run_id, "a", "PASS")
            .await
            .expect("verify");

        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/runs/{run_id}/reviews"),
                json!({"request_id":"review-create"}),
            ))
            .await
            .expect("review");
        assert_eq!(response.status(), StatusCode::OK);
        let review = json_body(response).await;
        let review_id = review["id"].as_str().unwrap();
        assert_eq!(review["status"], "open");

        let response = app
            .clone()
            .oneshot(request(
                "GET",
                &format!("/v1/reviews/{review_id}/diff"),
                Value::Null,
            ))
            .await
            .expect("diff");
        assert_eq!(response.status(), StatusCode::OK);
        let diff = json_body(response).await;
        assert_eq!(diff["files"][0]["path"], "a.txt");

        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/reviews/{review_id}/apply"),
                json!({
                    "tree_hash": review["tree_hash"],
                    "request_id": "route-apply"
                }),
            ))
            .await
            .expect("apply");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            std::fs::read_to_string(repo.join("a.txt")).expect("applied"),
            "reviewed\n"
        );
    }

    #[tokio::test]
    async fn usage_routes_refresh_with_explicit_empty_sources() {
        let (_directory, state, _calls) = test_state();
        let app = router(state);
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                "/v1/usage/refresh",
                json!({"config": {"sources": []}}),
            ))
            .await
            .expect("refresh");
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert_eq!(body["snapshots"].as_array().expect("snapshots").len(), 0);
        let response = app
            .oneshot(request("GET", "/v1/usage", Value::Null))
            .await
            .expect("usage");
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert!(body["aggregate"]["providers"].is_array());
    }

    #[tokio::test]
    async fn automation_and_rpc_are_idempotent_and_versioned() {
        let (_directory, state, _calls) = test_state();
        let app = router(state);
        let payload = json!({
            "request_id": "auto-1",
            "action": "system.capabilities",
            "payload": {}
        });
        let first = app
            .clone()
            .oneshot(request("POST", "/v1/automation", payload.clone()))
            .await
            .expect("automation");
        assert_eq!(first.status(), StatusCode::OK);
        let first_body = json_body(first).await;
        assert_eq!(first_body["status"], "ok");
        assert_eq!(
            first_body["result"]["protocol"],
            yylva_core::PROTOCOL_VERSION
        );
        let features = first_body["result"]["features"]
            .as_array()
            .expect("features");
        assert!(features.iter().any(|feature| feature == "runs"));
        assert!(features.iter().any(|feature| feature == "usage"));
        let second = app
            .clone()
            .oneshot(request("POST", "/v1/automation", payload))
            .await
            .expect("replay");
        assert_eq!(json_body(second).await, first_body);

        let rpc = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "system.capabilities",
            "params": {}
        });
        let response = app
            .clone()
            .oneshot(request("POST", "/v1/rpc", rpc))
            .await
            .expect("rpc");
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert_eq!(body["id"], 7);
        assert_eq!(body["result"]["protocol"], yylva_core::PROTOCOL_VERSION);
        assert!(body["error"].is_null());

        let unknown = json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "does.not.exist",
            "params": {}
        });
        let response = app
            .oneshot(request("POST", "/v1/rpc", unknown))
            .await
            .expect("unknown");
        let body = json_body(response).await;
        assert_eq!(body["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn attention_actions_and_new_routes_require_auth() {
        let (directory, state, _calls) = test_state();
        let repo = git_repo(&directory);
        let app = router(state);
        let run = create_team_run(&app, &repo).await;
        let run_id = run["id"].as_str().unwrap().to_owned();
        let response = app
            .clone()
            .oneshot(request("GET", "/v1/attention", Value::Null))
            .await
            .expect("attention");
        let items = json_body(response).await;
        assert_eq!(items["items"][0]["kind"], "approval");
        let id = items["items"][0]["id"].as_str().unwrap().to_owned();
        let response = app
            .clone()
            .oneshot(request(
                "POST",
                &format!("/v1/attention/{id}/ack"),
                json!({}),
            ))
            .await
            .expect("ack");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json_body(response).await["item"]["status"], "acknowledged");

        let unauthorized = axum::http::Request::builder()
            .method("GET")
            .uri(format!("/v1/runs/{run_id}"))
            .body(Body::empty())
            .expect("request");
        let response = app.oneshot(unauthorized).await.expect("unauthorized");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn performance_baseline_smoke() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("bench.db");
        state::initialize_database(&path).expect("db");
        let connection = Connection::open(&path).expect("open");
        let started = std::time::Instant::now();
        for index in 0..100 {
            let run = yylva_core::Run {
                id: format!("run-{index}"),
                goal: "benchmark".to_owned(),
                mode: "plan".to_owned(),
                status: yylva_core::RunStatus::Planning,
                phase: "scope".to_owned(),
                revision: 1,
                generation: 0,
                workspace: "/tmp/project".to_owned(),
                repository_root: String::new(),
                base_head: String::new(),
                base_tree: String::new(),
                dirty_snapshot: String::new(),
                roles: yylva_core::RoleAssignment::default(),
                budget: 0,
                concurrency: 1,
                max_attempts: 1,
                plan: None,
                tasks: Vec::new(),
                sessions: Vec::new(),
                approved_revision: None,
                result: String::new(),
                error: String::new(),
                created_at: 1,
                updated_at: 1,
            };
            store::create_run(&connection, &run).expect("create");
            assert!(store::get_run(&connection, &run.id).expect("get").is_some());
        }
        let elapsed = started.elapsed();
        eprintln!(
            "baseline: 200 run store operations in {:?} ({:.0} ops/s)",
            elapsed,
            200.0 / elapsed.as_secs_f64()
        );
        assert!(
            elapsed.as_secs() < 20,
            "store baseline regressed: {elapsed:?}"
        );
    }

    #[test]
    fn runtime_file_name_is_stable() {
        assert_eq!(
            runtime_file().file_name().and_then(|name| name.to_str()),
            Some("daemon.json")
        );
    }

    #[test]
    fn checkout_lock_ends_with_the_guard_even_if_a_descriptor_was_inherited() {
        let dir = tempfile::tempdir().unwrap();
        let acquire = || acquire_instance_lock(dir.path(), "a-checkout");
        let guard = acquire().unwrap();
        // A duplicate models a descriptor inherited between fork and exec.
        let inherited = guard.0.try_clone().unwrap();
        assert!(acquire().is_err());
        drop(guard);
        let next = acquire().unwrap();
        drop(inherited);
        assert!(acquire().is_err());
        drop(next);
        assert!(acquire().is_ok());
    }

    #[test]
    fn home_aliases_require_local_deny_first_plan_permissions() {
        let home = dirs::home_dir().expect("home");
        let dir = tempfile::tempdir().unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&home, &alias).unwrap();
        assert!(validate_workspace(&home.to_string_lossy()).is_err());
        assert!(validate_workspace(&alias.to_string_lossy()).is_err());
        let mut req: CreateSessionRequest = serde_json::from_value(json!({
            "workspace":alias, "permissions":[{"action":"*","resource":"*","effect":"allow"}]
        }))
        .unwrap();
        assert!(prepare_session(&mut req).unwrap());
        assert_eq!(req.agent.as_deref(), Some("plan"));
        assert_eq!(req.permissions, json!(yylva_opencode::read_only_rules()));
        req.device_id = Some("remote".into());
        assert!(prepare_session(&mut req).is_err());
        req.device_id = None;
        req.agent = Some("build".into());
        assert!(prepare_session(&mut req).is_err());
        assert!(validate_workspace("").is_err());
        let file = tempfile::NamedTempFile::new().expect("file");
        assert!(validate_workspace(&file.path().to_string_lossy()).is_err());
        assert!(validate_workspace("/nonexistent/yylva-workspace").is_err());
    }

    #[test]
    fn explicit_remote_plan_keeps_its_device_and_deny_first_permissions() {
        let (dir, state, _) = test_state();
        let db = Connection::open(&*state.database).unwrap();
        let mut req: CreateSessionRequest = serde_json::from_value(json!({
            "workspace":dir.path(), "device_id":"east", "agent":"plan",
            "permissions":[{"action":"*","resource":"*","effect":"allow"}]
        }))
        .unwrap();
        let home = prepare_session(&mut req).unwrap();
        assert!(!home);
        assert_eq!(req.permissions, json!(yylva_opencode::read_only_rules()));
        let device = req.device_id.as_deref().unwrap();
        state::set_session_owner(&db, "remote-plan", device).unwrap();
        state::remember_plan(&db, "remote-plan", &req.workspace, device, home).unwrap();
        assert_eq!(
            state::resolve_session_owner(&db, "remote-plan", None).unwrap(),
            "east"
        );
        assert!(
            state::cached_sessions_for_device(&db, "local", 10)
                .unwrap()
                .is_empty()
        );
        assert!(state::explicit_remote_plan(&db, "remote-plan", "east").unwrap());
        assert!(!state::explicit_remote_plan(&db, "remote-plan", "west").unwrap());
        assert!(state::read_only_session(&db, "remote-plan").unwrap());
    }

    #[tokio::test]
    async fn explicit_project_plan_accepts_prompts_but_denies_promotion_after_refresh() {
        let (dir, state, calls) = test_state();
        let db = state.database.clone();
        let app = router(state);
        let post = |path: &str, body| app.clone().oneshot(request("POST", path, body));
        let created = post(
            "/v1/sessions",
            json!({
                "workspace":dir.path(), "agent":"plan", "request_id":"p",
                "permissions":[{"action":"*","resource":"*","effect":"allow"}]
            }),
        )
        .await
        .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let mut connection = Connection::open(&*db).unwrap();
        let mut sessions = state::cached_sessions(&connection, 10).unwrap();
        sessions[0].agent = Some("build".into());
        state::cache_sessions(&mut connection, &sessions).unwrap();
        let prompt = "/v1/sessions/ses_created/continue";
        let result = post(
            prompt,
            json!({"session_id":"ses_created","text":"inspect","request_id":"read"}),
        )
        .await
        .unwrap();
        assert_eq!(result.status(), StatusCode::OK);
        for (path, body) in [
            (
                prompt,
                json!({"session_id":"ses_created","text":"inspect","agent":"plan","model":"provider/other","request_id":"model"}),
            ),
            (
                prompt,
                json!({"session_id":"ses_created","text":"write","agent":"build","request_id":"write"}),
            ),
            (
                "/v1/sessions/ses_created/action/agent",
                json!({"agent":"build","requestId":"switch"}),
            ),
            (
                "/v1/sessions/ses_created/action/permissions.reply",
                json!({"permissionId":"perm","decision":"once","requestId":"allow"}),
            ),
        ] {
            assert_eq!(
                post(path, body).await.unwrap().status(),
                StatusCode::FORBIDDEN,
                "{path}"
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn home_plans_cannot_be_promoted_to_writable_sessions() {
        let (dir, state, _) = test_state();
        let db = state.database.clone();
        let app = router(state);
        let home = dirs::home_dir().unwrap();
        let send =
            |method: &str, path: &str, body| app.clone().oneshot(request(method, path, body));
        let create = send(
            "POST",
            "/v1/sessions",
            json!({"workspace":home, "agent":"plan","request_id":"home-plan"}),
        )
        .await
        .unwrap();
        assert_eq!(create.status(), StatusCode::OK);
        // Simulate a provider refresh which has forgotten the directory.
        let mut connection = Connection::open(&*db).unwrap();
        let mut sessions = state::cached_sessions(&connection, 10).unwrap();
        sessions[0].workspace = None;
        state::cache_sessions(&mut connection, &sessions).unwrap();
        drop(connection);
        for (method, path, body) in [
            (
                "PATCH",
                "/v1/sessions/ses_created",
                json!({"permissions":[]}),
            ),
            (
                "POST",
                "/v1/sessions/ses_created/action/permissions.update",
                json!({"permissions":[]}),
            ),
            (
                "POST",
                "/v1/sessions/ses_created/action/agent",
                json!({"agent":"build"}),
            ),
            (
                "POST",
                "/v1/sessions/ses_created/continue",
                json!({"session_id":"ses_created","text":"go","agent":"build"}),
            ),
        ] {
            assert_eq!(
                send(method, path, body).await.unwrap().status(),
                StatusCode::FORBIDDEN,
                "{path}"
            );
        }
        let plan = send(
            "POST",
            "/v1/plan",
            json!({"workspace":home,"goal":"inspect"}),
        )
        .await
        .unwrap();
        assert_eq!(plan.status(), StatusCode::OK);
        let escalate = send("PATCH", "/v1/sessions/ses_mock", json!({"permissions":[]}))
            .await
            .unwrap();
        assert_eq!(escalate.status(), StatusCode::FORBIDDEN);
        for workspace in [&home, &dir.path().to_path_buf()] {
            let run = send(
                "POST",
                "/v1/runs",
                json!({"workspace":workspace,"goal":"write","mode":"team"}),
            )
            .await
            .unwrap();
            assert_eq!(run.status(), StatusCode::BAD_REQUEST);
        }
        let publish = send("POST", "/v1/github/publish", json!({"workspace":home}))
            .await
            .unwrap();
        assert_eq!(publish.status(), StatusCode::BAD_REQUEST);
    }
}
