//! Use the CLI the same way as the desktop process. No daemon or real provider.
#![cfg(unix)]
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const MARKER: &str = "private-fixture-marker";

fn invoke(home: &Path, args: &[&str], input: &str, success: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_yylva"))
        .env_clear()
        .current_dir(home)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_RUNTIME_DIR", home.join("runtime"))
        .env("YYLVA_NO_AUTOSTART", "1")
        .arg("chat-profile")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.stderr.is_empty());
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    assert!(!stdout.contains(MARKER) && !stdout.contains("api_key"));
    assert_eq!(stdout.lines().count(), 1);
    let response: Value = serde_json::from_str(stdout).unwrap();
    assert_eq!(output.status.success(), success, "{response}");
    assert_eq!(response["ok"], success);
    if !success {
        assert!(response["error"].as_str().is_some_and(|s| !s.is_empty()));
    }
    response
}

#[test]
fn desktop_roundtrip_handles_one_json_line_and_never_touches_a_daemon() {
    let temp = tempfile::Builder::new()
        .prefix("chat-helper-")
        .tempdir()
        .unwrap();
    let home = temp.path();
    let project = home.join("chosen project");
    fs::create_dir(&project).unwrap();
    let instructions = "Plan first.\nThen run the tests.\n";
    fs::write(project.join("AGENTS.md"), instructions).unwrap();
    fs::write(home.join("AGENTS.md"), "Private home instructions").unwrap();

    assert!(invoke(home, &["show"], "", true)["profile"].is_null());
    assert!(!home.join("config").exists());
    let mut input = json!({
        "kind":"openclaw", "model":"fixture/model", "base_url":"https://demo.example/api/v1",
        "project":home,
    });
    invoke(home, &["preview"], &input.to_string(), false);
    input["project"] = json!(project);
    let response = invoke(home, &["preview"], &format!("{input}\n"), true);
    assert_eq!(response["preview"]["text"], instructions);
    input["digest"] = response["preview"]["digest"].clone();
    input["api_key"] = json!(MARKER);
    let saved = invoke(
        home,
        &["save"],
        &format!("{input}\nignored second line\n"),
        true,
    );
    assert_eq!(saved["profile"]["project"], input["project"]);
    assert_eq!(saved["profile"]["has_key"], true);
    assert_eq!(saved["profile"]["kind"], "openclaw");
    assert_eq!(saved["profile"]["digest"], input["digest"]);
    assert_eq!(saved, invoke(home, &["show"], "", true));
    let file = home.join("config/yylva/chat-profile.secrets.json");
    let stored = fs::read_to_string(&file).unwrap();
    assert!(stored.contains(MARKER) && !stored.contains("Plan first."));
    input["api_key"] = json!("");
    fs::write(project.join("AGENTS.md"), "Unreviewed change.").unwrap();
    invoke(home, &["save"], &input.to_string(), false);
    input["digest"] = Value::Null;
    input["project"] = json!("");
    let revoked = invoke(home, &["save"], &input.to_string(), true);
    assert!(revoked["profile"]["digest"].is_null());
    assert_eq!(
        revoked["profile"]["provider_id"],
        saved["profile"]["provider_id"]
    );
    assert!(invoke(home, &["clear"], "", true)["profile"].is_null());
    assert!(!file.exists() && !home.join("runtime").exists());
}

#[test]
fn errors_do_not_echo_keys_or_unrecognized_input() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    for line in [
        format!("{{\"kind\":\"{MARKER}\"}}\n"),
        format!("{{\"{MARKER}\":false}}\n"),
        format!("{{\"api_key\":\"{MARKER}\""),
        json!({"kind":"managed","model":"fixture","provider_id":"example","api_key":MARKER}).to_string(),
        json!({"kind":"hermes","model":"fixture","base_url":format!("https://{MARKER}@demo.example/"),"api_key":MARKER}).to_string(),
        "x".repeat(16 * 1024 + 1),
    ] {
        invoke(home, &["save"], &line, false);
    }
    invoke(home, &["save", MARKER], "", false);
    invoke(home, &["save", "--api-key", MARKER], "", false);
    assert!(invoke(home, &["show"], "", true)["profile"].is_null());
}
