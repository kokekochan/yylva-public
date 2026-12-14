//! Run after building the workspace binaries with:
//! cargo test --locked -p yylva-cli --test opencode -- --ignored
//! The only upstream is an authenticated HTTP fixture bound to ephemeral loopback.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const CLI: &str = env!("CARGO_BIN_EXE_yylva");
const SESSION: &str = "ses-selected";
const PERMISSION: &[&str] = &[
    "permission",
    SESSION,
    "--decision",
    "once",
    "--permission-id",
    "perm-selected",
];
const INTERRUPT: &[&str] = &["interrupt", SESSION];
const DIFF: &[&str] = &["diff", SESSION];
const DEADLINE: Duration = Duration::from_secs(10);

fn isolated(binary: &Path, root: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .env_clear()
        .current_dir(root)
        .env("HOME", root)
        .env("TMPDIR", root)
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("OPENCODE_SERVICE_FILE", root.join("mock.json"))
        .env("YYLVA_SUPERVISE_OPENCODE", "0")
        .stdin(Stdio::null());
    command
}

struct Fixture {
    daemon: Child,
    mock: TcpListener,
    scratch: TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

impl Fixture {
    fn new(read_only: bool) -> Self {
        Self::profile(read_only, "opencode")
    }

    fn profile(read_only: bool, backend: &str) -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        let mock = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        mock.set_nonblocking(true).unwrap();
        let service = json!({
            "url": format!("http://{}", mock.local_addr().unwrap()),
            "password": "fixture",
        });
        fs::write(root.join("mock.json"), service.to_string()).unwrap();
        let daemon = isolated(&Path::new(CLI).with_file_name("yylva-d"), root)
            .env("YYLVA_BACKEND", backend)
            .env(
                "YYLVA_OPENCODE_READ_ONLY",
                if read_only { "1" } else { "0" },
            )
            .stdout(Stdio::null())
            .spawn()
            .expect("build yylva-d before running the OpenCode fixture");
        let mut fixture = Self {
            daemon,
            mock,
            scratch,
        };
        let start = Instant::now();
        while !fixture
            .scratch
            .path()
            .join("run/yylva/daemon.json")
            .is_file()
        {
            assert!(
                fixture.daemon.try_wait().unwrap().is_none(),
                "daemon exited"
            );
            assert!(start.elapsed() < DEADLINE, "daemon startup timed out");
            thread::sleep(Duration::from_millis(10));
        }
        fixture
    }

    /// Keep serving until the CLI exits. A stubbed success, duplicate request,
    /// or forbidden write is a test failure even when the exit code looks right.
    fn invoke(&self, args: &[&str], mut expected: Option<Reply>) -> Output {
        let mut child = isolated(Path::new(CLI), self.scratch.path())
            .arg("opencode")
            .args(args)
            .arg("--json")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            match self.mock.accept() {
                Ok((stream, _)) => expected
                    .take()
                    .expect("unexpected upstream call")
                    .serve(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if child.try_wait().unwrap().is_some() {
                        break;
                    }
                    if start.elapsed() >= DEADLINE {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("CLI timed out: {args:?}");
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("mock accept: {error}"),
            }
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            expected.is_none(),
            "missing upstream request for {args:?}: {output:?}"
        );
        output
    }

    fn accepted(&self, args: &[&str], reply: Reply) -> Value {
        let output = self.invoke(args, Some(reply));
        assert!(output.status.success(), "{args:?} failed: {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn rejected(&self, args: &[&str], reply: Option<Reply>) {
        let output = self.invoke(args, reply);
        assert!(!output.status.success(), "unexpected success: {args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private upstream body"));
    }
}

struct Reply {
    request_line: &'static str,
    request_body: Option<Value>,
    status: &'static str,
    response: Value,
}

impl Reply {
    fn ok(args: &[&str], response: Value) -> Self {
        let (request_line, request_body) = match args {
            PERMISSION => (
                "POST /api/session/ses-selected/permission/perm-selected/reply HTTP/1.1",
                Some(json!({"decision":"once"})),
            ),
            INTERRUPT => (
                "POST /api/session/ses-selected/interrupt HTTP/1.1",
                Some(json!({})),
            ),
            DIFF => ("GET /api/session/ses-selected/diff HTTP/1.1", None),
            _ => panic!("no upstream contract for {args:?}"),
        };
        Self {
            request_line,
            request_body,
            status: "200 OK",
            response,
        }
    }

    fn serve(self, mut stream: TcpStream) {
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(DEADLINE)).unwrap();
        stream.set_write_timeout(Some(DEADLINE)).unwrap();
        let mut reader = BufReader::new(&stream);
        let mut lines = reader.by_ref().lines().map(Result::unwrap);
        assert_eq!(lines.next().unwrap(), self.request_line);
        let mut length = 0;
        let mut authenticated = false;
        for header in lines.take_while(|line| !line.is_empty()) {
            let (name, value) = header.split_once(':').unwrap();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().unwrap();
            } else if name.eq_ignore_ascii_case("authorization") {
                // Synthetic HTTP Basic credentials for opencode:fixture.
                authenticated = value.trim() == "Basic b3BlbmNvZGU6Zml4dHVyZQ==";
            }
        }
        assert!(authenticated);
        assert!(length < 1024);
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let parsed = (!body.is_empty()).then(|| serde_json::from_slice::<Value>(&body).unwrap());
        assert_eq!(parsed, self.request_body);
        let response = self.response.to_string();
        write!(stream, "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", self.status, response.len()).unwrap();
    }
}

fn assert_diff(fixture: &Fixture) {
    let files = json!([{"file":"src/selected.rs","additions":2,"deletions":1}]);
    let diff = fixture.accepted(DIFF, Reply::ok(DIFF, json!({"data":files})));
    assert_eq!(diff["session_id"], SESSION);
    assert_eq!(diff["files"], files);
}

#[test]
#[ignore = "requires prebuilt sibling yylva-d"]
fn selected_session_forwards_exact_calls_and_reports_upstream_failure() {
    let fixture = Fixture::new(false);
    fixture.rejected(&["permission", SESSION, "--decision", "once"], None);
    for decision in ["always", "allow", ""] {
        fixture.rejected(
            &[
                "permission",
                SESSION,
                "--permission-id",
                "id",
                "--decision",
                decision,
            ],
            None,
        );
    }
    for malformed in [json!(false), json!({"data": {}}), json!({"data": ["file"]})] {
        fixture.rejected(DIFF, Some(Reply::ok(DIFF, malformed)));
    }
    for (args, action, success, failure) in [
        (
            PERMISSION,
            "permission.reply",
            json!({"data":true}),
            json!({"data":false}),
        ),
        (INTERRUPT, "interrupt", json!(true), json!(false)),
    ] {
        let result = fixture.accepted(args, Reply::ok(args, success));
        assert_eq!(result["ok"], true);
        assert_eq!(result["action"], action);
        assert_eq!(result["session_id"], SESSION);
        fixture.rejected(args, Some(Reply::ok(args, failure)));
    }
    assert_diff(&fixture);
    for args in [PERMISSION, INTERRUPT, DIFF] {
        let mut reply = Reply::ok(args, json!({"error":"private upstream body"}));
        reply.status = "503 Service Unavailable";
        fixture.rejected(args, Some(reply));
    }
}

#[test]
#[ignore = "requires prebuilt sibling yylva-d"]
fn read_only_profile_forwards_diff_but_never_mutations() {
    let fixture = Fixture::new(true);
    fixture.rejected(PERMISSION, None);
    fixture.rejected(INTERRUPT, None);
    assert_diff(&fixture);
}

#[test]
#[ignore = "requires prebuilt sibling yylva-d"]
fn disabled_backend_ignores_a_present_service_descriptor() {
    let fixture = Fixture::profile(false, "none");
    for args in [PERMISSION, INTERRUPT, DIFF] {
        fixture.rejected(args, None);
    }
}
