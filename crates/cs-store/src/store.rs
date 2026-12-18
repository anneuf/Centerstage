//! [`Store`]: one writer thread per database, read-only connections for reads (ADR-0010).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::thread::{self, JoinHandle};

use rusqlite::Connection;

use crate::db::{self, ConnectionSettings};
use crate::error::{Result, StoreError};
use crate::schema;

/// Idle read connections kept for reuse; more may exist while many reads run concurrently.
const MAX_IDLE_READERS: usize = 4;

type Job = Box<dyn FnOnce(&Connection) + Send>;

/// Read access to the store inside one read transaction (a consistent snapshot).
///
/// Obtained from [`Store::read`]; also reachable from a [`Writer`] (reads inside the write
/// transaction see its uncommitted changes). Repository getters are methods on this type.
pub struct Reader<'c> {
    pub(crate) conn: &'c Connection,
}

/// Write access inside one `BEGIN IMMEDIATE` transaction, on the writer thread.
///
/// Obtained from [`Store::write`]. Dereferences to [`Reader`] for reads in the same
/// transaction. Repository mutations are methods on this type.
pub struct Writer<'c> {
    reader: Reader<'c>,
}

impl<'c> std::ops::Deref for Writer<'c> {
    type Target = Reader<'c>;
    fn deref(&self) -> &Reader<'c> {
        &self.reader
    }
}

impl Reader<'_> {
    /// Effective SQLite settings of this connection (diagnostics).
    pub fn settings(&self) -> Result<ConnectionSettings> {
        db::settings(self.conn)
    }
}

/// The SQLite store of one process (desktop library DB or stage DB, ADR-0005).
///
/// - **One writer:** [`Store::open`] starts a thread that owns the only read-write
///   connection. [`Store::write`] sends a closure to it and blocks until the transaction has
///   **committed** (or failed); success is returned only after `COMMIT` returned (ADR-0010:
///   acknowledge only after commit). Writes are serialized in arrival order.
/// - **Reads** run on the calling thread on separate read-only connections, each inside one
///   read transaction (a consistent snapshot, WAL: never blocked by the writer). Connections
///   come from a small pool (up to 4 idle ones are kept; extra ones are
///   opened on demand). Reads see every write whose `write` call has returned.
/// - **Shutdown:** [`Store::close`] (or drop) stops the writer, runs
///   `PRAGMA wal_checkpoint(TRUNCATE)` and closes the connections.
///
/// `Store` is `Send + Sync`; share it with `Arc`.
pub struct Store {
    path: PathBuf,
    jobs: Option<mpsc::Sender<Job>>,
    writer: Option<JoinHandle<Result<()>>>,
    writer_thread: thread::ThreadId,
    readers: Mutex<Vec<Connection>>,
    migration_backup: Option<PathBuf>,
}

impl Store {
    /// Opens (or creates) the database at `path`.
    ///
    /// - **Missing file:** a new database is created and migrated at a temp sibling
    ///   (`.{name}.{pid}-{n}.cs-new`), closed, synced and renamed into place, so a new
    ///   database is never visible at `path` half-created or as an empty file. Leftover temp
    ///   files of an interrupted creation for the same `path` are removed first. If a `-wal`
    ///   or `-journal` sidecar exists without the main file, nothing is created:
    ///   [`StoreError::MissingDatabaseFile`].
    /// - **Zero-length file:** refused with [`StoreError::EmptyDatabaseFile`] (a lost library,
    ///   never auto-replaced; sidecars are left untouched).
    /// - **Existing file:** open the write connection with the ADR-0010 settings →
    ///   `PRAGMA quick_check` (a damaged or non-database file is refused with
    ///   [`StoreError::IntegrityCheckFailed`]; restoring a backup is the caller's decision) →
    ///   migrations (refuses newer schemas; online backup before migrating an existing
    ///   database) → start the writer thread.
    ///
    /// Callers must not open the same `path` from two stores at once while it is being
    /// created (the second could remove the first's temp file).
    pub fn open(path: impl AsRef<Path>) -> Result<Store> {
        Self::open_with(path.as_ref(), schema::MIGRATIONS)
    }

    pub(crate) fn open_with(path: &Path, migrations: &'static [&'static str]) -> Result<Store> {
        db::remove_stale_new_db(path);
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(sidecar) = db::existing_journal(path) {
                    return Err(StoreError::MissingDatabaseFile { sidecar });
                }
                create_new(path, migrations)?;
            }
            Err(e) => return Err(e.into()),
            Ok(_) => {
                let meta = std::fs::metadata(path)?;
                if meta.is_file() && meta.len() == 0 {
                    return Err(StoreError::EmptyDatabaseFile(path.to_owned()));
                }
            }
        }
        let conn = db::open_write(path).map_err(|e| match e {
            StoreError::Sqlite(e) if db::is_corruption(&e) => {
                StoreError::IntegrityCheckFailed(vec![e.to_string()])
            }
            other => other,
        })?;
        db::quick_check_mapped(&conn)?;
        let migration_backup = schema::migrate(&conn, path, migrations)?;
        let (tx, rx) = mpsc::channel::<Job>();
        let writer = thread::Builder::new()
            .name("cs-store-writer".into())
            .spawn(move || writer_loop(conn, &rx))
            .map_err(StoreError::Io)?;
        Ok(Store {
            path: path.to_owned(),
            jobs: Some(tx),
            writer_thread: writer.thread().id(),
            writer: Some(writer),
            readers: Mutex::new(Vec::new()),
            migration_backup,
        })
    }

    /// Path of the database file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Backup written by [`Store::open`] before it migrated an existing database, if any.
    #[must_use]
    pub fn migration_backup(&self) -> Option<&Path> {
        self.migration_backup.as_deref()
    }

    /// Runs `f` in one write transaction on the writer thread and returns its result after
    /// COMMIT. If `f` returns an error or panics, the transaction is rolled back and nothing
    /// is written. Dangling references are reported at commit as
    /// [`StoreError::ForeignKeyViolation`] (and rolled back). Calling `write` from inside a
    /// write closure returns [`StoreError::NestedWrite`] instead of deadlocking.
    pub fn write<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Writer<'_>) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        if thread::current().id() == self.writer_thread {
            return Err(StoreError::NestedWrite);
        }
        let jobs = self.jobs.as_ref().ok_or(StoreError::WriterGone)?;
        let (reply_tx, reply_rx) = mpsc::sync_channel::<Result<T>>(1);
        let job: Job = Box::new(move |conn: &Connection| {
            // The caller may have gone away; nothing to do then.
            let _ = reply_tx.send(run_write(conn, f));
        });
        jobs.send(job).map_err(|_| StoreError::WriterGone)?;
        reply_rx.recv().map_err(|_| StoreError::WriterGone)?
    }

    /// Runs `f` on a read-only connection inside one read transaction.
    pub fn read<T>(&self, f: impl FnOnce(&Reader<'_>) -> Result<T>) -> Result<T> {
        let conn = self.take_reader()?;
        conn.execute_batch("BEGIN")?;
        let result = f(&Reader { conn: &conn });
        // A read transaction has nothing to commit; ending it releases the snapshot.
        let end = conn.execute_batch("COMMIT");
        if end.is_ok() {
            self.return_reader(conn);
        }
        let value = result?;
        end?;
        Ok(value)
    }

    /// `PRAGMA quick_check` on a read connection; [`StoreError::IntegrityCheckFailed`] lists
    /// the problems.
    pub fn quick_check(&self) -> Result<()> {
        let conn = self.take_reader()?;
        let r = db::quick_check_mapped(&conn);
        self.return_reader(conn);
        r
    }

    /// Writes a consistent online copy of the database to `dest` (must not exist yet). Writes
    /// may continue meanwhile. See the crate docs for what is not done automatically.
    pub fn backup_to(&self, dest: impl AsRef<Path>) -> Result<()> {
        let conn = self.take_reader()?;
        let r = db::backup(&conn, dest.as_ref());
        self.return_reader(conn);
        r
    }

    /// Stops the writer (after queued writes), checkpoints the WAL (`TRUNCATE`) and closes all
    /// connections. Dropping the store does the same but ignores errors.
    pub fn close(mut self) -> Result<()> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<()> {
        // Idle readers would not block a checkpoint, but close them first anyway.
        self.readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        drop(self.jobs.take());
        match self.writer.take() {
            // Dropped on the writer thread itself (last `Arc` released inside a write
            // closure): the loop ends after this job and checkpoints; joining would deadlock.
            Some(_) if thread::current().id() == self.writer_thread => Ok(()),
            Some(handle) => handle.join().map_err(|_| StoreError::WriterPanicked)?,
            None => Ok(()),
        }
    }

    fn take_reader(&self) -> Result<Connection> {
        let pooled = self
            .readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop();
        match pooled {
            Some(c) => Ok(c),
            None => db::open_read(&self.path),
        }
    }

    fn return_reader(&self, conn: Connection) {
        if !conn.is_autocommit() {
            return; // never reuse a connection with an open transaction
        }
        let mut pool = self
            .readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool.len() < MAX_IDLE_READERS {
            pool.push(conn);
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Creates and migrates a new database at a temp sibling, closes it (the last close
/// checkpoints the WAL into the main file), syncs it and renames it to `path`. The temp files
/// are always removed afterwards; on failure `path` stays absent.
fn create_new(path: &Path, migrations: &'static [&'static str]) -> Result<()> {
    let tmp = db::new_db_tmp_path(path)?;
    let result = (|| {
        let conn = db::open_write(&tmp)?;
        schema::migrate(&conn, &tmp, migrations)?;
        conn.close().map_err(|(_, e)| e)?;
        if let Some(journal) = db::existing_journal(&tmp) {
            return Err(StoreError::Io(std::io::Error::other(format!(
                "journal {} left after closing the new database",
                journal.display()
            ))));
        }
        // Write access is needed for FlushFileBuffers on Windows.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&tmp)?
            .sync_all()?;
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(StoreError::Io(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("{} appeared while it was being created", path.display()),
            )));
        }
        std::fs::rename(&tmp, path)?;
        db::sync_parent_dir(path)
    })();
    db::remove_db_files(&tmp);
    result
}

fn writer_loop(conn: Connection, jobs: &mpsc::Receiver<Job>) -> Result<()> {
    for job in jobs {
        job(&conn);
    }
    // Clean shutdown: move the WAL content into the main file and truncate the WAL.
    let checkpoint = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        r.get::<_, i64>(0)
    });
    let close = conn.close().map_err(|(_, e)| e);
    checkpoint?;
    close?;
    Ok(())
}

fn run_write<T, F>(conn: &Connection, f: F) -> Result<T>
where
    F: FnOnce(&Writer<'_>) -> Result<T>,
{
    db::begin_immediate(conn)?;
    let writer = Writer {
        reader: Reader { conn },
    };
    match catch_unwind(AssertUnwindSafe(|| f(&writer))) {
        Ok(Ok(value)) => db::commit(conn).map(|()| value),
        Ok(Err(e)) => {
            db::rollback(conn);
            Err(e)
        }
        Err(_) => {
            db::rollback(conn);
            Err(StoreError::WriterPanicked)
        }
    }
}
