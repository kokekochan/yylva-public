mod operations;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use yylva_core::encode_component;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("OpenCode service state not found at {0}")]
    StateNotFound(PathBuf),
    #[error("invalid OpenCode service state: {0}")]
    InvalidState(String),
    #[error("invalid OpenCode URL: {0}")]
    InvalidUrl(String),
    #[error("invalid OpenCode command or resource ID")]
    InvalidRequest,
    #[error("OpenCode response exceeded the size limit")]
    TooLarge,
    #[error("OpenCode request failed")]
    Http(#[from] reqwest::Error),
    #[error("OpenCode returned HTTP {status}: {body}")]
    Status { status: u16, body: String },
    #[error("invalid OpenCode response: {0}")]
    Decode(String),
}

pub use yylva_core::{ModelRef, PermissionRule};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionLocation {
    pub directory: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionSpec {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelRef>,
    pub location: SessionLocation,
    pub permissions: Vec<PermissionRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSpec {
    pub id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Value>,
    pub delivery: String,
}

#[derive(Debug, Deserialize)]
struct ServiceState {
    url: String,
    password: String,
}

#[derive(Clone)]
pub struct OpenCodeClient {
    base_url: String,
    password: String,
    auth: AuthMode,
    http: reqwest::Client,
}

impl std::fmt::Debug for OpenCodeClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OpenCodeClient")
            .field("base_url", &self.base_url)
            .field("auth", &self.auth)
            .field("password", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Basic,
    Bearer,
}

fn session_path(session_id: &str, suffix: &str) -> Result<String, Error> {
    if !yylva_core::valid_resource_id(session_id) {
        return Err(Error::InvalidRequest);
    }
    Ok(format!("/api/session/{session_id}{suffix}"))
}

const MAX_RESPONSE: usize = 8 * 1024 * 1024;

async fn bounded_bytes(mut response: reqwest::Response) -> Result<Vec<u8>, Error> {
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Status {
            status: status.as_u16(),
            body: "[redacted]".into(),
        });
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE as u64)
    {
        return Err(Error::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > MAX_RESPONSE - bytes.len() {
            return Err(Error::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn parse_response<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(bytes).map_err(|error| {
        Error::Decode(format!(
            "invalid data at line {} column {}",
            error.line(),
            error.column()
        ))
    })
}

fn with_directory(path: &str, directory: Option<&str>) -> String {
    match directory.filter(|value| !value.is_empty()) {
        Some(directory) => format!("{path}?directory={}", encode_component(directory)),
        None => path.to_owned(),
    }
}

impl OpenCodeClient {
    pub fn new(base_url: impl Into<String>, password: impl Into<String>) -> Result<Self, Error> {
        Self::with_auth(base_url, password, AuthMode::Basic, false)
    }

    pub fn new_remote_basic(
        base_url: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, Error> {
        Self::with_auth(base_url, password, AuthMode::Basic, false)
    }

    pub fn new_bearer(
        base_url: impl Into<String>,
        token: impl Into<String>,
    ) -> Result<Self, Error> {
        Self::with_auth(base_url, token, AuthMode::Bearer, false)
    }

    /// Explicit migration escape hatch for a trusted private network that
    /// cannot provide TLS. Callers must surface a warning to the user.
    pub fn new_remote_basic_allow_http(
        base_url: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, Error> {
        Self::with_auth(base_url, password, AuthMode::Basic, true)
    }

    /// Explicit migration escape hatch for bearer-token HTTP transport.
    pub fn new_bearer_allow_http(
        base_url: impl Into<String>,
        token: impl Into<String>,
    ) -> Result<Self, Error> {
        Self::with_auth(base_url, token, AuthMode::Bearer, true)
    }

    fn with_auth(
        base_url: impl Into<String>,
        credential: impl Into<String>,
        auth: AuthMode,
        allow_remote_http: bool,
    ) -> Result<Self, Error> {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        Self::validate_endpoint(&base_url, allow_remote_http)?;
        Self::build(base_url, credential.into(), auth)
    }

    /// Enforce the same origin policy during pairing and on every connection.
    pub fn validate_endpoint(base_url: &str, allow_remote_http: bool) -> Result<(), Error> {
        // Parsing a base in isolation can discard trailing whitespace that
        // changes the actual request path once "/api/..." is appended.
        if base_url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        {
            return Err(Error::InvalidUrl("invalid OpenCode URL characters".into()));
        }
        let url = Url::parse(base_url).map_err(|error| Error::InvalidUrl(error.to_string()))?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::InvalidUrl(
                "OpenCode URL must not contain credentials, query or fragment".to_owned(),
            ));
        }
        let loopback = matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
        );
        if url.scheme() != "https" && !(url.scheme() == "http" && (loopback || allow_remote_http)) {
            return Err(Error::InvalidUrl(
                "only HTTPS or loopback HTTP OpenCode URLs are allowed".to_owned(),
            ));
        }
        Ok(())
    }

    fn build(base_url: String, credential: String, auth: AuthMode) -> Result<Self, Error> {
        Ok(Self {
            base_url,
            password: credential,
            auth,
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(20))
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }

    fn authorize(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self.auth {
            AuthMode::Basic => request.basic_auth("opencode", Some(&self.password)),
            AuthMode::Bearer => request.bearer_auth(&self.password),
        }
    }

    pub fn from_state_file() -> Result<Self, Error> {
        let path = std::env::var_os("OPENCODE_SERVICE_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("XDG_STATE_HOME")
                    .map(PathBuf::from)
                    .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
                    .unwrap_or_else(|| PathBuf::from(".local/state"))
                    .join("opencode/service.json")
            });
        if !path.is_file() {
            return Err(Error::StateNotFound(path));
        }
        let contents =
            std::fs::read(&path).map_err(|error| Error::InvalidState(error.to_string()))?;
        let state: ServiceState = serde_json::from_slice(&contents)
            .map_err(|error| Error::InvalidState(error.to_string()))?;
        Self::new(state.url, state.password)
    }

    pub async fn health(&self) -> Result<Value, Error> {
        self.request_json(reqwest::Method::GET, "/api/info", None)
            .await
    }

    async fn request_json(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, Error> {
        let mut request = self.authorize(
            self.http
                .request(method, format!("{}{}", self.base_url, path)),
        );
        if let Some(body) = body {
            request = request.json(&body);
        }
        let bytes = bounded_bytes(request.send().await?).await?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        parse_response(&bytes)
    }

    pub async fn list_sessions(&self, limit: u32, cursor: Option<&str>) -> Result<Value, Error> {
        let mut path = format!("/api/session?limit={}", limit.clamp(1, 500));
        if let Some(cursor) = cursor.filter(|value| !value.is_empty()) {
            path.push_str("&cursor=");
            path.push_str(&encode_component(cursor));
        }
        self.request_json(reqwest::Method::GET, &path, None).await
    }

    pub async fn session(&self, session_id: &str) -> Result<Value, Error> {
        self.request_json(reqwest::Method::GET, &session_path(session_id, "")?, None)
            .await
    }

    pub async fn session_messages(
        &self,
        session_id: &str,
        limit: u32,
        order: &str,
    ) -> Result<Value, Error> {
        let order = if order == "asc" { "asc" } else { "desc" };
        self.request_json(
            reqwest::Method::GET,
            &session_path(
                session_id,
                &format!("/message?order={order}&limit={}", limit.clamp(1, 500)),
            )?,
            None,
        )
        .await
    }

    pub async fn continue_session(
        &self,
        session_id: &str,
        text: &str,
        files: &[Value],
    ) -> Result<Value, Error> {
        let mut body = serde_json::json!({ "text": text });
        if !files.is_empty() {
            body["files"] = Value::Array(files.to_vec());
        }
        self.prompt(session_id, body).await
    }

    pub async fn models(&self) -> Result<Value, Error> {
        self.request_json(reqwest::Method::GET, "/api/model", None)
            .await
    }

    pub async fn providers(&self) -> Result<Value, Error> {
        self.request_json(reqwest::Method::GET, "/api/provider", None)
            .await
    }

    pub async fn agents(&self, directory: Option<&str>) -> Result<Value, Error> {
        self.request_json(
            reqwest::Method::GET,
            &with_directory("/api/agent", directory),
            None,
        )
        .await
    }

    pub async fn commands(&self, directory: Option<&str>) -> Result<Value, Error> {
        self.request_json(
            reqwest::Method::GET,
            &with_directory("/api/command", directory),
            None,
        )
        .await
    }

    pub async fn skills(&self, directory: Option<&str>) -> Result<Value, Error> {
        self.request_json(
            reqwest::Method::GET,
            &with_directory("/api/skill", directory),
            None,
        )
        .await
    }

    pub async fn event_stream(&self, types: &[String]) -> Result<reqwest::Response, Error> {
        if types.len() > 128 || !types.iter().all(|kind| yylva_core::valid_resource_id(kind)) {
            return Err(Error::InvalidRequest);
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut url = Url::parse(&format!("{}/api/event", self.base_url))
            .map_err(|_| Error::InvalidRequest)?;
        for kind in types {
            url.query_pairs_mut().append_pair("types", kind);
        }
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            self.authorize(client.get(url)).send(),
        )
        .await
        .map_err(|_| Error::Decode("event stream did not send headers".into()))??;
        if response.status().is_success()
            && !response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next())
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"))
        {
            return Err(Error::Decode("expected an event stream".into()));
        }
        Ok(response)
    }

    pub async fn create_session(&self, spec: &CreateSessionSpec) -> Result<String, Error> {
        let body = serde_json::to_value(spec).map_err(|_| Error::InvalidRequest)?;
        let value = self
            .request_json(reqwest::Method::POST, "/api/session", Some(body))
            .await?;
        operations::check_response(&value)?;
        value["data"]["id"]
            .as_str()
            .filter(|id| yylva_core::valid_resource_id(id))
            .map(str::to_owned)
            .ok_or_else(|| Error::Decode("invalid session ID".into()))
    }

    pub async fn send_prompt(&self, session_id: &str, prompt: &PromptSpec) -> Result<(), Error> {
        let body = serde_json::to_value(prompt).map_err(|_| Error::InvalidRequest)?;
        self.prompt(session_id, body).await.map(|_| ())
    }

    async fn prompt(&self, id: &str, body: Value) -> Result<Value, Error> {
        let value = self
            .request_json(
                reqwest::Method::POST,
                &session_path(id, "/prompt")?,
                Some(body),
            )
            .await?;
        operations::check_response(&value)?;
        // 204 and acknowledgements without a message ID are legal. A present
        // provider ID must be usable as one opaque resource identifier.
        for item in [&value, &value["data"]] {
            if item
                .get("id")
                .is_some_and(|v| !v.as_str().is_some_and(yylva_core::valid_resource_id))
            {
                return Err(Error::Decode("invalid message ID".into()));
            }
        }
        Ok(value)
    }
}

pub fn read_only_rules() -> Vec<PermissionRule> {
    vec![
        PermissionRule::new("*", "*", "deny"),
        PermissionRule::new("read", "*", "allow"),
        PermissionRule::new("glob", "*", "allow"),
        PermissionRule::new("grep", "*", "allow"),
        PermissionRule::new("webfetch", "*", "allow"),
        PermissionRule::new("websearch", "*", "allow"),
        PermissionRule::new("question", "*", "allow"),
        PermissionRule::new("skill", "*", "allow"),
        PermissionRule::new("external_directory", "*", "allow"),
        PermissionRule::new("read", "*.env", "ask"),
        PermissionRule::new("read", "*.env.*", "ask"),
        PermissionRule::new("read", "*.env.example", "allow"),
    ]
}

pub fn plan_prompt(goal: &str) -> String {
    format!(
        "You are a senior planning agent. Produce an implementation plan only.\n\
         Do not edit files or run mutating commands. Inspect the workspace read-only.\n\
         Ask targeted questions about missing goals, scope, constraints and verification. Use prior answers.\n\
         Include approach, ordered steps with file/symbol references, risks and acceptance checks.\n\
         Goal: {goal}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::get, routing::post};
    use serde_json::json;
    use tokio::sync::mpsc;

    async fn spawn_mock() -> (String, mpsc::Receiver<Value>, mpsc::Receiver<Value>) {
        let (session_tx, session_rx) = mpsc::channel(4);
        let (prompt_tx, prompt_rx) = mpsc::channel(4);
        let app = Router::new()
            .route(
                "/api/session",
                post({
                    let session_tx = session_tx.clone();
                    move |Json(body): Json<Value>| {
                        let session_tx = session_tx.clone();
                        async move {
                            session_tx.send(body).await.expect("session receiver");
                            Json(json!({"data": {"id": "ses_test"}}))
                        }
                    }
                })
                .get(|| async {
                    Json(json!({
                        "data": [{"id": "ses_test", "title": "Test", "time": {"updated": 1}}],
                        "cursor": null
                    }))
                }),
            )
            .route(
                "/api/session/ses_test/message",
                get(|| async {
                    Json(json!({"data": [{"id": "msg_1", "type": "user", "text": "hello"}]}))
                }),
            )
            .route(
                "/api/model",
                get(|| async { Json(json!({"data": [{"id": "model", "providerID": "test"}]})) }),
            )
            .route(
                "/api/session/ses_test/prompt",
                post({
                    let prompt_tx = prompt_tx.clone();
                    move |Json(body): Json<Value>| {
                        let prompt_tx = prompt_tx.clone();
                        async move {
                            prompt_tx.send(body).await.expect("prompt receiver");
                            Json(json!({"data": {}}))
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind mock");
        let address = listener.local_addr().expect("mock address");
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve mock");
        });
        (format!("http://{address}"), session_rx, prompt_rx)
    }

    #[test]
    fn read_only_rules_deny_mutations_before_read_allows() {
        let rules = read_only_rules();
        assert_eq!(rules[0], PermissionRule::new("*", "*", "deny"));
        assert!(
            rules
                .iter()
                .any(|rule| rule.action == "read" && rule.effect == "allow")
        );
        assert!(
            !rules
                .iter()
                .any(|rule| rule.action == "shell" && rule.effect == "allow")
        );
        assert!(
            !rules
                .iter()
                .any(|rule| rule.action == "edit" && rule.effect == "allow")
        );
    }

    #[tokio::test]
    async fn plan_session_is_read_only_and_prompt_is_idempotent() {
        let (url, mut session_rx, mut prompt_rx) = spawn_mock().await;
        let client = OpenCodeClient::new(url, "test-password").expect("client");
        let session_id = client
            .create_session(&CreateSessionSpec {
                title: "Test plan".to_owned(),
                model: None,
                location: SessionLocation {
                    directory: "/tmp/project".to_owned(),
                },
                permissions: read_only_rules(),
                agent: Some("plan".to_owned()),
            })
            .await
            .expect("create session");
        assert_eq!(session_id, "ses_test");

        let session_body = session_rx.recv().await.expect("session body");
        assert_eq!(session_body["agent"], "plan");
        assert_eq!(session_body["location"]["directory"], "/tmp/project");
        let permissions = session_body["permissions"].as_array().expect("permissions");
        assert_eq!(permissions[0]["effect"], "deny");
        assert!(!permissions.iter().any(|rule| {
            rule["action"] == "shell" && rule["effect"] == "allow"
                || rule["action"] == "edit" && rule["effect"] == "allow"
        }));

        client
            .send_prompt(
                &session_id,
                &PromptSpec {
                    id: "msg_test_123".to_owned(),
                    text: plan_prompt("Implement nothing"),
                    files: Vec::new(),
                    delivery: "queue".to_owned(),
                },
            )
            .await
            .expect("send prompt");
        let prompt_body = prompt_rx.recv().await.expect("prompt body");
        assert_eq!(prompt_body["id"], "msg_test_123");
        assert_eq!(prompt_body["delivery"], "queue");
        assert!(
            prompt_body["text"]
                .as_str()
                .expect("prompt text")
                .contains("Implement nothing")
        );
    }

    #[tokio::test]
    async fn lists_sessions_messages_and_models() {
        let (url, _session_rx, _prompt_rx) = spawn_mock().await;
        let client = OpenCodeClient::new(url, "test-password").expect("client");

        let sessions = client.list_sessions(25, None).await.expect("sessions");
        assert_eq!(sessions["data"][0]["id"], "ses_test");

        let messages = client
            .session_messages("ses_test", 10, "desc")
            .await
            .expect("messages");
        assert_eq!(messages["data"][0]["text"], "hello");

        let models = client.models().await.expect("models");
        assert_eq!(models["data"][0]["providerID"], "test");
    }

    #[test]
    fn session_ids_are_single_path_segments() {
        assert!(session_path("ses_/../other", "").is_err());
        assert!(session_path("..", "").is_err());
        assert_eq!(
            session_path("ses_1", "/diff").unwrap(),
            "/api/session/ses_1/diff"
        );
        assert_eq!(encode_component("a b"), "a%20b");
    }

    #[test]
    fn non_loopback_http_urls_are_rejected_by_default() {
        let error = OpenCodeClient::new("http://example.com", "pw").expect_err("reject http");
        assert!(matches!(error, Error::InvalidUrl(_)));
        assert!(OpenCodeClient::new_remote_basic("http://example.com", "pw").is_err());
        assert!(OpenCodeClient::new_bearer("http://example.com", "pw").is_err());
        assert!(OpenCodeClient::new("https://example.com", "pw").is_ok());
        assert!(OpenCodeClient::new_remote_basic("https://example.com", "pw").is_ok());
        assert!(OpenCodeClient::new_bearer("https://example.com", "pw").is_ok());
        assert!(OpenCodeClient::new("http://127.0.0.1:4096", "pw").is_ok());
        assert!(OpenCodeClient::new_remote_basic_allow_http("http://example.com", "pw").is_ok());
    }

    #[test]
    fn debug_output_redacts_credentials() {
        let client = OpenCodeClient::new("https://example.com", "super-secret").expect("client");
        let debug = format!("{client:?}");
        assert!(!debug.contains("super-secret"));
        assert!(debug.contains("[redacted]"));
    }
}
