//! Match the daemon's session routes. The two request IDs live with a turn
//! until its receipt arrives. A retry never silently creates a second chat.
use super::{
    editor::Editor,
    route::{self, Route},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use yylva_client::{Client, ratchet::terminal_text};
use yylva_core::{
    ContinueSessionRequest, CreateSessionRequest, ModelRef, SessionAction, SessionMessage,
    SessionSummary, is_home_workspace, valid_resource_id,
};

#[derive(Clone)]
pub(super) struct Target {
    pub workspace: String,
    pub location: String,
    pub device: String,
    pub id: Option<String>,
    pub title: String,
    pub agent: Option<String>,
    pub model: Option<ModelRef>,
    pub images: Option<bool>,
    pub variants: Vec<String>,
    pub home: bool,
    pub route: Route,
}

impl Target {
    pub fn initial(route: Route) -> Self {
        let path = std::env::current_dir()
            .ok()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        Self::project(&path, route)
    }

    pub fn project(path: &Path, route: Route) -> Self {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let home = is_home_workspace(&path);
        let workspace = path.to_str().unwrap_or_default();
        Self {
            workspace: workspace.to_owned(),
            location: crate::screen::local_path(workspace),
            device: "local".into(),
            id: None,
            title: String::new(),
            agent: home.then(|| "plan".to_owned()),
            model: route.model(),
            images: route.gateway().then_some(false),
            variants: vec![],
            home,
            route,
        }
    }

    pub fn resume(summary: SessionSummary, load_route: fn() -> Route) -> Result<Self, String> {
        if !valid_resource_id(&summary.id) || !valid_resource_id(&summary.device_id) {
            return Err("Session has an invalid device or ID.".into());
        }
        let model = summary.model.as_deref().and_then(parse_model);
        let route = if route::gateway_session(&summary.id) {
            if summary.device_id != "local" {
                return Err(route::CHANGED.into());
            }
            let active = load_route();
            if !active.gateway() || active.model() != model {
                return Err(route::CHANGED.into());
            }
            active
        } else {
            if model
                .as_ref()
                .is_some_and(|m| route::gateway_provider(&m.provider_id))
            {
                return Err(route::CHANGED.into());
            }
            Route::Ordinary
        };
        let workspace = summary.workspace.unwrap_or_default();
        let home = summary.device_id == "local"
            && Path::new(&workspace)
                .canonicalize()
                .is_ok_and(|path| is_home_workspace(&path));
        Ok(Self {
            location: if summary.device_id == "local" {
                crate::screen::local_path(&workspace)
            } else {
                terminal_text(&workspace)
            },
            workspace,
            home,
            device: summary.device_id,
            id: Some(summary.id),
            title: summary.title,
            agent: summary.agent,
            model,
            images: route.gateway().then_some(false),
            variants: vec![],
            route,
        })
    }

    pub fn plan(&self) -> bool {
        self.home || self.route.gateway() || self.agent.as_deref() == Some("plan")
    }

    pub fn model_label(&self) -> String {
        match &self.route {
            Route::Saved(p) => return terminal_text(&format!("{} · {}", p.display_name, p.model)),
            Route::Unavailable => return "Saved chat unavailable · /setup".into(),
            Route::Ordinary => {}
        }
        self.model
            .as_ref()
            .map(|m| {
                let variant = m
                    .variant
                    .as_deref()
                    .map(|v| format!(" · {v}"))
                    .unwrap_or_default();
                terminal_text(&format!("{}/{}{variant}", m.provider_id, m.id))
            })
            .unwrap_or_else(|| "Default model".into())
    }

    pub fn creation(&self) -> Result<CreateSessionRequest, String> {
        if self.device != "local" {
            return Err("Open the existing remote session or choose a local workspace.".into());
        }
        if !Path::new(&self.workspace).is_absolute() || self.workspace == "/" {
            return Err("Choose a workspace with /workspace PATH.".into());
        }
        match &self.route {
            Route::Unavailable => return Err(route::UNAVAILABLE.into()),
            Route::Saved(_) if self.route.model() != self.model => {
                return Err(route::CHANGED.into());
            }
            Route::Ordinary
                if self
                    .model
                    .as_ref()
                    .is_some_and(|m| route::gateway_provider(&m.provider_id)) =>
            {
                return Err(route::CHANGED.into());
            }
            _ => {}
        }
        Ok(CreateSessionRequest {
            workspace: self.workspace.clone(),
            title: "Yylva chat".into(),
            model: self.model.as_ref().map(|m| json!(m)),
            agent: if self.home || self.route.gateway() {
                Some("plan".into())
            } else {
                self.agent.clone()
            },
            device_id: Some(self.device.clone()),
            request_id: Uuid::new_v4().to_string(),
            permissions: json!([]),
        })
    }
}

pub(super) fn parse_model(id: &str) -> Option<ModelRef> {
    let (provider, id) = id.split_once('/')?;
    let model = ModelRef {
        provider_id: provider.to_owned(),
        id: id.into(),
        variant: None,
    };
    SessionAction::Model {
        model: model.clone(),
    }
    .valid()
    .then_some(model)
}

pub(super) fn workspace(input: &str, base: &str) -> Result<PathBuf, String> {
    let path = match input {
        "~" => dirs::home_dir().ok_or("Home directory is unavailable.")?,
        s if s.starts_with("~/") => dirs::home_dir()
            .ok_or("Home directory is unavailable.")?
            .join(&s[2..]),
        "" => return Err("Use /workspace PATH to start a local chat.".into()),
        path => Path::new(base).join(path),
    };
    path.canonicalize()
        .ok()
        .filter(|p| p.is_dir() && p.to_str().is_some() && p.parent().is_some())
        .ok_or_else(|| "Choose an existing directory below the filesystem root.".into())
}

#[derive(Clone)]
pub(super) struct Turn {
    pub route: Route,
    pub create: Option<CreateSessionRequest>,
    pub prompt: ContinueSessionRequest,
    pub background: bool,
}

impl Turn {
    pub fn new(target: &Target, editor: &Editor) -> Result<Self, String> {
        let text = editor.text();
        if !editor.images.is_empty() && target.images == Some(false) {
            return Err("Choose a model with image input or /detach.".into());
        }
        if text.trim().is_empty() && editor.images.is_empty() {
            return Err("Type a prompt or paste an image.".into());
        }
        let create = if target.id.is_none() {
            Some(target.creation()?)
        } else {
            None
        };
        let prompt = ContinueSessionRequest {
            session_id: target.id.clone().unwrap_or_default(),
            device_id: Some(target.device.clone()),
            text: if text.trim().is_empty() {
                "Describe this image.".into()
            } else {
                text
            },
            files: editor
                .images
                .iter()
                .map(|image| image.file.clone())
                .collect(),
            // The agent and model were already set at creation. Reconfiguring
            // them on continuation would promote a read-only Plan.
            agent: None,
            model: None,
            request_id: Uuid::new_v4().to_string(),
        };
        Ok(Self {
            route: target.route.clone(),
            create,
            prompt,
            background: false,
        })
    }

    pub fn background(target: &Target, text: &str, name: &str) -> Result<Self, String> {
        if target.route.gateway() {
            return Err("Chat-only connection. Choose a regular model for background jobs.".into());
        }
        if text.trim().is_empty() {
            return Err("Enter a prompt after the command.".into());
        }
        let mut separate = target.clone();
        separate.id = None;
        let mut editor = Editor::default();
        editor.replace(text);
        let mut turn = Self::new(&separate, &editor)?;
        if let Some(create) = &mut turn.create {
            create.title = format!("{}: {}", name, text.chars().take(48).collect::<String>());
        }
        turn.background = true;
        Ok(turn)
    }

    pub fn same_draft(&self, mut other: Self) -> bool {
        other.prompt.request_id.clone_from(&self.prompt.request_id);
        if let (Some(a), Some(b)) = (&self.create, &mut other.create) {
            b.request_id.clone_from(&a.request_id);
        }
        self.background == other.background
            && self.route == other.route
            && self.prompt == other.prompt
            && self.create == other.create
    }

    // Acknowledge creation before continuing. A failed continuation must
    // leave a known session attached, even if the user edits their draft.
    pub fn send_step(&self, client: &Client) -> Result<String, String> {
        if let Some(request) = &self.create {
            let receipt = client.create_session(request)?;
            if !valid_resource_id(&receipt.session_id)
                || route::gateway_session(&receipt.session_id) != self.route.gateway()
            {
                return Err(
                    "Invalid session receipt. Inspect /sessions before sending again.".into(),
                );
            }
            return Ok(receipt.session_id);
        }
        let receipt = client.continue_session(&self.prompt)?;
        if receipt.session_id != self.prompt.session_id || receipt.message_id.is_empty() {
            return Err("Wrong prompt receipt. Inspect /sessions before sending again.".into());
        }
        Ok(receipt.session_id)
    }
}

#[derive(Clone)]
pub(super) struct Action {
    pub id: String,
    pub device: String,
    pub kind: SessionAction,
    key: String,
}

impl Action {
    pub fn new(target: &Target, kind: SessionAction) -> Result<Self, String> {
        if !kind.valid() {
            return Err("Check the command arguments.".into());
        }
        if target.plan() && !kind.allowed_in_plan() {
            return Err("Read-only Plan. Start a project chat with /workspace PATH.".into());
        }
        Ok(Self {
            id: target
                .id
                .clone()
                .ok_or("Send a prompt or resume a session first.")?,
            device: target.device.clone(),
            kind,
            key: Uuid::new_v4().to_string(),
        })
    }

    pub fn send(&self, client: &Client) -> Result<Value, String> {
        let response =
            client.session_action(&self.id, Some(&self.device), &self.kind, &self.key)?;
        if response["ok"] == false || response["success"] == false || !response["error"].is_null() {
            return Err("The daemon did not confirm the action.".into());
        }
        let value = response.get("data").unwrap_or(&response);
        if !self.kind.is_read() {
            if matches!(self.kind, SessionAction::Fork {}) {
                if !value["id"].as_str().is_some_and(valid_resource_id) {
                    return Err("The daemon did not confirm a forked session ID.".into());
                }
            } else if response["ok"] != true {
                return Err("No write receipt from the daemon.".into());
            }
        }
        Ok(response.get("data").cloned().unwrap_or(response))
    }
}

pub(super) fn transcript(
    client: &Client,
    id: &str,
    device: &str,
) -> Result<Vec<SessionMessage>, String> {
    let mut messages = client.session_messages(id, 100, Some(device))?.messages;
    if messages.iter().any(|m| m.session_id != id) {
        return Err("Session mismatch. Keeping the last confirmed transcript.".into());
    }
    messages.reverse();
    messages.sort_by_key(|m| m.created_at);
    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_always_creates_plan_and_continuation_cannot_change_it() {
        let mut target = Target::project(&dirs::home_dir().unwrap(), Route::Ordinary);
        target.agent = Some("build".into());
        target.model = parse_model("p/model");
        let mut editor = Editor::default();
        editor.replace("hello");
        let turn = Turn::new(&target, &editor).unwrap();
        let create = turn.create.as_ref().unwrap();
        assert_eq!(create.agent.as_deref(), Some("plan"));
        assert_eq!(create.device_id.as_deref(), Some("local"));
        assert_eq!(create.model.as_ref().unwrap()["providerID"], "p");
        assert_ne!(create.request_id, turn.prompt.request_id);
        assert_eq!(turn.clone().prompt, turn.prompt);
        assert!(turn.prompt.model.is_none() && turn.prompt.agent.is_none());
        target.device = "another".into();
        assert!(target.creation().is_err());
        target.id = Some("session".into());
        assert!(
            Action::new(
                &target,
                SessionAction::Agent {
                    agent: "build".into()
                }
            )
            .is_err()
        );
    }
}
