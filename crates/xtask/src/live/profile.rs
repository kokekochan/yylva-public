use super::{
    Outcome, Timer,
    child::{self, OwnedChild},
};
use landlock::{
    ABI, Access, AccessFs, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr,
    RulesetCreatedAttr, RulesetStatus,
};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use yylva_client::Client;
use yylva_core::{PRODUCT_NAME, PROTOCOL_VERSION, RUNTIME_FILE, RuntimeInfo};

const START: &str = "start the matching development daemon";
#[derive(Clone, Copy)]
pub(super) enum Backend {
    Native,
    Remote,
    Team(u16),
    #[cfg(test)]
    Fixture,
}

pub(super) struct Profile<'a> {
    root: tempfile::TempDir,
    daemon: &'a Path,
    pub timer: &'a Timer,
    pub workspace: PathBuf,
    pub worktrees: PathBuf,
    pub service: PathBuf,
}

impl<'a> Profile<'a> {
    pub fn new(daemon: &'a Path, timer: &'a Timer) -> Outcome<Self> {
        let failed = "create private scratch profile";
        let root = tempfile::Builder::new()
            .prefix("yylva-dev-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .map_err(|_| failed)?;
        let workspace = root.path().join("fixture");
        let worktrees = root.path().join("state/yylva-dev/yylva/worktrees");
        let service = root.path().join("dedicated.json");
        for name in [
            "home",
            "tmp",
            "run/yylva-dev",
            "config/yylva-dev",
            "cache/yylva-dev",
            "data/yylva-dev",
        ] {
            fs::create_dir_all(root.path().join(name)).map_err(|_| failed)?;
        }
        fs::create_dir(&workspace).map_err(|_| failed)?;
        fs::create_dir_all(&worktrees).map_err(|_| failed)?;
        Ok(Self {
            root,
            daemon,
            timer,
            workspace,
            worktrees,
            service,
        })
    }

    pub fn command(&self, exe: &str) -> Command {
        let mut cmd = Command::new(exe);
        let root = self.root.path();
        cmd.env_clear()
            .current_dir(&self.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("LANG", "C.UTF-8")
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "core.hooksPath")
            .env("GIT_CONFIG_VALUE_0", "/dev/null")
            .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
            .env("GIT_CONFIG_VALUE_1", "false")
            .env("GIT_AUTHOR_NAME", "yylva-dev")
            .env("GIT_AUTHOR_EMAIL", "dev@example.invalid")
            .env("GIT_COMMITTER_NAME", "yylva-dev")
            .env("GIT_COMMITTER_EMAIL", "dev@example.invalid")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CEILING_DIRECTORIES", root);
        for (var, subdir) in [
            ("HOME", "home"),
            ("TMPDIR", "tmp"),
            ("XDG_RUNTIME_DIR", "run/yylva-dev"),
            ("XDG_CONFIG_HOME", "config/yylva-dev"),
            ("XDG_CACHE_HOME", "cache/yylva-dev"),
            ("XDG_STATE_HOME", "state/yylva-dev"),
            ("XDG_DATA_HOME", "data/yylva-dev"),
        ] {
            cmd.env(var, root.join(subdir));
        }
        cmd
    }

    pub fn git(&self, args: &[&str]) -> Outcome<Vec<u8>> {
        let mut command = self.command("/usr/bin/git");
        command.args(args);
        child::capture(command, self.timer)
    }

    pub fn start(&self, backend: Backend, configure: impl FnOnce(&mut Command)) -> Outcome<Daemon> {
        self.timer.check()?;
        if !self.daemon.is_absolute() || !self.daemon.symlink_metadata().is_ok_and(|m| m.is_file())
        {
            return Err(START);
        }
        let health_backend = match backend {
            Backend::Native => "native",
            Backend::Remote => "none",
            Backend::Team(_) => "opencode",
            #[cfg(test)]
            Backend::Fixture => "opencode",
        };
        let mut command = self.command("/usr/bin/setpriv");
        command
            .args(["--pdeathsig=KILL", "--"])
            .arg(self.daemon)
            .env("YYLVA_PROFILE", "development")
            .env("YYLVA_SERVICE_NAME", "yylva-dev-d.service")
            .env("YYLVA_NO_AUTOSTART", "1")
            .env("YYLVA_SUPERVISE_OPENCODE", "0")
            .env("OPENCODE_SERVICE_FILE", &self.service)
            .env("OPENCODE_BIN", self.root.path().join("disabled"))
            .env(
                "YYLVA_BACKEND",
                if matches!(backend, Backend::Native) {
                    "native"
                } else {
                    "opencode"
                },
            )
            .env(
                "YYLVA_OPENCODE_READ_ONLY",
                if health_backend == "opencode" {
                    "0"
                } else {
                    "1"
                },
            );
        configure(&mut command);
        let mut child = match backend {
            Backend::Team(port) => OwnedChild::limited(command, port, START)?,
            _ => OwnedChild::spawn(command, START)?,
        };
        let runtime = self
            .root
            .path()
            .join("run/yylva-dev/yylva")
            .join(RUNTIME_FILE);
        let start = Instant::now();
        loop {
            if !child.running() || start.elapsed() > Duration::from_secs(12) {
                return Err(START);
            }
            if let Ok(bytes) = fs::read(&runtime)
                && let Ok(info) = serde_json::from_slice::<RuntimeInfo>(&bytes)
                && info.pid == child.child.id()
            {
                let client =
                    Client::from_runtime(info, Duration::from_secs(30)).map_err(|_| START)?;
                let health = client.health().map_err(|_| START)?;
                if health.pid != child.child.id()
                    || health.protocol != PROTOCOL_VERSION
                    || health.product != PRODUCT_NAME
                    || health.status != "ok"
                    || health.database != "ok"
                    || health.backend != health_backend
                {
                    return Err(START);
                }
                return Ok(Daemon {
                    client,
                    _child: child,
                });
            }
            self.timer.poll()?;
        }
    }

    // The agents can change files under worktrees. Run the separate Git
    // consumer in a restricted thread so even a rewritten .git pointer or
    // symlink cannot grant it access to a user's repositories or home.
    pub fn confine_team(&self) -> Outcome<()> {
        let failed = "team filesystem confinement unavailable";
        let fd = |path: &Path| PathFd::new(path).map_err(|_| failed);
        let access = AccessFs::from_all(ABI::V3);
        let status = Ruleset::default()
            .set_compatibility(CompatLevel::HardRequirement)
            .handle_access(access)
            .map_err(|_| failed)?
            .create()
            .map_err(|_| failed)?
            .add_rule(PathBeneath::new(
                fd(self.root.path())?,
                access & !AccessFs::Execute,
            ))
            .map_err(|_| failed)?
            .add_rule(PathBeneath::new(
                fd(self.daemon)?,
                AccessFs::ReadFile | AccessFs::Execute,
            ))
            .map_err(|_| failed)?
            .add_rule(PathBeneath::new(
                fd(Path::new("/usr"))?,
                AccessFs::from_read(ABI::V3),
            ))
            .map_err(|_| failed)?
            .add_rule(PathBeneath::new(
                fd(Path::new("/dev/null"))?,
                AccessFs::ReadFile | AccessFs::WriteFile,
            ))
            .map_err(|_| failed)?
            .add_rule(PathBeneath::new(
                fd(Path::new("/dev/urandom"))?,
                AccessFs::ReadFile,
            ))
            .map_err(|_| failed)?
            .restrict_self()
            .map_err(|_| failed)?;
        if status.ruleset != RulesetStatus::FullyEnforced || !status.no_new_privs {
            return Err(failed);
        }
        Ok(())
    }

    pub fn close(self) -> Outcome<()> {
        self.root.close().map_err(|_| "scratch cleanup failed")
    }
}

// Drop the client first and reap only the child spawned here. No PID from a
// runtime file or from OpenCode is ever used as a signal target.
pub(super) struct Daemon {
    pub client: Client,
    _child: OwnedChild,
}
