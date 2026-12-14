//! Optional Rozenregen scoped reader. No service key, write operation or user-supplied path.
use super::{AppState, authorized, error_response, unauthorized};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, path::PathBuf, sync::Arc, time::Duration};

const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_CURSOR: u64 = (1 << 53) - 1; // Ratchet uses JavaScript safe integers.

#[derive(Clone)]
pub(super) enum Connection {
    Disabled,
    Invalid,
    Configured(Arc<Gateway>),
}

pub(super) struct Gateway {
    endpoint: Url,
    token_path: PathBuf,
    client: Client,
}

impl Connection {
    pub(super) fn from_env() -> Self {
        match (
            std::env::var_os("YYLVA_RATCHET_URL"),
            std::env::var_os("YYLVA_RATCHET_TOKEN_FILE"),
        ) {
            (None, None) => Self::Disabled,
            (Some(url), Some(file)) => Gateway::new(&url.to_string_lossy(), file.into())
                .map(|gateway| Self::Configured(Arc::new(gateway)))
                .unwrap_or(Self::Invalid),
            _ => Self::Invalid,
        }
    }

    pub(super) fn enabled(&self) -> bool {
        matches!(self, Self::Configured(_))
    }
}

fn read_token(path: PathBuf) -> Option<String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 128 {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 {
            return None;
        }
    }
    let mut raw = String::new();
    file.take(129).read_to_string(&mut raw).ok()?;
    let token = raw.trim_end_matches(['\r', '\n']);
    let suffix = token.strip_prefix("rtk_")?;
    ((20..=100).contains(&suffix.len())
        && suffix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then(|| token.to_owned())
}

enum ReadOp {
    Status,
    Runs,
    Show(String),
    Events(String, u64),
    Decisions,
}

impl ReadOp {
    fn valid(&self) -> bool {
        let id = match self {
            Self::Events(_, after) if *after > MAX_CURSOR => return false,
            Self::Events(id, _) | Self::Show(id) => id,
            _ => return true,
        };
        !id.is_empty() && id.len() <= 256 && id.trim() == id && !id.chars().any(char::is_control)
    }

    fn request(&self) -> (&'static str, Value) {
        match self {
            Self::Status => ("status_summary", json!({})),
            Self::Runs => ("list_runs", json!({"limit":50})),
            Self::Show(id) => ("get_run", json!({"runId":id})),
            Self::Events(id, after) => ("events", json!({"runId":id,"since_event_id":after})),
            Self::Decisions => ("pending_decisions", json!({})),
        }
    }

    fn accepts(&self, body: &Value) -> bool {
        match self {
            Self::Status => {
                body["projects"].is_array()
                    && body["active_runs"].is_array()
                    && body["pending_decisions"].is_u64()
                    && body["waiting_workflows"].is_u64()
            }
            Self::Runs => body["runs"]
                .as_array()
                .is_some_and(|runs| runs.iter().all(|r| r["run_id"].is_string())),
            Self::Show(id) => body["run"]["run_id"] == *id,
            Self::Events(id, after) => {
                let Some(events) = body["events"].as_array() else {
                    return false;
                };
                let mut cursor = *after;
                for event in events {
                    let Some(next) = event["id"].as_u64() else {
                        return false;
                    };
                    if next <= cursor || next > MAX_CURSOR || event["run_id"] != *id {
                        return false;
                    }
                    cursor = next;
                }
                body["last_event_id"] == cursor
                    && body["has_more"]
                        .as_bool()
                        .is_some_and(|more| !more || cursor > *after)
            }
            Self::Decisions => body["commands"].is_array() && body["workflows"].is_array(),
        }
    }
}

type Failure = (StatusCode, &'static str);
const INVALID: Failure = (StatusCode::BAD_GATEWAY, "Invalid Ratchet response");
const OFFLINE: Failure = (StatusCode::BAD_GATEWAY, "Ratchet unavailable");
const DENIED: Failure = (StatusCode::FORBIDDEN, "Ratchet access denied");

impl Gateway {
    fn new(raw: &str, token_path: PathBuf) -> Option<Self> {
        let endpoint = Url::parse(raw).ok()?;
        let local = endpoint
            .host_str()?
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
        if !(endpoint.scheme() == "https" || (endpoint.scheme() == "http" && local))
            || endpoint.path() != "/"
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || !token_path.is_absolute()
        {
            return None;
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(4))
            .build()
            .ok()?;
        Some(Self {
            endpoint,
            token_path,
            client,
        })
    }

    async fn read(&self, op: ReadOp) -> Result<Value, Failure> {
        let path = self.token_path.clone();
        let token = tokio::task::spawn_blocking(move || read_token(path))
            .await
            .ok()
            .flatten()
            .ok_or((
                StatusCode::SERVICE_UNAVAILABLE,
                "Ratchet token file unavailable or invalid",
            ))?;
        let (name, args) = op.request();
        let mut url = self.endpoint.clone();
        url.set_path(&format!("/remote/v1/{name}"));
        let mut response = self
            .client
            .post(url)
            .bearer_auth(&token)
            .json(&args)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        let status = response.status();
        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(DENIED),
            StatusCode::TOO_MANY_REQUESTS => return Err((status, "Ratchet rate limit exceeded")),
            StatusCode::OK | StatusCode::BAD_REQUEST => (),
            _ => return Err(OFFLINE),
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
            if chunk.len() > MAX_BODY - bytes.len() {
                return Err(INVALID);
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if status == StatusCode::BAD_REQUEST {
            return Err(match body["error"].as_str() {
                Some("Unauthorized.") => DENIED,
                Some("Run not found.") => (StatusCode::NOT_FOUND, "Ratchet run not found"),
                _ => INVALID,
            });
        }
        if !op.accepts(&body) || body.to_string().contains(&token) {
            return Err(INVALID);
        }
        Ok(body)
    }
}

async fn read(state: AppState, headers: HeaderMap, op: ReadOp) -> Response {
    if !authorized(&headers, &state.token) {
        return unauthorized();
    }
    if !op.valid() {
        return error_response(StatusCode::BAD_REQUEST, "Invalid Ratchet run ID or cursor");
    }
    let result = match &state.ratchet {
        Connection::Configured(gateway) => gateway.read(op).await,
        Connection::Disabled => Err((StatusCode::SERVICE_UNAVAILABLE, "Ratchet disabled")),
        Connection::Invalid => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "Invalid Ratchet configuration",
        )),
    };
    match result {
        Ok(value) => ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response(),
        Err((status, message)) => error_response(status, message),
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Cursor {
    #[serde(default)]
    after: u64,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/ratchet/status",
            get(|State(s), h| read(s, h, ReadOp::Status)),
        )
        .route(
            "/v1/ratchet/runs",
            get(|State(s), h| read(s, h, ReadOp::Runs)),
        )
        .route(
            "/v1/ratchet/runs/{id}",
            get(|State(s), h, Path(id)| read(s, h, ReadOp::Show(id))),
        )
        .route(
            "/v1/ratchet/runs/{id}/events",
            get(|State(s), h, Path(id), Query(q): Query<Cursor>| {
                read(s, h, ReadOp::Events(id, q.after))
            }),
        )
        .route(
            "/v1/ratchet/decisions",
            get(|State(s), h| read(s, h, ReadOp::Decisions)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[test]
    fn only_connect_to_trusted_origin_shapes() {
        let valid = |url| Gateway::new(url, PathBuf::from("/tmp/token")).is_some();
        assert!(valid("http://[::1]:2222"));
        assert!(valid("http://127.0.0.1:99/"));
        assert!(valid("https://ratchet.example"));
        for url in [
            "http://ratchet.example",
            "https://u:p@ratchet.example",
            "https://ratchet.example/api",
            "https://ratchet.example?token=bad",
            "file:///tmp/test",
        ] {
            assert!(!valid(url), "{url}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn private_file_required_and_rechecked_after_rotation() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("token");
        let value = format!("rtk_{}", "z".repeat(36));
        std::fs::write(&file, &value).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_token(file.clone()).is_none());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_token(file.clone()), Some(value));
        let link = tmp.path().join("link");
        symlink(&file, &link).unwrap();
        assert!(read_token(link).is_none());
        std::fs::write(&file, "service key").unwrap();
        assert!(read_token(file).is_none());
    }

    #[test]
    fn v9_gateway_contract_and_cursor_isolation() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/protocol-v9.json")).unwrap();
        // This fixture records the v9 introduction of the read-only bridge.
        assert_eq!(fixture["protocol"], 9);
        assert!(ReadOp::Status.accepts(&fixture["status"]));
        assert!(ReadOp::Runs.accepts(&fixture["runs"]));
        assert!(ReadOp::Decisions.accepts(&fixture["decisions"]));
        assert!(ReadOp::Show("run1".into()).accepts(&fixture["show"]));
        assert!(!ReadOp::Show("other".into()).accepts(&fixture["show"]));
        let page = &fixture["events"];
        assert!(ReadOp::Events("run1".into(), 10).accepts(page));
        assert!(!ReadOp::Events("run1".into(), 11).accepts(page));
        assert!(!ReadOp::Events("other".into(), 0).accepts(page));
        assert!(
            !ReadOp::Events("run1".into(), 11)
                .accepts(&json!({"events":[],"last_event_id":11,"has_more":true}))
        );
    }

    #[tokio::test]
    async fn scoped_transport_never_follows_redirects_or_relays_upstream_secrets() {
        use axum::{response::Redirect, routing::post};
        let token = format!("rtk_{}", "s".repeat(32));
        let secret = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(secret.path(), &token).unwrap();
        let server = Router::new()
            .route(
                "/remote/v1/events",
                post(|headers: HeaderMap, Json(args): Json<Value>| async move {
                    assert!(headers.contains_key(header::AUTHORIZATION));
                    assert_eq!(args, json!({"runId":"run1","since_event_id":8}));
                    Json(json!({"events":[],"last_event_id":8,"has_more":false}))
                }),
            )
            .route(
                "/remote/v1/list_runs",
                post(
                    move || async move { Json(json!({"runs":[{"run_id":"run1","brief":token}]})) },
                ),
            )
            .route(
                "/remote/v1/get_run",
                post(|| async { Redirect::temporary("/remote/v1/status_summary") }),
            )
            .route(
                "/remote/v1/status_summary",
                post(|| async { StatusCode::TOO_MANY_REQUESTS }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gateway = Gateway::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            secret.path().into(),
        )
        .unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let events = gateway
            .read(ReadOp::Events("run1".into(), 8))
            .await
            .unwrap();
        assert_eq!(events["last_event_id"], 8);
        assert_eq!(gateway.read(ReadOp::Runs).await.unwrap_err(), INVALID);
        assert_eq!(
            gateway.read(ReadOp::Show("run1".into())).await.unwrap_err(),
            OFFLINE
        );
        assert_eq!(
            gateway.read(ReadOp::Status).await.unwrap_err().0,
            StatusCode::TOO_MANY_REQUESTS
        );
        task.abort();
    }

    #[tokio::test]
    async fn auth_required_and_no_mutation_endpoints() {
        let (_tmp, state, _) = crate::tests::test_state();
        let app = crate::router(state);
        for path in [
            "/v1/ratchet/status",
            "/v1/ratchet/runs",
            "/v1/ratchet/runs/r",
            "/v1/ratchet/runs/r/events",
            "/v1/ratchet/decisions",
        ] {
            let response = app
                .clone()
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            for (method, expected) in [
                ("GET", StatusCode::SERVICE_UNAVAILABLE),
                ("POST", StatusCode::METHOD_NOT_ALLOWED),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(path)
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .body(Body::empty())
                    .unwrap();
                assert_eq!(
                    app.clone().oneshot(request).await.unwrap().status(),
                    expected
                );
            }
        }
    }
}
