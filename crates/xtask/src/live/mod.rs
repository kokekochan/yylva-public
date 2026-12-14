//! Owner-run Linux checks. Portable CI uses only disposable loopback doubles.
//! Neither upstream errors nor input values may enter terminal output or reports.
mod checks;
mod child;
mod config;
mod profile;
mod server;
mod team;
#[cfg(test)]
mod tests;

use clap::{Args, ValueEnum};
use serde_json::json;
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGTERM};
use std::io::{self, IsTerminal, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant, SystemTime};

use config::Config;
use profile::Profile;
type Outcome<T> = Result<T, &'static str>;

#[derive(Debug, Args)]
pub(super) struct Options {
    #[arg(value_enum)]
    check: Check,
    /// Print the plan without reading configuration or running anything (default).
    #[arg(long, conflicts_with = "run")]
    dry_run: bool,
    /// Request a live development check. Interactive confirmation is still required.
    #[arg(long)]
    run: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
enum Check {
    NativeProvider,
    RemoteDevice,
    OpencodeTeam,
}

impl Check {
    fn name(self) -> &'static str {
        match self {
            Self::NativeProvider => "native-provider",
            Self::RemoteDevice => "remote-device",
            Self::OpencodeTeam => "opencode-team",
        }
    }

    fn plan(self) -> &'static str {
        match self {
            Self::NativeProvider => "\
Send one synthetic nonce prompt to the configured native development model in a new
read-only Plan. No shell. Tool requests may cause up to 12 inference calls.
PASS requires the exact nonce in the final assistant reply and an empty workspace.
FAIL on an unexpected reply, changed files, provider error or a 3-minute deadline.",
            Self::RemoteDevice => "\
Pair the configured HTTPS test server in the temporary profile. Read server info and
one synthetic session summary. Unpair locally. No remote writes or inference.
PASS requires the expected session on that device and an empty pairing after removal.
FAIL on a transport, authentication, fixture or unpair error.",
            Self::OpencodeTeam => "\
REQUIRED: disposable VM with no production access. Restrict DNS and network egress.
Start foreground OpenCode in Bubblewrap. No saved login or service discovery.
Landlock limits outbound TCP to port 443. It does not filter hosts, DNS or UDP.
Approve only two fixed changes to alpha.txt and beta.txt in a new Git fixture. Run two executors with
shell access inside the sandbox, two independent verifiers and synthesis. No task retry.
Open a review without applying. Multiple model calls are possible. No spend cap.
PASS requires all five sessions, two passing verdicts, the exact reviewed tree and an
unchanged checkout. FAIL on missing isolation, paid/unknown pricing, a mismatch or timeout (12 min).",
        }
    }

    fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::OpencodeTeam => 720,
            _ => 180,
        })
    }
}

pub(super) fn run(options: Options) -> Outcome<()> {
    let check = options.check;
    let name = check.name();
    println!(
        "yylva-dev / {name}\n\
         Read only the dedicated yylva-dev-{name}.json selected by YYLVA_VERIFY_CONFIG.\n\
         Start a matching private yylva-d in a new temporary home. No installed profile or service.\n{}\n\
         Stop owned processes, remove the scratch profile and leave a new private redacted JSON\n\
         under /tmp for HANDOFF.md. No repository edits. Use only a disposable no-cost target.",
        check.plan()
    );
    if !options.run {
        println!("PREVIEW only. Pass --run from a terminal to confirm.");
        return Ok(());
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("live verification requires an interactive terminal");
    }
    let phrase = format!("verify {name}");
    print!("I checked isolation, the development target and cost. Type '{phrase}' to proceed > ");
    io::stdout()
        .flush()
        .map_err(|_| "confirmation unavailable")?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| "confirmation unavailable")?;
    if line.trim_end_matches(['\n', '\r']) != phrase {
        return Err("declined, nothing started");
    }
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        signal_hook::flag::register(signal, stop.clone())
            .map_err(|_| "signal guard unavailable")?;
    }
    let timer = Timer::new(check.timeout(), stop);
    let daemon = std::env::current_exe()
        .map_err(|_| "cannot locate matched binary")?
        .with_file_name("yylva-d");
    let (path, result) = report(check, Path::new("/tmp"), || {
        let config = Config::load(check)?;
        let profile = Profile::new(&daemon, &timer)?;
        let result = execute(&profile, &config);
        profile.close()?;
        timer.check()?;
        result
    })?;
    println!(
        "{}  {}",
        if result.is_ok() { "PASS" } else { "FAIL" },
        path.display()
    );
    result
}

fn execute(profile: &Profile, config: &Config) -> Outcome<()> {
    profile.timer.check()?;
    match config {
        Config::Native(provider) => checks::native(profile, provider),
        Config::Remote(remote) => checks::remote(profile, remote),
        Config::Team(team) => {
            let fixture = team::seed(profile)?;
            server::with_server(profile, team, |server| {
                std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            profile.confine_team()?;
                            let daemon =
                                profile.start(profile::Backend::Team(server.port), |_| {})?;
                            team::verify(profile, &daemon.client, &team.model, server, &fixture)
                        })
                        .join()
                        .map_err(|_| "team check interrupted")?
                })
            })
        }
    }
}

// Use an allowlist, never heuristics over arbitrary remote text. A failure string
// can only be a static, local description of a stage.
fn report(
    check: Check,
    directory: &Path,
    probe: impl FnOnce() -> Outcome<()>,
) -> Outcome<(PathBuf, Outcome<()>)> {
    let mut output = tempfile::Builder::new()
        .prefix(&format!("yylva-dev-{}-", check.name()))
        .suffix(".json")
        .permissions(std::fs::Permissions::from_mode(0o600))
        .tempfile_in(directory)
        .map_err(|_| "cannot reserve result file")?;
    let start = Instant::now();
    let result = probe();
    let record = json!({
        "check": check.name(),
        "profile": "yylva-dev",
        "protocol": yylva_core::PROTOCOL_VERSION,
        "result": if result.is_ok() { "PASS" } else { "FAIL" },
        "stage": result.err().unwrap_or("complete"),
        "elapsed_ms": start.elapsed().as_millis(),
        "finished_unix": SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_secs())
    });
    let failed = "cannot save result file";
    writeln!(output, "{record}").map_err(|_| failed)?;
    output.as_file().sync_all().map_err(|_| failed)?;
    let (_, path) = output.keep().map_err(|_| failed)?;
    Ok((path, result))
}

struct Timer {
    deadline: Instant,
    stop: Arc<AtomicBool>,
}

impl Timer {
    fn new(budget: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            deadline: Instant::now() + budget,
            stop,
        }
    }

    fn check(&self) -> Outcome<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err("interrupted");
        }
        if Instant::now() >= self.deadline {
            return Err("deadline exceeded");
        }
        Ok(())
    }

    fn poll(&self) -> Outcome<()> {
        self.check()?;
        std::thread::sleep(Duration::from_millis(150));
        self.check()
    }
}
