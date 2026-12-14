//! Keep one read-only SQLite handle per daemon. Every health request
//! still checks the current schema and state in SQLite.
use super::{Result, SCHEMA_VERSION};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Probe {
    #[cfg(unix)]
    reader: std::sync::Mutex<Option<Reader>>,
}

#[cfg(unix)]
struct Reader {
    db: Connection,
    change: (i64, i64),
}

impl Probe {
    pub(crate) fn check(&self, path: &Path) -> Result<()> {
        #[cfg(not(unix))]
        return check_once(path);

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;

            // Do not queue behind a contended probe or retain a failed
            // reader. SQLite reads WAL commits in a new transaction each time.
            let Ok(mut slot) = self.reader.try_lock() else {
                return check_once(path);
            };
            let cached = slot.take();
            let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
            let change = (metadata.ctime(), metadata.ctime_nsec());
            let reader = match cached {
                Some(reader) if reader.change == change && reader.current(path) => reader,
                previous => {
                    drop(previous);
                    Reader {
                        db: open(path)?,
                        change,
                    }
                }
            };
            check_rows(&reader.db)?;
            *slot = Some(reader);
            Ok(())
        }
    }
}

#[cfg(unix)]
impl Reader {
    fn current(&self, path: &Path) -> bool {
        use rusqlite::{DEFAULT_NAME, FileControl};
        // Check the VFS identity as well as ctime, even on filesystems
        // with coarse timestamps. A renamed database must not stay healthy.
        let mut moved = 1;
        self.db.path().is_some_and(|p| Path::new(p) == path)
            && self
                .db
                .file_control(DEFAULT_NAME, FileControl::HasMoved(&mut moved))
                .is_ok()
            && moved == 0
    }
}

fn open(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| error.to_string())
}

pub(super) fn check_once(path: &Path) -> Result<()> {
    check_rows(&open(path)?)
}

fn check_rows(db: &Connection) -> Result<()> {
    // A single statement reads both values from the same committed snapshot.
    let (version, revision): (String, i64) = db
        .prepare_cached(
            "SELECT meta.value, ui_state.revision FROM meta, ui_state
                         WHERE meta.key = 'schema_version' AND ui_state.id = 1",
        )
        .and_then(|mut query| query.query_row([], |row| Ok((row.get(0)?, row.get(1)?))))
        .map_err(|error| error.to_string())?;
    if version != SCHEMA_VERSION {
        return Err(format!("unexpected schema version {version}"));
    }
    if revision < 0 {
        return Err("invalid state revision".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::initialize_database;

    #[test]
    fn fresh_snapshot_observes_commits_but_never_uncommitted_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.db");
        initialize_database(&path).unwrap();
        let probe = Probe::default();
        let db = Connection::open(&path).unwrap();
        probe.check(&path).unwrap();
        db.execute_batch("BEGIN IMMEDIATE; UPDATE ui_state SET revision = -1")
            .unwrap();
        probe.check(&path).unwrap();
        db.execute_batch("COMMIT").unwrap();
        assert_eq!(probe.check(&path).unwrap_err(), "invalid state revision");
        db.execute("UPDATE ui_state SET revision = 2", []).unwrap();
        probe.check(&path).unwrap();
        db.execute(
            "UPDATE meta SET value = 'old' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
        assert_eq!(
            probe.check(&path).unwrap_err(),
            "unexpected schema version old"
        );
        db.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            [SCHEMA_VERSION],
        )
        .unwrap();
        probe.check(&path).unwrap();
        db.execute("DELETE FROM ui_state", []).unwrap();
        assert!(probe.check(&path).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_or_replaced_database_is_never_served_from_the_old_handle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.db");
        initialize_database(&path).unwrap();
        let probe = Probe::default();
        probe.check(&path).unwrap();
        {
            let guard = probe.reader.lock().unwrap();
            let reader = guard.as_ref().unwrap();
            assert!(reader.current(&path));
            assert!(reader.db.is_readonly(rusqlite::MAIN_DB).unwrap());
            assert!(reader.db.is_autocommit());
            probe
                .check(&path)
                .expect("a concurrent probe uses its own connection");
        }
        let old = dir.path().join("old.db");
        std::fs::rename(&path, &old).unwrap();
        assert!(probe.check(&path).is_err());
        assert!(!path.exists());
        std::fs::rename(&old, &path).unwrap();
        probe.check(&path).unwrap();
        std::fs::rename(&path, &old).unwrap();
        std::fs::write(&path, "broken database").unwrap();
        assert!(probe.check(&path).is_err());
        std::fs::rename(&old, &path).unwrap();
        probe.check(&path).unwrap();
    }
}
