//! One local chat destination. Provider requests and history belong to the daemon.
//! Only the reviewed AGENTS.md digest is saved, never a copy of the instructions.
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::path::Path;
use url::Url;

mod files;
mod instructions;
mod storage;
use storage::Store;

const INVALID: &str = "Invalid chat settings.";
const CHANGED: &str = "Chat settings changed. Reload the selected connection.";
const REVIEW: &str = "Preview AGENTS.md again for this project and chat connection.";
const PREFIX: &str = "yylva-chat-";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ChatKind {
    Managed,
    Hermes,
    #[serde(rename = "openclaw")]
    OpenClaw,
    Dot,
    #[serde(rename = "openai-compatible")]
    OpenAiCompatible,
    Anthropic,
}

/// Input only. It must never enter a debug log or a response.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatProfileInput {
    pub kind: ChatKind,
    pub model: String,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub service_id: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub project: Option<String>,
    pub digest: Option<String>,
}

/// Safe for display. A gateway gets a fresh provider ID when its route changes.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChatProfile {
    pub kind: ChatKind,
    pub model: String,
    pub service_id: String,
    pub provider_id: String,
    pub base_url: String,
    pub display_name: String,
    pub has_key: bool,
    pub project: Option<String>,
    pub digest: Option<String>,
}

#[derive(Serialize)]
pub struct InstructionPreview {
    pub project: String,
    pub text: String,
    pub digest: String,
}

pub fn load() -> Result<Option<ChatProfile>, String> {
    Ok(Store::local().read()?.profile)
}

pub fn preview(input: ChatProfileInput) -> Result<InstructionPreview, String> {
    Store::local().preview(input)
}

pub fn save(input: ChatProfileInput) -> Result<ChatProfile, String> {
    Store::local().save(input)
}

pub fn clear() -> Result<(), String> {
    Store::local().clear()
}

impl ChatProfile {
    /// A snapshot is not a bearer capability. Check the current saved selection.
    pub async fn api_key(&self) -> Result<Option<String>, String> {
        Store::local().current_key(self)
    }

    /// The caller must pass the selected local session's canonical project root.
    /// A different project gets no text. A stale review requires a fresh preview.
    pub fn approved_instructions(&self, workspace: &Path) -> Result<Option<String>, String> {
        Store::local().instructions(self, workspace)
    }

    fn binding(&self) -> String {
        hash(&(
            self.kind,
            &self.service_id,
            &self.provider_id,
            &self.base_url,
            &self.model,
        ))
    }

    fn same_route(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.model == other.model
            && self.service_id == other.service_id
            && self.base_url == other.base_url
            && (self.kind != ChatKind::Managed || self.provider_id == other.provider_id)
    }
}

fn hash<T: Serialize>(value: &T) -> String {
    let encoded = serde_json::to_vec(value).expect("chat identity contains only strings");
    let mut result = String::with_capacity(64);
    for byte in digest(&SHA256, &encoded).as_ref() {
        write!(result, "{byte:02x}").expect("write to string");
    }
    result
}

fn valid_key(key: &str) -> bool {
    (1..=4096).contains(&key.len()) && key.bytes().all(|c| c.is_ascii_graphic())
}

fn valid_provider(id: &str) -> bool {
    id.strip_prefix(PREFIX)
        .is_some_and(|suffix| suffix.len() == 32 && suffix.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn local(url: &Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
}

fn gateway_url(raw: &str) -> Result<Url, String> {
    const ERROR: &str =
        "Use an HTTPS API base or numeric loopback URL without credentials, query or fragment.";
    if raw.len() > 2048
        || !raw.bytes().all(|c| c.is_ascii_graphic())
        || raw.contains(['\\', '@', '%', '?', '#'])
    {
        return Err(ERROR.into());
    }
    let (_, rest) = raw.split_once("://").ok_or(ERROR)?;
    let authority = rest.split('/').next().ok_or(ERROR)?;
    let url = Url::parse(raw).map_err(|_| ERROR)?;
    let host = url.host_str().ok_or(ERROR)?;
    if !(url.scheme() == "https" || (url.scheme() == "http" && local(&url)))
        || url.port() == Some(0)
        || authority.is_empty()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(ERROR.into());
    }
    // A WHATWG parser accepts aliases such as 127.1, integer IPs and empty
    // userinfo. Require the exact parsed authority and a plain API base path.
    let with_port = format!("{host}:{}", url.port_or_known_default().ok_or(ERROR)?);
    if !(authority.eq_ignore_ascii_case(&with_port)
        || (url.port().is_none() && authority.eq_ignore_ascii_case(host)))
        || (url.domain().is_some()
            && (host.len() > 253
                || host.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })))
        || rest
            .strip_suffix('/')
            .unwrap_or(rest)
            .split('/')
            .skip(1)
            .any(|s| !crate::valid_resource_id(s))
    {
        return Err(ERROR.into());
    }
    Ok(url)
}

impl ChatProfileInput {
    fn selection(&self, current: Option<&ChatProfile>) -> Result<ChatProfile, String> {
        if !(1..=256).contains(&self.model.len())
            || matches!(self.model.as_str(), "." | "..")
            || !self
                .model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.:/~+@".contains(&c))
        {
            return Err("Enter a model ID of up to 256 characters.".into());
        }
        let mut profile = ChatProfile {
            kind: self.kind,
            service_id: self.service_id.clone(),
            model: self.model.clone(),
            provider_id: self.provider_id.clone(),
            base_url: String::new(),
            display_name: String::new(),
            has_key: false,
            project: None,
            digest: None,
        };
        if self.kind == ChatKind::Managed {
            if profile.service_id.is_empty() {
                profile.service_id = "opencode".into();
            }
            if !matches!(profile.service_id.as_str(), "opencode" | "codex" | "native")
                || !crate::valid_resource_id(&self.provider_id)
                || self.provider_id.to_ascii_lowercase().starts_with(PREFIX)
                || !self.base_url.is_empty()
                || !self.api_key.is_empty()
            {
                return Err(
                    "Choose an existing local service and provider without a URL or key.".into(),
                );
            }
            profile.display_name = format!("{} · {}", profile.service_id, profile.provider_id);
        } else {
            if !self.service_id.is_empty() {
                return Err(INVALID.into());
            }
            let url = gateway_url(&self.base_url)?;
            profile.base_url = url.as_str().trim_end_matches('/').to_owned();
            let name = match self.kind {
                ChatKind::Hermes => "Hermes",
                ChatKind::OpenClaw => "OpenClaw",
                ChatKind::Dot => "Dot",
                ChatKind::OpenAiCompatible => "OpenAI-compatible",
                ChatKind::Anthropic => "Anthropic",
                ChatKind::Managed => unreachable!(),
            };
            profile.display_name = format!(
                "{name} · {}",
                &url[url::Position::BeforeHost..url::Position::AfterPort]
            );
            let same = current.filter(|old| profile.same_route(old));
            if !self.provider_id.is_empty()
                && same.is_none_or(|old| old.provider_id != self.provider_id)
            {
                return Err(CHANGED.into());
            }
            profile.provider_id = match same {
                Some(old) => old.provider_id.clone(),
                None => format!("{PREFIX}{}", uuid::Uuid::new_v4().simple()),
            };
        }
        Ok(profile)
    }
}

#[cfg(test)]
mod tests;
