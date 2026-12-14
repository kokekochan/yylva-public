use super::*;
use std::fs;
use tempfile::TempDir;

const GATEWAY: &str = "https://gateway.example:8443/chat/v1";
const FIRST: &str = "fixture-one-not-a-credential";
const NEXT: &str = "fixture-two-not-a-credential";
const FILE: &str = "chat-profile.secrets.json";

fn fixture() -> (TempDir, Store) {
    // A project under a hidden .tmp directory would correctly fail review.
    let dir = tempfile::Builder::new()
        .prefix("chat-test-")
        .tempdir()
        .unwrap();
    let store = Store(dir.path().join("settings"));
    (dir, store)
}

fn gateway(key: &str) -> ChatProfileInput {
    serde_json::from_value(serde_json::json!({
        "kind":"openai-compatible", "model":"org/model:latest",
        "base_url":GATEWAY, "api_key":key
    }))
    .unwrap()
}

fn managed() -> ChatProfileInput {
    serde_json::from_value(serde_json::json!({
        "kind":"managed","provider_id":"example-provider","model":"example-1"
    }))
    .unwrap()
}

fn with_project(
    mut input: ChatProfileInput,
    path: &Path,
    digest: Option<&str>,
) -> ChatProfileInput {
    input.project = Some(path.to_str().unwrap().into());
    input.digest = digest.map(str::to_owned);
    input
}

#[test]
fn gateway_bases_require_an_unambiguous_origin_and_plain_api_path() {
    for base in [
        "",
        "http://example.test",
        "http://localhost:9000",
        "http://localhost.other",
        "http://127.1",
        "http://127.0.0.1.",
        "http://[::ffff:127.0.0.1]",
        "http://2130706433",
        "http://0177.0.0.1",
        "http://0x7f000001",
        "https:///host",
        "ftp://example.test",
        "https://user:pass@host",
        "https://@host",
        "https://host/path#",
        "https://host/?query",
        "https://host/path?",
        "https://host/path\n",
        " https://host",
        "https://host\\foo",
        "https://host:0",
        "https://host:65536",
        "https://host:",
        "https://host:bad",
        "https://host/../v1",
        "https://host/x/./v1",
        "https://host/%2E%2E/foo",
        "https://host/a%2fb",
        "https://host//v1",
        "https://host//",
        "https://%40host",
        "https://.bad",
        "https://-bad.com",
    ] {
        assert!(gateway_url(base).is_err(), "{base}");
    }
    for base in [
        "https://host/",
        GATEWAY,
        "http://127.0.0.1:8000/v1/",
        "http://[::1]:8000",
        "https://host:443/foo-_~.bar",
    ] {
        assert!(gateway_url(base).is_ok(), "{base}");
    }
    assert!(gateway_url(&format!("https://test/{}", "a".repeat(2050))).is_err());
}

#[test]
fn managed_routes_are_explicit_local_and_never_own_gateway_credentials() {
    let (_dir, store) = fixture();
    let profile = store.save(managed()).unwrap();
    assert_eq!(profile.service_id, "opencode");
    assert_eq!(profile.provider_id, "example-provider");
    assert_eq!(store.current_key(&profile).unwrap(), None);
    for service in ["codex", "native", "opencode"] {
        let mut input = managed();
        input.service_id = service.into();
        assert_eq!(store.save(input).unwrap().service_id, service);
    }
    for provider in ["", "foo/bar", "yylva-chat-a", "YYLVA-CHAT-a"] {
        let mut input = managed();
        input.provider_id = provider.into();
        assert!(store.save(input).is_err());
    }
    let mut invalid = managed();
    invalid.service_id = "remote".into();
    assert!(store.save(invalid).is_err());
    let mut invalid = managed();
    invalid.api_key = FIRST.into();
    assert!(store.save(invalid).is_err());
    let mut invalid = managed();
    invalid.base_url = GATEWAY.into();
    assert!(store.save(invalid).is_err());
}

#[test]
fn anonymous_chat_is_limited_to_numeric_loopback() {
    let (_dir, store) = fixture();
    assert!(store.save(gateway("")).is_err());
    for kind in [
        ChatKind::Hermes,
        ChatKind::OpenClaw,
        ChatKind::Dot,
        ChatKind::OpenAiCompatible,
        ChatKind::Anthropic,
    ] {
        let mut input = gateway("");
        input.kind = kind;
        input.base_url = "http://[::1]:3030/api/v1/".into();
        let profile = store.save(input).unwrap();
        assert!(!profile.has_key);
        assert!(valid_provider(&profile.provider_id));
        assert_eq!(profile.base_url, "http://[::1]:3030/api/v1");
        assert!(profile.display_name.contains("[::1]:3030"));
    }
}

#[test]
fn rotate_in_place_and_forget_old_credentials_across_route_changes() {
    let (_dir, store) = fixture();
    assert!(store.read().unwrap().profile.is_none());
    let first = store.save(gateway(FIRST)).unwrap();
    assert!(first.has_key);
    assert!(first.display_name.contains("gateway.example:8443"));
    assert!(!serde_json::to_string(&first).unwrap().contains(FIRST));
    assert!(!format!("{first:?}").contains(FIRST));
    assert_eq!(store.save(gateway("")).unwrap(), first);
    assert_eq!(store.current_key(&first).unwrap().as_deref(), Some(FIRST));
    let rotated = store.save(gateway(NEXT)).unwrap();
    assert_eq!(rotated.provider_id, first.provider_id);
    assert_eq!(store.current_key(&rotated).unwrap().as_deref(), Some(NEXT));
    let file = store.0.join(FILE);
    assert!(!fs::read_to_string(&file).unwrap().contains(FIRST));
    for field in 0..4 {
        let mut input = gateway("");
        match field {
            0 => input.base_url = "https://other.example/v1".into(),
            1 => input.base_url = format!("{GATEWAY}/another"),
            2 => input.kind = ChatKind::Anthropic,
            _ => input.model = "new-model".into(),
        }
        assert!(store.save(input).is_err());
        assert_eq!(store.current_key(&rotated).unwrap().as_deref(), Some(NEXT));
    }
    let mut changed = gateway(FIRST);
    changed.model = "new-model".into();
    let next = store.save(changed).unwrap();
    assert_ne!(next.provider_id, rotated.provider_id);
    let mut stale = gateway(FIRST);
    stale.base_url = "https://other.example/v1".into();
    assert!(store.save(stale).is_err());
    assert_eq!(store.current_key(&next).unwrap().as_deref(), Some(FIRST));
    assert!(store.current_key(&rotated).is_err());
    assert!(!fs::read_to_string(&file).unwrap().contains(NEXT));
    let mut local = gateway("");
    local.base_url = "http://127.0.0.1:9999".into();
    let unkeyed = store.save(local).unwrap();
    assert!(!unkeyed.has_key);
    assert!(!fs::read_to_string(&file).unwrap().contains(FIRST));
    let last = store.save(gateway(FIRST)).unwrap();
    assert_ne!(last.provider_id, first.provider_id);
    store.clear().unwrap();
    store.clear().unwrap();
    assert!(!file.exists());
    assert!(store.current_key(&last).is_err());
    assert!(store.read().unwrap().profile.is_none());
}

#[test]
fn reject_invalid_key_model_or_untrusted_connection_id_without_replacing_settings() {
    let (_dir, store) = fixture();
    let first = store.save(gateway(FIRST)).unwrap();
    for invalid in ["\na".to_owned(), "x x".into(), "ß".into(), "x".repeat(4097)] {
        assert!(store.save(gateway(&invalid)).is_err());
    }
    for invalid in [
        "".into(),
        "a\nb".into(),
        "with space".into(),
        "x".repeat(257),
        FIRST.into(),
    ] {
        let mut input = gateway(FIRST);
        input.model = invalid;
        assert!(store.save(input).is_err());
    }
    let mut changed = gateway(NEXT);
    changed.provider_id = first.provider_id.clone();
    changed.model = "other".into();
    assert!(store.save(changed).is_err());
    let mut spoofed = first.clone();
    spoofed.base_url = "https://other.example/v1".into();
    assert!(store.current_key(&spoofed).is_err());
    let file = store.0.join(FILE);
    let stored = fs::read_to_string(&file).unwrap();
    fs::write(&file, stored.replace("gateway.example", "other.example")).unwrap();
    assert!(store.read().is_err());
    store.clear().unwrap();
}

#[cfg(unix)]
#[test]
fn only_private_unaliased_settings_are_accepted() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (dir, store) = fixture();
    store.save(gateway(FIRST)).unwrap();
    let file = store.0.join(FILE);
    assert_eq!(
        store.0.metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let other = dir.path().join("other");
    for mode in [0o640, 0o644, 0o400, 0o700] {
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        assert!(store.read().is_err());
        assert!(store.save(gateway(NEXT)).is_err());
    }
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&file, &other).unwrap();
    assert!(store.read().is_err());
    fs::remove_file(&file).unwrap();
    symlink(&other, &file).unwrap();
    assert!(store.read().is_err());
    assert!(store.save(gateway(NEXT)).is_err());
    assert!(store.clear().is_err());
    assert!(fs::read_to_string(other).unwrap().contains(FIRST));
    let alias = Store(dir.path().join("alias"));
    symlink(&store.0, &alias.0).unwrap();
    assert!(alias.read().is_err());
    assert!(Store(alias.0.join("child")).save(gateway(NEXT)).is_err());
    assert!(!store.0.join("child").exists());
}

#[cfg(unix)]
#[test]
fn malformed_and_oversized_private_settings_do_not_leak_or_block_clear() {
    let (_dir, store) = fixture();
    store.save(gateway(FIRST)).unwrap();
    let file = store.0.join(FILE);
    for data in [
        format!("{{\"malformed\":{FIRST}}}"),
        format!("{{}}{}", " ".repeat(65_536)),
    ] {
        fs::write(&file, data).unwrap();
        let error = store.read().err().unwrap();
        assert!(!error.contains(FIRST));
        assert!(store.save(gateway(NEXT)).is_err());
    }
    store.clear().unwrap();
    assert!(!file.exists());
}

#[cfg(unix)]
#[test]
fn reviewed_bytes_follow_one_destination_project_and_live_approval() {
    let (dir, store) = fixture();
    let project = dir.path().join("one");
    let other = dir.path().join("two");
    let original = "Plan first.\nKeep tests small.";
    for path in [&project, &other] {
        fs::create_dir(path).unwrap();
        fs::write(path.join("AGENTS.md"), original).unwrap();
    }
    let preview = store
        .preview(with_project(gateway(""), &project, None))
        .unwrap();
    assert_eq!(preview.text, original);
    assert_eq!(preview.digest.len(), 64);
    assert!(store.read().unwrap().profile.is_none());
    assert!(
        !fs::read_to_string(store.0.join(FILE))
            .unwrap()
            .contains("Plan first")
    );
    let save = || with_project(gateway(FIRST), &project, Some(&preview.digest));
    assert!(
        store
            .save(with_project(gateway(FIRST), &other, Some(&preview.digest)))
            .is_err()
    );
    let mut changed = save();
    changed.model = "different".into();
    assert!(store.save(changed).is_err());
    let mut changed = save();
    changed.base_url = "https://elsewhere.test/v1".into();
    assert!(store.save(changed).is_err());
    fs::write(project.join("AGENTS.md"), "changed").unwrap();
    assert!(store.save(save()).is_err());
    fs::write(project.join("AGENTS.md"), original).unwrap();
    let selected = store.save(save()).unwrap();
    assert_eq!(selected.digest.as_deref(), Some(preview.digest.as_str()));
    assert_eq!(store.instructions(&selected, &other).unwrap(), None);
    assert_eq!(
        store.instructions(&selected, &project).unwrap().as_deref(),
        Some(original)
    );
    fs::write(project.join("AGENTS.md"), "changed again").unwrap();
    assert!(store.instructions(&selected, &project).is_err());
    assert!(store.save(save()).is_err());
    fs::write(project.join("AGENTS.md"), original).unwrap();
    let revoked = store.save(gateway("")).unwrap();
    assert!(store.instructions(&selected, &project).is_err());
    assert_eq!(store.instructions(&revoked, &project).unwrap(), None);
    assert!(store.save(save()).is_err());
    let pending = store
        .preview(with_project(gateway(""), &project, None))
        .unwrap();
    store.clear().unwrap();
    assert!(
        store
            .save(with_project(
                gateway(FIRST),
                &project,
                Some(&pending.digest)
            ))
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn changed_managed_service_or_provider_invalidates_review() {
    let (dir, store) = fixture();
    let project = dir.path();
    fs::write(project.join("AGENTS.md"), "Fixture instructions.").unwrap();
    let review = store
        .preview(with_project(managed(), project, None))
        .unwrap();
    let approved = || with_project(managed(), project, Some(&review.digest));
    let mut changed = approved();
    changed.service_id = "native".into();
    assert!(store.save(changed).is_err());
    let mut changed = approved();
    changed.provider_id = "other".into();
    assert!(store.save(changed).is_err());
    let selected = store.save(approved()).unwrap();
    assert!(store.instructions(&selected, project).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn review_rejects_sensitive_or_alias_paths_and_unbounded_reads() {
    use std::os::unix::fs::symlink;
    let (dir, store) = fixture();
    let root = dir.path();
    let review = |path: &Path| store.preview(with_project(managed(), path, None));
    for name in [
        ".private",
        "secrets",
        "credentials",
        "auth.json",
        "id_ed25519",
    ] {
        let path = root.join(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("AGENTS.md"), "sensitive").unwrap();
        assert!(review(&path).is_err());
    }
    let project = root.join("project");
    fs::create_dir(&project).unwrap();
    let file = project.join("AGENTS.md");
    let other = root.join("ordinary");
    fs::write(&other, "fixture").unwrap();
    symlink(&other, &file).unwrap();
    assert!(review(&project).is_err());
    fs::remove_file(&file).unwrap();
    fs::hard_link(&other, &file).unwrap();
    assert!(review(&project).is_err());
    fs::remove_file(&file).unwrap();
    fs::write(&file, "fixture").unwrap();
    symlink(&project, root.join("alias")).unwrap();
    for alias in [
        root.join("alias"),
        project.join("..").join("project"),
        "relative".into(),
        "/".into(),
    ] {
        assert!(review(&alias).is_err());
    }
    for text in [
        vec![b'x'; 32 * 1024 + 1],
        vec![0xff],
        b"bad\0text".to_vec(),
        b"\x1b[31m".to_vec(),
    ] {
        fs::write(&file, text).unwrap();
        assert!(review(&project).is_err());
    }
    store.save(gateway(FIRST)).unwrap();
    fs::write(&file, FIRST).unwrap();
    assert!(review(&project).is_err());
}
