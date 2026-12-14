//! Launch one foreground process. Do not discover, start or stop a user service.
//! The kernel policy applies solely to a short-lived spawning thread and its
//! children. The parent still needs to talk to the two private loopback ports.
use super::{Outcome, Profile, child::OwnedChild, config::Team};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const START: &str = "start isolated foreground OpenCode v2 with Bubblewrap";

pub(super) struct Identity {
    pub port: u16,
    pub url: String,
    pub tmp: String,
}

impl Identity {
    pub fn matches(&self, info: &Value) -> bool {
        info["urls"] == json!([self.url])
            && info["paths"]["tmp"] == self.tmp
            && info["pid"].as_u64().is_some_and(|pid| pid > 0)
            && info["version"].as_str().is_some_and(|v| !v.is_empty())
    }
}

pub(super) fn sandbox(p: &Profile, team: &Team, password: &str, tmp: &str) -> Outcome<Command> {
    let config = p.service.with_file_name("opencode.json");
    let policy = json!({
        "update":"disable",
        "model":team.model,
        "policies":[
            {"action":"provider.use","resource":"*","effect":"deny"},
            {"action":"provider.use","resource":"opencode","effect":"allow"}
        ]
    });
    yylva_core::replace_private_file(&config, policy.to_string().as_bytes()).map_err(|_| START)?;
    let mut cmd = p.command("/usr/bin/bwrap");
    cmd.env_clear()
        .env("LANG", "C.UTF-8")
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/private/home")
        .env("TMPDIR", tmp)
        .env("XDG_RUNTIME_DIR", "/private/run")
        .env("XDG_CONFIG_HOME", "/private/config")
        .env("XDG_STATE_HOME", "/private/state")
        .env("XDG_DATA_HOME", "/private/data")
        .env("XDG_CACHE_HOME", "/private/cache")
        .env("OPENCODE_DB", "/private/dev.db")
        .env("OPENCODE_PASSWORD", password)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::piped());
    for name in [
        "AUTOUPDATE",
        "MODELS_FETCH",
        "PROJECT_CONFIG",
        "CLAUDE_CODE",
    ] {
        cmd.env(format!("OPENCODE_DISABLE_{name}"), "1");
    }
    cmd.args([
        "--die-with-parent",
        "--new-session",
        "--unshare-all",
        "--share-net",
        "--cap-drop",
        "ALL",
        "--hostname",
        "yylva-dev",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--tmpfs",
        "/private",
        "--dir",
        "/private/home",
        "--dir",
        "/private/run",
        "--dir",
        tmp,
        "--symlink",
        "usr/bin",
        "/bin",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib64",
        "/lib64",
    ]);
    for path in [
        "/usr/bin",
        "/usr/lib",
        "/usr/lib64",
        "/usr/share/git-core",
        "/etc/resolv.conf",
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/ssl/cert.pem",
    ] {
        cmd.args(["--ro-bind-try", path, path]);
    }
    // Never mount the profile root, the descriptor, the daemon DB or the host home.
    cmd.arg("--ro-bind")
        .arg(&config)
        .arg("/private/config/opencode/opencode.json")
        .arg("--ro-bind")
        .arg(&team.executable)
        .arg("/opt/opencode")
        .arg("--ro-bind")
        .arg(&p.workspace)
        .arg(&p.workspace)
        .arg("--bind")
        .arg(&p.worktrees)
        .arg(&p.worktrees)
        .arg("--chdir")
        .arg(&p.workspace)
        .args([
            "--",
            "/opt/opencode",
            "serve",
            "--hostname",
            "127.0.0.1",
            "--port",
            "0",
        ]);
    Ok(cmd)
}

pub(super) fn parse_port(line: &str) -> Option<u16> {
    let text = line.strip_prefix("server listening on http://127.0.0.1:")?;
    let port = text.parse::<u16>().ok()?;
    (port > 1023 && port.to_string() == text).then_some(port)
}

fn listen(p: &Profile, child: &mut OwnedChild) -> Outcome<u16> {
    let mut pipe = BufReader::new(child.child.stdout.take().ok_or(START)?);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in pipe.by_ref().take(16384).lines().map_while(Result::ok) {
            if let Some(port) = parse_port(&line) {
                let _ = tx.send(port);
                break;
            }
        }
        drop(tx);
        let _ = io::copy(&mut pipe, &mut io::sink());
    });
    let started = Instant::now();
    loop {
        if !child.running() || started.elapsed() > Duration::from_secs(45) {
            return Err(START);
        }
        match rx.try_recv() {
            Ok(port) => return Ok(port),
            Err(mpsc::TryRecvError::Disconnected) => return Err(START),
            Err(mpsc::TryRecvError::Empty) => p.timer.poll()?,
        }
    }
}

pub(super) fn with_server(
    p: &Profile,
    team: &Team,
    probe: impl FnOnce(&Identity) -> Outcome<()>,
) -> Outcome<()> {
    let password = Uuid::new_v4().simple().to_string();
    let tmp = format!("/private/tmp-{}", Uuid::new_v4().simple());
    let command = sandbox(p, team, &password, &tmp)?;
    let mut child = OwnedChild::limited(command, 443, START)?;
    let port = listen(p, &mut child)?;
    let identity = Identity {
        port,
        url: format!("http://127.0.0.1:{port}"),
        tmp: format!("{tmp}/opencode"),
    };
    let descriptor = json!({"url":identity.url,"password":password});
    yylva_core::replace_private_file(&p.service, descriptor.to_string().as_bytes())
        .map_err(|_| START)?;
    let result = probe(&identity);
    if !child.running() {
        return Err(START);
    }
    child.stop()?;
    result
}
