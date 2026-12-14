use super::*;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use tempfile::tempdir;
mod offline;

fn config_file(check: Check, root: &Path, contents: &Value) -> PathBuf {
    let path = root.join(format!("yylva-dev-{}.json", check.name()));
    yylva_core::replace_private_file(&path, contents.to_string().as_bytes()).unwrap();
    path
}

fn native_config(url: &str) -> Value {
    json!({"profile":"yylva-dev","target":{
        "provider":"openai-compatible","url":url,"model":"synthetic"
    }})
}

#[test]
fn explicit_profile_only_closed_fields_and_safe_endpoints() {
    let dir = tempdir().unwrap();
    let check = Check::NativeProvider;
    let valid = native_config("http://127.0.0.1:8081/v1");
    let accepts = |json: &Value| Config::read(check, &config_file(check, dir.path(), json)).is_ok();
    assert!(accepts(&valid));
    assert!(accepts(&native_config("https://test.invalid/v1")));
    for url in [
        "http://127.0.0.1",
        "http://test.invalid:9999",
        "https://user:test@dev.invalid",
        "file:///tmp/dev",
        "https://dev.invalid/k?key=secret",
        "https://dev.invalid/#secret",
        "https://dev.invalid/ x",
    ] {
        assert!(!accepts(&native_config(url)));
    }
    let mut broken = valid.clone();
    broken["profile"] = json!("production");
    assert!(!accepts(&broken));
    let mut broken = valid;
    broken["target"]["allow_shell"] = json!(true);
    assert!(!accepts(&broken));
}

#[test]
fn devices_require_remote_tls_and_specific_session() {
    let dir = tempdir().unwrap();
    let check = Check::RemoteDevice;
    let accepts = |url: &str, id: &str| {
        Config::read(
            check,
            &config_file(
                check,
                dir.path(),
                &json!({"profile":"yylva-dev", "target":{"url":url,"kind":"opencode",
        "credential":"fixture","session_id":id}}),
            ),
        )
        .is_ok()
    };
    assert!(accepts("https://dev.invalid", "ses_verify"));
    assert!(!accepts("https://dev.invalid", "../s"));
    assert!(!accepts("http://dev.invalid", "s"));
    assert!(!accepts("https://127.0.0.1:9876", "s"));
    assert!(!accepts("http://localhost:9876", "s"));
    for url in [
        "https://127.0.0.2",
        "https://[::ffff:127.0.0.1]",
        "https://localhost.",
        "https://dev.localhost",
        "https://[::]",
        "https://0.0.0.0",
    ] {
        assert!(!accepts(url, "s"));
    }
}

#[test]
fn config_rejects_links_wrong_names_bad_modes_and_large_files() {
    let dir = tempdir().unwrap();
    let check = Check::NativeProvider;
    let path = config_file(check, dir.path(), &native_config("https://dev.invalid"));
    let alias = dir.path().join("other.json");
    fs::rename(&path, &alias).unwrap();
    assert!(Config::read(check, &alias).is_err());
    symlink(&alias, &path).unwrap();
    assert!(Config::read(check, &path).is_err());
    fs::remove_file(&path).unwrap();
    fs::hard_link(&alias, &path).unwrap();
    assert!(Config::read(check, &path).is_err());
    fs::remove_file(alias).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Config::read(check, &path).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(Config::read(check, &path).is_ok());
    fs::write(&path, "x".repeat(8193)).unwrap();
    assert!(Config::read(check, &path).is_err());
}

#[test]
fn output_is_unique_private_and_whitelisted_on_failure_and_success() {
    let dir = tempdir().unwrap();
    for result in [Ok(()), Err("assistant nonce mismatch")] {
        let (file, outcome) = report(Check::NativeProvider, dir.path(), || result).unwrap();
        assert_eq!(outcome, result);
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let value: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let keys: std::collections::BTreeSet<_> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "check",
                "profile",
                "protocol",
                "result",
                "stage",
                "elapsed_ms",
                "finished_unix"
            ]
            .into()
        );
        assert_eq!(
            value["result"],
            if result.is_ok() { "PASS" } else { "FAIL" }
        );
        assert_eq!(value["profile"], "yylva-dev");
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

fn catalog() -> Value {
    json!({"data":[{"id":"test","providerID":"opencode","enabled":true,
        "cost":[{"input":0,"output":0,"cache":{"read":0,"write":0}}]}]})
}

#[test]
fn unknown_or_nonzero_pricing_never_permits_team_approval() {
    let good = catalog();
    let free = |c: &Value| team::free_model(c, "opencode/test");
    assert!(free(&good));
    assert!(!team::free_model(&good, "other/test"));
    for pointer in [
        "/data/0/cost/0/input",
        "/data/0/cost/0/output",
        "/data/0/cost/0/cache/write",
        "/data/0/cost/0/cache/read",
    ] {
        for value in [Value::Null, json!(0.001), json!("0")] {
            let mut bad = good.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(!free(&bad));
        }
    }
    let mut bad = good.clone();
    bad["data"][0]["enabled"] = json!(false);
    assert!(!free(&bad));
    bad = good.clone();
    bad["data"][0]["cost"] = json!([]);
    assert!(!free(&bad));
    bad = good.clone();
    bad["data"][0]["cost"]
        .as_array_mut()
        .unwrap()
        .push(json!({"input":0.1}));
    assert!(!free(&bad));
    bad = good.clone();
    bad["data"]
        .as_array_mut()
        .unwrap()
        .push(good["data"][0].clone());
    assert!(!free(&bad));
}

#[test]
fn timer_observes_cancellation_and_timeout() {
    let flag = Arc::new(AtomicBool::new(false));
    let expired = Timer::new(Duration::ZERO, flag.clone());
    assert_eq!(expired.check(), Err("deadline exceeded"));
    let timer = Timer::new(Duration::from_secs(60), flag.clone());
    flag.store(true, Ordering::Relaxed);
    assert_eq!(timer.check(), Err("interrupted"));
}

#[test]
fn profile_does_not_inherit_discovery_or_installed_state() {
    let timer = Timer::new(Duration::from_secs(1), Arc::default());
    let p = Profile::new(Path::new("/absent"), &timer).unwrap();
    let root = p.service.parent().unwrap().to_path_buf();
    assert_eq!(
        fs::metadata(&root).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let command = p.command("/usr/bin/git");
    for (name, value) in command.get_envs() {
        let name = name.to_str().unwrap();
        assert!(!name.starts_with("OPENCODE") && !name.starts_with("YYLVA"));
        if name.starts_with("XDG_") || matches!(name, "HOME" | "TMPDIR") {
            assert!(Path::new(value.unwrap()).starts_with(&root));
        }
    }
    assert!(p.start(profile::Backend::Remote, |_| {}).is_err());
    p.close().unwrap();
    assert!(!root.exists());
}

#[test]
fn kernel_policy_enforces_or_refuses_before_launch() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let supported = std::thread::spawn(move || {
        if child::restrict(443).is_err() {
            return false;
        }
        let err = std::net::TcpStream::connect(addr).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        true
    })
    .join()
    .unwrap();
    if !supported {
        let timer = Timer::new(Duration::from_secs(2), Arc::default());
        let p = Profile::new(Path::new("/absent"), &timer).unwrap();
        let team = config::Team {
            executable: "/absent".into(),
            model: "opencode/test".into(),
        };
        assert_eq!(
            server::with_server(&p, &team, |_| panic!("unexpected launch")),
            Err("Landlock network and IPC restrictions unavailable")
        );
        assert!(!p.service.exists());
    }
}

#[test]
#[ignore = "optional Linux Bubblewrap check with an inert fake executable"]
fn bubblewrap_hides_profile_and_exposes_only_fixture_mounts() {
    let timer = Timer::new(Duration::from_secs(10), Arc::default());
    let p = Profile::new(Path::new("/absent"), &timer).unwrap();
    let outside = p.service.with_file_name("hidden");
    fs::write(&outside, "synthetic").unwrap();
    let executable = p.service.with_file_name("stub");
    fs::write(
        &executable,
        format!(
            r#"#!/usr/bin/bash
set -eu
[[ "$*" == "serve --hostname 127.0.0.1 --port 0" ]]
[[ -n "$OPENCODE_PASSWORD" && "$HOME" == /private/home ]]
[[ ! -e "{}" && ! -w "$PWD" ]]
[[ -r /private/config/opencode/opencode.json ]]
echo 'server listening on http://127.0.0.1:4095'
exit 0
"#,
            outside.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let team = config::Team {
        executable,
        model: "opencode/test".into(),
    };
    let output = server::sandbox(&p, &team, "fake", "/private/temp")
        .unwrap()
        .process_group(0)
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stub failed: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        server::parse_port(String::from_utf8_lossy(&output.stdout).trim()),
        Some(4095)
    );
    p.close().unwrap();
}

#[test]
fn no_forged_listener_or_verdict() {
    for s in [
        "server listening on http://0.0.0.0:4000",
        "server listening on http://127.0.0.1:0",
        "server listening on http://127.0.0.1:443",
        "server listening on http://127.0.0.1:4000/other",
        "service started http://127.0.0.1:4000",
    ] {
        assert_eq!(server::parse_port(s), None);
    }
    assert!(team::pass_line("PASS"));
    assert!(team::pass_line("pass - inspected"));
    assert!(!team::pass_line("PASSIVE"));
    assert!(!team::pass_line("PASS1"));
    assert!(!team::pass_line("failed"));
    let identity = server::Identity {
        url: "http://127.0.0.1:3800".into(),
        port: 3800,
        tmp: "/scratch/opencode".into(),
    };
    let mut info =
        json!({"urls":[identity.url],"pid":1,"version":"test","paths":{"tmp":identity.tmp}});
    assert!(identity.matches(&info));
    info["paths"]["tmp"] = json!("/other");
    assert!(!identity.matches(&info));
    info["paths"]["tmp"] = json!(identity.tmp);
    info["urls"] = json!(["http://127.0.0.1:3800", "http://127.0.0.1:3801"]);
    assert!(!identity.matches(&info));
}

#[test]
fn git_capture_bounds_data_and_reaps_on_deadline() {
    let timer = Timer::new(Duration::from_secs(5), Arc::default());
    let p = Profile::new(Path::new("/absent"), &timer).unwrap();
    let mut output = p.command("/usr/bin/head");
    output.args(["-c", "65537", "/dev/zero"]);
    assert!(child::capture(output, &timer).is_err());
    let mut block = p.command("/usr/bin/tail");
    block.args(["-f", "/dev/null"]);
    let timer = Timer::new(Duration::from_millis(100), Arc::default());
    assert_eq!(child::capture(block, &timer), Err("deadline exceeded"));
}

#[test]
fn team_config_needs_an_explicit_trusted_binary_and_provider() {
    let dir = tempdir().unwrap();
    let check = Check::OpencodeTeam;
    let binary = dir.path().join("stub");
    fs::write(&binary, "inert").unwrap();
    let accepts = |model: &str| {
        Config::read(
            check,
            &config_file(
                check,
                dir.path(),
                &json!({"profile":"yylva-dev", "target":{"model":model, "executable":binary}}),
            ),
        )
        .is_ok()
    };
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(accepts("opencode/fixture"));
    assert!(!accepts("fixture"));
    assert!(!accepts("other/fixture"));
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(!accepts("opencode/fixture"));
}

#[test]
#[ignore = "requires Landlock ABI 6 and Bubblewrap, never launches real OpenCode"]
fn combined_sandbox_preflight() {
    let binary = crate::workspace_root().join("target/debug/yylva-d");
    let timer = Timer::new(Duration::from_secs(15), Arc::default());
    let p = Profile::new(&binary, &timer).unwrap();
    let _fixture = team::seed(&p).unwrap();
    let decoy = tempfile::NamedTempFile::new().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let executable = p.service.with_file_name("stub");
    fs::write(&executable, format!("#!/usr/bin/bash\nset -eu\n[[ -n \"$OPENCODE_PASSWORD\" ]]\necho 'server listening on http://127.0.0.1:{port}'\nexec /usr/bin/tail -f /dev/null\n")).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let team = config::Team {
        executable,
        model: "opencode/test".into(),
    };
    server::with_server(&p, &team, |id| {
        assert_eq!(id.port, port);
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    p.confine_team()?;
                    assert!(fs::read(decoy.path()).is_err());
                    assert!(p.git(&["status", "--porcelain"])?.is_empty());
                    let daemon = p.start(profile::Backend::Team(port), |_| {})?;
                    assert_eq!(daemon.client.health().unwrap().backend, "opencode");
                    Ok(())
                })
                .join()
                .unwrap()
        })
    })
    .unwrap();
    p.close().unwrap();
}
