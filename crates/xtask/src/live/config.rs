use super::{Check, Outcome};
use rustix::fs::OFlags;
use serde::Deserialize;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const INVALID: &str = "check the private yylva-dev configuration and its permissions";
const SIZE: u64 = 8192;

pub(super) enum Config {
    Native(Native),
    Remote(Remote),
    Team(Team),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File<T> {
    profile: String,
    target: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Native {
    pub provider: String,
    pub url: String,
    pub model: String,
    pub api_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remote {
    pub kind: String,
    pub url: String,
    pub credential: String,
    pub session_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Team {
    pub executable: PathBuf,
    pub model: String,
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn endpoint(url: &str, local: bool) -> bool {
    if yylva_opencode::OpenCodeClient::validate_endpoint(url, false).is_err() {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let normalized = host.trim_end_matches('.');
    let ip = normalized
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .ok()
        .map(|addr| addr.to_canonical());
    if normalized.is_empty() || ip.is_some_and(|addr| addr.is_unspecified() || addr.is_multicast())
    {
        return false;
    }
    let loopback = normalized == "localhost"
        || normalized.ends_with(".localhost")
        || ip.is_some_and(|addr| addr.is_loopback());
    // A native development server must have an explicit loopback port or HTTPS.
    // The device trial measures off-machine TLS, so it never accepts loopback.
    if loopback {
        return local
            && matches!(host, "127.0.0.1" | "localhost" | "[::1]")
            && parsed.port().is_some_and(|p| p > 0);
    }
    parsed.scheme() == "https" && parsed.port() != Some(0)
}

fn target<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Outcome<T> {
    let file: File<T> = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    (file.profile == "yylva-dev")
        .then_some(file.target)
        .ok_or(INVALID)
}

impl Config {
    pub fn load(check: Check) -> Outcome<Self> {
        let path = std::env::var_os("YYLVA_VERIFY_CONFIG").ok_or(INVALID)?;
        Self::read(check, Path::new(&path))
    }

    pub(super) fn read(check: Check, path: &Path) -> Outcome<Self> {
        let name = format!("yylva-dev-{}.json", check.name());
        if !path.is_absolute() || path.file_name().and_then(|f| f.to_str()) != Some(name.as_str()) {
            return Err(INVALID);
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(path)
            .map_err(|_| INVALID)?;
        let meta = file.metadata().map_err(|_| INVALID)?;
        if !meta.is_file()
            || meta.mode() & 0o7777 != 0o600
            || meta.nlink() != 1
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.len() > SIZE
        {
            return Err(INVALID);
        }
        let mut bytes = Vec::new();
        file.take(SIZE + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 > SIZE {
            return Err(INVALID);
        }
        match check {
            Check::NativeProvider => {
                let t: Native = target(&bytes)?;
                if !matches!(t.provider.as_str(), "openai-compatible" | "anthropic")
                    || !endpoint(&t.url, true)
                    || !valid_text(&t.model, 256)
                    || t.api_key.as_deref().is_some_and(|k| !valid_text(k, 4096))
                {
                    return Err(INVALID);
                }
                Ok(Self::Native(t))
            }
            Check::RemoteDevice => {
                let t: Remote = target(&bytes)?;
                if !matches!(t.kind.as_str(), "opencode" | "remote-harness")
                    || !endpoint(&t.url, false)
                    || !valid_text(&t.credential, 4096)
                    || !yylva_core::valid_resource_id(&t.session_id)
                {
                    return Err(INVALID);
                }
                Ok(Self::Remote(t))
            }
            Check::OpencodeTeam => {
                let t: Team = target(&bytes)?;
                let binary = t.executable.symlink_metadata().map_err(|_| INVALID)?;
                if !t.executable.is_absolute()
                    || !binary.is_file()
                    || binary.mode() & 0o111 == 0
                    || binary.mode() & 0o6022 != 0
                    || !matches!(binary.uid(), 0)
                        && binary.uid() != rustix::process::geteuid().as_raw()
                    || !t
                        .model
                        .strip_prefix("opencode/")
                        .is_some_and(yylva_core::valid_resource_id)
                {
                    return Err(INVALID);
                }
                Ok(Self::Team(t))
            }
        }
    }
}
