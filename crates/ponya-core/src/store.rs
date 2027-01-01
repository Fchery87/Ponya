//! SQLite persistence for Ponya. Migrations are append-only; shipped SQL is
//! never edited. Private opening owns the directory permissions and lock.

use crate::api::Error;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i64 = 3;
pub const MIGRATION_1: &str = include_str!("../migrations/001_init.sql");
pub const MIGRATION_2: &str = include_str!("../migrations/002_revision.sql");
pub const MIGRATION_3: &str = include_str!("../migrations/003_delivery.sql");

const O_NOFOLLOW: i32 = 0o400000;
const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

unsafe extern "C" {
    fn geteuid() -> u32;
    fn flock(fd: i32, operation: i32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(pub i64);

pub struct Store {
    pub(crate) conn: Connection,
    _lock: File,
}

impl Store {
    /// A disposable in-memory store for contract tests and preview-only tools.
    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory().map_err(store_err)?;
        migrate(&mut conn)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open("/dev/null")
            .map_err(store_err)?;
        Ok(Self { conn, _lock: lock })
    }

    /// Resolve `$XDG_STATE_HOME/ponya`, falling back to
    /// `$HOME/.local/state/ponya`. The returned path is not created here.
    pub fn default_state_dir() -> Result<PathBuf, Error> {
        let xdg = std::env::var_os("XDG_STATE_HOME");
        let home = std::env::var_os("HOME");
        resolve_state_dir(xdg.as_deref(), home.as_deref())
    }

    /// Open history in an explicit state directory. Existing unsafe paths,
    /// ownership or permissions are rejected; new files are owner-only (0600).
    pub fn open_private_at(state_dir: &Path) -> Result<Self, Error> {
        if state_dir.as_os_str().is_empty() {
            return Err(Error::Invalid("state directory cannot be empty".into()));
        }
        ensure_private_dir(state_dir)?;
        let db_path = state_dir.join("history.sqlite");
        let lock_path = state_dir.join("history.lock");
        let lock = open_private_lock(&lock_path)?;
        acquire_lock(&lock)?;

        let existed = fs::symlink_metadata(&db_path).is_ok();
        if existed {
            validate_private_file(&db_path)?;
        } else {
            // Pre-create with owner-only mode; SQLite otherwise creates files
            // with the process umask, which is commonly 0644.
            let created = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .custom_flags(O_NOFOLLOW)
                .open(&db_path)
                .map_err(store_err)?;
            drop(created);
            validate_private_file(&db_path)?;
        }
        let sidecars = sidecar_paths(state_dir);
        for sidecar in &sidecars {
            if let Ok(metadata) = fs::symlink_metadata(sidecar) {
                if metadata.file_type().is_symlink() {
                    return Err(Error::Store("history sidecar must not be a symlink".into()));
                }
                if metadata.is_file() && (metadata.mode() & 0o077 != 0 || metadata.uid() != euid())
                {
                    return Err(Error::Store(
                        "history sidecar permissions are not private".into(),
                    ));
                }
            }
        }

        let mut conn = Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_FULL_MUTEX,
        )
        .map_err(store_err)?;
        configure(&conn).map_err(store_err)?;
        // WAL keeps concurrent readers responsive while the core serializes writers.
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(store_err)?;
        validate_private_file(&db_path)?;
        migrate(&mut conn)?;
        // New sidecars follow the database's secure mode; tighten any that
        // SQLite created during the first WAL/migration pass.
        for sidecar in &sidecars {
            if sidecar.exists() {
                let metadata = fs::symlink_metadata(sidecar).map_err(store_err)?;
                if metadata.file_type().is_symlink() || metadata.uid() != euid() {
                    return Err(Error::Store("history sidecar ownership is unsafe".into()));
                }
                fs::set_permissions(sidecar, fs::Permissions::from_mode(0o600))
                    .map_err(store_err)?;
                validate_private_file(sidecar)?;
            }
        }
        recover_interrupted_turns(&mut conn)?;
        Ok(Self { conn, _lock: lock })
    }

    pub fn schema_version(&self) -> Result<i64, Error> {
        self.conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(store_err)
    }

    pub fn revision(&self) -> Result<Revision, Error> {
        let raw: String = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'revision'", [], |row| {
                row.get(0)
            })
            .map_err(store_err)?;
        raw.parse::<i64>()
            .map(Revision)
            .map_err(|_| Error::Store("invalid local revision".into()))
    }

    /// Snapshot a read with the revision it was taken at.
    pub fn read<T>(
        &self,
        query: impl FnOnce(&Connection) -> Result<T, Error>,
    ) -> Result<(T, Revision), Error> {
        let revision = self.revision()?;
        let value = query(&self.conn)?;
        Ok((value, revision))
    }

    /// Atomically apply a change only when the caller's revision is current.
    pub fn commit<T>(
        &mut self,
        expected: Revision,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, Error>,
    ) -> Result<(T, Revision), Error> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(store_err)?;
        let raw: String = tx
            .query_row("SELECT value FROM meta WHERE key = 'revision'", [], |row| {
                row.get(0)
            })
            .map_err(store_err)?;
        let current = raw
            .parse::<i64>()
            .map_err(|_| Error::Store("invalid local revision".into()))?;
        if current != expected.0 {
            return Err(Error::Conflict);
        }
        let value = change(&tx)?;
        let next = current
            .checked_add(1)
            .ok_or_else(|| Error::Store("revision overflow".into()))?;
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'revision'",
            params![next.to_string()],
        )
        .map_err(store_err)?;
        tx.commit().map_err(store_err)?;
        Ok((value, Revision(next)))
    }
}

fn euid() -> u32 {
    unsafe { geteuid() }
}

fn store_err<E: std::fmt::Display>(_error: E) -> Error {
    Error::Store("local history operation failed".into())
}

pub fn resolve_state_dir(
    xdg_state_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, Error> {
    if let Some(xdg) = xdg_state_home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(xdg);
        if !path.is_absolute() {
            return Err(Error::Invalid(
                "XDG_STATE_HOME must be an absolute path".into(),
            ));
        }
        return Ok(path.join("ponya"));
    }
    let home =
        home.ok_or_else(|| Error::Invalid("HOME is not set; cannot locate Ponya state".into()))?;
    let home = PathBuf::from(home);
    if !home.is_absolute() {
        return Err(Error::Invalid("HOME must be an absolute path".into()));
    }
    Ok(home.join(".local/state/ponya"))
}

fn ensure_private_dir(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(Error::Store("state directory must not be a symlink".into()));
            }
            if !metadata.is_dir() {
                return Err(Error::Store("state path is not a directory".into()));
            }
            if metadata.uid() != euid() {
                return Err(Error::Store(
                    "state directory is not owned by this user".into(),
                ));
            }
            if metadata.mode() & 0o077 != 0 {
                return Err(Error::Store(
                    "state directory permissions are too broad".into(),
                ));
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(path)
                .map_err(store_err)?;
            let metadata = fs::symlink_metadata(path).map_err(store_err)?;
            if !metadata.is_dir()
                || metadata.file_type().is_symlink()
                || metadata.mode() & 0o077 != 0
            {
                return Err(Error::Store(
                    "state directory was not created privately".into(),
                ));
            }
            Ok(())
        }
        Err(error) => Err(store_err(error)),
    }
}

fn validate_private_file(path: &Path) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(path).map_err(store_err)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(Error::Store("history file must be a regular file".into()));
    }
    if metadata.uid() != euid() {
        return Err(Error::Store(
            "history file is not owned by this user".into(),
        ));
    }
    if metadata.mode() & 0o077 != 0 {
        return Err(Error::Store(
            "history file permissions are too broad".into(),
        ));
    }
    Ok(())
}

fn open_private_lock(path: &Path) -> Result<File, Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(Error::Store("lock path must be a regular file".into()));
            }
            if metadata.uid() != euid() || metadata.mode() & 0o077 != 0 {
                return Err(Error::Store("lock file permissions are not private".into()));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(store_err(error)),
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(O_NOFOLLOW)
        .open(path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                Error::Store("lock path is unsafe".into())
            } else {
                store_err(error)
            }
        })
}

fn acquire_lock(lock: &File) -> Result<(), Error> {
    let result = unsafe { flock(lock.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Err(Error::AlreadyOpen)
    } else {
        Err(store_err(error))
    }
}

fn sidecar_paths(state_dir: &Path) -> [PathBuf; 2] {
    [
        state_dir.join("history.sqlite-wal"),
        state_dir.join("history.sqlite-shm"),
    ]
}

pub fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
}

/// Create or upgrade the schema transactionally. Existing newer stores are
/// refused rather than downgraded.
pub fn migrate(conn: &mut Connection) -> Result<(), Error> {
    configure(conn).map_err(store_err)?;
    let mut version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(store_err)?;
    if version > SCHEMA_VERSION {
        return Err(Error::Store(format!(
            "history was created by a newer Ponya (schema {version}); update Ponya before opening it"
        )));
    }
    let migrations: [(i64, &str); 3] = [(1, MIGRATION_1), (2, MIGRATION_2), (3, MIGRATION_3)];
    for (target, sql) in migrations {
        if version >= target {
            continue;
        }
        apply_script_tx(conn, sql)?;
        version = target;
    }
    Ok(())
}

fn apply_script_tx(conn: &mut Connection, sql: &str) -> Result<(), Error> {
    let tx = conn.transaction().map_err(store_err)?;
    tx.execute_batch(sql).map_err(store_err)?;
    tx.commit().map_err(store_err)?;
    Ok(())
}

/// Any turn that was active when the previous process exited is uncertain until
/// an exact read-only check proves otherwise. This runs before new work is accepted.
pub fn recover_interrupted_turns(conn: &mut Connection) -> Result<(), Error> {
    conn.execute(
        "UPDATE turns SET state = 'unknown', partial = 1, ended_at = NULL, \
         elapsed_ms = CASE WHEN last_live_at > started_at THEN last_live_at - started_at ELSE 0 END \
         WHERE state IN ('running', 'waiting-on-you', 'stopping')",
        [],
    )
    .map_err(store_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_transaction_rolls_back_on_error() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let before: i64 = conn
            .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
            .unwrap();
        let failure = apply_script_tx(
            &mut conn,
            "INSERT INTO projects (name, default_dir) VALUES ('Rollback', '/work/rollback'); THIS IS NOT SQL;",
        );
        assert!(failure.is_err());
        let after: i64 = conn
            .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
            .unwrap();
        assert_eq!(before, after);
    }
}
