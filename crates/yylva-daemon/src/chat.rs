//! Explicit chat routes are local to the matched daemon. Runs, automation,
//! device pairing, upstream permissions and scheduling keep their backend.
//! A missing saved route must never turn into a request to another provider.
use crate::AppState;
use serde_json::{Value, json};
pub(crate) mod managed;
use managed::Binding;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;
use yylva_core::chat_profile::{self, ChatKind, ChatProfile};
use yylva_core::{
    BackendError, ContinueSessionRequest, ContinueSessionResponse, CreateSessionRequest,
    CreateSessionResponse, ExecutionBackend, ModelRef, SessionAction, SessionListResponse,
};
use yylva_runtime::NativeRuntime;

const GATEWAY: &str = "yylva-chat-";
const SESSION: &str = "ses-ychat-";
const ACCOUNT: &str =
    "This chat belongs to another connection. Start a new chat or restore the original connection.";
type Result<T> = std::result::Result<T, BackendError>;

#[derive(Default)]
pub(crate) struct ChatRoutes {
    gateway: Mutex<Option<Arc<NativeRuntime>>>,
}

pub(crate) fn reserved(model: &str) -> bool {
    model.trim().to_ascii_lowercase().starts_with(GATEWAY)
}

pub(crate) fn direct(model: Option<&Value>) -> bool {
    model.is_some_and(|v| {
        v.as_str()
            .or_else(|| v["providerID"].as_str())
            .is_some_and(reserved)
    })
}

fn selected() -> Result<Option<ChatProfile>> {
    chat_profile::load().map_err(BackendError::failed)
}

fn gateway_for(device: &str) -> Result<Option<ChatProfile>> {
    if device != "local" {
        return Ok(None);
    }
    selected().map(|p| p.filter(|p| p.kind != ChatKind::Managed))
}

fn matches(profile: &ChatProfile, model: &ModelRef) -> bool {
    profile.provider_id == model.provider_id && profile.model == model.id
}

fn missing() -> BackendError {
    BackendError::failed(ACCOUNT)
}

// Some services return 200 even for error envelopes. A UI that checks
// the response before unwrapping data would reject the local route too.
fn reported_error(reply: &Value) -> bool {
    reply["ok"] == false
        || reply
            .get("error")
            .is_some_and(|e| !e.is_null() && e != false && e != "" && e != 0)
}

fn usable_info(reply: &Value) -> bool {
    let data = reply.get("data").unwrap_or(reply);
    data.is_object() && !reported_error(reply) && !reported_error(data)
}

// An unrelated managed service can be unavailable or return an invalid
// catalog. Preserve valid metadata and never let it hide or impersonate a
// configured local destination. Indexing a scalar mutably would panic.
fn insert_route(mut catalog: Value, key: &str, extra: Value) -> Value {
    if reported_error(&catalog) {
        return json!({"data": [extra]});
    }
    let rows = if catalog.is_array() {
        catalog.as_array_mut()
    } else {
        catalog.get_mut("data").and_then(Value::as_array_mut)
    };
    let Some(rows) = rows else {
        return json!({"data": [extra]});
    };
    rows.retain(|v| !v[key].as_str().is_some_and(reserved));
    rows.insert(0, extra);
    catalog
}

impl AppState {
    async fn gateway(&self, profile: &ChatProfile) -> Result<Arc<NativeRuntime>> {
        let mut current = self.chats.gateway.lock().await;
        if let Some(runtime) = &*current
            && runtime.chat_provider() == Some(&profile.provider_id)
        {
            return Ok(runtime.clone());
        }
        let profile = profile.clone();
        let runtime = tokio::task::spawn_blocking(move || {
            NativeRuntime::chat_only(&profile, &yylva_core::state_dir().join("chat-connections"))
        })
        .await
        .map_err(|_| missing())?
        .map_err(|_| missing())?;
        let runtime = Arc::new(runtime);
        *current = Some(runtime.clone());
        Ok(runtime)
    }

    pub(super) async fn conversation(
        &self,
        device: &str,
        id: &str,
    ) -> Result<Arc<dyn ExecutionBackend>> {
        if id.starts_with(SESSION) {
            let profile = gateway_for(device)?.ok_or_else(missing)?;
            return Ok(self.gateway(&profile).await?);
        }
        Ok(self.backend.clone())
    }

    pub(super) async fn begin_chat(
        &self,
        device: &str,
        req: &CreateSessionRequest,
    ) -> Result<(CreateSessionResponse, Option<Binding>)> {
        let model = req.model.as_ref().and_then(crate::backend::model_ref);
        if direct(req.model.as_ref()) {
            let profile = gateway_for(device)?.ok_or_else(missing)?;
            if !model
                .as_ref()
                .is_some_and(|m| matches(&profile, m) && m.variant.is_none())
            {
                return Err(missing());
            }
            // Catch stale approval before the first prompt can be queued.
            profile
                .approved_instructions(Path::new(&req.workspace))
                .map_err(BackendError::failed)?;
            return self
                .gateway(&profile)
                .await?
                .create_session(device, req)
                .await
                .map(|response| (response, None));
        }
        let local = device == "local";
        let active = if local { selected()? } else { None };
        // A new local chat can ask planning questions without a profile.
        // Never attach project text on this path. Leave custom agents,
        // paired devices and explicit overrides of a saved route alone.
        let introductory = local
            && active.is_none()
            && self.backend.id() == "opencode"
            && matches!(req.agent.as_deref(), None | Some("" | "plan"));
        let binding = active
            .filter(|p| {
                p.kind == ChatKind::Managed
                    && p.service_id == self.backend.id()
                    && model.as_ref().is_some_and(|m| matches(p, m))
            })
            .map(|p| Binding::for_profile(p, &req.workspace))
            .transpose()?
            .or_else(|| introductory.then(|| Binding::intro(&req.workspace)));
        let result = self.backend.create_session(device, req).await?;
        if result.session_id.starts_with(SESSION) {
            return Err(missing());
        }
        Ok((result, binding))
    }

    pub(super) async fn prompt_chat(
        &self,
        device: &str,
        req: &ContinueSessionRequest,
        binding: Option<&Binding>,
    ) -> Result<ContinueSessionResponse> {
        if direct(req.model.as_ref()) {
            return Err(missing());
        }
        let backend = self.conversation(device, &req.session_id).await?;
        if req.session_id.starts_with(SESSION) {
            if req.model.is_some() || req.agent.is_some() {
                return Err(missing());
            }
            return backend.continue_session(device, req).await;
        }
        if let Some(binding) = binding {
            return binding.prompt(backend.as_ref(), device, req).await;
        }
        if device == "local" && backend.id() == "native" && req.agent.is_none() {
            // The native runtime reconstructs its system message on every
            // turn. Keep the interview active without persisting it in chat.
            return backend
                .continue_with_guidance(device, req, yylva_runtime::CHAT_GUIDANCE.to_owned())
                .await;
        }
        backend.continue_session(device, req).await
    }

    pub(super) async fn chats(
        &self,
        device: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<SessionListResponse> {
        let base = self.backend.list_sessions(device, limit, cursor).await;
        // Never allow an upstream id to impersonate a local connection.
        if base
            .as_ref()
            .is_ok_and(|r| r.sessions.iter().any(|s| s.id.starts_with(SESSION)))
        {
            return Err(missing());
        }
        if cursor.is_some() {
            return base;
        }
        let Some(profile) = gateway_for(device)? else {
            return base;
        };
        let mut local = self
            .gateway(&profile)
            .await?
            .list_sessions("local", limit, None)
            .await?;
        if let Ok(other) = base {
            local.cursor = other.cursor;
            local.sessions.extend(other.sessions);
            local
                .sessions
                .sort_by_key(|s| std::cmp::Reverse(s.updated_at));
            local.sessions.truncate(limit.clamp(1, 500) as usize);
        }
        Ok(local)
    }

    pub(super) async fn chat_catalog(
        &self,
        device: &str,
        kind: &str,
        directory: Option<&str>,
    ) -> Result<Value> {
        let base = self.backend.catalog(device, kind, directory).await;
        if !matches!(kind, "models" | "providers") {
            return base;
        }
        let Some(profile) = gateway_for(device)? else {
            return base;
        };
        let key = if kind == "models" { "providerID" } else { "id" };
        let extra = if kind == "models" {
            json!({"id": profile.model, "providerID": profile.provider_id, "enabled":true, "type":"chat"})
        } else {
            json!({"id": profile.provider_id, "name":profile.display_name})
        };
        Ok(insert_route(base.unwrap_or_default(), key, extra))
    }

    pub(super) async fn chat_info(&self, device: &str) -> Result<Value> {
        let reply = self.backend.server_info(device).await;
        if !reply.as_ref().is_ok_and(usable_info)
            && let Some(profile) = gateway_for(device)?
        {
            return Ok(json!({"status":"ok","provider":profile.provider_id,"model":profile.model}));
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_availability_survives_empty_and_failed_info_envelopes() {
        for unavailable in [
            Value::Null,
            json!(false),
            json!([]),
            json!({"ok":false}),
            json!({"error":"offline"}),
            json!({"data":null}),
            json!({"data":{"ok":false}}),
        ] {
            assert!(!usable_info(&unavailable));
        }
        assert!(usable_info(&json!({"status":"ok"})));
        assert!(usable_info(
            &json!({"ok":true,"error":null,"data":{"status":"ok"}})
        ));
    }

    #[test]
    fn saved_chat_survives_invalid_catalogs_and_keeps_real_provider_routes() {
        let local = json!({"id":"yylva-chat-a", "name":"My gateway"});
        for invalid in [
            Value::Null,
            json!(true),
            json!("offline"),
            json!({"data":{}}),
            json!({"ok":false,"data":[{"id":"invalid"}]}),
            json!({"error":"offline","data":[]}),
        ] {
            assert_eq!(
                insert_route(invalid, "id", local.clone()),
                json!({"data":[local]})
            );
        }
        let upstream = json!({"data":[{"id":"YYLVA-chat-a"},{"id":"bedrock"}],"cursor":"more"});
        assert_eq!(
            insert_route(upstream, "id", local.clone()),
            json!({"data":[local,{"id":"bedrock"}],"cursor":"more"})
        );
        let model = json!({"providerID":"yylva-chat-a","id":"claude"});
        let bedrock = json!({"providerID":"bedrock","id":"claude"});
        let upstream = json!([{"providerID":"yylva-chat-b","id":"claude"},bedrock]);
        assert_eq!(
            insert_route(upstream, "providerID", model.clone()),
            json!([model, bedrock])
        );
    }

    #[test]
    fn recognize_managed_and_chat_routes_with_similar_model_names() {
        assert!(direct(Some(
            &json!({"providerID":"yylva-chat-a","id":"claude"})
        )));
        assert!(direct(Some(&json!("yylva-chat-b/tenant/model"))));
        assert!(!direct(Some(
            &json!({"providerID":"amazon-bedrock","id":"us.anthropic.claude"})
        )));
        assert!(!direct(Some(&json!("openai/yylva-chat-test"))));
        assert!(!direct(None));
    }
}
