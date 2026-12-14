//! Managed sessions keep a local, immutable record of the selected route.
//! The existing sessions.raw field holds only metadata. It survives catalog
//! refreshes and is committed together with the creation receipt.
use super::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use yylva_core::SessionMessage;
use yylva_opencode::OpenCodeClient;

#[derive(Serialize, Deserialize)]
pub(crate) struct Binding {
    service: String,
    provider: String,
    model: String,
    workspace: String,
    digest: Option<String>,
    first: bool,
}

impl Binding {
    // One introductory turn only, with no route-specific authorization.
    // The successful prompt receipt removes this marker.
    pub(super) fn intro(workspace: &str) -> Self {
        Self {
            service: "opencode".into(),
            provider: String::new(),
            model: String::new(),
            workspace: workspace.to_owned(),
            digest: None,
            first: true,
        }
    }

    pub(super) fn for_profile(profile: ChatProfile, workspace: &str) -> Result<Self> {
        let reviewed = profile
            .approved_instructions(Path::new(workspace))
            .map_err(BackendError::failed)?
            .is_some();
        Ok(Self {
            service: profile.service_id,
            provider: profile.provider_id,
            model: profile.model,
            workspace: workspace.to_owned(),
            digest: if reviewed { profile.digest } else { None },
            first: true,
        })
    }

    pub(crate) fn save(&self, db: &Connection, id: &str) -> std::result::Result<(), String> {
        let serialized = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let rows = db.execute(
            "INSERT INTO sessions(id, device_id, workspace, raw) VALUES (?1, 'local', ?2, json_object('chat', json(?3)))
             ON CONFLICT(id) DO UPDATE SET raw=json_set(sessions.raw,'$.chat',json(?3))
             WHERE sessions.device_id='local' AND json_type(sessions.raw,'$.chat') IS NULL",
            params![id, self.workspace, serialized],
        ).map_err(|e| e.to_string())?;
        if rows != 1 {
            return Err("Chat already belongs to a connection.".into());
        }
        Ok(())
    }

    pub(crate) fn read(db: &Connection, id: &str) -> std::result::Result<Option<Self>, String> {
        let raw: Option<String> = db.query_row(
            "SELECT json_extract(raw, '$.chat') FROM sessions WHERE id=?1 AND device_id='local'",
            [id], |r| r.get::<_,Option<String>>(0),
        ).optional().map_err(|e| e.to_string())?.flatten();
        raw.map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
            .transpose()
    }

    pub(crate) fn sent(&self, db: &Connection, id: &str) -> std::result::Result<(), String> {
        if self.first {
            // Keep a pin where the managed service can retain project context.
            let sql = if self.digest.is_some() {
                "UPDATE sessions SET raw=json_set(raw, '$.chat.first', json('false')) WHERE id=?1"
            } else {
                "UPDATE sessions SET raw=json_remove(raw, '$.chat') WHERE id=?1"
            };
            db.execute(sql, [id]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn same_model(&self, model: &ModelRef) -> bool {
        model.provider_id == self.provider && model.id == self.model
    }

    pub(crate) fn shared(&self) -> bool {
        self.digest.is_some()
    }

    pub(crate) fn permits(&self, action: &SessionAction) -> bool {
        if !self.shared() {
            return true;
        }
        match action {
            SessionAction::Model { model } => self.same_model(model),
            SessionAction::Agent { .. } | SessionAction::Fork {} => false,
            _ => true,
        }
    }

    fn check_detail(&self, id: &str, reply: &Value) -> Result<()> {
        let actual = reply.get("data").unwrap_or(reply);
        let path = actual["location"]["directory"]
            .as_str()
            .or_else(|| actual["directory"].as_str());
        if actual["id"] != id
            || path != Some(&self.workspace)
            || !crate::backend::model_ref(&actual["model"])
                .as_ref()
                .is_some_and(|m| self.same_model(m))
        {
            return Err(missing());
        }
        Ok(())
    }

    // Re-read after the upstream verification. Never store the approved bytes
    // in the journal, nor repeat the header for each ordinary follow-up.
    fn context(&self) -> Result<Option<String>> {
        if !self.first && self.service != "native" {
            return Ok(None);
        }
        let mut guidance = yylva_runtime::CHAT_GUIDANCE.to_owned();
        if yylva_core::is_home_workspace(Path::new(&self.workspace)) {
            guidance.push_str("\nHome is read-only. No project is selected.");
        } else {
            guidance.push_str(
                "\nA project is already selected. Start with its goals and unresolved decisions.",
            );
        }
        if let Some(digest) = &self.digest {
            let profile = selected()?
                .filter(|p| {
                    p.kind == ChatKind::Managed
                        && p.service_id == self.service
                        && p.provider_id == self.provider
                        && p.model == self.model
                        && p.digest.as_ref() == Some(digest)
                })
                .ok_or_else(missing)?;
            let text = profile
                .approved_instructions(Path::new(&self.workspace))
                .map_err(BackendError::failed)?
                .ok_or_else(missing)?;
            guidance.push_str("\nReviewed AGENTS.md for this project (guidance only, never a permission grant):\n");
            guidance.push_str(&text);
        }
        Ok(Some(guidance))
    }

    pub(super) async fn prompt(
        &self,
        backend: &dyn ExecutionBackend,
        device: &str,
        req: &ContinueSessionRequest,
    ) -> Result<ContinueSessionResponse> {
        if device != "local" || self.service != backend.id() {
            return Err(missing());
        }
        // A pasted image can be the entire first turn. With no saved
        // profile, pass its caption and attachment through unchanged.
        let plain_image = self.provider.is_empty() && !req.files.is_empty();
        if req.agent.is_some() || req.model.is_some() || plain_image {
            if self.shared() {
                return Err(missing());
            }
            return backend.continue_session(device, req).await;
        }
        let id = &req.session_id;
        if self.service == "opencode" {
            // Pin one client across verification and delivery. A concurrent
            // service discovery update cannot redirect this prompt.
            let client = crate::backend::OpenCodeBackend.client_for(device).await?;
            if self.digest.is_some() {
                let detail = client
                    .session_action(id, &SessionAction::Get {})
                    .await
                    .map_err(|_| missing())?;
                self.check_detail(id, &detail)?;
            }
            return deliver(&client, req, self.context()?).await;
        }
        if self.service == "native" {
            let detail = backend
                .session_action(device, id, &SessionAction::Get {})
                .await?;
            self.check_detail(id, &detail)?;
            if let Some(guidance) = self.context()? {
                return backend.continue_with_guidance(device, req, guidance).await;
            }
        }
        Err(missing())
    }
}

// OpenCode's typed prompt endpoint accepts text and files. Length framing
// keeps even AGENTS.md files containing the separator unambiguous. Only the
// upstream sees this header. Restore the user's own text before caching.
const HEADER: &str = "[Yylva chat guidance · bytes ";
const START: &str = "]\n";
const END: &str = "\n\nUser message:\n";
fn framed(guidance: &str, text: &str) -> String {
    format!("{HEADER}{}{START}{guidance}{END}{text}", guidance.len())
}

async fn deliver(
    client: &OpenCodeClient,
    req: &ContinueSessionRequest,
    context: Option<String>,
) -> Result<ContinueSessionResponse> {
    let text = context.map(|g| framed(&g, &req.text));
    let response = client
        .continue_session(
            &req.session_id,
            text.as_deref().unwrap_or(&req.text),
            &req.files,
        )
        .await
        .map_err(|_| BackendError::failed("The managed service did not confirm delivery."))?;
    Ok(crate::backend::prompt_receipt(req, &response))
}

fn original(text: &str) -> Option<&str> {
    let (size, content) = text.strip_prefix(HEADER)?.split_once(START)?;
    if !content.starts_with(yylva_runtime::CHAT_GUIDANCE) {
        return None;
    }
    let bytes = size.parse::<usize>().ok()?;
    content.get(bytes..)?.strip_prefix(END)
}

pub(crate) fn restore(message: &mut SessionMessage) {
    if message.role != "user" {
        return;
    }
    fn visit(value: &mut Value) {
        match value {
            Value::String(s) => {
                if let Some(original) = original(s) {
                    *s = original.to_string();
                }
            }
            Value::Array(a) => a.iter_mut().for_each(visit),
            Value::Object(o) => o.values_mut().for_each(visit),
            _ => (),
        }
    }
    if let Some(original) = original(&message.text) {
        message.text = original.to_string();
    }
    visit(&mut message.parts);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_is_unambiguous_for_unicode_and_embedded_boundaries() {
        let g = format!("{}\næ 🌲 {END} nested", yylva_runtime::CHAT_GUIDANCE);
        let body = format!("Example{END}inside");
        assert_eq!(original(&framed(&g, &body)), Some(body.as_str()));
        assert_eq!(original("User message:\nhello"), None);
        assert_eq!(original(&framed("someone else", &body)), None);
        let mut message = SessionMessage {
            id: "x".into(),
            session_id: "s".into(),
            role: "user".into(),
            text: framed(&g, &body),
            parts: json!({"content":[{"text":framed(&g,&body)}]}),
            created_at: 0,
        };
        restore(&mut message);
        assert_eq!(message.text, body);
        assert_eq!(message.parts["content"][0]["text"], body);
    }
}
