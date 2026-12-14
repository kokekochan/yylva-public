//! Authenticated discovery and JSON transport for yylva clients.
//!
//! The CLI, TUI and desktop adapters share this module so protocol negotiation,
//! timeout, redirect and token handling cannot drift between surfaces.

pub mod catalog;
pub mod git;
pub mod manager;
pub mod opencode;
pub mod projects;
pub mod ratchet;
pub mod sessions;

pub use yylva_core::encode_component;

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::Read;
use std::time::Duration;
use yylva_core::{HealthResponse, PROTOCOL_VERSION, RuntimeInfo, runtime_file};

pub struct Client {
    info: RuntimeInfo,
    http: reqwest::blocking::Client,
}

impl Client {
    pub fn discover(timeout: Duration) -> Result<Self, String> {
        let info = read_runtime_info()?;
        Self::from_runtime(info, timeout)
    }

    pub fn from_runtime(info: RuntimeInfo, timeout: Duration) -> Result<Self, String> {
        if info.protocol != PROTOCOL_VERSION {
            return Err(format!(
                "daemon protocol {} does not match client protocol {PROTOCOL_VERSION}",
                info.protocol
            ));
        }
        let http = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self { info, http })
    }

    pub fn info(&self) -> &RuntimeInfo {
        &self.info
    }

    fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<reqwest::blocking::Response, String> {
        let mut request = self
            .http
            .request(method, format!("http://127.0.0.1:{}{path}", self.info.port))
            .bearer_auth(&self.info.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        request.send().map_err(|error| error.to_string())
    }

    pub fn request<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, String> {
        let response = self.send(method, path, body)?;
        let status = response.status();
        // Doctor and startup diagnostics must not echo a daemon error body.
        if !status.is_success() && path == "/v1/health" {
            return Err(format!("daemon returned HTTP {status}"));
        }
        let bytes = response.bytes().map_err(|error| error.to_string())?;
        if !status.is_success() {
            return Err(format!(
                "daemon returned HTTP {status}: {}",
                String::from_utf8_lossy(&bytes)
            ));
        }
        if bytes.is_empty() {
            return serde_json::from_value(serde_json::Value::Null)
                .map_err(|error| error.to_string());
        }
        serde_json::from_slice(&bytes).map_err(|error| error.to_string())
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        self.request(reqwest::Method::GET, path, None)
    }

    /// Fetch one JSON snapshot without buffering an unlimited body or exposing
    /// response text in errors. Apply the limit to streamed responses as well.
    pub fn get_bounded<T: DeserializeOwned>(
        &self,
        path: &str,
        max_bytes: u64,
    ) -> Result<T, String> {
        const TOO_LARGE: &str = "daemon response exceeds size limit";
        let response = self
            .send(reqwest::Method::GET, path, None)
            .map_err(|_| "daemon request failed")?;
        if !response.status().is_success() {
            return Err(format!("daemon returned HTTP {}", response.status()));
        }
        if response.content_length().is_some_and(|n| n > max_bytes) {
            return Err(TOO_LARGE.into());
        }
        let mut bytes = Vec::new();
        response
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| "could not read daemon response")?;
        if bytes.len() as u64 > max_bytes {
            return Err(TOO_LARGE.into());
        }
        serde_json::from_slice(&bytes).map_err(|_| "invalid daemon response".into())
    }

    pub fn post<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, String> {
        let value = serde_json::to_value(body).map_err(|error| error.to_string())?;
        self.request(reqwest::Method::POST, path, Some(value))
    }

    pub fn put<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, String> {
        let value = serde_json::to_value(body).map_err(|error| error.to_string())?;
        self.request(reqwest::Method::PUT, path, Some(value))
    }

    pub fn patch<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, String> {
        let value = serde_json::to_value(body).map_err(|error| error.to_string())?;
        self.request(reqwest::Method::PATCH, path, Some(value))
    }

    pub fn delete_json<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, String> {
        let value = serde_json::to_value(body).map_err(|error| error.to_string())?;
        self.request(reqwest::Method::DELETE, path, Some(value))
    }

    pub fn health(&self) -> Result<HealthResponse, String> {
        let health: HealthResponse = self.get("/v1/health")?;
        if health.product != yylva_core::PRODUCT_NAME {
            return Err(format!("unexpected daemon product: {}", health.product));
        }
        if health.protocol != PROTOCOL_VERSION || health.protocol != self.info.protocol {
            return Err("daemon protocol mismatch".to_owned());
        }
        if health.pid != self.info.pid {
            return Err("daemon PID does not match runtime file".to_owned());
        }
        if health.status != "ok" {
            return Err(format!("daemon health is {}", health.status));
        }
        Ok(health)
    }
}

pub fn read_runtime_info() -> Result<RuntimeInfo, String> {
    let path = runtime_file();
    let contents =
        std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let info: RuntimeInfo = serde_json::from_slice(&contents)
        .map_err(|error| format!("invalid runtime file: {error}"))?;
    if info.protocol != PROTOCOL_VERSION {
        return Err(format!(
            "daemon protocol {} does not match client protocol {PROTOCOL_VERSION}",
            info.protocol
        ));
    }
    if info.token.len() < 32 || !process_alive(info.pid) {
        return Err("stale daemon runtime file".to_owned());
    }
    Ok(info)
}

pub fn process_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::path::Path::new("/proc").join(pid.to_string()).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn serve_once(
        status: &'static str,
        body: &'static str,
    ) -> (Client, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let info = RuntimeInfo::new(port);
        let auth = format!("Bearer {}", info.token);
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let headers = BufReader::new(&stream)
                .lines()
                .map(|line| line.expect("request"))
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            assert!(headers.iter().any(|line| line.split_once(": ").is_some_and(
                |(name, value)| name.eq_ignore_ascii_case("authorization") && value == auth
            )));
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("response");
        });
        let client = Client::from_runtime(info, Duration::from_secs(5)).expect("client");
        (client, thread)
    }

    #[test]
    fn client_reads_authenticated_json() {
        let (client, thread) = serve_once("200 OK", r#"{"ok":true}"#);
        let value: serde_json::Value = client.get("/v1/test").expect("get");
        assert_eq!(value["ok"], true);
        thread.join().expect("server");
    }

    #[test]
    fn bounded_reads_accept_exact_limits_and_never_echo_error_data() {
        let (client, thread) = serve_once("200 OK", "42");
        assert_eq!(client.get_bounded::<u8>("/v1/test", 2).unwrap(), 42);
        thread.join().unwrap();
        for (status, body, limit, error) in [
            ("200 OK", "420", 2, "daemon response exceeds size limit"),
            ("200 OK", r#""private""#, 50, "invalid daemon response"),
            (
                "403 Forbidden",
                "private",
                50,
                "daemon returned HTTP 403 Forbidden",
            ),
        ] {
            let (client, thread) = serve_once(status, body);
            assert_eq!(
                client.get_bounded::<u8>("/v1/test", limit).unwrap_err(),
                error
            );
            thread.join().unwrap();
        }
    }

    #[test]
    fn bounded_reads_enforce_limits_on_unknown_length_streams() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let info = RuntimeInfo::new(listener.local_addr().unwrap().port());
        let client = Client::from_runtime(info, Duration::from_secs(3)).unwrap();
        let thread = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            while reader.read_line(&mut String::new()).unwrap() > 2 {}
            write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n420").unwrap();
        });
        assert_eq!(
            client.get_bounded::<u16>("/v1/test", 2).unwrap_err(),
            "daemon response exceeds size limit"
        );
        thread.join().unwrap();
    }

    #[test]
    fn health_errors_do_not_echo_the_response_body() {
        let (client, thread) = serve_once("403 Forbidden", "private fixture");
        assert_eq!(
            client.health().unwrap_err(),
            "daemon returned HTTP 403 Forbidden"
        );
        thread.join().expect("server");
    }

    #[test]
    fn runtime_file_path_is_stable() {
        assert_eq!(
            runtime_file().file_name().and_then(|name| name.to_str()),
            Some("daemon.json")
        );
    }
}
