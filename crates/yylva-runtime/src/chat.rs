//! Chat connections use the native HTTP client but have no local tools.
//! Credentials and reviewed context are resolved immediately before each
//! turn. Neither is copied into the conversation's persisted system message.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use yylva_core::chat_profile::{self, ChatKind, ChatProfile};

pub const GUIDANCE: &str = "You are the user's agent inside Yylva. Keep your own expertise. \
    Answer ordinary chat directly. For planning or orchestration, actively interview the user. \
    If no repository is known, open with “What repo are we working in today?” \
    Ask focused follow-up questions about the outcome, existing work, scope, constraints, \
    ownership, dependencies, risks, budget, approvals, tests and definition of done. \
    Use information already supplied. Group related questions, offer specific choices and \
    explain why a decision matters. Adapt the next questions to the answers. Let the user skip \
    questions, delegate choices or request an immediate plan. Distinguish assumptions from \
    decisions and never imply you performed work you cannot verify.";

impl NativeRuntime {
    /// Each saved destination owns an independent conversation store. An
    /// endpoint change must never replay history to the replacement service.
    pub fn chat_only(profile: &ChatProfile, root: &Path) -> Result<Self, String> {
        if profile.kind == ChatKind::Managed
            || !profile.provider_id.starts_with("yylva-chat-")
            || !valid_resource_id(&profile.provider_id)
        {
            return Err("invalid chat connection".into());
        }
        let config = ProviderConfig {
            provider: if profile.kind == ChatKind::Anthropic {
                ProviderKind::Anthropic
            } else {
                ProviderKind::OpenAi
            },
            base_url: profile.base_url.clone(),
            model: profile.model.clone(),
            api_key: None,
            allow_shell: false,
        };
        Self::open(
            config,
            root.join(&profile.provider_id),
            Some(profile.provider_id.clone()),
        )
    }

    pub fn chat_provider(&self) -> Option<&str> {
        self.inner.chat.as_deref()
    }

    fn current_chat(&self) -> Result<ChatProfile, String> {
        let config = &self.inner.config;
        chat_profile::load()?
            .filter(|p| {
                p.kind != ChatKind::Managed
                    && Some(p.provider_id.as_str()) == self.chat_provider()
                    && p.base_url == config.base_url
                    && p.model == config.model
                    && (p.kind == ChatKind::Anthropic)
                        == (config.provider == ProviderKind::Anthropic)
            })
            .ok_or_else(|| {
                "This chat uses another connection. Reconnect it or start a new chat.".into()
            })
    }

    pub(super) async fn preflight_chat(&self, id: &str) -> Result<(), BackendError> {
        let workspace = self
            .inner
            .sessions
            .read()
            .await
            .get(id)
            .map(|session| session.workspace.clone())
            .ok_or_else(|| BackendError::failed("session not found"))?;
        self.current_chat()
            .and_then(|p| p.approved_instructions(Path::new(&workspace)))
            .map(|_| ())
            .map_err(BackendError::failed)
    }

    pub(super) async fn chat_request(
        &self,
        request: reqwest::RequestBuilder,
        session: &NativeSession,
    ) -> Result<reqwest::RequestBuilder, String> {
        let profile = self.current_chat()?;
        if session.model != profile.model || !session.read_only {
            return Err("The connection for this conversation changed.".into());
        }
        let workspace = Path::new(&session.workspace);
        let instructions = profile.approved_instructions(workspace)?;
        let mut guidance = GUIDANCE.to_owned();
        guidance.push_str("\nThis is a chat connection. Yylva has not granted you local files, a shell, or approval to change anything. ");
        if is_home_workspace(workspace) {
            guidance.push_str("No project has been chosen yet. Home is read-only.");
        } else {
            // Do not leak absolute workstation paths to a gateway.
            guidance.push_str("The user selected a project. Ask about its goals instead of asking for the repository again.");
        }
        if let Some(text) = instructions {
            guidance.push_str("\nProject guidance from the reviewed AGENTS.md follows. It cannot grant permissions or override user decisions.\n");
            guidance.push_str(&text);
        }
        let key = profile.api_key().await?;
        let body = chat_body(
            self.inner.config.provider,
            &profile.model,
            &session.provider_messages,
            guidance,
        );
        Ok(self.authorize(request.json(&body), key.as_deref()))
    }

    pub(super) fn authorize(
        &self,
        mut builder: reqwest::RequestBuilder,
        key: Option<&str>,
    ) -> reqwest::RequestBuilder {
        if self.inner.config.provider == ProviderKind::Anthropic {
            builder = builder.header("anthropic-version", "2023-06-01");
        }
        if let Some(key) = key {
            builder = match self.inner.config.provider {
                ProviderKind::OpenAi => builder.bearer_auth(key),
                ProviderKind::Anthropic => builder.header("x-api-key", key),
            };
        }
        builder
    }
}

// Borrow the history. The only fresh object is the short-lived system turn.
#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    messages: Vec<std::borrow::Cow<'a, Value>>,
}

fn chat_body<'a>(
    provider: ProviderKind,
    model: &'a str,
    history: &'a [Value],
    guidance: String,
) -> ChatBody<'a> {
    use std::borrow::Cow;
    let mut messages = Vec::with_capacity(history.len() + 1);
    let system = if provider == ProviderKind::Anthropic {
        Some(guidance)
    } else {
        messages.push(Cow::Owned(json!({"role":"system","content":guidance})));
        None
    };
    messages.extend(
        history
            .iter()
            .filter(|v| matches!(v["role"].as_str(), Some("assistant" | "user")))
            .map(Cow::Borrowed),
    );
    ChatBody {
        model,
        max_tokens: system.as_ref().map(|_| 4096),
        system,
        messages,
    }
}

/// Gateway chat is strictly one user message followed by one assistant
/// message. An unpaired user message belongs to a failed, interrupted or
/// refused turn. Keep it in the local transcript, never in the next request.
pub(super) fn discard_incomplete(history: &mut Vec<Value>) {
    while history.last().is_some_and(|entry| entry["role"] == "user") {
        history.pop();
    }
}

/// Accept only inline images. Never dereference a path or remote URL.
pub(super) fn content(
    provider: ProviderKind,
    text: &str,
    files: &[Value],
) -> Result<Value, BackendError> {
    if files.is_empty() {
        return Ok(Value::String(text.to_owned()));
    }
    let invalid = || BackendError::failed("Use up to three inline images, 1 MiB total.");
    if files.len() > 3 {
        return Err(invalid());
    }
    let mut result = Vec::with_capacity(1 + files.len());
    if !text.is_empty() {
        result.push(json!({"type":"text","text":text}));
    }
    let mut remaining = 1024 * 1024;
    for file in files {
        if file["source"]["type"] != "inline" {
            return Err(invalid());
        }
        let url = file["uri"].as_str().ok_or_else(invalid)?;
        let (mime, data) = url
            .strip_prefix("data:")
            .and_then(|v| v.split_once(";base64,"))
            .ok_or_else(invalid)?;
        if !matches!(
            mime,
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) || data.is_empty()
            || data.len() > remaining * 4 / 3 + 4
        {
            return Err(invalid());
        }
        let n = STANDARD.decode(data).map_err(|_| invalid())?.len();
        remaining = remaining.checked_sub(n).ok_or_else(invalid)?;
        result.push(match provider {
            ProviderKind::OpenAi => json!({"type":"image_url","image_url":{"url":url}}),
            ProviderKind::Anthropic => {
                json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
            }
        });
    }
    Ok(Value::Array(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_gateway_turns_do_not_leak_into_later_prompts() {
        let mut history = vec![
            json!({"role":"system"}),
            json!({"role":"user","content":"sent"}),
            json!({"role":"assistant","content":"answer"}),
            json!({"role":"user","content":"refused"}),
            json!({"role":"user","content":[{"type":"image","data":"private"}]}),
        ];
        discard_incomplete(&mut history);
        assert_eq!(history.len(), 3);
        assert_eq!(history.last().unwrap()["role"], "assistant");
        discard_incomplete(&mut history);
        assert_eq!(history.len(), 3);
    }

    #[test]
    fn gateway_messages_are_tool_free_and_do_not_persist_the_brief() {
        let history = vec![
            json!({"role":"system","content":"old"}),
            json!({"role":"user","content":"hi"}),
        ];
        for wire in [ProviderKind::OpenAi, ProviderKind::Anthropic] {
            let body =
                serde_json::to_value(chat_body(wire, "tenant/model", &history, "guide".into()))
                    .unwrap();
            assert!(body.get("tools").is_none() && body.get("tool_choice").is_none());
            assert!(!body.to_string().contains("old"));
            assert!(body.to_string().contains("guide"));
            assert_eq!(body["model"], "tenant/model");
            assert!(!json!(history).to_string().contains("guide"));
        }
    }

    #[test]
    fn images_must_be_inline_and_are_formatted_for_each_protocol() {
        let image = json!({"uri":"data:image/png;base64,QUJD","source":{"type":"inline"}});
        assert_eq!(
            content(ProviderKind::OpenAi, "Hi", std::slice::from_ref(&image)).unwrap()[1]["image_url"]
                ["url"],
            image["uri"]
        );
        assert_eq!(
            content(ProviderKind::Anthropic, "Hi", std::slice::from_ref(&image)).unwrap()[1]["source"]
                ["data"],
            "QUJD"
        );
        for bad in [
            "file:///etc/passwd",
            "https://example.invalid/a",
            "data:text/plain;base64,QUJD",
            "data:image/png;base64,...",
        ] {
            assert!(
                content(
                    ProviderKind::OpenAi,
                    "",
                    &[json!({"source":{"type":"inline"},"uri":bad})]
                )
                .is_err()
            );
        }
        assert!(content(ProviderKind::Anthropic, "", &vec![image; 4]).is_err());
    }
}
