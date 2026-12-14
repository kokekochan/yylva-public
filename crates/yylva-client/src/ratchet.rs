//! Read-only Ratchet requests through the local authenticated daemon.
//! Preserve the scoped gateway's JSON response, including extension fields.

use crate::{Client, encode_component};
use serde_json::Value;

impl Client {
    pub fn ratchet_status(&self) -> Result<Value, String> {
        self.get("/v1/ratchet/status")
    }

    pub fn ratchet_runs(&self) -> Result<Value, String> {
        self.get("/v1/ratchet/runs")
    }

    pub fn ratchet_run(&self, id: &str) -> Result<Value, String> {
        self.get(&run_path(id)?)
    }

    pub fn ratchet_events(&self, id: &str, after: u64) -> Result<Value, String> {
        self.get(&format!("{}/events?after={after}", run_path(id)?))
    }

    pub fn ratchet_decisions(&self) -> Result<Value, String> {
        self.get("/v1/ratchet/decisions")
    }
}

fn run_path(id: &str) -> Result<String, String> {
    // URL parsers normalize dot segments even when percent-encoded.
    if id.trim().is_empty() || matches!(id, "." | "..") {
        return Err("Invalid Ratchet run ID".into());
    }
    Ok(format!("/v1/ratchet/runs/{}", encode_component(id)))
}

/// Keep each human-readable field on one line and strip terminal control bytes.
pub fn terminal_text(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        time::Duration,
    };
    use yylva_core::RuntimeInfo;

    #[test]
    fn ratchet_routes_are_authenticated_gets_and_keep_the_gateway_shape() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let info = RuntimeInfo::new(listener.local_addr().unwrap().port());
        let auth = format!("authorization: Bearer {}", info.token);
        let client = Client::from_runtime(info, Duration::from_secs(3)).unwrap();
        let server = std::thread::spawn(move || {
            for path in [
                "status",
                "runs",
                "runs/a%3Fb",
                "runs/a%3Fb/events?after=42",
                "decisions",
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
                assert_eq!(
                    lines.next().unwrap(),
                    format!("GET /v1/ratchet/{path} HTTP/1.1")
                );
                assert!(
                    lines
                        .take_while(|line| !line.is_empty())
                        .any(|line| line.eq_ignore_ascii_case(&auth))
                );
                let body = r#"{"extra":42}"#;
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        for result in [
            client.ratchet_status(),
            client.ratchet_runs(),
            client.ratchet_run("a?b"),
            client.ratchet_events("a?b", 42),
            client.ratchet_decisions(),
        ] {
            assert_eq!(result.unwrap()["extra"], 42);
        }
        server.join().unwrap();
        assert!(run_path("..").is_err());
    }

    #[test]
    fn ratchet_terminal_output_is_single_line() {
        assert_eq!(terminal_text("λ\r\n\x1b[2J\u{009b}"), "λ   [2J ");
    }
}
