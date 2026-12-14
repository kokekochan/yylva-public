//! Allowlisted, redacted diagnostics export.
//!
//! The exporter never copies runtime databases, device configuration, auth
//! files, or session transcripts. Paths are replaced with stable labels and
//! secrets are removed before serialization.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use yylva_core::{Check, CheckStatus, HealthResponse, PRODUCT_NAME, PROTOCOL_VERSION};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub schema_version: u32,
    pub product: String,
    pub version: String,
    pub protocol: u32,
    pub os: String,
    pub arch: String,
    pub generated_at: i64,
    pub backend: String,
    pub database: String,
    pub daemon: Option<HealthResponse>,
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<String>,
    pub redacted: bool,
}

pub struct Redactor {
    secrets: Vec<String>,
    home: Option<String>,
    replacements: Vec<(String, String)>,
    patterns: Vec<(Regex, &'static str)>,
}

impl Redactor {
    pub fn new(secrets: Vec<String>) -> Self {
        let home = dirs::home_dir().map(|path| path.to_string_lossy().into_owned());
        let mut replacements = Vec::new();
        for (path, label) in [
            (dirs::config_dir(), "$XDG_CONFIG_HOME"),
            (dirs::state_dir(), "$XDG_STATE_HOME"),
            (dirs::cache_dir(), "$XDG_CACHE_HOME"),
            (dirs::data_dir(), "$XDG_DATA_HOME"),
        ] {
            if let Some(path) = path {
                replacements.push((path.to_string_lossy().into_owned(), label.to_owned()));
            }
        }
        if let Some(home) = &home {
            replacements.push((home.clone(), "~".to_owned()));
        }
        let patterns = vec![
            (
                Regex::new(r"(?i)bearer\s+[A-Za-z0-9._~+/=-]+").expect("regex"),
                "Bearer [redacted]",
            ),
            (
                Regex::new(
                    r#"(?i)(token|secret|password|api[_-]?key)["']?\s*[:=]\s*["']?[^"'\s,}]+"#,
                )
                .expect("regex"),
                "$1=[redacted]",
            ),
            (
                Regex::new(r"\b(sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9]{12,})\b")
                    .expect("regex"),
                "[redacted]",
            ),
            (
                Regex::new(r"https?://[^/\s:@]+:[^/\s@]+@").expect("regex"),
                "https://[redacted]@",
            ),
            (
                Regex::new(r"\b[A-Fa-f0-9]{32,}\b").expect("regex"),
                "[redacted]",
            ),
        ];
        Self {
            secrets: secrets
                .into_iter()
                .filter(|secret| secret.len() >= 4)
                .collect(),
            home,
            replacements,
            patterns,
        }
    }

    pub fn from_environment() -> Self {
        let mut secrets = Vec::new();
        if let Ok(contents) = std::fs::read_to_string(yylva_core::runtime_file())
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&contents)
            && let Some(token) = value.get("token").and_then(|value| value.as_str())
        {
            secrets.push(token.to_owned());
        }
        if let Ok(contents) = std::fs::read_to_string(yylva_core::config_dir().join("devices.json"))
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&contents)
            && let Some(devices) = value.as_array()
        {
            for device in devices {
                for key in ["password", "token", "apiKey", "secret"] {
                    if let Some(secret) = device.get(key).and_then(|value| value.as_str()) {
                        secrets.push(secret.to_owned());
                    }
                }
            }
        }
        for (key, value) in std::env::vars() {
            let upper = key.to_ascii_uppercase();
            if upper.ends_with("TOKEN")
                || upper.ends_with("SECRET")
                || upper.ends_with("PASSWORD")
                || upper.ends_with("API_KEY")
            {
                secrets.push(value);
            }
        }
        Self::new(secrets)
    }

    pub fn redact(&self, input: &str) -> String {
        let mut output = input.to_owned();
        for secret in &self.secrets {
            if !secret.is_empty() {
                output = output.replace(secret, "[redacted]");
            }
        }
        for (path, label) in &self.replacements {
            output = output.replace(path, label);
        }
        if let Some(home) = &self.home {
            output = output.replace(home, "~");
        }
        for (pattern, replacement) in &self.patterns {
            output = pattern.replace_all(&output, *replacement).into_owned();
        }
        output
    }
}

pub fn collect(daemon: Option<HealthResponse>, backend: &str) -> DiagnosticReport {
    let redactor = Redactor::from_environment();
    let mut checks = Vec::new();
    for (name, path) in [
        ("config_dir", yylva_core::config_dir()),
        ("state_dir", yylva_core::state_dir()),
        ("cache_dir", yylva_core::cache_dir()),
        ("runtime_dir", yylva_core::runtime_dir()),
    ] {
        checks.push(check_directory(name, &path));
    }
    checks.push(check_private_file(
        "runtime_file",
        &yylva_core::runtime_file(),
    ));
    checks.push(check_private_file(
        "database_file",
        &yylva_core::database_file(),
    ));
    let database = if daemon
        .as_ref()
        .is_some_and(|health| health.database == "ok")
    {
        "ok".to_owned()
    } else {
        "unknown".to_owned()
    };
    let daemon = daemon.map(|health| HealthResponse {
        product: health.product,
        version: health.version,
        protocol: health.protocol,
        status: health.status,
        database: redactor.redact(&health.database),
        backend: redactor.redact(&health.backend),
        pid: health.pid,
    });
    DiagnosticReport {
        schema_version: 1,
        product: PRODUCT_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol: PROTOCOL_VERSION,
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        generated_at: now_millis(),
        backend: redactor.redact(backend),
        database,
        daemon,
        checks,
        logs: None,
        redacted: true,
    }
}

pub fn attach_logs(report: &mut DiagnosticReport) -> Result<(), String> {
    let output = std::process::Command::new("journalctl")
        .args([
            "--user",
            "-u",
            "yylva-d",
            "-n",
            "100",
            "--no-pager",
            "-o",
            "cat",
        ])
        .output()
        .map_err(|error| error.to_string())?;
    let text = if output.status.success() {
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        format!(
            "journalctl unavailable: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    };
    let redactor = Redactor::from_environment();
    report.logs = Some(redactor.redact(&text));
    Ok(())
}

pub fn export(report: &DiagnosticReport, path: &Path, force: bool) -> Result<(), String> {
    if path.exists() && !force {
        return Err(format!(
            "{} already exists; pass --force to replace it",
            path.display()
        ));
    }
    if let Ok(metadata) = std::fs::symlink_metadata(path)
        && metadata.file_type().is_symlink()
    {
        return Err("refusing to write diagnostics through a symlink".to_owned());
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temporary = parent.join(format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("diagnostics"),
        std::process::id()
    ));
    let contents = serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?;
    {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|error| format!("cannot create diagnostics file: {error}"))?;
        file.write_all(&contents)
            .map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
    }
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())?;
    Ok(())
}

fn check_directory(name: &str, path: &Path) -> Check {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => Check::new(name, CheckStatus::Ok, "present"),
        Ok(_) => Check::new(name, CheckStatus::Fail, "not a directory"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Check::new(name, CheckStatus::Warn, "will be created")
        }
        Err(error) => Check::new(name, CheckStatus::Fail, error.to_string()),
    }
}

fn check_private_file(name: &str, path: &Path) -> Check {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Check::new(name, CheckStatus::Warn, "not present");
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        if mode & 0o077 == 0 {
            Check::new(name, CheckStatus::Ok, format!("mode {mode:04o}"))
        } else {
            Check::new(
                name,
                CheckStatus::Fail,
                format!("mode {mode:04o}, expected 0600"),
            )
        }
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Check::new(name, CheckStatus::Ok, "present")
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_tokens_and_paths() {
        let redactor = Redactor::new(vec![
            "super-secret-value".to_owned(),
            "0123456789abcdef0123456789abcdef".to_owned(),
        ]);
        let api_canary = "c".repeat(20);
        let input = format!(
            "home={} token=super-secret-value auth=Bearer {} api_key={api_canary}",
            dirs::home_dir().unwrap().display(),
            "0123456789abcdef0123456789abcdef"
        );
        let output = redactor.redact(&input);
        assert!(!output.contains("super-secret-value"));
        assert!(!output.contains("0123456789abcdef0123456789abcdef"));
        assert!(!output.contains(&api_canary));
        assert!(output.contains('~'));
    }

    #[test]
    fn export_is_private_and_does_not_overwrite_by_default() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("diagnostics.json");
        let report = collect(None, "test");
        export(&report, &path, false).expect("export");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        assert!(export(&report, &path, false).is_err());
        export(&report, &path, true).expect("force");
        let contents = std::fs::read_to_string(&path).expect("contents");
        assert!(contents.contains("\"redacted\": true"));
        assert!(!contents.contains("runtime_file\": \"/"));
    }

    #[test]
    fn report_never_contains_runtime_token() {
        let report = collect(None, "test");
        let text = serde_json::to_string(&report).expect("json");
        if let Ok(contents) = std::fs::read_to_string(yylva_core::runtime_file())
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&contents)
            && let Some(token) = value.get("token").and_then(|value| value.as_str())
        {
            assert!(!text.contains(token));
        }
    }
}
