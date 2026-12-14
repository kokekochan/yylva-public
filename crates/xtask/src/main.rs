use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "linux")]
mod live;

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "yylva_ development tasks")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Format, lint and test the workspace.
    Check,
    /// Build all workspace binaries.
    Build,
    /// Run unit and integration tests.
    Test,
    /// Run every portable verification step.
    Verify,
    /// Run workspace verification plus the isolated cross-product pipeline.
    VerifyPair,
    /// Preview or explicitly confirm one owner-run development probe.
    #[cfg(target_os = "linux")]
    VerifyLive(live::Options),
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("xtask lives under crates/xtask")
        .to_path_buf()
}

fn run(command: &mut Command) -> Result<(), String> {
    let rendered = format!(
        "{} {}",
        command.get_program().to_string_lossy(),
        command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!("+ {rendered}");
    let status = command.status().map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("command failed: {rendered}"))
    }
}

fn cargo(args: &[&str]) -> Result<(), String> {
    let mut command = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()));
    command.current_dir(workspace_root()).args(args);
    run(&mut command)
}

fn check() -> Result<(), String> {
    cargo(&["fmt", "--all", "--", "--check"])?;
    cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ])?;
    cargo(&["test", "--workspace", "--all-targets", "--locked"])
}

fn verify() -> Result<(), String> {
    let root = workspace_root();
    check()?;
    cargo(&["build", "--workspace", "--bins", "--locked"])?;
    #[cfg(target_os = "linux")]
    {
        cargo(&[
            "test",
            "--locked",
            "-p",
            "xtask",
            "live::tests::offline",
            "--",
            "--ignored",
        ])?;
        cargo(&[
            "test",
            "--locked",
            "-p",
            "yylva-tui",
            "--test",
            "terminal",
            "--",
            "--ignored",
        ])?;
        run(Command::new("bash")
            .current_dir(&root)
            .arg("tests/e2e/verify-live.sh"))?;
        run(Command::new("bash")
            .current_dir(&root)
            .arg("tests/e2e/first-run.sh"))?;
        for proof in ["tests/e2e/chat-profile.mjs", "tests/e2e/managed-chat.mjs"] {
            run(Command::new("node").current_dir(&root).arg(proof))?;
        }
    }
    cargo(&[
        "test",
        "--locked",
        "-p",
        "yylva-cli",
        "--test",
        "opencode",
        "--",
        "--ignored",
    ])?;
    for script in [
        "tests/e2e/vertical-slice.sh",
        "tests/e2e/boundaries.sh",
        "tests/e2e/codex.sh",
    ] {
        run(Command::new("bash").current_dir(&root).arg(script))?;
    }
    Ok(())
}

fn verify_pair() -> Result<(), String> {
    let root = workspace_root();
    let repo = std::env::var_os("ROZENREGEN_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("../Rozenregen"));
    let repo = repo
        .canonicalize()
        .map_err(|_| "Set ROZENREGEN_DIR to the Rozenregen checkout")?;
    if !repo.join("server.mjs").is_file() || !repo.join("test/allocator.test.mjs").is_file() {
        return Err("Missing Rozenregen server or allocator tests".into());
    }
    run(Command::new("node")
        .current_dir(&repo)
        .args(["--test", "test/allocator.test.mjs"]))?;
    verify()?;
    run(Command::new("bash")
        .current_dir(&root)
        .args(["tests/e2e/tonight.sh", "all", "check"]))?;
    run(Command::new("bash")
        .current_dir(&root)
        .env("ROZENREGEN_DIR", repo)
        .arg("tests/e2e/ratchet.sh"))
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Task::Check => check(),
        Task::Build => cargo(&["build", "--workspace", "--bins", "--locked"]),
        Task::Test => cargo(&["test", "--workspace", "--all-targets", "--locked"]),
        Task::Verify => verify(),
        Task::VerifyPair => verify_pair(),
        #[cfg(target_os = "linux")]
        Task::VerifyLive(options) => live::run(options).map_err(str::to_owned),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_root_is_repository_root() {
        let root = workspace_root();
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join("crates/yylva-core").is_dir());
    }
}
