//! Launch the actual release executables with no inherited application state.

use super::{TIMEOUT, elapsed_us};
use rustix::process::{Pid, Signal, kill_process};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use yylva_client::Client;
use yylva_core::{CheckStatus, DoctorReport, RuntimeInfo};

pub(super) fn binary(name: &str) -> PathBuf {
    // Cargo layouts vary. Both release/deps and release/build/.../out share
    // the same profile directory with the actual CLI and daemon.
    let test = std::env::current_exe().unwrap();
    let dir = test
        .ancestors()
        .find(|dir| dir.ends_with("release"))
        .expect("run tools/benchmark on a release build");
    dir.join(name)
}

fn command(root: &Path, binary_name: &str) -> Command {
    let mut command = Command::new(binary(binary_name));
    command
        .env_clear()
        .current_dir(root)
        .stdin(Stdio::null())
        .env("PATH", root.join("empty-bin"))
        .env("OPENCODE_SERVICE_FILE", root.join("fixture.json"))
        .env("OPENCODE_BIN", root.join("absent"))
        .env("YYLVA_SUPERVISE_OPENCODE", "0")
        .env("YYLVA_OPENCODE_READ_ONLY", "1")
        .env("YYLVA_NO_AUTOSTART", "1");
    for (name, dir) in [
        ("HOME", "home"),
        ("TMPDIR", "tmp"),
        ("XDG_RUNTIME_DIR", "run"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
    ] {
        let path = root.join(dir);
        fs::create_dir_all(&path).unwrap();
        command.env(name, path);
    }
    command
}

pub(super) enum Backend {
    None,
    Native(u16),
    Events(u16),
}

struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) struct Daemon {
    process: Guard,
    root: TempDir,
    pub(super) client: Client,
    pub(super) ready_us: u64,
}

impl Daemon {
    pub(super) fn launch(root: TempDir, backend: Backend) -> Self {
        let mut start = command(root.path(), "yylva-d");
        let expected = match backend {
            Backend::None => "none",
            Backend::Native(port) => {
                start
                    .env(
                        "YYLVA_NATIVE_BASE_URL",
                        format!("http://127.0.0.1:{port}/v1"),
                    )
                    .env("YYLVA_NATIVE_MODEL", "benchmark");
                "native"
            }
            Backend::Events(port) => {
                let fixture = serde_json::json!({
                    "url": format!("http://127.0.0.1:{port}"), "password":"fixture"
                });
                fs::write(root.path().join("fixture.json"), fixture.to_string()).unwrap();
                "opencode"
            }
        };
        start.env("YYLVA_BACKEND", expected).stdout(Stdio::null());
        let runtime = root.path().join("run/yylva").join(yylva_core::RUNTIME_FILE);
        let before = Instant::now();
        let mut process = Guard(start.spawn().unwrap());
        let info = loop {
            assert!(
                process.0.try_wait().unwrap().is_none(),
                "daemon exited early"
            );
            if let Ok(bytes) = fs::read(&runtime)
                && let Ok(info) = serde_json::from_slice::<RuntimeInfo>(&bytes)
                && info.pid == process.0.id()
            {
                break info;
            }
            assert!(before.elapsed() < TIMEOUT, "daemon startup timed out");
            thread::sleep(Duration::from_millis(1));
        };
        let client = Client::from_runtime(info, TIMEOUT).unwrap();
        assert_eq!(client.health().unwrap().backend, expected);
        Self {
            process,
            root,
            client,
            ready_us: elapsed_us(before),
        }
    }

    pub(super) fn home(&self) -> String {
        self.root.path().join("home").to_str().unwrap().to_owned()
    }

    pub(super) fn doctor_us(&self) -> u64 {
        let mut doctor = command(self.root.path(), "yylva");
        doctor.args(["doctor", "--json"]);
        let start = Instant::now();
        let output = doctor.output().unwrap();
        let elapsed = elapsed_us(start);
        assert!(output.status.success());
        let report: DoctorReport = serde_json::from_slice(&output.stdout).unwrap();
        let health = report.daemon.expect("doctor did not connect");
        assert_eq!(health.pid, self.process.0.id());
        assert_eq!(health.database, "ok");
        assert!(report.checks.iter().all(|c| c.status != CheckStatus::Fail));
        elapsed
    }

    pub(super) fn memory_kib(&self, field: &str) -> u64 {
        let status = fs::read_to_string(format!("/proc/{}/status", self.process.0.id())).unwrap();
        let row = status.lines().find(|line| line.starts_with(field)).unwrap();
        assert!(row.ends_with(" kB"));
        let value = row.split_whitespace().nth(1).unwrap().parse().unwrap();
        assert!(value > 0);
        value
    }

    pub(super) fn stop(mut self) -> TempDir {
        kill_process(Pid::from_child(&self.process.0), Signal::TERM).unwrap();
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.process.0.try_wait().unwrap() {
                assert!(status.success(), "daemon failed to stop cleanly");
                return self.root;
            }
            assert!(Instant::now() < deadline, "daemon shutdown timed out");
            thread::sleep(Duration::from_millis(2));
        }
    }
}
