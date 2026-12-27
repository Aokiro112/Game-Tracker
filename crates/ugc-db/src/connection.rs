use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::Connection;

use crate::error::{DbError, DbResult};
use crate::migrations;

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    revision: Arc<AtomicU64>,
}

impl Database {
    /// Open or create a file-backed SQLite database, configure WAL + foreign keys,
    /// and apply all pending schema migrations transactionally.
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::configure_and_migrate(conn)
    }

    /// Open an isolated in-memory database (ideal for automated unit & integration tests).
    pub fn open_in_memory() -> DbResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::configure_and_migrate(conn)
    }

    fn configure_and_migrate(mut conn: Connection) -> DbResult<Self> {
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;
            ",
        )?;
        migrations::run_migrations(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            revision: Arc::new(AtomicU64::new(1)),
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn bump_revision(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn with_conn<F, T>(&self, f: F) -> DbResult<T>
    where
        F: FnOnce(&mut Connection) -> DbResult<T>,
    {
        let mut guard = self.conn.lock().expect("database mutex poisoned");
        f(&mut guard)
    }

    /// Create a consistent online hot backup of the SQLite database using SQLite's native Backup API.
    pub fn backup_to(&self, dest_path: &Path) -> DbResult<()> {
        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        self.with_conn(|src| {
            let mut dst = Connection::open(dest_path)?;
            let backup = Backup::new(src, &mut dst)?;
            backup.run_to_completion(100, Duration::from_millis(10), None)?;
            Ok(())
        })
    }

    /// Verify a backup SQLite file's integrity and restore it safely into the active database.
    pub fn restore_from(&self, src_path: &Path) -> DbResult<()> {
        if !src_path.exists() {
            return Err(DbError::NotFound(format!(
                "backup file does not exist: {}",
                src_path.display()
            )));
        }

        let mut src = Connection::open(src_path)?;
        let integrity: String = src.query_row("PRAGMA integrity_check;", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(DbError::Migration(format!(
                "backup integrity check failed: {}",
                integrity
            )));
        }

        let has_games_table: i64 = src.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='games'",
            [],
            |r| r.get(0),
        )?;
        if has_games_table == 0 {
            return Err(DbError::Migration(
                "selected file is not a valid Universal Gaming Companion database".to_string(),
            ));
        }

        // Ensure backup has latest migrations applied before restoring into live connection.
        migrations::run_migrations(&mut src)?;

        self.with_conn(|dst| {
            {
                let backup = Backup::new(&src, dst)?;
                backup.run_to_completion(100, Duration::from_millis(10), None)?;
            }
            dst.execute_batch("PRAGMA foreign_keys = ON;")?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }
}
