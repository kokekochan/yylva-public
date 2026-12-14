//! Linux-only process harness. The child runs the real daemon and SQLite
//! stack in an isolated profile. No test hooks are built into yylva-d.

use reqwest::{Client, Method, RequestBuilder};
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use yylva_core::RuntimeInfo;

const TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn checkpoint(kind: &str, step: &str) {
    if std::env::var("YYLVA_TEST_CRASH_KIND").as_deref() == Ok(kind)
        && std::env::var("YYLVA_TEST_CRASH_STEP").as_deref() == Ok(step)
        && let Some(marker) = std::env::var_os("YYLVA_TEST_CRASH_MARKER")
    {
        fs::write(marker, step).unwrap();
        // Keep the transaction and all in-memory state live for SIGKILL.
        loop {
            std::thread::park();
        }
    }
}

pub(crate) fn database(root: &Path) -> PathBuf {
    root.join("state/yylva").join(yylva_core::DATABASE_FILE)
}

#[tokio::test]
#[ignore = "only run as an isolated child of the crash harness"]
async fn daemon_child() {
    if std::env::var_os("YYLVA_TEST_CRASH_MARKER").is_none() {
        return;
    }
    assert_eq!(
        yylva_core::database_file(),
        database(&std::env::current_dir().unwrap())
    );
    crate::run().await.unwrap();
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(crate) struct Daemon {
    child: ChildGuard,
    marker: PathBuf,
    client: Client,
    info: RuntimeInfo,
}

impl Daemon {
    /// root/bin is first on PATH for counting Git/gh fixtures. An optional
    /// root/opencode.json may select a loopback mock. No env is inherited.
    pub(crate) async fn start(root: &Path, point: Option<(&str, &str)>) -> Self {
        let root = root.canonicalize().unwrap();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .env_clear()
            .current_dir(&root)
            .args([
                "--exact",
                "crash_tests::daemon_child",
                "--ignored",
                "--nocapture",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        for (var, subdir) in [
            ("HOME", "home"),
            ("TMPDIR", "tmp"),
            ("XDG_RUNTIME_DIR", "run"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_DATA_HOME", "data"),
        ] {
            let path = root.join(subdir);
            fs::create_dir_all(&path).unwrap();
            command.env(var, path);
        }
        let service = root.join("opencode.json");
        let backend = if service.exists() {
            let fixture: serde_json::Value =
                serde_json::from_slice(&fs::read(&service).unwrap()).unwrap();
            let url = reqwest::Url::parse(fixture["url"].as_str().unwrap()).unwrap();
            assert_eq!(url.host_str(), Some("127.0.0.1"));
            assert_eq!(url.scheme(), "http");
            assert!(url.port().is_some());
            "opencode"
        } else {
            "none"
        };
        let bin = root.join("bin");
        let path = std::env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
            .unwrap();
        let marker = root.join(format!("checkpoint-{}", uuid::Uuid::new_v4()));
        command
            .env("PATH", path)
            .env(
                "YYLVA_OPENCODE_READ_ONLY",
                if root.join("read-only").exists() {
                    "1"
                } else {
                    "0"
                },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("OPENCODE_SERVICE_FILE", service)
            .env("OPENCODE_BIN", root.join("nonexistent-opencode"))
            .env("YYLVA_BACKEND", backend)
            .env("YYLVA_SUPERVISE_OPENCODE", "0")
            .env("YYLVA_TEST_CRASH_MARKER", &marker);
        if let Some((kind, step)) = point {
            command
                .env("YYLVA_TEST_CRASH_KIND", kind)
                .env("YYLVA_TEST_CRASH_STEP", step);
        }
        let mut child = ChildGuard(command.spawn().unwrap());
        let runtime = root.join("run/yylva").join(yylva_core::RUNTIME_FILE);
        let deadline = Instant::now() + TIMEOUT;
        let info = loop {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "test daemon exited during startup"
            );
            // A killed process leaves its old runtime file on disk.
            if let Ok(bytes) = fs::read(&runtime)
                && let Ok(info) = serde_json::from_slice::<RuntimeInfo>(&bytes)
                && info.pid == child.0.id()
            {
                break info;
            }
            assert!(Instant::now() < deadline, "test daemon did not start");
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .unwrap();
        let daemon = Self {
            child,
            marker,
            client,
            info,
        };
        let health = daemon
            .request(Method::GET, "/v1/health")
            .send()
            .await
            .unwrap();
        assert_eq!(health.status(), 200);
        daemon
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        assert!(path.starts_with("/v1/"));
        self.client
            .request(method, format!("http://127.0.0.1:{}{path}", self.info.port))
            .bearer_auth(&self.info.token)
    }

    pub(crate) fn post(&self, path: &str, body: &serde_json::Value) -> RequestBuilder {
        self.request(Method::POST, path).json(body)
    }

    pub(crate) async fn kill_at(&mut self, request: RequestBuilder) {
        let response = request.send();
        tokio::pin!(response);
        tokio::select! {
            result = &mut response => panic!("request finished before checkpoint: {:?}", result.map(|r| r.status())),
            () = async {
                while !self.marker.exists() {
                    assert!(self.child.0.try_wait().unwrap().is_none(), "test daemon exited before checkpoint");
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            } => {}
        }
        self.child.0.kill().unwrap();
        assert_eq!(self.child.0.wait().unwrap().signal(), Some(9));
        assert!(response.await.is_err(), "unexpected reply after SIGKILL");
    }
}
