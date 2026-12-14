//! Versioned automation and JSON-RPC dispatch.
//!
//! Transport handlers stay thin: they authenticate and decode, then call this
//! dispatcher. Idempotency keys are journaled through the same operation log
//! used by session state.

use crate::{AppState, state, store};
use serde_json::{Value, json};
use yylva_core::{
    ApplyRequest, AutomationRequest, AutomationResponse, ReviewStatus, RpcError, RpcRequest,
    RpcResponse, RunSpec,
};
use yylva_usage::UsageConfig;

async fn dispatch(state: &AppState, action: &str, payload: Value) -> Result<Value, String> {
    match action {
        "system.capabilities" => {
            let mut features = vec![
                "runs",
                "tasks",
                "approvals",
                "worktrees",
                "reviews",
                "attention",
                "usage",
                "automation",
                "rpc",
                "legacy-usage-export",
            ];
            if state.backend.id() == "native" {
                features.push("native-runtime");
            }
            if crate::github::installed() {
                features.push("github");
            }
            features.push("git");
            let active = crate::active_backend(state);
            let mut capabilities = state.backend.capabilities();
            if active == "none" {
                capabilities.clear();
            }
            if state.ratchet.enabled() {
                features.push("ratchet-read");
            }
            Ok(json!({
                "protocol": yylva_core::PROTOCOL_VERSION,
                "backend": active,
                "features": features,
                "backend_capabilities": capabilities,
            }))
        }
        "runs.list" => {
            let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(100) as u32;
            Ok(json!({"runs": state.run_engine.list(limit)?}))
        }
        "runs.get" => {
            let id = required_str(&payload, "run_id")?;
            Ok(serde_json::to_value(state.run_engine.get(id)?)
                .map_err(|error| error.to_string())?)
        }
        "runs.create" => {
            let spec: RunSpec =
                serde_json::from_value(payload).map_err(|error| error.to_string())?;
            Ok(serde_json::to_value(state.run_engine.create(spec).await?)
                .map_err(|error| error.to_string())?)
        }
        "runs.start_plan" => {
            let id = required_str(&payload, "run_id")?;
            Ok(serde_json::to_value(state.run_engine.start_plan(id).await?)
                .map_err(|error| error.to_string())?)
        }
        "runs.submit_plan" => {
            let id = required_str(&payload, "run_id")?;
            let text = required_str(&payload, "text")?;
            Ok(
                serde_json::to_value(state.run_engine.submit_plan(id, text)?)
                    .map_err(|error| error.to_string())?,
            )
        }
        "runs.approve" => {
            let id = required_str(&payload, "run_id")?;
            let revision = payload
                .get("revision")
                .and_then(Value::as_u64)
                .ok_or_else(|| "revision is required".to_owned())?;
            let graph_hash = required_str(&payload, "graph_hash")?;
            let generation = payload
                .get("generation")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            Ok(serde_json::to_value(
                state
                    .run_engine
                    .approve(id, revision, graph_hash, generation)
                    .await?,
            )
            .map_err(|error| error.to_string())?)
        }
        "runs.schedule" => {
            let id = required_str(&payload, "run_id")?;
            Ok(
                serde_json::to_value(state.run_engine.schedule_ready(id).await?)
                    .map_err(|error| error.to_string())?,
            )
        }
        "runs.complete_task" => {
            let run_id = required_str(&payload, "run_id")?;
            let task_id = required_str(&payload, "task_id")?;
            let text = required_str(&payload, "text")?;
            Ok(serde_json::to_value(
                state
                    .run_engine
                    .complete_task(run_id, task_id, text)
                    .await?,
            )
            .map_err(|error| error.to_string())?)
        }
        "runs.verify_task" => {
            let run_id = required_str(&payload, "run_id")?;
            let task_id = required_str(&payload, "task_id")?;
            let verdict = required_str(&payload, "verdict")?;
            Ok(serde_json::to_value(
                state
                    .run_engine
                    .verify_task(run_id, task_id, verdict)
                    .await?,
            )
            .map_err(|error| error.to_string())?)
        }
        "runs.retry_task" => {
            let run_id = required_str(&payload, "run_id")?;
            let task_id = required_str(&payload, "task_id")?;
            Ok(
                serde_json::to_value(state.run_engine.retry_task(run_id, task_id).await?)
                    .map_err(|error| error.to_string())?,
            )
        }
        "runs.synthesis" => {
            let id = required_str(&payload, "run_id")?;
            let text = required_str(&payload, "text")?;
            Ok(
                serde_json::to_value(state.run_engine.finish_synthesis(id, text).await?)
                    .map_err(|error| error.to_string())?,
            )
        }
        "runs.pause" => {
            let id = required_str(&payload, "run_id")?;
            Ok(serde_json::to_value(state.run_engine.pause(id).await?)
                .map_err(|error| error.to_string())?)
        }
        "runs.resume" => {
            let id = required_str(&payload, "run_id")?;
            Ok(serde_json::to_value(state.run_engine.resume(id).await?)
                .map_err(|error| error.to_string())?)
        }
        "runs.cancel" => {
            let id = required_str(&payload, "run_id")?;
            Ok(serde_json::to_value(state.run_engine.cancel(id).await?)
                .map_err(|error| error.to_string())?)
        }
        "runs.events" => {
            let id = required_str(&payload, "run_id")?;
            let after = payload.get("after").and_then(Value::as_u64).unwrap_or(0);
            let connection =
                rusqlite::Connection::open(&*state.database).map_err(|error| error.to_string())?;
            Ok(json!({"events": store::list_events(&connection, id, after, 500)?}))
        }
        "reviews.list" => {
            let id = required_str(&payload, "run_id")?;
            Ok(json!({"reviews": state.review_engine.list(id)?}))
        }
        "reviews.create" => {
            let id = required_str(&payload, "run_id")?;
            Ok(serde_json::to_value(state.review_engine.create(id).await?)
                .map_err(|error| error.to_string())?)
        }
        "reviews.get" => {
            let id = required_str(&payload, "review_id")?;
            Ok(serde_json::to_value(state.review_engine.get(id)?)
                .map_err(|error| error.to_string())?)
        }
        "reviews.diff" => {
            let id = required_str(&payload, "review_id")?;
            Ok(serde_json::to_value(state.review_engine.diff(id)?)
                .map_err(|error| error.to_string())?)
        }
        "reviews.status" => {
            let id = required_str(&payload, "review_id")?;
            let status: ReviewStatus =
                serde_json::from_value(payload.get("status").cloned().unwrap_or(Value::Null))
                    .map_err(|error| error.to_string())?;
            Ok(
                serde_json::to_value(state.review_engine.update_status(id, status)?)
                    .map_err(|error| error.to_string())?,
            )
        }
        "reviews.apply" => {
            let request: ApplyRequest =
                serde_json::from_value(payload).map_err(|error| error.to_string())?;
            state.review_engine.apply(&request).await
        }
        "reviews.undo" => {
            let id = required_str(&payload, "review_id")?;
            let request_id = payload
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            state.review_engine.undo(id, request_id).await
        }
        "reviews.decline" => {
            let id = required_str(&payload, "review_id")?;
            let request_id = payload
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            state.review_engine.decline(id, request_id).await
        }
        "usage.list" => state.usage_service.list(),
        "usage.refresh" => {
            let config: UsageConfig = match payload.get("config") {
                Some(value) => {
                    serde_json::from_value(value.clone()).map_err(|error| error.to_string())?
                }
                None => crate::usage::UsageService::load_config(),
            };
            state.usage_service.collect(config).await
        }
        "attention.list" => {
            let include_resolved = payload
                .get("include_resolved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let connection =
                rusqlite::Connection::open(&*state.database).map_err(|error| error.to_string())?;
            Ok(json!({"items": store::list_attention(&connection, include_resolved, 200)?}))
        }
        "attention.action" => {
            let id = required_str(&payload, "id")?;
            let action = required_str(&payload, "action")?;
            let connection =
                rusqlite::Connection::open(&*state.database).map_err(|error| error.to_string())?;
            let mut item = store::list_attention(&connection, true, 500)?
                .into_iter()
                .find(|item| item.id == id)
                .ok_or_else(|| "attention item not found".to_owned())?;
            let now = state::now_millis();
            match action {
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
                _ => return Err("unknown attention action".to_owned()),
            }
            store::save_attention(&connection, &item)?;
            Ok(json!({"ok": true, "item": item}))
        }
        other => Err(format!("unknown automation action: {other}")),
    }
}

fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

/// A JSON-RPC envelope ID correlates a response. It may be reused on the
/// next connection and is deliberately never treated as an idempotency key.
pub(super) async fn invoke(
    state: &AppState,
    action: &str,
    key: &str,
    mut payload: Value,
) -> Result<Value, String> {
    if matches!(
        action,
        "system.capabilities"
            | "runs.list"
            | "runs.get"
            | "runs.events"
            | "reviews.list"
            | "reviews.get"
            | "reviews.diff"
            | "usage.list"
            | "attention.list"
    ) {
        return dispatch(state, action, payload).await;
    }
    if !matches!(
        action,
        "runs.create"
            | "runs.start_plan"
            | "runs.submit_plan"
            | "runs.approve"
            | "runs.schedule"
            | "runs.complete_task"
            | "runs.verify_task"
            | "runs.retry_task"
            | "runs.synthesis"
            | "runs.pause"
            | "runs.resume"
            | "runs.cancel"
            | "reviews.create"
            | "reviews.status"
            | "reviews.apply"
            | "reviews.undo"
            | "reviews.decline"
            | "usage.refresh"
            | "attention.action"
    ) {
        return Err(format!("unknown automation action: {action}"));
    }
    if key.trim().is_empty() {
        return Err("request_id is required for a write".into());
    }
    if let Some(fields) = payload.as_object_mut()
        && let Some(nested) = fields.remove("request_id")
        && nested != key
    {
        return Err("conflicting request IDs".into());
    }
    // Apply/undo own a recoverable, tree-aware journal. A second reservation
    // around that call would block reconciliation after a partial checkout.
    if matches!(action, "reviews.apply" | "reviews.undo" | "reviews.decline") {
        let fields = payload
            .as_object_mut()
            .ok_or("a review payload is required")?;
        fields.insert("request_id".into(), json!(key));
        return dispatch(state, action, payload).await;
    }
    crate::journal::run(
        &state.database,
        "automation",
        key,
        &format!("automation.{action}"),
        &payload,
        dispatch(state, action, payload.clone()),
    )
    .await
}

pub async fn execute(state: &AppState, request: AutomationRequest) -> AutomationResponse {
    let result = invoke(state, &request.action, &request.request_id, request.payload).await;
    let (status, result) = match result {
        Ok(value) => ("ok", value),
        Err(error) => ("error", json!({"error":error})),
    };
    AutomationResponse {
        request_id: request.request_id,
        status: status.into(),
        result,
    }
}

pub async fn rpc(state: &AppState, request: RpcRequest) -> RpcResponse {
    let key = request
        .params
        .get("request_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let result = if request.jsonrpc != "2.0" {
        Err("jsonrpc 2.0 is required".into())
    } else {
        invoke(state, &request.method, &key, request.params).await
    };
    match result {
        Ok(result) => RpcResponse {
            jsonrpc: "2.0".to_owned(),
            id: request.id,
            result: Some(result),
            error: None,
        },
        Err(error) => {
            let code = if error.contains("unknown automation action") {
                -32601
            } else if error.contains("is required") {
                -32602
            } else {
                -32000
            };
            RpcResponse {
                jsonrpc: "2.0".to_owned(),
                id: request.id,
                result: None,
                error: Some(RpcError {
                    code,
                    message: error,
                    data: None,
                }),
            }
        }
    }
}
