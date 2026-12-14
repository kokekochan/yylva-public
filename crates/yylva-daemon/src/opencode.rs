//! Typed OpenCode session operations. Keep transport, authentication and
//! remote-device lookup in the existing execution backend.

use crate::{AppState, authorized, error_response, journal, sessions, state, unauthorized};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};
use yylva_core::{
    OpenCodeActionResponse, OpenCodeCapabilitiesResponse, OpenCodeOperationStatus, OpenCodeRequest,
    PermissionDecision, SessionAction, valid_resource_id as valid_id,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PermissionReplyRequest {
    request_id: String,
    decision: String,
    permission_id: String,
}

fn unavailable() -> Response {
    error_response(
        StatusCode::NOT_IMPLEMENTED,
        "OpenCode is not configured for this operation",
    )
}

pub(super) fn read_only() -> bool {
    std::env::var("YYLVA_OPENCODE_READ_ONLY").as_deref() == Ok("1")
}

fn support(backend: &str, read_only: bool) -> OpenCodeCapabilitiesResponse {
    let mut res = OpenCodeCapabilitiesResponse {
        backend: backend.into(),
        supported: Vec::new(),
        unsupported: Vec::new(),
    };
    let mut gate = |operation: &str, reason: &str| {
        res.unsupported.push(OpenCodeOperationStatus {
            operation: operation.into(),
            state: "gated".into(),
            reason: reason.into(),
        })
    };
    for name in [
        "sessions",
        "messages",
        "models",
        "providers",
        "agents",
        "diff",
        "permissions",
        "interrupt",
    ] {
        if backend != "opencode" {
            gate(name, "OpenCode is not configured");
        } else if read_only && matches!(name, "permissions" | "interrupt") {
            gate(name, "This profile is read-only");
        } else {
            res.supported.push(name.into());
        }
    }
    gate("share", "External session sharing is disabled");
    gate(
        "tools.list",
        "The adapter does not expose a generic tool list",
    );
    res
}

pub(crate) async fn capabilities(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    Json(support(crate::active_backend(&state), read_only())).into_response()
}

pub(crate) async fn operation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<OpenCodeRequest>,
) -> axum::response::Result<Json<Value>> {
    if !authorized(&headers, &state.token) {
        return Err(unauthorized().into());
    }
    if !valid_id(&req.device_id) || !req.operation.valid() {
        return Err(error_response(StatusCode::BAD_REQUEST, "invalid OpenCode operation").into());
    }
    if state.backend.id() != "opencode" {
        return Err(unavailable().into());
    }
    if !req.operation.is_read() && read_only() {
        return Err(error_response(StatusCode::FORBIDDEN, "OpenCode is read-only").into());
    }
    let db = Connection::open(&*state.database).map_err(|_| journal::Failure::Unavailable)?;
    let intent = if req.operation.is_read() {
        None
    } else {
        match journal::begin(&db, "opencode", &req.request_id, "opencode.operation", &req)? {
            journal::Start::Replay(value) => return Ok(Json(value)),
            journal::Start::New(intent) => Some(intent),
        }
    };
    let value = state
        .backend
        .opencode_operation(&req.device_id, &req.operation)
        .await
        .map_err(crate::backend_error)?;
    if let Some(intent) = intent {
        intent.finish(&db, &value, |tx| {
            if matches!(req.operation, yylva_core::OpenCodeOperation::Import { .. })
                && let Some(id) = value["data"]["id"].as_str()
            {
                state::set_session_owner(tx, id, &req.device_id)?;
            }
            state::bump_revision(tx).map(|_| ())
        })?;
    }
    Ok(Json(value))
}

async fn perform(
    state: &AppState,
    id: &str,
    key: &str,
    action: &SessionAction,
) -> Result<Value, Response> {
    if state.backend.id() != "opencode" {
        return Err(unavailable());
    }
    sessions::perform(state, id, None, key, action).await
}

pub(crate) fn acknowledged(response: &Value) -> bool {
    let data = response.get("data").unwrap_or(response);
    response.get("error").is_none_or(Value::is_null)
        && response["ok"] != false
        && (data == true || (data["ok"] == true && data.get("error").is_none_or(Value::is_null)))
}

async fn write(state: &AppState, session_id: String, key: &str, action: SessionAction) -> Response {
    match perform(state, &session_id, key, &action).await {
        Err(response) => response,
        Ok(_) => {
            let (action, detail) = if matches!(action, SessionAction::Reply { .. }) {
                ("permission.reply", "OpenCode accepted the permission reply")
            } else {
                ("interrupt", "OpenCode acknowledged the interrupt")
            };
            Json(OpenCodeActionResponse {
                ok: true,
                session_id,
                action: action.into(),
                detail: detail.into(),
            })
            .into_response()
        }
    }
}

pub(crate) async fn reply_permission(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Json(req): Json<PermissionReplyRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let decision = match req.decision.as_str() {
        "once" => PermissionDecision::Once,
        "reject" | "deny" => PermissionDecision::Reject,
        _ => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "use once, reject or deny for one pending request",
            );
        }
    };
    if !valid_id(&req.permission_id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid permission ID");
    }
    write(
        &state,
        session_id,
        &req.request_id,
        SessionAction::Reply {
            permission_id: req.permission_id,
            decision,
        },
    )
    .await
}

pub(crate) async fn session_diff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    let value = match perform(&state, &session_id, "", &SessionAction::Diff {}).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let files = value.get("data").unwrap_or(&value);
    if value.get("error").is_some_and(|e| !e.is_null())
        || !files
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_object))
    {
        return error_response(StatusCode::BAD_GATEWAY, "invalid OpenCode session diff");
    }
    Json(json!({"session_id":session_id,"backend":state.backend.id(),"files":files}))
        .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InterruptRequest {
    request_id: String,
}

pub(crate) async fn interrupt(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Json(req): Json<InterruptRequest>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    write(
        &state,
        session_id,
        &req.request_id,
        SessionAction::Interrupt {},
    )
    .await
}

pub(crate) async fn share(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(_): Path<String>,
) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    error_response(
        StatusCode::NOT_IMPLEMENTED,
        "external session sharing is disabled",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capabilities_follow_backend_and_read_only_profile() {
        for id in ["none", "native", "codex"] {
            assert!(support(id, false).supported.is_empty());
        }
        let read = support("opencode", true);
        assert!(read.supported.iter().any(|name| name == "diff"));
        assert!(
            !read
                .supported
                .iter()
                .any(|name| name == "interrupt" || name == "permissions")
        );
        let write = support("opencode", false);
        assert!(write.supported.iter().any(|name| name == "interrupt"));
        assert!(
            write
                .unsupported
                .iter()
                .any(|entry| entry.operation == "share")
        );
    }
    #[test]
    fn identifiers_and_confirmations_fail_closed() {
        for invalid in ["", ".", "..", "%2e", "a/b", "one?two", "x#y", " a "] {
            assert!(!valid_id(invalid));
        }
        for ok in [json!(true), json!({"data":true}), json!({"ok":true})] {
            assert!(acknowledged(&ok));
        }
        for bad in [
            Value::Null,
            json!(false),
            json!({}),
            json!({"ok":false,"data":true}),
            json!({"data":false}),
            json!({"ok":true,"error":"failed"}),
        ] {
            assert!(!acknowledged(&bad));
        }
    }
}
