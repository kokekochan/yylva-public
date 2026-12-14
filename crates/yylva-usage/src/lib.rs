//! Usage sources and compatibility projection.
//!
//! Sources are independent of OpenCode. They may read native provider APIs,
//! exported collector files, or a directory of legacy records. Secrets are
//! referenced by environment variable name and are never part of the
//! serialized configuration.

pub mod advisor;
mod limits;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use yylva_core::{UsageLimit, UsageSnapshot, UsageSource};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSpec {
    File {
        id: String,
        path: String,
    },
    Directory {
        id: String,
        path: String,
        #[serde(default)]
        provider_id: String,
    },
    Http {
        id: String,
        provider_id: String,
        url: String,
        #[serde(default)]
        token_env: String,
        #[serde(default)]
        allow_insecure_http: bool,
    },
}

impl SourceSpec {
    pub fn id(&self) -> &str {
        match self {
            Self::File { id, .. } | Self::Directory { id, .. } | Self::Http { id, .. } => id,
        }
    }

    pub fn describe(&self) -> Value {
        match self {
            Self::File { id, path } => json!({"id": id, "kind": "file", "path": path}),
            Self::Directory {
                id,
                path,
                provider_id,
            } => {
                json!({"id": id, "kind": "directory", "path": path, "provider_id": provider_id})
            }
            Self::Http {
                id,
                provider_id,
                url,
                token_env,
                allow_insecure_http,
            } => {
                let mut display_url = url.clone();
                if let Ok(mut parsed) = reqwest::Url::parse(url)
                    && (!parsed.username().is_empty() || parsed.password().is_some())
                {
                    let _ = parsed.set_username("");
                    let _ = parsed.set_password(None);
                    display_url = parsed.to_string();
                }
                json!({
                    "id": id,
                    "kind": "http",
                    "provider_id": provider_id,
                    "url": display_url,
                    "token_env": token_env,
                    "allow_insecure_http": allow_insecure_http,
                })
            }
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageConfig {
    #[serde(default)]
    pub sources: Vec<SourceSpec>,
    #[serde(default)]
    pub legacy_export_dir: Option<String>,
    #[serde(default)]
    pub refresh_interval_sec: u64,
}

impl UsageConfig {
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let contents = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        serde_json::from_str(&contents).map_err(|error| format!("invalid usage config: {error}"))
    }
}

pub fn build_sources(config: &UsageConfig) -> Vec<Box<dyn UsageSource>> {
    config
        .sources
        .iter()
        .map(|spec| -> Box<dyn UsageSource> {
            match spec {
                SourceSpec::File { id, path } => Box::new(FileSource {
                    id: id.clone(),
                    path: PathBuf::from(path),
                    directory: false,
                    provider_id: String::new(),
                }),
                SourceSpec::Directory {
                    id,
                    path,
                    provider_id,
                } => Box::new(FileSource {
                    id: id.clone(),
                    path: PathBuf::from(path),
                    directory: true,
                    provider_id: provider_id.clone(),
                }),
                SourceSpec::Http {
                    id,
                    provider_id,
                    url,
                    token_env,
                    allow_insecure_http,
                } => Box::new(HttpSource {
                    id: id.clone(),
                    provider_id: provider_id.clone(),
                    url: url.clone(),
                    token_env: token_env.clone(),
                    allow_insecure_http: *allow_insecure_http,
                }),
            }
        })
        .collect()
}

struct FileSource {
    id: String,
    path: PathBuf,
    directory: bool,
    provider_id: String,
}

#[async_trait]
impl UsageSource for FileSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn supports(&self, provider_id: &str) -> bool {
        self.provider_id.is_empty() || self.provider_id == provider_id
    }

    async fn collect(&self, _config: &Value) -> Result<Vec<UsageSnapshot>, String> {
        if !self.directory {
            let value = read_json_file(&self.path)?;
            return Ok(parse_records(&value, &self.id));
        }
        let mut entries = std::fs::read_dir(&self.path)
            .map_err(|error| format!("{}: {error}", self.path.display()))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
            .collect::<Vec<_>>();
        entries.sort();
        let mut snapshots = Vec::new();
        for path in entries {
            if let Ok(value) = read_json_file(&path) {
                snapshots.extend(parse_records(&value, &self.id));
            }
        }
        Ok(snapshots)
    }
}

struct HttpSource {
    id: String,
    provider_id: String,
    url: String,
    token_env: String,
    allow_insecure_http: bool,
}

#[async_trait]
impl UsageSource for HttpSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn supports(&self, provider_id: &str) -> bool {
        self.provider_id == provider_id
    }

    async fn collect(&self, _config: &Value) -> Result<Vec<UsageSnapshot>, String> {
        let url = reqwest::Url::parse(&self.url).map_err(|error| error.to_string())?;
        let loopback = url
            .host_str()
            .is_some_and(|host| host == "localhost" || host == "127.0.0.1" || host == "::1");
        if url.scheme() != "https"
            && !(self.allow_insecure_http || (url.scheme() == "http" && loopback))
        {
            return Err("remote usage sources require HTTPS".to_owned());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("usage source URL must not contain credentials".to_owned());
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| error.to_string())?;
        let mut request = client.get(url);
        if !self.token_env.is_empty()
            && let Ok(token) = std::env::var(&self.token_env)
            && !token.is_empty()
        {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .await
            .map_err(|error| format!("usage source {}: {error}", self.id))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("usage source {} returned HTTP {status}", self.id));
        }
        let bytes = response.bytes().await.map_err(|error| error.to_string())?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err("usage response is too large".to_owned());
        }
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid usage JSON: {error}"))?;
        Ok(parse_records(&value, &self.id))
    }
}

fn read_json_file(path: &Path) -> Result<Value, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if metadata.len() > 4 * 1024 * 1024 {
        return Err(format!("{} is too large", path.display()));
    }
    let contents = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&contents).map_err(|error| format!("invalid JSON: {error}"))
}

/// Parse canonical snapshots, a `{"snapshots": [...]}` envelope, or the legacy
/// QML record shape.
pub fn parse_records(value: &Value, source_id: &str) -> Vec<UsageSnapshot> {
    let values = if let Some(items) = value.as_array() {
        items.clone()
    } else if let Some(items) = value.get("snapshots").and_then(Value::as_array) {
        items.clone()
    } else {
        vec![value.clone()]
    };
    values
        .iter()
        .filter_map(|value| parse_record(value, source_id))
        .collect()
}

fn parse_record(value: &Value, source_id: &str) -> Option<UsageSnapshot> {
    if value.get("provider_id").is_some()
        && value.get("source").is_some()
        && (value.get("collected_at").is_some() || value.get("metadata").is_some())
        && let Some(mut snapshot) = native_record(value)
    {
        if snapshot.source.is_empty() {
            snapshot.source = source_id.to_owned();
        }
        return Some(snapshot);
    }
    let provider_id = value
        .get("providerID")
        .or_else(|| value.get("providerId"))
        .or_else(|| value.get("provider_id"))
        .or_else(|| value.get("id"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if provider_id.is_empty() {
        return None;
    }
    let account_id = value
        .get("accountId")
        .or_else(|| value.get("account_id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            value
                .get("accounts")
                .and_then(Value::as_array)
                .and_then(|accounts| {
                    accounts
                        .iter()
                        .find(|account| {
                            account
                                .get("active")
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        })
                        .or_else(|| accounts.first())
                })
                .and_then(|account| account.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let plan = value
        .get("tierLabel")
        .or_else(|| value.get("plan"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let limits = value
        .get("limits")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(limits::parse).collect())
        .unwrap_or_default();
    let stats = legacy_stats(value);
    let scope = value
        .get("scope")
        .and_then(Value::as_str)
        .unwrap_or("device")
        .to_owned();
    let mut legacy = value.clone();
    redact(&mut legacy);
    Some(UsageSnapshot {
        source: source_id.to_owned(),
        provider_id,
        account_id,
        plan,
        limits,
        balance: value.get("balance").cloned(),
        spend: value.get("spend").cloned(),
        tokens: value.get("tokens").cloned().unwrap_or_else(|| json!({})),
        metadata: json!({
            "scope": scope,
            "name": value.get("name").cloned().unwrap_or(Value::Null),
            "stats": stats,
            "retry_advised": value.get("retryAdvised").cloned().unwrap_or(Value::Bool(false)),
            "retry_at": timestamp_ms(value.get("retryAt").or_else(|| value.get("retry_at"))),
            "usage_status": value.get("usageStatusText").cloned().unwrap_or(Value::Null),
            "auth_help": value.get("authHelpText").cloned().unwrap_or(Value::Null),
            "has_prompt_stats": value.get("hasPromptStats").cloned().unwrap_or(Value::Bool(true)),
            "legacy": legacy,
        }),
        collected_at: timestamp_ms(
            value
                .get("fetchedAt")
                .or_else(|| value.get("updatedAt"))
                .or_else(|| value.get("collected_at")),
        ),
        stale: value.get("stale").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn native_record(value: &Value) -> Option<UsageSnapshot> {
    let mut fields = value.clone();
    let windows = fields.as_object_mut()?.remove("limits");
    if !fields["collected_at"].is_i64() {
        fields["collected_at"] = json!(timestamp_ms(
            fields
                .get("collected_at")
                .or_else(|| fields.get("fetchedAt"))
                .or_else(|| fields.get("updatedAt"))
        ));
    }
    let mut snapshot = serde_json::from_value::<UsageSnapshot>(fields).ok()?;
    if let Some(items) = windows.as_ref().and_then(Value::as_array) {
        limits::import(&mut snapshot, items);
    }
    Some(snapshot)
}

fn legacy_stats(value: &Value) -> Value {
    let keys = [
        "todayPrompts",
        "todaySessions",
        "todayTotalTokens",
        "todayTokensByModel",
        "hasLocalStats",
        "recentDays",
        "totalPrompts",
        "totalSessions",
        "activeDays",
        "activeDates",
        "modelUsage",
        "hasPromptStats",
    ];
    let mut stats = Map::new();
    for key in keys {
        if let Some(value) = value.get(key) {
            stats.insert(key.to_owned(), value.clone());
        }
    }
    Value::Object(stats)
}

/// Produce the record shape the current Agents QML can render while clients
/// migrate to the daemon-native usage API.
pub fn legacy_record(snapshot: &UsageSnapshot) -> Value {
    let empty = json!({});
    let legacy = snapshot.metadata.get("legacy").unwrap_or(&empty);
    let stats = legacy_stats(&snapshot.metadata["stats"]);
    let name = snapshot
        .metadata
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or(&snapshot.provider_id);
    let limits = snapshot
        .limits
        .iter()
        .enumerate()
        .map(|(i, limit)| limits::display(limit, legacy["limits"].get(i)))
        .collect::<Vec<_>>();
    let mut record = json!({
        "id": snapshot.provider_id,
        "name": name,
        "providerID": snapshot.provider_id,
        "source": snapshot.source,
        "ready": legacy["ready"].as_bool().unwrap_or(!snapshot.stale),
        "limitsStale": snapshot.stale || legacy["limitsStale"].as_bool().unwrap_or(false),
        "limitsFetchedAt": legacy.get("limitsFetchedAt").map_or(snapshot.collected_at, |at| timestamp_ms(Some(at))),
        "accountId": snapshot.account_id,
        "plan": snapshot.plan,
        "tierLabel": snapshot.plan,
        "limits": limits,
        "balance": snapshot.balance.clone().unwrap_or(Value::Null),
        "spend": snapshot.spend.clone().unwrap_or(Value::Null),
        "tokens": snapshot.tokens,
        "scope": snapshot.metadata.get("scope").cloned().unwrap_or_else(|| json!("device")),
        "stale": snapshot.stale,
        "fetchedAt": snapshot.collected_at,
        "updatedAt": snapshot.collected_at,
        "retryAdvised": snapshot.metadata.get("retry_advised").cloned().unwrap_or(Value::Bool(false)),
        "retryAt": snapshot.metadata.get("retry_at").cloned().unwrap_or_else(|| json!(0)),
        "usageStatusText": snapshot.metadata.get("usage_status").cloned().unwrap_or(Value::Null),
        "authHelpText": snapshot.metadata.get("auth_help").cloned().unwrap_or(Value::Null),
        "hasPromptStats": snapshot.metadata.get("has_prompt_stats").cloned().unwrap_or(Value::Bool(true)),
    });
    if let Some(object) = record.as_object_mut() {
        if let Some(stats) = stats.as_object() {
            for (key, value) in stats {
                object.insert(key.clone(), value.clone());
            }
        }
        // Preserve account/onboarding metadata only in the local compatibility
        // projection. Sync snapshots use aggregate() instead.
        if let Some(accounts) = legacy.get("accounts") {
            object.insert("accounts".to_owned(), limits::accounts(accounts));
        }
        for field in ["resetCredits", "accountName"] {
            if let Some(value) = legacy.get(field) {
                object.insert(field.to_owned(), value.clone());
            }
        }
        if let Some(account_switch) = legacy.get("accountSwitch") {
            object.insert("accountSwitch".to_owned(), account_switch.clone());
        }
    }
    record
}

pub fn write_legacy_records(
    directory: &Path,
    snapshots: &[UsageSnapshot],
) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700));
    }
    let mut paths = Vec::new();
    for snapshot in snapshots {
        let mut name = String::new();
        for character in snapshot.provider_id.chars() {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                name.push(character);
            } else if !name.ends_with('-') {
                name.push('-');
            }
        }
        let name = if name.is_empty() {
            "provider".to_owned()
        } else {
            name
        };
        let path = directory.join(format!("{name}.json"));
        if !path.starts_with(directory) {
            return Err("unsafe legacy record path".to_owned());
        }
        let temporary = directory.join(format!(".{name}.{}.tmp", std::process::id()));
        let record = legacy_record(snapshot);
        std::fs::write(
            &temporary,
            serde_json::to_vec_pretty(&record).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
        std::fs::rename(&temporary, &path).map_err(|error| error.to_string())?;
        paths.push(path);
    }
    Ok(paths)
}

/// Aggregate provider statistics for display. Device-scoped observations are
/// additive; account-scoped observations are independent views of the same
/// upstream truth and therefore use the maximum, matching the legacy widget.
pub fn aggregate(snapshots: &[UsageSnapshot]) -> Value {
    let mut by_provider: BTreeMap<String, Vec<&UsageSnapshot>> = BTreeMap::new();
    for snapshot in snapshots {
        by_provider
            .entry(snapshot.provider_id.clone())
            .or_default()
            .push(snapshot);
    }
    let mut providers = Vec::new();
    for (provider_id, snapshots) in by_provider {
        let device = snapshots
            .iter()
            .copied()
            .filter(|snapshot| {
                snapshot.metadata.get("scope").and_then(Value::as_str) != Some("account")
            })
            .collect::<Vec<_>>();
        let account = snapshots
            .iter()
            .copied()
            .filter(|snapshot| {
                snapshot.metadata.get("scope").and_then(Value::as_str) == Some("account")
            })
            .collect::<Vec<_>>();
        let stats = if account.is_empty() {
            combine_stats(&device, false)
        } else {
            combine_stats(&account, true)
        };
        providers.push(json!({
            "provider_id": provider_id,
            "scope": if account.is_empty() { "device" } else { "account" },
            "stats": stats,
            "snapshots": snapshots.len(),
        }));
    }
    json!({"providers": providers})
}

fn combine_stats(snapshots: &[&UsageSnapshot], account_scope: bool) -> Value {
    let mut output = Map::new();
    let keys = [
        "todayPrompts",
        "todaySessions",
        "todayTotalTokens",
        "totalPrompts",
        "totalSessions",
        "activeDays",
    ];
    for key in keys {
        let values = snapshots
            .iter()
            .filter_map(|snapshot| snapshot.metadata.get("stats")?.get(key))
            .filter_map(Value::as_f64);
        let value = if account_scope {
            values.fold(0.0, f64::max)
        } else {
            values.sum()
        };
        output.insert(key.to_owned(), json!(value));
    }
    let mut dates = std::collections::BTreeSet::new();
    let mut recent: BTreeMap<String, Value> = BTreeMap::new();
    let mut models = Map::new();
    for snapshot in snapshots {
        let Some(stats) = snapshot.metadata.get("stats") else {
            continue;
        };
        if let Some(items) = stats.get("activeDates").and_then(Value::as_array) {
            for date in items.iter().filter_map(Value::as_str) {
                dates.insert(date.to_owned());
            }
        }
        if let Some(items) = stats.get("recentDays").and_then(Value::as_array) {
            for item in items {
                if let Some(date) = item.get("date").and_then(Value::as_str) {
                    recent.insert(date.to_owned(), item.clone());
                }
            }
        }
        if let Some(items) = stats.get("modelUsage").and_then(Value::as_object) {
            for (model, value) in items {
                let previous = models.get(model).and_then(Value::as_f64).unwrap_or(0.0);
                let next = value.as_f64().unwrap_or(0.0);
                models.insert(
                    model.clone(),
                    json!(if account_scope {
                        previous.max(next)
                    } else {
                        previous + next
                    }),
                );
            }
        }
    }
    output.insert(
        "activeDates".to_owned(),
        Value::Array(dates.into_iter().map(Value::String).collect()),
    );
    output.insert(
        "activeDays".to_owned(),
        json!(
            output
                .get("activeDates")
                .and_then(Value::as_array)
                .map(|dates| dates.len())
                .unwrap_or(0)
        ),
    );
    output.insert(
        "recentDays".to_owned(),
        Value::Array(recent.into_values().collect()),
    );
    output.insert("modelUsage".to_owned(), Value::Object(models));
    Value::Object(output)
}

fn redact(value: &mut Value) {
    match value {
        Value::Object(object) => {
            for (key, value) in object.iter_mut() {
                let lower = key.to_ascii_lowercase();
                if lower.contains("token")
                    || lower.contains("secret")
                    || lower.contains("password")
                    || lower == "apikey"
                    || lower == "api_key"
                {
                    *value = Value::String("[redacted]".to_owned());
                } else {
                    redact(value);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact(item);
            }
        }
        _ => {}
    }
}

fn timestamp_ms(value: Option<&Value>) -> i64 {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    let Some(value) = value else { return 0 };
    let text = value.as_str().unwrap_or_default().trim();
    if let Some(epoch) = value.as_i64().or_else(|| text.parse().ok()) {
        return match epoch {
            ..=0 => 0,
            1..100_000_000_000 => epoch * 1000,
            _ => epoch,
        };
    }
    OffsetDateTime::parse(text, &Rfc3339)
        .ok()
        .and_then(|date| i64::try_from(date.unix_timestamp_nanos() / 1_000_000).ok())
        .unwrap_or_default()
        .max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(provider: &str, scope: &str, prompts: u64, dates: &[&str]) -> UsageSnapshot {
        UsageSnapshot {
            source: "test".to_owned(),
            provider_id: provider.to_owned(),
            account_id: String::new(),
            plan: "pro".to_owned(),
            limits: vec![UsageLimit {
                name: "5h".to_owned(),
                used: 25.0,
                limit: 100.0,
                unit: "percent".to_owned(),
                resets_at: 1_700_000_000,
            }],
            balance: None,
            spend: None,
            tokens: json!({}),
            metadata: json!({
                "scope": scope,
                "stats": {
                    "todayPrompts": prompts,
                    "todaySessions": 1,
                    "todayTotalTokens": prompts * 10,
                    "totalPrompts": prompts,
                    "totalSessions": 1,
                    "activeDates": dates,
                    "recentDays": [{"date": "2026-01-01", "totalTokens": prompts}],
                    "modelUsage": {"model": prompts}
                }
            }),
            collected_at: 1_700_000_000_000,
            stale: false,
        }
    }

    #[test]
    fn parses_legacy_records_and_round_trips_safe_fields() {
        let legacy = json!({
            "id": "claude",
            "name": "Claude",
            "tierLabel": "Max",
            "limits": [{"label": "5h", "percent": 42, "resetsAt": 1700000000}],
            "todayPrompts": 3,
            "todaySessions": 1,
            "todayTotalTokens": 1200,
            "recentDays": [{"date": "2026-01-01", "totalTokens": 1200}],
            "activeDates": ["2026-01-01"],
            "stale": true,
            "retryAdvised": true,
            "apiKey": "must-not-survive"
        });
        let snapshots = parse_records(&legacy, "external");
        assert_eq!(snapshots.len(), 1);
        let snapshot = &snapshots[0];
        assert_eq!(snapshot.provider_id, "claude");
        assert_eq!(snapshot.limits[0].used, 42.0);
        assert_eq!(snapshot.limits[0].resets_at, 1_700_000_000_000);
        assert!(!snapshot.metadata.to_string().contains("must-not-survive"));
        let record = legacy_record(snapshot);
        assert_eq!(record["id"], "claude");
        assert_eq!(record["tierLabel"], "Max");
        assert_eq!(record["limits"][0]["label"], "5h");
        assert_eq!(record["limits"][0]["percent"], 0.42);
        assert_eq!(record["todayPrompts"], 3);
        assert_eq!(record["retryAdvised"], true);
    }

    #[test]
    fn stats_cannot_replace_the_provider_or_its_limits() {
        let mut usage = snapshot("claude", "account", 2, &[]);
        usage.metadata["stats"] = json!({
            "todayPrompts": 7, "providerID":"replacement", "id":"different",
            "limits":[{"label":"unexpected"}], "secret":"sensitive"
        });
        let result = legacy_record(&usage);
        assert_eq!(result["todayPrompts"], 7);
        assert_eq!(result["providerID"], "claude");
        assert_eq!(result["id"], "claude");
        assert_ne!(result["limits"][0]["label"], "unexpected");
        assert!(result.get("secret").is_none());
    }

    #[test]
    fn aggregation_sums_devices_and_takes_account_maximum() {
        let device_a = snapshot("claude", "device", 3, &["2026-01-01"]);
        let device_b = snapshot("claude", "device", 4, &["2026-01-01", "2026-01-02"]);
        let device_total = aggregate(&[device_a.clone(), device_b.clone()]);
        assert_eq!(
            device_total["providers"][0]["stats"]["todayPrompts"].as_f64(),
            Some(7.0)
        );
        assert_eq!(device_total["providers"][0]["stats"]["activeDays"], 2);

        let account_a = snapshot("claude", "account", 10, &["2026-01-01"]);
        let account_b = snapshot("claude", "account", 12, &["2026-01-02"]);
        let account_total = aggregate(&[account_a, account_b]);
        assert_eq!(
            account_total["providers"][0]["stats"]["todayPrompts"].as_f64(),
            Some(12.0)
        );
        assert_eq!(account_total["providers"][0]["scope"], "account");
    }

    #[tokio::test]
    async fn file_and_directory_sources_are_read_only() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("claude.json");
        let original = json!({"id": "claude", "todayPrompts": 1});
        std::fs::write(&path, serde_json::to_vec(&original).expect("json")).expect("write");
        let before = std::fs::read(&path).expect("before");
        let config = UsageConfig {
            sources: vec![SourceSpec::Directory {
                id: "legacy".to_owned(),
                path: directory.path().to_string_lossy().into_owned(),
                provider_id: String::new(),
            }],
            ..UsageConfig::default()
        };
        let sources = build_sources(&config);
        let snapshots = sources[0].collect(&json!({})).await.expect("collect");
        assert_eq!(snapshots[0].provider_id, "claude");
        assert_eq!(std::fs::read(&path).expect("after"), before);
    }
}
