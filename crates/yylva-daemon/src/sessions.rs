//! Authenticated session commands share one policy, owner lookup and journal.
//! Even the short CLI routes enter here before reaching an execution adapter.
use crate::chat::managed::Binding;
use crate::{
    AppState, SessionQuery, authorized, backend_error, error_response, journal, opencode,
    prepare_session, state, unauthorized,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use yylva_core::{
    ContinueSessionRequest, CreateSessionRequest, Draft, SessionAction, valid_resource_id,
};

type Outcome<T> = Result<T, Response>;

fn database(state: &AppState) -> Outcome<Connection> {
    Connection::open(&*state.database).map_err(|_| journal::Failure::Unavailable.into_response())
}

fn invalid() -> Response {
    error_response(StatusCode::BAD_REQUEST, "invalid session command")
}

pub(super) fn device_guard(state: &AppState, id: &str, write: bool) -> Outcome<()> {
    if !valid_resource_id(id) {
        return Err(invalid());
    }
    if id != "local" && state.backend.id() != "opencode" {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "backend does not support remote devices",
        ));
    }
    if write && state.backend.id() == "opencode" && opencode::read_only() {
        return Err(error_response(
            StatusCode::FORBIDDEN,
            "OpenCode is read-only",
        ));
    }
    if write && id != "local" {
        let devices = crate::read_device_values().map_err(|_| {
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "device registry unavailable",
            )
        })?;
        crate::device_pin::checked(&state.database, &devices, id)
            .map_err(|_| error_response(StatusCode::CONFLICT, "check device pairing"))?;
    }
    Ok(())
}

// The owner lookup and an awaited upstream request cannot be one SQLite
// transaction. Claim the destination before the effect, even on a first
// write for a session whose listing has not reached the local cache yet.
fn bind_write(db: &Connection, id: &str, device: &str) -> Outcome<()> {
    match state::claim_session(db, id, device) {
        Ok(true) => Ok(()),
        Ok(false) => Err(error_response(
            StatusCode::CONFLICT,
            "conflicting session owner",
        )),
        Err(_) => Err(journal::Failure::Unavailable.into_response()),
    }
}

pub(super) fn owner(db: &Connection, id: &str, requested: Option<&str>) -> Outcome<String> {
    if !valid_resource_id(id) {
        return Err(invalid());
    }
    state::resolve_session_owner(db, id, requested)
        .map_err(|_| error_response(StatusCode::CONFLICT, "session device could not be verified"))
}

fn read_only(db: &Connection, id: &str) -> Outcome<bool> {
    state::read_only_session(db, id).map_err(|_| {
        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "session policy unavailable",
        )
    })
}

fn read_only_denied() -> Response {
    error_response(StatusCode::FORBIDDEN, "read-only session")
}

fn advance(db: &Connection) -> Result<(), String> {
    state::bump_revision(db).map(|_| ())
}

pub(super) async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut request): Json<CreateSessionRequest>,
) -> Outcome<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized());
    }
    let home_plan = prepare_session(&mut request)
        .map_err(|error| error_response(StatusCode::BAD_REQUEST, error))?;
    let device = request.device_id.as_deref().unwrap_or("local");
    device_guard(&state, device, true)?;
    let db = database(&state)?;
    let intent = match journal::begin(
        &db,
        "session",
        &request.request_id,
        "session.create",
        &request,
    )
    .map_err(IntoResponse::into_response)?
    {
        journal::Start::Replay(value) => return Ok(Json(value)),
        journal::Start::New(intent) => intent,
    };
    let (response, binding) = state
        .begin_chat(device, &request)
        .await
        .map_err(backend_error)?;
    let value = json!(response);
    intent
        .finish(&db, &value, |tx| {
            state::set_session_owner(tx, &response.session_id, device)?;
            if let Some(binding) = &binding {
                binding.save(tx, &response.session_id)?;
            }
            if request.agent.as_deref() == Some("plan") {
                state::remember_plan(
                    tx,
                    &response.session_id,
                    &request.workspace,
                    device,
                    home_plan,
                )?;
            }
            advance(tx)
        })
        .map_err(IntoResponse::into_response)?;
    Ok(Json(value))
}

pub(super) async fn continue_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Json(mut request): Json<ContinueSessionRequest>,
) -> Outcome<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized());
    }
    if request.session_id != session_id {
        return Err(invalid());
    }
    let db = database(&state)?;
    let device = owner(&db, &session_id, request.device_id.as_deref())?;
    device_guard(&state, &device, true)?;
    if read_only(&db, &session_id)? {
        let prompt_only = request.model.is_none()
            && matches!(request.agent.as_deref(), None | Some("" | "plan"))
            && (device == "local"
                || state::explicit_remote_plan(&db, &session_id, &device)
                    .map_err(|_| journal::Failure::Unavailable.into_response())?);
        if !prompt_only {
            return Err(read_only_denied());
        }
        // A prompt must never reconfigure the upstream agent, including
        // when a client redundantly sends "plan".
        request.agent = None;
    }
    let binding = Binding::read(&db, &session_id)
        .map_err(|_| journal::Failure::Unavailable.into_response())?;
    if binding.as_ref().is_some_and(Binding::shared)
        && (request.agent.is_some() || request.model.is_some())
    {
        return Err(error_response(
            StatusCode::CONFLICT,
            "This chat has shared project instructions. Start a new chat for another connection.",
        ));
    }
    request.device_id = Some(device.clone());
    let intent = match journal::begin(
        &db,
        "session",
        &request.request_id,
        "session.continue",
        &request,
    )
    .map_err(IntoResponse::into_response)?
    {
        journal::Start::Replay(value) => return Ok(Json(value)),
        journal::Start::New(intent) => intent,
    };
    bind_write(&db, &session_id, &device)?;
    let response = state
        .prompt_chat(&device, &request, binding.as_ref())
        .await
        .map_err(backend_error)?;
    let value = json!(response);
    intent
        .finish(&db, &value, |tx| {
            if let Some(binding) = binding {
                binding.sent(tx, &session_id)?;
            }
            state::put_draft(
                tx,
                &Draft {
                    session_id,
                    text: String::new(),
                    files: Vec::new(),
                    updated_at: state::now_millis(),
                },
            )?;
            advance(tx)
        })
        .map_err(IntoResponse::into_response)?;
    Ok(Json(value))
}

pub(super) async fn perform(
    state: &AppState,
    id: &str,
    requested: Option<&str>,
    key: &str,
    action: &SessionAction,
) -> Outcome<Value> {
    if !action.valid()
        || matches!(action,SessionAction::Model{model} if crate::chat::reserved(&model.provider_id))
    {
        return Err(invalid());
    }
    let db = database(state)?;
    let device = owner(&db, id, requested)?;
    device_guard(state, &device, !action.is_read())?;
    if !action.allowed_in_plan() && read_only(&db, id)? {
        return Err(read_only_denied());
    }
    if !action.is_read()
        && Binding::read(&db, id)
            .map_err(|_| journal::Failure::Unavailable.into_response())?
            .is_some_and(|chat| !chat.permits(action))
    {
        return Err(error_response(
            StatusCode::CONFLICT,
            "This chat has shared project instructions. Start a new chat for another connection.",
        ));
    }
    let intent = if action.is_read() {
        None
    } else {
        let binding = (&device, id, action);
        match journal::begin(&db, "session", key, "session.action", &binding)
            .map_err(IntoResponse::into_response)?
        {
            journal::Start::Replay(value) => return Ok(value),
            journal::Start::New(intent) => {
                bind_write(&db, id, &device)?;
                Some(intent)
            }
        }
    };
    let value = state
        .conversation(&device, id)
        .await
        .map_err(backend_error)?
        .session_action(&device, id, action)
        .await
        .map_err(backend_error)?;
    if let Some(intent) = intent {
        // Every mutation except fork is consumed as an acknowledgement. Do
        // not cache echoed form answers or a full session as a write receipt.
        let result = if matches!(action, SessionAction::Fork {}) {
            let child = value.get("data").unwrap_or(&value)["id"]
                .as_str()
                .filter(|id| valid_resource_id(id))
                .ok_or_else(|| error_response(StatusCode::BAD_GATEWAY, "no forked session ID"))?;
            json!({"data":{"id":child}})
        } else {
            json!({"ok":true})
        };
        intent
            .finish(&db, &result, |tx| {
                if let Some(child) = result["data"]["id"].as_str() {
                    state::set_session_owner(tx, child, &device)?;
                }
                advance(tx)
            })
            .map_err(IntoResponse::into_response)?;
        return Ok(result);
    }
    Ok(value)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Command {
    device_id: Option<String>,
    #[serde(default)]
    request_id: String,
    #[serde(flatten)]
    fields: Map<String, Value>,
}

impl Command {
    async fn dispatch(mut self, state: &AppState, id: &str, name: String) -> Outcome<Json<Value>> {
        // The URL supplies the action. Duplicate or conflicting body tags
        // cannot change the operation or its read/write classification.
        if self
            .fields
            .insert("action".into(), Value::String(name))
            .is_some()
        {
            return Err(invalid());
        }
        let action: SessionAction =
            serde_json::from_value(Value::Object(self.fields)).map_err(|_| invalid())?;
        perform(
            state,
            id,
            self.device_id.as_deref(),
            &self.request_id,
            &action,
        )
        .await
        .map(Json)
    }
}

pub(super) async fn session_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, name)): Path<(String, String)>,
    Json(payload): Json<Command>,
) -> Outcome<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized());
    }
    payload.dispatch(&state, &id, name).await
}

pub(super) async fn patch_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<Command>,
) -> Outcome<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized());
    }
    let name = match payload.fields.keys().next().map(String::as_str) {
        Some("title") => "rename",
        Some("archived") => "archive",
        Some("permissions") => "permissions.update",
        _ => return Err(invalid()),
    };
    payload.dispatch(&state, &id, name.into()).await
}

pub(super) async fn session_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<SessionQuery>,
) -> Outcome<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized());
    }
    perform(
        &state,
        &id,
        query.device.as_deref(),
        "",
        &SessionAction::Get {},
    )
    .await
    .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeleteQuery {
    device: Option<String>,
    request_id: String,
}

pub(super) async fn delete_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<DeleteQuery>,
) -> Outcome<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized());
    }
    perform(
        &state,
        &id,
        query.device.as_deref(),
        &query.request_id,
        &SessionAction::Delete {},
    )
    .await
    .map(Json)
}
