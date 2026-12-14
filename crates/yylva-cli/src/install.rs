use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use yylva_client::Client;
use yylva_core::{HealthResponse, encode_component};

#[derive(Clone)]
struct Profile {
    name: &'static str,
    app_id: &'static str,
    service: &'static str,
    supervise: bool,
    development: bool,
}

fn profile(name: &str) -> Result<Profile, String> {
    match name {
        "production" => Ok(Profile {
            name: "production",
            app_id: "yylva",
            service: "yylva-d.service",
            supervise: true,
            development: false,
        }),
        "development" => Ok(Profile {
            name: "development",
            app_id: "yylva-dev",
            service: "yylva-dev-d.service",
            supervise: false,
            development: true,
        }),
        _ => Err(format!("unknown install profile: {name}")),
    }
}

// The wrapper selects the profile's XDG directories. A development name
// alone must never install a link to a production wrapper or enter cutover.
fn validate_stage(
    requested: &Profile,
    migrate: bool,
    receipt: &str,
    wrapper: Option<&str>,
) -> Result<(), String> {
    if requested.development && migrate {
        return Err("development installs cannot migrate production".to_owned());
    }
    let staged = receipt
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("profile="));
    if staged != Some(requested.name)
        || wrapper.is_some_and(|name| name != requested.name)
        || (requested.development && wrapper.is_none())
    {
        return Err(format!(
            "use the matching bin/yylva wrapper from tools/install-profile {}",
            requested.name
        ));
    }
    Ok(())
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
}

fn state_home() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
}

fn real_user_config_home() -> PathBuf {
    home().join(".config")
}

fn current_link(profile: &Profile) -> PathBuf {
    if profile.development {
        data_home().join("yylva/current-development")
    } else {
        data_home().join("yylva/current")
    }
}

fn staged_prefix() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let prefix = executable
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "cannot determine install prefix".to_owned())?
        .to_path_buf();
    if prefix.join("share/yylva/qml/yylva/App.qml").is_file() {
        Ok(prefix)
    } else {
        Err(format!(
            "{} does not contain a staged yylva_ payload; run tools/install-profile first",
            prefix.display()
        ))
    }
}

fn install_file(source: &Path, destination: &Path) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = destination.with_extension(format!(
        "{}tmp-{}",
        destination
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| format!("{value}."))
            .unwrap_or_default(),
        std::process::id()
    ));
    std::fs::copy(source, &temporary).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, destination).map_err(|error| error.to_string())?;
    Ok(())
}

fn copy_dir(source: &Path, destination: &Path) -> Result<(), String> {
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    for entry in std::fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if file_type.is_symlink() {
            let link = std::fs::read_link(entry.path()).map_err(|error| error.to_string())?;
            let _ = std::fs::remove_file(&target);
            #[cfg(unix)]
            std::os::unix::fs::symlink(link, &target).map_err(|error| error.to_string())?;
        } else {
            std::fs::copy(entry.path(), &target).map_err(|error| error.to_string())?;
            let permissions = std::fs::metadata(entry.path())
                .map_err(|error| error.to_string())?
                .permissions();
            std::fs::set_permissions(&target, permissions).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn replace_dir(source: &Path, destination: &Path) -> Result<(), String> {
    let parent = destination
        .parent()
        .ok_or_else(|| "invalid destination".to_owned())?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let name = destination
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("plugin");
    let temporary = parent.join(format!(".{name}.tmp-{}", std::process::id()));
    let old = parent.join(format!(".{name}.old-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    let _ = std::fs::remove_dir_all(&old);
    copy_dir(source, &temporary)?;
    if destination.exists() {
        std::fs::rename(destination, &old).map_err(|error| error.to_string())?;
    }
    if let Err(error) = std::fs::rename(&temporary, destination) {
        if old.exists() {
            let _ = std::fs::rename(&old, destination);
        }
        return Err(error.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

fn symlink(target: &Path, link: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let _ = std::fs::remove_file(link);
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).map_err(|error| error.to_string())?;
    Ok(())
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let status = systemctl_command()
        .args(args)
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("systemctl --user {} failed", args.join(" ")))
    }
}

fn systemctl_ok(args: &[&str]) -> bool {
    systemctl_command()
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

fn systemctl_optional(args: &[&str]) {
    // Optional legacy units may not exist; keep their expected failures from
    // making an otherwise successful migration look broken.
    let _ = systemctl_command().args(args).output();
}

fn systemctl_command() -> Command {
    // Development profiles move XDG_RUNTIME_DIR to an isolated directory.
    // systemctl still needs the real user manager socket.
    let runtime = user_runtime_dir();
    let mut command = Command::new("systemctl");
    command.arg("--user").env("XDG_RUNTIME_DIR", &runtime).env(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={}/bus", runtime.display()),
    );
    command
}

fn user_runtime_dir() -> PathBuf {
    let uid = Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .unwrap_or_else(|| "1000".to_owned());
    let runtime = PathBuf::from(format!("/run/user/{uid}"));
    if runtime.exists() {
        runtime
    } else {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or(runtime)
    }
}

fn patch_development_qml(root: &Path) -> Result<(), String> {
    for entry in walk(root)? {
        if entry.is_dir() {
            continue;
        }
        let extension = entry
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        let is_script = entry
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|name| name == "yylva-app" || name == "lucia-agentchat-app");
        if !matches!(extension, "qml" | "js" | "json") && !is_script {
            continue;
        }
        let contents = std::fs::read_to_string(&entry).map_err(|error| error.to_string())?;
        let patched = contents
            .replace("\"id\": \"yylva.agents\"", "\"id\": \"yylva-dev.agents\"")
            .replace("\"id\": \"yylva\"", "\"id\": \"yylva-dev\"")
            .replace(
                "moduleName: \"yylva.agents\"",
                "moduleName: \"yylva-dev.agents\"",
            )
            .replace(
                "ipcTarget: \"yylva.agents\"",
                "ipcTarget: \"yylva-dev.agents\"",
            )
            .replace("moduleName: \"yylva\"", "moduleName: \"yylva-dev\"")
            .replace("ipcTarget: \"yylva\"", "ipcTarget: \"yylva-dev\"")
            .replace("target: \"yylva.app\"", "target: \"yylva-dev.app\"")
            .replace("title: \"yylva_\"", "title: \"yylva_ (development)\"")
            .replace("../yylva.agents/", "../yylva-dev.agents/")
            .replace("omarchy-shell yylva show", "omarchy-shell yylva-dev show")
            .replace("QS_APP_ID=\"yylva\"", "QS_APP_ID=\"yylva-dev\"")
            .replace(
                "YYLVA_SERVICE_NAME=\"yylva-d.service\"",
                "YYLVA_SERVICE_NAME=\"yylva-dev-d.service\"",
            )
            .replace("call -- yylva.app show", "call -- yylva-dev.app show");
        std::fs::write(&entry, patched).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn walk(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    if !root.exists() {
        return Ok(files);
    }
    for entry in std::fs::read_dir(root).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            files.extend(walk(&path)?);
        } else {
            files.push(path);
        }
    }
    Ok(files)
}

fn link_plugin_imports(plugin: &Path) -> Result<(), String> {
    let qs = plugin.join("qs");
    std::fs::create_dir_all(&qs).map_err(|error| error.to_string())?;
    symlink(
        Path::new("/usr/share/omarchy/shell/Commons"),
        &qs.join("Commons"),
    )?;
    symlink(Path::new("/usr/share/omarchy/shell/Ui"), &qs.join("Ui"))?;
    Ok(())
}

fn install_payload(profile: &Profile, prefix: &Path) -> Result<(), String> {
    let share = prefix.join("share/yylva");
    let plugin_root = config_home().join("omarchy/plugins");
    let desktop_plugin = plugin_root.join(profile.app_id);
    let agents_id = if profile.development {
        "yylva-dev.agents"
    } else {
        "yylva.agents"
    };
    let agents_plugin = plugin_root.join(agents_id);
    replace_dir(&share.join("qml/yylva"), &desktop_plugin)?;
    replace_dir(&share.join("qml/yylva.agents"), &agents_plugin)?;
    if profile.development {
        patch_development_qml(&desktop_plugin)?;
        patch_development_qml(&agents_plugin)?;
    }
    link_plugin_imports(&desktop_plugin)?;
    link_plugin_imports(&agents_plugin)?;

    let current = current_link(profile);
    if current != prefix {
        symlink(prefix, &current)?;
    }
    let local_bin = home().join(".local/bin");
    std::fs::create_dir_all(&local_bin).map_err(|error| error.to_string())?;
    let cli_name = if profile.development {
        "yylva-dev"
    } else {
        "yylva"
    };
    symlink(&current.join("bin/yylva"), &local_bin.join(cli_name))?;

    let desktop_template = if profile.development {
        "yylva-dev.desktop.in"
    } else {
        "yylva.desktop.in"
    };
    let desktop = std::fs::read_to_string(share.join("packaging").join(desktop_template))
        .map_err(|error| error.to_string())?
        .replace("@BIN@", &local_bin.to_string_lossy());
    let desktop_dir = data_home().join("applications");
    std::fs::create_dir_all(&desktop_dir).map_err(|error| error.to_string())?;
    std::fs::write(
        desktop_dir.join(format!("{}.desktop", profile.app_id)),
        desktop,
    )
    .map_err(|error| error.to_string())?;

    let service_template = std::fs::read_to_string(share.join("packaging/yylva-d.service.in"))
        .map_err(|error| error.to_string())?
        .replace("@CURRENT@", &current.to_string_lossy())
        .replace("@PROFILE@", profile.name)
        .replace("@SERVICE@", profile.service)
        .replace("@SUPERVISE@", if profile.supervise { "1" } else { "0" })
        .replace("@READ_ONLY@", if profile.development { "1" } else { "0" });
    let service_dir = real_user_config_home().join("systemd/user");
    std::fs::create_dir_all(&service_dir).map_err(|error| error.to_string())?;
    std::fs::write(service_dir.join(profile.service), service_template)
        .map_err(|error| error.to_string())?;
    let _ = crate::icons::run_with_options(None, profile.app_id, !profile.development);
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct BackupEntry {
    path: String,
    existed: bool,
    kind: String,
    backup: String,
    link_target: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct BackupManifest {
    created_at: i64,
    sync_was_active: bool,
    #[serde(default)]
    yylva_was_active: bool,
    entries: Vec<BackupEntry>,
}

struct Backup {
    directory: PathBuf,
    manifest: BackupManifest,
}

fn backup_candidates() -> Vec<PathBuf> {
    let home = home();
    vec![
        home.join(".config/omarchy/plugins/lucia.agentchat"),
        home.join(".config/omarchy/plugins/lucia.agents"),
        home.join(".config/omarchy/agentchat"),
        home.join(".local/state/omarchy/agentchat"),
        home.join(".local/share/applications/lucia-agentchat.desktop"),
        home.join(".config/systemd/user/lucia-agentd.service"),
        home.join(".config/systemd/user/graphical-session.target.wants/lucia-agentd.service"),
        home.join(".config/omarchy/shell.json"),
        home.join(".config/hypr/looknfeel.lua"),
        home.join(".config/hypr/holmgang.lua"),
        home.join(".config/hypr/yylva.lua"),
        home.join(".config/omarchy/hooks/theme-set.d/15-holmgang-icon"),
        home.join(".config/omarchy/hooks/theme-set.d/16-yylva-icons"),
        home.join(".config/omarchy/plugins/yylva"),
        home.join(".config/omarchy/plugins/yylva.agents"),
        home.join(".local/share/applications/yylva.desktop"),
        home.join(".config/systemd/user/yylva-d.service"),
        home.join(".local/share/yylva/current"),
        home.join(".local/state/yylva"),
        home.join(".config/yylva"),
        home.join(".local/bin/yylva"),
        home.join(".local/bin/oc"),
    ]
}

fn backup_path(path: &Path, destination: &Path) -> Result<BackupEntry, String> {
    let existed = path.symlink_metadata().is_ok();
    let mut entry = BackupEntry {
        path: path.to_string_lossy().into_owned(),
        existed,
        kind: "missing".to_owned(),
        backup: String::new(),
        link_target: None,
    };
    if !existed {
        return Ok(entry);
    }
    let file_type = path.symlink_metadata().map_err(|error| error.to_string())?;
    if file_type.is_symlink() {
        entry.kind = "symlink".to_owned();
        entry.link_target = Some(
            std::fs::read_link(path)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .into_owned(),
        );
    } else if file_type.is_dir() {
        entry.kind = "dir".to_owned();
        entry.backup = destination.to_string_lossy().into_owned();
        copy_dir(path, destination)?;
    } else {
        entry.kind = "file".to_owned();
        entry.backup = destination.to_string_lossy().into_owned();
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::copy(path, destination).map_err(|error| error.to_string())?;
    }
    Ok(entry)
}

fn create_backup() -> Result<Backup, String> {
    let yylva_was_active = systemctl_ok(&["is-active", "--quiet", "yylva-d.service"]);
    let sync_was_active = systemctl_ok(&["is-active", "--quiet", "lucia-sync.timer"]);
    if yylva_was_active {
        // The database is in WAL mode; stop the daemon so the rollback copy is
        // a consistent snapshot rather than a half-written WAL state.
        systemctl(&["stop", "yylva-d.service"])?;
    } else {
        systemctl_optional(&["stop", "lucia-sync.timer"]);
        systemctl_optional(&["stop", "lucia-agentd.service"]);
        stop_legacy_qml();
    }
    let result = (|| -> Result<Backup, String> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let prefix = if yylva_was_active {
            "yylva"
        } else {
            "holmgang"
        };
        let directory = data_home().join("yylva/backups").join(format!(
            "{prefix}-{stamp}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| error.to_string())?;
        }
        let mut entries = Vec::new();
        for (index, path) in backup_candidates().iter().enumerate() {
            let destination = directory.join("files").join(index.to_string());
            entries.push(backup_path(path, &destination)?);
        }
        let manifest = BackupManifest {
            created_at: i64::try_from(stamp).unwrap_or(i64::MAX),
            sync_was_active,
            yylva_was_active,
            entries,
        };
        std::fs::write(
            directory.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        Ok(Backup {
            directory,
            manifest,
        })
    })();
    if result.is_err() && yylva_was_active {
        let _ = systemctl(&["start", "yylva-d.service"]);
    }
    result
}

fn stop_legacy_qml() {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        if pid == std::process::id() {
            continue;
        }
        let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let arguments: Vec<String> = cmdline
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        if arguments
            .iter()
            .any(|argument| argument.contains("lucia.agentchat/App.qml"))
            && arguments.iter().any(|argument| argument.contains("qs"))
        {
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
    }
}

fn validate_backup(backup: &Backup) -> Result<(), String> {
    let base = backup
        .directory
        .canonicalize()
        .map_err(|error| format!("backup directory: {error}"))?;
    let candidates = backup_candidates();
    for entry in &backup.manifest.entries {
        let destination = PathBuf::from(&entry.path);
        if !candidates.iter().any(|candidate| candidate == &destination) {
            return Err(format!(
                "backup entry is outside the allowed restore set: {}",
                entry.path
            ));
        }
        if !entry.existed {
            continue;
        }
        match entry.kind.as_str() {
            "dir" | "file" => {
                if entry.backup.is_empty() {
                    return Err("backup entry has no payload".to_owned());
                }
                let payload = if Path::new(&entry.backup).is_absolute() {
                    PathBuf::from(&entry.backup)
                } else {
                    base.join(&entry.backup)
                };
                let payload = payload
                    .canonicalize()
                    .map_err(|error| format!("backup payload: {error}"))?;
                if !payload.starts_with(&base) {
                    return Err("backup payload escapes the backup directory".to_owned());
                }
                if entry.kind == "dir" && !payload.is_dir() {
                    return Err("backup payload is not a directory".to_owned());
                }
                if entry.kind == "file" && !payload.is_file() {
                    return Err("backup payload is not a file".to_owned());
                }
            }
            "symlink" => {
                if entry.link_target.is_none() {
                    return Err("symlink backup entry has no target".to_owned());
                }
            }
            "missing" => {}
            other => return Err(format!("unknown backup entry kind: {other}")),
        }
    }
    Ok(())
}

fn restore_backup(backup: &Backup) -> Result<(), String> {
    validate_backup(backup)?;
    let _ = systemctl(&["stop", "yylva-d.service"]);
    if !backup.manifest.yylva_was_active {
        let _ = systemctl(&["stop", "yylva-dev-d.service"]);
    }
    for entry in &backup.manifest.entries {
        let path = PathBuf::from(&entry.path);
        if path.symlink_metadata().is_ok() {
            if path.is_dir() && !path.is_symlink() {
                std::fs::remove_dir_all(&path).map_err(|error| error.to_string())?;
            } else {
                std::fs::remove_file(&path).map_err(|error| error.to_string())?;
            }
        }
        if !entry.existed {
            continue;
        }
        match entry.kind.as_str() {
            "dir" => copy_dir(Path::new(&entry.backup), &path)?,
            "file" => {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                std::fs::copy(&entry.backup, &path).map_err(|error| error.to_string())?;
            }
            "symlink" => {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                if let Some(target) = &entry.link_target {
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(target, &path).map_err(|error| error.to_string())?;
                }
            }
            _ => {}
        }
    }
    let _ = systemctl(&["daemon-reload"]);
    if backup.manifest.yylva_was_active {
        // Upgrade rollback: the backup contains the prior yylva binaries,
        // plugins and pre-v4 database. Restore them as one unit.
        let _ = systemctl(&["enable", "yylva-d.service"]);
        systemctl(&["restart", "yylva-d.service"])?;
        return Ok(());
    }
    let _ = systemctl(&["disable", "yylva-d.service"]);
    let _ = systemctl(&["disable", "yylva-dev-d.service"]);
    let _ = systemctl(&["enable", "lucia-agentd.service"]);
    let _ = systemctl(&["start", "lucia-agentd.service"]);
    if backup.manifest.sync_was_active {
        let _ = systemctl(&["start", "lucia-sync.timer"]);
    }
    let _ = Command::new("uwsm-app")
        .args(["--", "gtk-launch", "--", "lucia-agentchat.desktop"])
        .spawn();
    Ok(())
}

fn migrate_devices() -> Result<usize, String> {
    let old = home().join(".config/omarchy/agentchat/backend.json");
    let Ok(contents) = std::fs::read_to_string(&old) else {
        return Ok(0);
    };
    import_devices(&contents, &yylva_core::config_dir().join("devices.json"))
}

fn import_devices(contents: &str, path: &Path) -> Result<usize, String> {
    let value: serde_json::Value =
        serde_json::from_str(contents).map_err(|error| error.to_string())?;
    let Some(devices) = value.get("devices").and_then(serde_json::Value::as_array) else {
        return Ok(0);
    };
    let mut migrated = Vec::new();
    for device in devices {
        let Some(id) = device.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if id == "local" || id.is_empty() {
            continue;
        }
        let mut entry = serde_json::Map::new();
        entry.insert("id".to_owned(), serde_json::Value::String(id.to_owned()));
        if let Some(kind) = device.get("kind") {
            entry.insert("kind".to_owned(), kind.clone());
        }
        if let Some(name) = device.get("name") {
            entry.insert("name".to_owned(), name.clone());
        }
        if let Some(url) = device.get("baseUrl").or_else(|| device.get("url")) {
            entry.insert("url".to_owned(), url.clone());
        }
        if let Some(token) = device.get("token").or_else(|| device.get("password")) {
            entry.insert("token".to_owned(), token.clone());
        }
        migrated.push(serde_json::Value::Object(entry));
    }
    let count = migrated.len();
    if count > 0 {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        // The daemon moves legacy tokens into its secret store on startup.
        // Keep the registry private from its first byte, even on replacement.
        let bytes = serde_json::to_vec_pretty(&migrated).map_err(|error| error.to_string())?;
        yylva_core::replace_private_file(path, &bytes).map_err(|error| error.to_string())?;
    }
    Ok(count)
}

fn update_shell_json(path: &Path) -> Result<(), String> {
    let contents = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut value: serde_json::Value =
        serde_json::from_str(&contents).map_err(|error| error.to_string())?;
    let Some(layout) = value
        .get_mut("bar")
        .and_then(|bar| bar.get_mut("layout"))
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Err("shell.json has no bar.layout".to_owned());
    };
    for section in [
        "left",
        "centerBegin",
        "center",
        "centerEnd",
        "right",
        "tray",
    ] {
        let Some(entries) = layout
            .get_mut(section)
            .and_then(serde_json::Value::as_array_mut)
        else {
            continue;
        };
        for entry in entries {
            let Some(object) = entry.as_object_mut() else {
                continue;
            };
            if object.get("id").and_then(serde_json::Value::as_str) == Some("lucia.agentchat") {
                object.insert(
                    "id".to_owned(),
                    serde_json::Value::String("yylva".to_owned()),
                );
            }
            if object.get("id").and_then(serde_json::Value::as_str) == Some("lucia.windows")
                && let Some(pinned) = object
                    .get_mut("pinned")
                    .and_then(serde_json::Value::as_array_mut)
            {
                for item in pinned {
                    if item.as_str() == Some("lucia-agentchat") {
                        *item = serde_json::Value::String("yylva".to_owned());
                    }
                }
            }
        }
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn runtime_health() -> Result<HealthResponse, String> {
    Client::discover(Duration::from_secs(2))?.health()
}

fn daemon_get(path: &str) -> Result<serde_json::Value, String> {
    Client::discover(Duration::from_secs(5))?.get(path)
}

fn daemon_post(path: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    Client::discover(Duration::from_secs(10))?.post(path, body)
}

fn clear_unsafe_permissions() -> usize {
    let Ok(sessions) = daemon_get("/v1/sessions?limit=500") else {
        return 0;
    };
    let Some(items) = sessions
        .get("sessions")
        .and_then(serde_json::Value::as_array)
    else {
        return 0;
    };
    let mut cleared = 0;
    for session in items {
        let Some(id) = session.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Ok(detail) = daemon_get(&format!("/v1/sessions/{}", encode_component(id))) else {
            continue;
        };
        let Some(rules) = detail
            .get("data")
            .and_then(|data| data.get("permissions"))
            .and_then(serde_json::Value::as_array)
        else {
            continue;
        };
        let mut changed = false;
        let filtered: Vec<serde_json::Value> = rules
            .iter()
            .filter(|rule| {
                let unsafe_rule = rule.get("action").and_then(serde_json::Value::as_str)
                    == Some("*")
                    && rule.get("resource").and_then(serde_json::Value::as_str) == Some("*")
                    && rule.get("effect").and_then(serde_json::Value::as_str) == Some("allow");
                if unsafe_rule {
                    changed = true;
                }
                !unsafe_rule
            })
            .cloned()
            .collect();
        if changed {
            let body = serde_json::json!({
                "permissions": filtered,
                "deviceId": session.get("device_id").and_then(serde_json::Value::as_str).unwrap_or("local"),
                "requestId": format!("migrate-permissions-{id}")
            });
            if daemon_post(
                &format!(
                    "/v1/sessions/{}/action/permissions.update",
                    encode_component(id)
                ),
                &body,
            )
            .is_ok()
            {
                cleared += 1;
            }
        }
    }
    cleared
}

fn wait_until_ready() -> Result<HealthResponse, String> {
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut last_error = String::new();
    while Instant::now() < deadline {
        match runtime_health() {
            Ok(health) if health.status == "ok" && health.database == "ok" => {
                if daemon_get("/v1/sessions?limit=1").is_ok() {
                    return Ok(health);
                }
                last_error = "daemon is up but OpenCode sessions are unavailable".to_owned();
            }
            Ok(health) => last_error = format!("daemon status: {}", health.status),
            Err(error) => last_error = error,
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(last_error)
}

fn migrate_system(profile: &Profile, share: &Path, backup: &Path) -> Result<String, String> {
    let home = home();
    update_shell_json(&home.join(".config/omarchy/shell.json"))?;
    let looknfeel = home.join(".config/hypr/looknfeel.lua");
    if looknfeel.exists() {
        let contents = std::fs::read_to_string(&looknfeel).map_err(|error| error.to_string())?;
        let updated = if contents.contains("pcall(require, \"hypr.holmgang\")") {
            contents.replace(
                "pcall(require, \"hypr.holmgang\")",
                "pcall(require, \"hypr.yylva\")",
            )
        } else if contents.contains("pcall(require, \"hypr.yylva\")") {
            contents
        } else {
            format!("{contents}\npcall(require, \"hypr.yylva\")\n")
        };
        std::fs::write(&looknfeel, updated).map_err(|error| error.to_string())?;
    }

    let hook_dir = home.join(".config/omarchy/hooks/theme-set.d");
    std::fs::create_dir_all(&hook_dir).map_err(|error| error.to_string())?;
    let _ = std::fs::remove_file(hook_dir.join("15-holmgang-icon"));
    let hook = hook_dir.join("16-yylva-icons");
    install_file(&share.join("packaging/yylva-theme-hook"), &hook)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| error.to_string())?;
    }

    let _ = std::fs::remove_file(home.join(".local/share/applications/lucia-agentchat.desktop"));
    let _ =
        std::fs::remove_file(home.join(".config/omarchy/plugins/lucia.agentchat/active-run.json"));
    let _ = std::fs::remove_file(home.join(".local/state/omarchy/agentchat/active-run.json"));
    let _ = std::fs::remove_dir_all(home.join(".config/omarchy/plugins/lucia.agentchat"));
    let _ = std::fs::remove_dir_all(home.join(".config/omarchy/plugins/lucia.agents"));
    let _ = symlink(
        &config_home().join("omarchy/plugins/yylva/bin/oc"),
        &home.join(".local/bin/oc"),
    );

    let _ = systemctl(&["daemon-reload"]);
    systemctl_optional(&["disable", "lucia-agentd.service"]);
    let _ = systemctl(&["enable", profile.service]);
    let (devices_migrated, devices_error) = match migrate_devices() {
        Ok(count) => (count, serde_json::Value::Null),
        Err(error) => {
            eprintln!("yylva: device migration was incomplete: {error}");
            (0, serde_json::Value::String(error))
        }
    };
    systemctl(&["restart", profile.service])?;
    let health = wait_until_ready()?;
    let cleared = clear_unsafe_permissions();
    let report = serde_json::json!({
        "migratedAt": state::now_millis(),
        "backup": backup.to_string_lossy(),
        "daemon": health,
        "sessions": "OpenCode sessions remain in OpenCode and are listed through the daemon",
        "activeRuns": "archived in the backup and not resumed",
        "unsafeWildcardPermissionsCleared": cleared,
        "devicesMigrated": devices_migrated,
        "devicesMigrationError": devices_error,
        "syncTimer": "left stopped until dotfiles stop distributing application source"
    });
    let report_dir = state_home().join("yylva");
    std::fs::create_dir_all(&report_dir).map_err(|error| error.to_string())?;
    std::fs::write(
        report_dir.join("migration-report.json"),
        serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    Ok(format!(
        "migrated to yylva_; backup preserved, {} unsafe permission override(s) cleared",
        cleared
    ))
}

mod state {
    pub fn now_millis() -> i64 {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        i64::try_from(millis).unwrap_or(i64::MAX)
    }
}

pub fn install(profile_name: &str, dry_run: bool, migrate: bool) -> Result<String, String> {
    let profile = profile(profile_name)?;
    if profile.name == "production" && !migrate {
        let installed = config_home()
            .join("omarchy/plugins/yylva/App.qml")
            .is_file();
        if !installed {
            return Err(
                "production installation requires --migrate so both icons move together".to_owned(),
            );
        }
    }
    let prefix = staged_prefix()?;
    let receipt = std::fs::read_to_string(prefix.join("receipt"))
        .map_err(|error| format!("cannot read staged profile receipt: {error}"))?;
    validate_stage(
        &profile,
        migrate,
        &receipt,
        std::env::var("YYLVA_PROFILE").ok().as_deref(),
    )?;
    if dry_run {
        return Ok(format!(
            "would install {} profile from {} (migrate={migrate})",
            profile.name,
            prefix.display()
        ));
    }
    if !migrate {
        install_payload(&profile, &prefix)?;
        let _ = systemctl(&["daemon-reload"]);
        return Ok(format!(
            "installed {} profile; run `{} gui` or start {}",
            profile.name,
            if profile.development {
                "yylva-dev"
            } else {
                "yylva"
            },
            profile.service
        ));
    }

    let backup = create_backup()?;
    let share = prefix.join("share/yylva");
    let result = (|| -> Result<String, String> {
        install_payload(&profile, &prefix)?;
        migrate_system(&profile, &share, &backup.directory)
    })();
    if let Err(error) = result {
        let rollback_result = restore_backup(&backup);
        return Err(format!(
            "migration failed: {error}; rollback: {}",
            match rollback_result {
                Ok(()) => format!("restored {}", backup.directory.display()),
                Err(rollback) => format!("failed: {rollback}"),
            }
        ));
    }
    Ok(format!(
        "{}; rollback backup: {}",
        result.unwrap_or_default(),
        backup.directory.display()
    ))
}

pub fn rollback(path: &Path) -> Result<String, String> {
    let manifest_path = path.join("manifest.json");
    let manifest: BackupManifest =
        serde_json::from_slice(&std::fs::read(&manifest_path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let backup = Backup {
        directory: path.to_path_buf(),
        manifest,
    };
    restore_backup(&backup)?;
    let product = if backup.manifest.yylva_was_active {
        "yylva_"
    } else {
        "Holmgang"
    };
    Ok(format!("restored {product} from {}", path.display()))
}

fn apply_qs_environment(
    command: &mut Command,
    runtime_file: &Path,
    qml_import: &str,
    app_id: &str,
    service: &str,
) {
    let runtime_dir = user_runtime_dir();
    command
        .env("XDG_RUNTIME_DIR", &runtime_dir)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", runtime_dir.display()),
        )
        .env("QML2_IMPORT_PATH", qml_import)
        .env("QS_APP_ID", app_id)
        .env("YYLVA_SERVICE_NAME", service)
        .env("YYLVA_RUNTIME_FILE", runtime_file);
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland");
    if wayland {
        command.env("QT_QPA_PLATFORM", "wayland");
    }
}

pub fn gui() -> Result<(), String> {
    let development = std::env::var("YYLVA_PROFILE").as_deref() == Ok("development");
    let app_id = if development { "yylva-dev" } else { "yylva" };
    let service = if development {
        "yylva-dev-d.service"
    } else {
        "yylva-d.service"
    };
    let plugin = config_home().join("omarchy/plugins").join(app_id);
    let app = plugin.join("App.qml");
    if !app.is_file() {
        return Err(format!(
            "yylva_ GUI is not installed at {}",
            plugin.display()
        ));
    }
    let runtime = std::env::var_os("YYLVA_RUNTIME_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .map(|path| path.join("yylva/daemon.json"))
                .unwrap_or_else(|| state_home().join("yylva/run/daemon.json"))
        });
    let _ = systemctl(&["start", service]);
    let qml_import = std::env::var("QML2_IMPORT_PATH").unwrap_or_default();
    let qml_import = if qml_import.is_empty() {
        plugin.to_string_lossy().into_owned()
    } else {
        format!("{}:{qml_import}", plugin.to_string_lossy())
    };
    let ipc_target = format!("{app_id}.app");
    let mut ipc_command = Command::new("qs");
    ipc_command
        .arg("ipc")
        .arg("-p")
        .arg(&app)
        .arg("call")
        .arg("--")
        .arg(&ipc_target)
        .arg("show");
    apply_qs_environment(&mut ipc_command, &runtime, &qml_import, app_id, service);
    let ipc = ipc_command.status();
    if ipc.is_ok_and(|status| status.success()) {
        return Ok(());
    }
    let mut command = Command::new("qs");
    command.arg("-n").arg("-p").arg(&app);
    apply_qs_environment(&mut command, &runtime, &qml_import, app_id, service);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec();
        Err(error.to_string())
    }
    #[cfg(not(unix))]
    {
        command.status().map_err(|error| error.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_requires_its_own_stage_and_wrapper() {
        let dev = profile("development").expect("development profile");
        let receipt = "profile=development\nmode=debug\n";
        assert!(validate_stage(&dev, false, receipt, Some("development")).is_ok());
        for (invalid, wrapper) in [
            ("", Some("development")),
            ("mode=debug\nprofile=development", Some("development")),
            ("profile=production", Some("development")),
            (receipt, None),
            (receipt, Some("production")),
        ] {
            assert!(validate_stage(&dev, false, invalid, wrapper).is_err());
        }
    }

    #[test]
    #[cfg(unix)]
    fn imported_device_registry_is_private_and_never_overwrites_a_link_target() {
        use std::fs;
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = tempfile::tempdir().unwrap();
        let other = root.path().join("other");
        fs::write(&other, "unchanged").unwrap();
        let registry = root.path().join("devices.json");
        symlink(&other, &registry).unwrap();
        let data = r#"{"devices":[{"id":"local"},{"id":"fixture","password":"test"}]}"#;
        assert_eq!(import_devices(data, &registry).unwrap(), 1);
        assert_eq!(fs::read_to_string(other).unwrap(), "unchanged");
        let meta = fs::symlink_metadata(&registry).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        let saved = fs::read(&registry).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),
            serde_json::json!([{"id":"fixture","token":"test"}])
        );
        assert_eq!(import_devices(r#"{"devices":[]}"#, &registry).unwrap(), 0);
        assert_eq!(fs::read(registry).unwrap(), saved);
    }

    #[test]
    fn migration_requires_production_at_every_step() {
        let dev = profile("development").expect("development profile");
        let prod = profile("production").expect("production profile");
        let development = "profile=development\nmode=debug\n";
        let production = "profile=production\nmode=release\n";
        assert!(validate_stage(&dev, true, development, Some("development")).is_err());
        assert!(validate_stage(&prod, true, development, Some("production")).is_err());
        assert!(validate_stage(&prod, true, production, Some("development")).is_err());
        assert!(validate_stage(&prod, true, production, Some("production")).is_ok());
    }

    fn manifest(entries: Vec<BackupEntry>) -> BackupManifest {
        BackupManifest {
            created_at: 0,
            sync_was_active: false,
            yylva_was_active: false,
            entries,
        }
    }

    #[test]
    fn rollback_rejects_destinations_outside_the_allowlist() {
        let directory = tempfile::tempdir().expect("tempdir");
        let backup = Backup {
            directory: directory.path().to_path_buf(),
            manifest: manifest(vec![BackupEntry {
                path: "/tmp/victim".to_owned(),
                existed: false,
                kind: "missing".to_owned(),
                backup: String::new(),
                link_target: None,
            }]),
        };
        assert!(validate_backup(&backup).is_err());
    }

    #[test]
    fn rollback_rejects_payloads_outside_the_backup() {
        let directory = tempfile::tempdir().expect("tempdir");
        let candidate = backup_candidates()
            .into_iter()
            .next()
            .expect("candidate path");
        let backup = Backup {
            directory: directory.path().to_path_buf(),
            manifest: manifest(vec![BackupEntry {
                path: candidate.to_string_lossy().into_owned(),
                existed: true,
                kind: "file".to_owned(),
                backup: "/etc/passwd".to_owned(),
                link_target: None,
            }]),
        };
        let error = validate_backup(&backup).expect_err("escape rejected");
        assert!(error.contains("escapes"));
    }
}
