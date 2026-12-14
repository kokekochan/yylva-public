//! A chat default is a destination, never a fallback or a run model.
//! Keep the validated, display-safe snapshot with the draft and its retries.
use serde_json::Value;
use std::sync::Arc;
use yylva_client::{Client, catalog::Choice};
use yylva_core::{
    ModelRef,
    chat_profile::{self, ChatKind, ChatProfile},
};

pub(super) const CHANGED: &str =
    "Chat connection changed. Restore it in desktop setup or start /new.";
pub(super) const UNAVAILABLE: &str =
    "Saved chat unavailable. Check /setup or choose a model with /model.";

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum Route {
    #[default]
    Ordinary,
    Saved(Arc<ChatProfile>),
    Unavailable,
}

pub(super) fn gateway_provider(provider: &str) -> bool {
    provider
        .trim()
        .to_ascii_lowercase()
        .starts_with("yylva-chat-")
}

pub(super) fn gateway_session(id: &str) -> bool {
    id.starts_with("ses-ychat-")
}

impl Route {
    pub fn load() -> Self {
        match chat_profile::load() {
            Ok(Some(profile)) => Self::Saved(Arc::new(profile)),
            Ok(None) => Self::Ordinary,
            Err(_) => Self::Unavailable,
        }
    }

    pub fn gateway(&self) -> bool {
        matches!(self, Self::Saved(profile) if profile.kind != ChatKind::Managed)
    }

    pub fn model(&self) -> Option<ModelRef> {
        let Self::Saved(profile) = self else {
            return None;
        };
        Some(ModelRef {
            provider_id: profile.provider_id.clone(),
            id: profile.model.clone(),
            variant: None,
        })
    }

    pub fn label_models(&self, entries: &mut Vec<Choice>) {
        entries.retain_mut(|entry| {
            let Some(model) = entry.model.as_ref() else {
                return false;
            };
            if !gateway_provider(&model.provider_id) {
                return true;
            }
            let Self::Saved(profile) = self else {
                return false;
            };
            if !self.gateway() || self.model().as_ref() != Some(model) {
                return false;
            }
            entry.detail = format!("Chat only · {}", profile.display_name);
            true
        });
    }

    // This runs only on the request worker. No profile I/O or catalog calls
    // from the render loop, even when the forest is animated.
    pub fn check(
        &self,
        client: &Client,
        creating: bool,
        images: bool,
        load: fn() -> Route,
    ) -> Result<(), &'static str> {
        let profile = match self {
            Self::Ordinary => None,
            Self::Unavailable => return Err(UNAVAILABLE),
            Self::Saved(profile) => Some(profile.as_ref()),
        };
        if profile.is_some() && (creating || self.gateway()) && load() != *self {
            return Err(CHANGED);
        }
        let managed = profile.filter(|p| p.kind == ChatKind::Managed);
        if images || managed.is_some() {
            let health = client
                .health()
                .map_err(|_| "Cannot confirm the chat service. Try /connect.")?;
            if images && health.backend != "opencode" {
                return Err("Images require the OpenCode chat backend. Draft kept.");
            }
            if managed.is_some_and(|p| health.backend != p.service_id) {
                return Err("Saved chat uses another service. Check /setup or choose /model.");
            }
        }
        if let Some(profile) = profile
            && creating
        {
            let catalog = client
                .get_bounded::<Value>("/v1/catalog/models", 8 * 1024 * 1024)
                .map_err(|_| UNAVAILABLE)?;
            if !available(&catalog, profile) {
                return Err(UNAVAILABLE);
            }
        }
        Ok(())
    }
}

// The picker intentionally projects its rows down to Choice. Check the
// availability flags on the original rows before applying a saved default.
fn available(response: &Value, profile: &ChatProfile) -> bool {
    response["ok"] != false
        && response["success"] != false
        && response["error"].is_null()
        && response
            .get("data")
            .unwrap_or(response)
            .as_array()
            .is_some_and(|rows| {
                rows.iter().any(|row| {
                    row["providerID"] == profile.provider_id
                        && row["id"].as_str().or_else(|| row["modelID"].as_str())
                            == Some(&profile.model)
                        && row["enabled"] != false
                        && row["available"] != false
                        && row["disabled"] != true
                        && (row["type"].is_null() || row["type"] == "chat")
                })
            })
}
