//! SQLite persistence for Ponya. Schema v1 lives in `migrations/001_init.sql`.
//! A future schema change adds a new migration; shipped SQL is never edited.

use crate::api::Error;
use rusqlite::Connection;
use std::path::Path;

pub const SCHEMA_VERSION: i64 = 1;
pub const MIGRATION_1: &str = include_str!("../migrations/001_init.sql");

pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    /// A disposable in-memory store for contract tests and preview-only tools.
    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory().map_err(store_err)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_path(path: &Path) -> Result<Self, Error> {
        let mut conn = Connection::open(path).map_err(store_err)?;
        configure(&conn).map_err(store_err)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<i64, Error> {
        self.conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(store_err)
    }
}

fn store_err(_error: rusqlite::Error) -> Error {
    Error::Store("local history operation failed".into())
}

pub fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
}

/// Create or validate the schema. Existing v1 stores are left untouched;
/// newer stores are refused rather than downgraded.
pub fn migrate(conn: &mut Connection) -> Result<(), Error> {
    configure(conn).map_err(store_err)?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(store_err)?;
    match version {
        0 => {
            let tx = conn.transaction().map_err(store_err)?;
            tx.execute_batch(MIGRATION_1).map_err(store_err)?;
            tx.commit().map_err(store_err)?;
            Ok(())
        }
        1 => Ok(()),
        newer => Err(Error::Store(format!(
            "history was created by a newer Ponya (schema {newer}); update Ponya before opening it"
        ))),
    }
}
