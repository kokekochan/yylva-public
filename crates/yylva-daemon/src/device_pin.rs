//! Session ownership outlives the pairing file. Keep a non-secret destination
//! fingerprint in the existing devices table, including after unpairing.
//! The URL binds an origin and API prefix. It is not a TLS certificate pin.
use reqwest::Url;
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::path::Path;
use yylva_opencode::OpenCodeClient;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Conflict,
    Unavailable,
}

fn fingerprint(endpoint: &str) -> Result<String, Error> {
    // Match the adapter's trailing-slash handling and reqwest's URL parser.
    // The adapter and PairDevice separately enforce HTTPS for remote hosts.
    let endpoint = endpoint.trim_end_matches('/');
    OpenCodeClient::validate_endpoint(endpoint, true).map_err(|_| Error::Conflict)?;
    let url = Url::parse(endpoint).map_err(|_| Error::Conflict)?;
    Ok(json!({"endpointSha256":digest(&SHA256,url.as_str().as_bytes()).as_ref()}).to_string())
}

fn registered(record: &Value) -> Result<(&str, &str), Error> {
    let kind = record
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("opencode");
    let url = record
        .get("baseUrl")
        .or_else(|| record.get("url"))
        .and_then(Value::as_str)
        .ok_or(Error::Conflict)?;
    Ok((kind, url))
}

fn matches(db: &Connection, id: &str, kind: &str, config: &str) -> Result<bool, Error> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM devices
                   WHERE id=?1 AND kind=?2 AND local=0 AND config=?3)",
        params![id, kind, config],
        |r| r.get(0),
    )
    .map_err(|_| Error::Unavailable)
}

fn claim(db: &Connection, id: &str, kind: &str, url: &str, existing: bool) -> Result<(), Error> {
    if id == "local" || !yylva_core::valid_resource_id(id) {
        return Err(Error::Conflict);
    }
    let config = fingerprint(url)?;
    // A v9 device removed before upgrade may still have sessions but no
    // authoritative endpoint. Never give these sessions to a new pairing.
    db.execute(
        "INSERT INTO devices(id,kind,name,config)
        SELECT ?1,?2,?1,?3 WHERE ?4 OR NOT EXISTS (
            SELECT 1 FROM session_owners WHERE device_id=?1
            UNION ALL SELECT 1 FROM sessions WHERE device_id=?1
            UNION ALL SELECT 1 FROM run_sessions WHERE device_id=?1
            UNION ALL SELECT 1 FROM projects WHERE device_id=?1
        ) ON CONFLICT(id) DO NOTHING",
        params![id, kind, config, existing],
    )
    .map_err(|_| Error::Unavailable)?;
    if !matches(db, id, kind, &config)? {
        return Err(Error::Conflict);
    }
    Ok(())
}

pub(super) fn pair(
    database: &Path,
    devices: &[Value],
    pair: &super::PairDevice,
) -> Result<(), Error> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| Error::Unavailable)?;
    // Also cover an old registry first opened under a non-OpenCode backend.
    let mut old = devices.iter().filter(|v| v["id"] == pair.id);
    if let Some(record) = old.next() {
        let (kind, url) = registered(record)?;
        if old.next().is_some()
            || kind != pair.kind
            || fingerprint(url)? != fingerprint(&pair.base_url)?
        {
            return Err(Error::Conflict);
        }
        return claim(&db, &pair.id, kind, url, true);
    }
    claim(&db, &pair.id, &pair.kind, &pair.base_url, false)
}

/// Upgrade a v9 registry before serving any requests. Do not overwrite
/// existing bindings or let one damaged record disable the local daemon.
pub(super) fn remember_existing(database: &Path, devices: &[Value]) -> Result<(), Error> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| Error::Unavailable)?;
    let mut counts = std::collections::HashMap::new();
    for id in devices.iter().filter_map(|v| v["id"].as_str()) {
        *counts.entry(id).or_insert(0usize) += 1;
    }
    for record in devices {
        let Some(id) = record["id"].as_str() else {
            continue;
        };
        if counts[id] != 1 {
            tracing::warn!("ambiguous device registry entry, remote access blocked");
            continue;
        }
        match registered(record).and_then(|(kind, url)| claim(&db, id, kind, url, true)) {
            Ok(()) => (),
            Err(Error::Conflict) => {
                tracing::warn!("device destination does not match local history")
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Refuse a changed registry before fetching credentials or sending a request.
pub(super) fn checked<'a>(
    database: &Path,
    devices: &'a [Value],
    id: &str,
) -> Result<(&'a Value, &'a str, &'a str), Error> {
    let mut entries = devices.iter().filter(|v| v["id"] == id);
    let record = entries.next().ok_or(Error::Conflict)?;
    if entries.next().is_some() {
        return Err(Error::Conflict);
    }
    let (kind, url) = registered(record)?;
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| Error::Unavailable)?;
    if !matches(&db, id, kind, &fingerprint(url)?)? {
        return Err(Error::Conflict);
    }
    Ok((record, kind, url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state;

    #[test]
    fn canonical_destination_allows_rotation_but_binds_scheme_transport_and_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("db");
        state::initialize_database(&db_path).unwrap();
        let db = Connection::open(&db_path).unwrap();
        claim(
            &db,
            "east",
            "opencode",
            "https://Example.org:443/prefix/",
            false,
        )
        .unwrap();
        claim(&db, "east", "opencode", "https://example.org/prefix", false).unwrap();
        for other in [
            "https://example.org/prefix ",
            "https://example.org/prefix\t",
            "https://example.org/prefix#section",
            "https://example.org/prefix?host=example.org",
            "http://example.org/prefix",
            "https://example.org/other",
            "https://other.invalid/prefix",
            "https://example.org:8080/prefix",
        ] {
            assert_eq!(
                claim(&db, "east", "opencode", other, false),
                Err(Error::Conflict)
            );
        }
        assert_eq!(
            claim(
                &db,
                "east",
                "remote-harness",
                "https://example.org/prefix",
                false
            ),
            Err(Error::Conflict)
        );
        assert_eq!(
            claim(&db, "local", "opencode", "https://example.org/prefix", true),
            Err(Error::Conflict)
        );
        let config: String = db
            .query_row("SELECT config FROM devices WHERE id='east'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!config.contains("example.org") && !config.contains("prefix"));
    }

    #[test]
    fn legacy_sessions_require_an_unambiguous_existing_registry_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        state::initialize_database(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        state::set_session_owner(&db, "session", "east").unwrap();
        let endpoint = "https://example.org";
        assert_eq!(
            claim(&db, "east", "opencode", endpoint, false),
            Err(Error::Conflict)
        );
        let old = json!({"id":"east","url":endpoint});
        let dup = [old.clone(), old.clone()];
        remember_existing(&path, &dup).unwrap();
        assert!(checked(&path, &dup, "east").is_err());
        let registry = [old];
        assert!(checked(&path, &registry, "east").is_err());
        remember_existing(&path, &registry).unwrap();
        assert_eq!(checked(&path, &registry, "east").unwrap().2, endpoint);
        let replacement = [json!({"id":"east","baseUrl":"https://other.invalid"})];
        remember_existing(&path, &replacement).unwrap();
        assert!(checked(&path, &replacement, "east").is_err());
        claim(&db, "east", "opencode", endpoint, false).unwrap();
    }
}
