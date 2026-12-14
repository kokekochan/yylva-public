use std::process::Command;

#[test]
fn help_version_and_invalid_options_never_start_a_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let version = format!(
        "yylva-d {} (protocol {})",
        env!("CARGO_PKG_VERSION"),
        yylva_core::PROTOCOL_VERSION
    );
    for (flags, code, expected) in [
        (vec!["--help"], 0, "Usage: yylva-d"),
        (vec!["-h"], 0, "YYLVA_BACKEND"),
        (vec!["--version"], 0, version.as_str()),
        (vec!["-V"], 0, version.as_str()),
        (vec!["--unsupported"], 2, "Usage: yylva-d"),
        (vec!["--help", "--version"], 2, "Usage: yylva-d"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_yylva-d"))
            .args(flags)
            .env_clear()
            .current_dir(dir.path())
            .env("HOME", dir.path())
            .env("XDG_RUNTIME_DIR", dir.path())
            .env("XDG_STATE_HOME", dir.path())
            .env("YYLVA_BACKEND", "invalid-test-value")
            .env("OPENCODE_SERVICE_FILE", dir.path().join("absent"))
            .env("YYLVA_SUPERVISE_OPENCODE", "0")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code));
        let (answer, silent) = if code == 0 {
            (out.stdout, out.stderr)
        } else {
            (out.stderr, out.stdout)
        };
        assert!(silent.is_empty());
        assert!(String::from_utf8(answer).unwrap().contains(expected));
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}
