//! Run the real CLI against a disposable authenticated loopback fixture.
//! Any unexpected path, write, redirect or forwarded credential is a failure.
#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use yylva_core::RuntimeInfo;

const PRIVATE: &str = "private-canary";
const NOW: i64 = 1_800_000_000_000;

fn invoke(json: bool, usage: Option<Value>, runs: Option<Value>) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("run/yylva");
    fs::create_dir_all(&runtime).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let info = RuntimeInfo::new(address.port());
    fs::write(
        runtime.join("daemon.json"),
        serde_json::to_vec(&info).unwrap(),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_yylva"));
    command
        .env_clear()
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("XDG_RUNTIME_DIR", dir.path().join("run"))
        .env("YYLVA_NO_AUTOSTART", "1")
        .env("HTTP_PROXY", format!("http://{address}"))
        .args(["usage", "advise"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if json {
        command.arg("--json");
    }
    let mut child = command.spawn().unwrap();
    let mut expected = [("/v1/usage", usage), ("/v1/runs", runs)].into_iter();
    let start = Instant::now();
    loop {
        if start.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("local advice command timed out");
        }
        let mut socket = match listener.accept() {
            Ok((socket, _)) => socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(e) => panic!("fixture error {e}"),
        };
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let (path, response) = expected.next().expect("unexpected request");
        let mut headers = BufReader::new(&socket).lines().map(Result::unwrap);
        assert_eq!(headers.next().unwrap(), format!("GET {path} HTTP/1.1"));
        assert!(headers.take_while(|line| !line.is_empty()).any(|line| {
            line.split_once(": ").is_some_and(|(key, value)| {
                key.eq_ignore_ascii_case("authorization")
                    && value == format!("Bearer {}", info.token)
            })
        }));
        let (status, body) = if let Some(data) = response {
            ("200 OK".to_owned(), data.to_string())
        } else {
            (
                format!("302 Found\r\nLocation: http://{address}/v1/sessions"),
                PRIVATE.to_owned(),
            )
        };
        write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    }
    assert!(expected.next().is_none());
    let output = child.wait_with_output().unwrap();
    for bytes in [&output.stdout, &output.stderr] {
        let text = std::str::from_utf8(bytes).unwrap();
        assert!(!text.contains(PRIVATE));
        assert!(!text.contains(&info.token));
        assert!(!text.contains(dir.path().to_str().unwrap()));
    }
    output
}

#[test]
fn command_uses_only_cached_snapshots_and_session_assignments() {
    let usage = json!({"collected_at":NOW,"snapshots":[{
        "source":PRIVATE,"provider_id":"codex","collected_at":NOW,
        "account_id":PRIVATE,"limits":[{"name":PRIVATE,"used":90,"limit":100}]
    }]});
    let history = json!({"runs":[{
        "id":PRIVATE,"mode":"plan","goal":"Is yylva running?","status":"done",
        "phase":"done","revision":4,"generation":0,"workspace":PRIVATE,
        "base_head":"","base_tree":"","dirty_snapshot":"","repository_root":"",
        "sessions":[{"session_id":PRIVATE,"purpose":"plan","model":"claude-opus-4-7"}],
        "result":PRIVATE
    }]});
    let output = invoke(true, Some(usage.clone()), Some(history.clone()));
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        std::str::from_utf8(&output.stdout).unwrap().lines().count(),
        1
    );
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["counts"]["candidates"], 1);
    assert_eq!(response["counts"]["limit_windows"], 1);
    assert_eq!(response["recommendations"][0]["kind"], "model_fit");
    assert_eq!(response["recommendations"][1]["kind"], "quota");
    let plain = invoke(false, Some(usage), Some(history));
    assert!(plain.status.success());
    let text = std::str::from_utf8(&plain.stdout).unwrap();
    assert!(text.contains("yylva status"));
    assert!(text.contains("90%"));
    assert!(!text.contains("Is yylva running?"));
}

#[test]
fn empty_caches_return_a_report_without_invented_advice() {
    let output = invoke(
        true,
        Some(json!({"snapshots":[],"collected_at":NOW})),
        Some(json!({"runs":[]})),
    );
    assert!(output.status.success());
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(response["summary"].is_string());
    assert_eq!(response["recommendations"], json!([]));
    assert!(response["limitations"].is_array());
    assert_eq!(response["counts"]["runs"], 0);
}

#[test]
fn rejects_redirects_and_reports_partial_coverage_without_error_bodies() {
    let partial = invoke(true, None, Some(json!({"runs":[]})));
    assert!(partial.status.success());
    let response: Value = serde_json::from_slice(&partial.stdout).unwrap();
    assert!(
        response["limitations"]
            .to_string()
            .contains("Usage cache unavailable")
    );
    let failure = invoke(true, None, Some(json!({"runs":[{"id":PRIVATE}]})));
    assert!(!failure.status.success());
    assert!(failure.stdout.is_empty());
    assert!(!failure.stderr.is_empty());
}
