use async_trait::async_trait;
use serde_json::{Value, json};
use std::path::Path;
use yylva_core::{
    ContinueSessionRequest, ContinueSessionResponse, CreateSessionRequest, CreateSessionResponse,
    OpenCodeOperation, SecretStore, SessionAction, SessionListResponse, SessionMessage,
    SessionMessagesResponse, SessionSummary, valid_resource_id,
};
use yylva_opencode::{
    CreateSessionSpec, ModelRef, OpenCodeClient, PromptSpec, SessionLocation, plan_prompt,
    read_only_rules,
};

pub use yylva_core::{BackendError as BackendFailure, BackendPlan, ExecutionBackend};

pub struct OpenCodeBackend;

impl OpenCodeBackend {
    async fn create_planning_session(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: String,
        model: Option<Value>,
    ) -> Result<BackendPlan, BackendFailure> {
        self.ensure_writable()?;
        let client = self.client()?;
        let title = format!("yylva_ plan: {}", goal.chars().take(60).collect::<String>());
        let session_id = client
            .create_session(&CreateSessionSpec {
                title,
                model: model.as_ref().and_then(model_ref),
                location: SessionLocation {
                    directory: workspace.to_string_lossy().into_owned(),
                },
                permissions: read_only_rules(),
                agent: Some("plan".to_owned()),
            })
            .await
            .map_err(|error| BackendFailure::failed(format!("OpenCode: {error}")))?;
        let prompt = PromptSpec {
            id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
            text: prompt,
            files: Vec::new(),
            delivery: "queue".to_owned(),
        };
        if let Err(error) = client.send_prompt(&session_id, &prompt).await {
            return Err(BackendFailure {
                message: format!("OpenCode prompt: {error}"),
                unavailable: false,
                session_id: Some(session_id),
            });
        }
        Ok(BackendPlan { session_id })
    }

    fn client(&self) -> Result<OpenCodeClient, BackendFailure> {
        if self.id() == "none" {
            return Err(BackendFailure::unavailable("OpenCode disabled"));
        }
        OpenCodeClient::from_state_file()
            .map_err(|error| BackendFailure::unavailable(error.to_string()))
    }

    fn ensure_writable(&self) -> Result<(), BackendFailure> {
        if std::env::var("YYLVA_OPENCODE_READ_ONLY").as_deref() == Ok("1") {
            return Err(BackendFailure::failed(
                "this development profile is read-only against OpenCode".to_owned(),
            ));
        }
        Ok(())
    }

    pub(crate) async fn client_for(
        &self,
        device_id: &str,
    ) -> Result<OpenCodeClient, BackendFailure> {
        if self.id() == "none" {
            return Err(BackendFailure::unavailable("OpenCode disabled"));
        }
        if !valid_resource_id(device_id) {
            return Err(BackendFailure::failed("invalid device ID"));
        }
        if device_id == "local" {
            return self.client();
        }
        let path = yylva_core::config_dir().join("devices.json");
        let contents = std::fs::read_to_string(&path)
            .map_err(|error| BackendFailure::unavailable(format!("device config: {error}")))?;
        let devices: Vec<Value> = serde_json::from_str(&contents)
            .map_err(|error| BackendFailure::failed(error.to_string()))?;
        let (device, kind, url) =
            crate::device_pin::checked(&yylva_core::database_file(), &devices, device_id).map_err(
                |_| {
                    BackendFailure::unavailable(
                        "device is unknown or its destination changed. Check pairing.",
                    )
                },
            )?;
        let credential_ref = device
            .get("credentialRef")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let credential = if !credential_ref.is_empty() {
            let store =
                yylva_core::FileSecretStore::new(yylva_core::config_dir().join("secrets.json"));
            store
                .get(credential_ref)
                .await
                .map_err(BackendFailure::unavailable)?
                .unwrap_or_default()
        } else {
            device
                .get("password")
                .or_else(|| device.get("token"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        if url.is_empty() || credential.is_empty() {
            return Err(BackendFailure::unavailable(format!(
                "device {device_id} has no OpenCode URL or credential"
            )));
        }
        let allow_http = device
            .get("allowInsecureHttp")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match kind {
            "lucia" => Err(BackendFailure::unavailable(
                "Legacy device transport was retired. Pair an OpenCode or remote-harness endpoint."
                    .to_owned(),
            )),
            "remote-harness" if allow_http => {
                OpenCodeClient::new_bearer_allow_http(url, credential)
                    .map_err(|error| BackendFailure::unavailable(error.to_string()))
            }
            "remote-harness" => OpenCodeClient::new_bearer(url, credential)
                .map_err(|error| BackendFailure::unavailable(error.to_string())),
            "opencode" if allow_http => {
                OpenCodeClient::new_remote_basic_allow_http(url, credential)
                    .map_err(|error| BackendFailure::unavailable(error.to_string()))
            }
            "opencode" => OpenCodeClient::new_remote_basic(url, credential)
                .map_err(|error| BackendFailure::unavailable(error.to_string())),
            _ => Err(BackendFailure::failed("unsupported device transport")),
        }
    }
}

fn string(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn timestamp(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .or_else(|| value.get(key).and_then(Value::as_u64).map(|v| v as i64))
        .unwrap_or(0)
}

fn opencode_failure(context: &str, error: yylva_opencode::Error) -> BackendFailure {
    let unavailable = matches!(
        &error,
        yylva_opencode::Error::Http(error)
            if error.is_connect() || error.is_timeout() || error.is_request()
    ) || matches!(
        &error,
        yylva_opencode::Error::StateNotFound(_) | yylva_opencode::Error::InvalidState(_)
    );
    BackendFailure {
        message: format!("{context}: {error}"),
        unavailable,
        session_id: None,
    }
}

fn normalize_session(value: &Value) -> SessionSummary {
    let location = value.get("location").unwrap_or(&Value::Null);
    let time = value.get("time").unwrap_or(&Value::Null);
    let model = value.get("model").and_then(|model| {
        if let Some(model) = model.as_str() {
            return Some(model.to_owned());
        }
        let provider = model
            .get("providerID")
            .and_then(Value::as_str)
            .unwrap_or("");
        let id = model
            .get("id")
            .or_else(|| model.get("modelID"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if id.is_empty() {
            None
        } else if provider.is_empty() {
            Some(id.to_owned())
        } else {
            Some(format!("{provider}/{id}"))
        }
    });
    let updated_at = timestamp(time, "updated")
        .max(timestamp(time, "created"))
        .max(timestamp(value, "updatedAt"));
    SessionSummary {
        id: string(value, "id").unwrap_or_default(),
        title: string(value, "title").unwrap_or_default(),
        workspace: string(location, "directory")
            .or_else(|| string(value, "directory"))
            .or_else(|| string(value, "workspace")),
        agent: string(value, "agent"),
        model,
        parent_id: string(value, "parentID").or_else(|| string(value, "parent_id")),
        device_id: "local".to_owned(),
        created_at: timestamp(time, "created"),
        updated_at,
        status: string(value, "status").unwrap_or_else(|| {
            if value
                .get("outcome")
                .is_some_and(|outcome| !outcome.is_null())
            {
                "done".to_owned()
            } else {
                "idle".to_owned()
            }
        }),
    }
}

fn normalize_sessions(value: &Value, device_id: &str) -> SessionListResponse {
    let sessions = value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|session| {
                    let mut summary = normalize_session(session);
                    summary.device_id = device_id.to_owned();
                    summary
                })
                .collect()
        })
        .unwrap_or_default();
    SessionListResponse {
        sessions,
        cursor: string(value, "cursor"),
        revision: 0,
    }
}

fn normalize_messages(value: &Value, session_id: &str) -> SessionMessagesResponse {
    let messages = value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|message| {
                    let raw_role = string(message, "role")
                        .or_else(|| string(message, "type"))
                        .unwrap_or_else(|| "assistant".to_owned());
                    let role = match raw_role.as_str() {
                        "user" | "assistant" | "system" => raw_role,
                        _ => "system".to_owned(),
                    };
                    let text = string(message, "text").or_else(|| {
                        message
                            .get("content")
                            .and_then(Value::as_array)
                            .and_then(|content| {
                                content.iter().find_map(|part| {
                                    if part.get("type").and_then(Value::as_str) == Some("text") {
                                        part.get("text").and_then(Value::as_str).map(str::to_owned)
                                    } else {
                                        None
                                    }
                                })
                            })
                    });
                    let time = message.get("time").unwrap_or(&Value::Null);
                    SessionMessage {
                        id: string(message, "id").unwrap_or_default(),
                        session_id: string(message, "sessionID")
                            .unwrap_or_else(|| session_id.to_owned()),
                        role,
                        text: text.unwrap_or_default(),
                        // Keep the complete provider message for the QML view
                        // model while the daemon owns all API access.
                        parts: message.clone(),
                        created_at: timestamp(time, "created").max(timestamp(message, "createdAt")),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    SessionMessagesResponse {
        messages,
        cursor: string(value, "cursor"),
        revision: 0,
    }
}

pub(crate) fn model_ref(value: &Value) -> Option<ModelRef> {
    if let Some(model) = value.as_str() {
        let (provider, id) = model.split_once('/')?;
        return Some(ModelRef {
            provider_id: provider.to_owned(),
            id: id.to_owned(),
            variant: None,
        });
    }
    serde_json::from_value(value.clone()).ok()
}

pub(crate) fn prompt_receipt(
    request: &ContinueSessionRequest,
    response: &Value,
) -> ContinueSessionResponse {
    let message_id = string(response, "id")
        .or_else(|| response.get("data").and_then(|data| string(data, "id")))
        .unwrap_or_else(|| request.request_id.clone());
    ContinueSessionResponse {
        session_id: request.session_id.clone(),
        message_id,
        status: "queued".to_owned(),
    }
}

fn permission_rules(value: &Value) -> Vec<yylva_opencode::PermissionRule> {
    let mut rules = value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let action = item.get("action")?.as_str()?;
                    let resource = item.get("resource")?.as_str()?;
                    let effect = item.get("effect")?.as_str()?;
                    if !matches!(effect, "allow" | "ask" | "deny") {
                        return None;
                    }
                    Some(yylva_opencode::PermissionRule::new(
                        action, resource, effect,
                    ))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if rules.is_empty() {
        rules.push(yylva_opencode::PermissionRule::new("*", "*", "ask"));
    }
    rules
}

fn execution_permissions(role: &str) -> Value {
    if matches!(role, "verifier" | "orchestrator") {
        serde_json::to_value(read_only_rules()).unwrap_or_else(|_| json!([]))
    } else {
        json!([{"action": "*", "resource": "*", "effect": "allow"}])
    }
}

#[async_trait]
impl ExecutionBackend for OpenCodeBackend {
    fn id(&self) -> &str {
        if std::env::var("YYLVA_BACKEND").as_deref() == Ok("none") {
            "none"
        } else {
            "opencode"
        }
    }

    async fn start_plan(
        &self,
        goal: &str,
        workspace: &Path,
    ) -> Result<BackendPlan, BackendFailure> {
        self.create_planning_session(goal, workspace, plan_prompt(goal), None)
            .await
    }

    async fn start_plan_with_prompt(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: &str,
    ) -> Result<BackendPlan, BackendFailure> {
        self.create_planning_session(goal, workspace, prompt.to_owned(), None)
            .await
    }

    async fn start_plan_with_model(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: Option<&str>,
        model: Option<Value>,
    ) -> Result<BackendPlan, BackendFailure> {
        let prompt = prompt
            .map(str::to_owned)
            .unwrap_or_else(|| plan_prompt(goal));
        self.create_planning_session(goal, workspace, prompt, model)
            .await
    }

    async fn list_sessions(
        &self,
        device_id: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<SessionListResponse, BackendFailure> {
        let value = self
            .client_for(device_id)
            .await?
            .list_sessions(limit, cursor)
            .await
            .map_err(|error| opencode_failure("OpenCode", error))?;
        Ok(normalize_sessions(&value, device_id))
    }

    async fn session_messages(
        &self,
        device_id: &str,
        session_id: &str,
        limit: u32,
        order: &str,
    ) -> Result<SessionMessagesResponse, BackendFailure> {
        let value = self
            .client_for(device_id)
            .await?
            .session_messages(session_id, limit, order)
            .await
            .map_err(|error| opencode_failure("OpenCode", error))?;
        let mut response = normalize_messages(&value, session_id);
        for message in &mut response.messages {
            crate::chat::managed::restore(message);
        }
        Ok(response)
    }

    async fn create_session(
        &self,
        device_id: &str,
        request: &CreateSessionRequest,
    ) -> Result<CreateSessionResponse, BackendFailure> {
        self.ensure_writable()?;
        let workspace = &request.workspace;
        if workspace.trim().is_empty() {
            return Err(BackendFailure::failed(
                "an explicit workspace is required".to_owned(),
            ));
        }
        let mut spec = CreateSessionSpec {
            title: request.title.clone(),
            model: request.model.as_ref().and_then(model_ref),
            location: SessionLocation {
                directory: workspace.to_owned(),
            },
            permissions: permission_rules(&request.permissions),
            agent: request.agent.clone(),
        };
        if spec.title.is_empty() {
            spec.title = "New session".to_owned();
        }
        let session_id = self
            .client_for(device_id)
            .await?
            .create_session(&spec)
            .await
            .map_err(|error| BackendFailure::failed(format!("OpenCode: {error}")))?;
        Ok(CreateSessionResponse {
            session_id,
            status: "created".to_owned(),
        })
    }

    async fn continue_session(
        &self,
        device_id: &str,
        request: &ContinueSessionRequest,
    ) -> Result<ContinueSessionResponse, BackendFailure> {
        self.ensure_writable()?;
        if request.text.trim().is_empty() && request.files.is_empty() {
            return Err(BackendFailure::failed(
                "a prompt or attachment is required".to_owned(),
            ));
        }
        if let Some(model) = request.model.as_ref().and_then(model_ref) {
            self.session_action(
                device_id,
                &request.session_id,
                &SessionAction::Model { model },
            )
            .await?;
        }
        if let Some(agent) = request.agent.as_deref().filter(|agent| !agent.is_empty()) {
            self.session_action(
                device_id,
                &request.session_id,
                &SessionAction::Agent {
                    agent: agent.to_owned(),
                },
            )
            .await?;
        }
        let response = self
            .client_for(device_id)
            .await?
            .continue_session(&request.session_id, &request.text, &request.files)
            .await
            .map_err(|error| BackendFailure::failed(format!("OpenCode prompt: {error}")))?;
        Ok(prompt_receipt(request, &response))
    }

    async fn session_action(
        &self,
        device_id: &str,
        session_id: &str,
        action: &SessionAction,
    ) -> Result<Value, BackendFailure> {
        if !valid_resource_id(session_id) || !action.valid() {
            return Err(BackendFailure::failed("invalid session command"));
        }
        if !action.is_read() {
            self.ensure_writable()?;
        }
        let result = self
            .client_for(device_id)
            .await?
            .session_action(session_id, action)
            .await
            .map_err(|error| opencode_failure("OpenCode", error))?;
        if matches!(
            action,
            SessionAction::Reply { .. } | SessionAction::Interrupt {}
        ) && !crate::opencode::acknowledged(&result)
        {
            return Err(BackendFailure::failed(
                "OpenCode did not confirm the requested operation",
            ));
        }
        Ok(result)
    }

    async fn catalog(
        &self,
        device_id: &str,
        kind: &str,
        directory: Option<&str>,
    ) -> Result<Value, BackendFailure> {
        let client = self.client_for(device_id).await?;
        let result = match kind {
            "models" => client.models().await,
            "providers" => client.providers().await,
            "agents" => client.agents(directory).await,
            "commands" => client.commands(directory).await,
            "skills" => client.skills(directory).await,
            _ => {
                return Err(BackendFailure::failed(format!(
                    "unsupported catalog: {kind}"
                )));
            }
        };
        result.map_err(|error| BackendFailure::failed(error.to_string()))
    }

    async fn server_info(&self, device_id: &str) -> Result<Value, BackendFailure> {
        self.client_for(device_id)
            .await?
            .health()
            .await
            .map_err(|error| BackendFailure::failed(error.to_string()))
    }

    async fn execute_task(
        &self,
        run: &yylva_core::Run,
        task: &yylva_core::Task,
        worktree: &yylva_core::Worktree,
        prompt: &str,
    ) -> Result<yylva_core::RunSession, BackendFailure> {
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
        let model = if role_model.trim().is_empty() {
            None
        } else {
            Some(Value::String(role_model.clone()))
        };
        let request = CreateSessionRequest {
            workspace: worktree.path.clone(),
            title: format!("{}: {}", run.mode, task.title),
            model,
            agent: None,
            device_id: Some("local".to_owned()),
            request_id: format!("task-{}-{}", run.id, task.id),
            // The approved plan authorizes executor mutations inside the
            // isolated worktree. Verifiers and synthesis stay read-only.
            permissions: execution_permissions(&task.role),
        };
        let created = self.create_session("local", &request).await?;
        let prompt_request = ContinueSessionRequest {
            session_id: created.session_id.clone(),
            text: prompt.to_owned(),
            files: Vec::new(),
            model: None,
            agent: None,
            device_id: Some("local".to_owned()),
            request_id: format!("task-prompt-{}-{}-{}", run.id, task.id, task.attempts),
        };
        self.continue_session("local", &prompt_request).await?;
        Ok(yylva_core::RunSession {
            session_id: created.session_id,
            purpose: yylva_core::SessionPurpose::Execute,
            task_id: task.id.clone(),
            attempt: task.attempts,
            generation: run.generation,
            device_id: "local".to_owned(),
            model: String::new(),
            created_at: 0,
        })
    }

    async fn cancel_session(
        &self,
        device_id: &str,
        session_id: &str,
    ) -> Result<(), BackendFailure> {
        self.session_action(device_id, session_id, &SessionAction::Interrupt {})
            .await
            .map(|_| ())
    }

    async fn opencode_operation(
        &self,
        device_id: &str,
        operation: &OpenCodeOperation,
    ) -> Result<Value, BackendFailure> {
        if !operation.valid() {
            return Err(BackendFailure::failed("invalid OpenCode operation"));
        }
        if !operation.is_read() {
            self.ensure_writable()?;
        }
        self.client_for(device_id)
            .await?
            .operation(operation)
            .await
            .map_err(|error| opencode_failure("OpenCode", error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_sessions_and_messages() {
        let sessions = normalize_sessions(
            &json!({
                "data": [{
                    "id": "ses_1",
                    "title": "Test",
                    "location": {"directory": "/tmp/project"},
                    "model": {"providerID": "anthropic", "id": "claude"},
                    "time": {"created": 1, "updated": 2}
                }],
                "cursor": "next"
            }),
            "local",
        );
        assert_eq!(sessions.sessions[0].id, "ses_1");
        assert_eq!(
            sessions.sessions[0].workspace.as_deref(),
            Some("/tmp/project")
        );
        assert_eq!(
            sessions.sessions[0].model.as_deref(),
            Some("anthropic/claude")
        );
        assert_eq!(sessions.sessions[0].updated_at, 2);
        assert_eq!(sessions.cursor.as_deref(), Some("next"));

        let messages = normalize_messages(
            &json!({"data": [{"id": "msg_1", "type": "user", "text": "hello", "time": {"created": 3}}]}),
            "ses_1",
        );
        assert_eq!(messages.messages[0].role, "user");
        assert_eq!(messages.messages[0].text, "hello");
        assert_eq!(messages.messages[0].created_at, 3);
    }

    #[test]
    fn permission_rules_default_to_ask_and_preserve_explicit_policy() {
        let defaults = permission_rules(&Value::Null);
        assert_eq!(defaults.len(), 1);
        assert_eq!(defaults[0].effect, "ask");
        let explicit = permission_rules(&json!([
            {"action": "read", "resource": "*", "effect": "allow"},
            {"action": "edit", "resource": "src/**", "effect": "ask"},
            {"action": "bad", "resource": "*", "effect": "maybe"}
        ]));
        assert_eq!(explicit.len(), 2);
        assert_eq!(explicit[0].effect, "allow");
        assert_eq!(explicit[1].resource, "src/**");
        let verifier = execution_permissions("verifier");
        assert!(
            verifier
                .as_array()
                .expect("rules")
                .iter()
                .any(|rule| rule.get("effect").and_then(Value::as_str) == Some("deny"))
        );
        let executor = execution_permissions("executor");
        assert_eq!(executor[0]["effect"], "allow");
    }

    #[test]
    fn parses_model_references() {
        assert_eq!(
            model_ref(&json!("anthropic/claude")),
            Some(ModelRef {
                provider_id: "anthropic".to_owned(),
                id: "claude".to_owned(),
                variant: None,
            })
        );
    }
}
