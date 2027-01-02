//! Opening the store, step by step as the TypeScript store's `Database.layer` opens it, so either runtime opens what the
//! other made and neither opens what the other holds.

use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags, Transaction};

use crate::backups::{back_up_before_migrating, latest_backup};
use crate::error::{OpenError, StoreError, held, reason_of};
use crate::files::canonical_database;
use crate::maintenance;
use crate::migrations::{self, MIGRATIONS_TABLE, Migration};
use crate::owner::{Owner, own};
use crate::readers::{Lane, ReadLane, Readers, Version};
use crate::writer::{Writer, transaction};

/// How many prepared statements each connection keeps: more than the runtime has, with room for it to grow. It keeps
/// only what it has run, so room costs nothing until it's used.
pub const PREPARED: usize = 3_000;

/// Has SQLite keep no count of the memory it uses, before this process first uses it, as SQLite advises: nothing asks, and
/// counting takes one lock for the whole process at each allocation, which every store's threads then wait their turn for.
#[allow(unsafe_code)]
fn without_counting_memory() {
    static SAID: Once = Once::new();
    SAID.call_once(|| {
        // SAFETY: `sqlite3_config` takes this option with one int. Where another connection of this process came first, SQLite is
        // set up already: it then answers that it can't be changed, touches nothing, and counts on.
        unsafe {
            libsqlite3_sys::sqlite3_config(libsqlite3_sys::SQLITE_CONFIG_MEMSTATUS, 0);
        }
    });
}

/// Where the store is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// A profile's database file.
    File(PathBuf),
    /// A store in memory, for tests: no lock, no copies, no readers (reads run on the writer, read-only).
    Memory,
}

/// What tells the time a copy is named by.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// How to open the store.
#[derive(Clone)]
pub struct Options {
    location: Location,
    backups: Option<PathBuf>,
    busy_timeout: Duration,
    maintenance_token: Option<String>,
    migrations: Option<Vec<Migration>>,
    clock: Clock,
}

impl Options {
    /// A profile's database file.
    pub fn file(filename: impl Into<PathBuf>) -> Self {
        Self::at(Location::File(filename.into()))
    }

    /// A store in memory.
    pub fn memory() -> Self {
        Self::at(Location::Memory)
    }

    fn at(location: Location) -> Self {
        Self {
            location,
            backups: None,
            busy_timeout: Duration::from_secs(5),
            maintenance_token: None,
            migrations: None,
            clock: Arc::new(Timestamp::now),
        }
    }

    /// Where the store copies itself before it migrates (the profile's `backups`); without it, no copy is made.
    #[must_use]
    pub fn backups(mut self, folder: impl Into<PathBuf>) -> Self {
        self.backups = Some(folder.into());
        self
    }

    /// How long a statement waits for a lock another connection holds before it gives up: five seconds unless a test
    /// asks for less.
    #[must_use]
    pub fn busy_timeout(mut self, timeout: Duration) -> Self {
        self.busy_timeout = timeout;
        self
    }

    /// The permit a trusted host passes during its reserved update; never taken from a call or the environment.
    #[must_use]
    pub fn maintenance_token(mut self, token: impl Into<String>) -> Self {
        self.maintenance_token = Some(token.into());
        self
    }

    /// The migrations to run in place of the store's own. Tests pass their own; the runtime never does.
    #[must_use]
    pub fn migrations(mut self, list: Vec<Migration>) -> Self {
        self.migrations = Some(list);
        self
    }

    /// What tells the time a copy is named by.
    #[must_use]
    pub fn clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }
}

/// The store: its one writer, its two readers, and the lock that keeps any other runtime out, held until the last
/// handle to it is dropped. Cloning it shares it.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

/// The readers: two lanes beside a file's writer, or none for a store in memory.
enum Reads {
    Lanes {
        interactive: Box<ReadLane>,
        background: Box<ReadLane>,
    },
    OnWriter,
}

struct Inner {
    writer: Writer,
    reads: Reads,
    filename: PathBuf,
    migrated: Vec<i64>,
    backup: Option<PathBuf>,
    owner: Mutex<Option<Arc<Owner>>>,
}

impl Inner {
    /// The writer closes first, then the readers, then the lock goes, so no other runtime takes the profile while a
    /// connection of this one is still open. The writer's thread holds the lock too, until its connection has closed,
    /// for a store whose last handle a transaction dropped, whose thread this can't wait for.
    fn close(&self) {
        self.writer.close();
        if let Reads::Lanes {
            interactive,
            background,
        } = &self.reads
        {
            interactive.close();
            background.close();
        }
        let owner = self.owner.lock();
        drop(owner.unwrap_or_else(PoisonError::into_inner).take());
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.close();
    }
}

/// One step of opening, timed in the log as the TypeScript store times its own (`Startup`).
fn timed<T, E>(stage: &'static str, step: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let start = Instant::now();
    tracing::info!(stage, phase = "start", "Startup");
    let result = step();
    let phase = if result.is_ok() { "done" } else { "failed" };
    tracing::info!(
        stage,
        phase,
        duration_ms = start.elapsed().as_millis(),
        "Startup"
    );
    result
}

impl Store {
    /// Opens the store as the TypeScript store opens it, and gives it once every migration has run and foreign keys
    /// are on. It blocks while it migrates: run it off any thread that answers the person.
    ///
    /// 1. The maintenance marker, beside the path as given.
    /// 2. The canonical database, a regular file with one link, and the lock on its `.owner`.
    /// 3. The marker again, now under the lock.
    /// 4. The database in exclusive locking mode, so no older build without the `.owner` lock can open it either: WAL,
    ///    `synchronous = NORMAL`, the marker once more, foreign keys off, the newest migration it records against this
    ///    build's, a copy where one is pending, the migrations, `foreign_key_check`, foreign keys on. Then it closes.
    /// 5. The writer's connection, in WAL's normal locking mode, so the readers can read beside it.
    pub fn open(options: Options) -> Result<Self, OpenError> {
        without_counting_memory();
        let asked = match &options.location {
            Location::File(path) => path.clone(),
            Location::Memory => PathBuf::from(":memory:"),
        };
        let opened = match &options.location {
            Location::File(path) => open_file(path, &options),
            Location::Memory => open_memory(&options),
        };
        // As the TypeScript store says it: a failure that is another connection holding the database is that.
        opened.map_err(|error| match error {
            OpenError::MigrationFailed { ref reason, .. }
            | OpenError::BackupFailed { ref reason, .. }
            | OpenError::CouldNotOpen { ref reason, .. }
                if reason.to_lowercase().contains("database is locked")
                    || reason.contains("SQLITE_BUSY") =>
            {
                OpenError::DatabaseInUse { filename: asked }
            }
            other => other,
        })
    }

    /// Closes it once what was asked of it before is done, and lets go of the profile, whoever still has a handle to it:
    /// what they ask from here on is refused ([`StoreError::Closed`]). It blocks until then.
    pub fn close(&self) {
        self.inner.close();
    }

    /// The database's path, as it was asked for.
    pub fn filename(&self) -> &Path {
        &self.inner.filename
    }

    /// The migrations this open ran, by number: none for a store already up to date.
    pub fn migrated(&self) -> &[i64] {
        &self.inner.migrated
    }

    /// The copy made before this open migrated, where one was.
    pub fn backup(&self) -> Option<&Path> {
        self.inner.backup.as_deref()
    }

    /// Runs `body` in a write transaction, begun `IMMEDIATE`, on the writer's thread after the transactions before
    /// it: committed where it gives `Ok`, rolled back where it gives `Err` or panics (and the panic raised again here).
    /// `body` is synchronous, so nothing awaits while it holds the writer. One whose caller stops waiting before its
    /// turn never runs; one that has begun runs to its end.
    pub async fn write<R, E>(
        &self,
        body: impl FnOnce(&Transaction<'_>) -> Result<R, E> + Send + 'static,
    ) -> Result<R, E>
    where
        R: Send + 'static,
        E: From<StoreError> + Send + 'static,
    {
        self.write_then(body, |_| ()).await
    }

    /// Runs `body` as [`Store::write`] does, then `committed`, still on the writer's thread, once its transaction is, and
    /// before whoever asked goes on: what tells others the store has grown, so it does nothing but pass it on.
    pub(crate) async fn write_then<R, E>(
        &self,
        body: impl FnOnce(&Transaction<'_>) -> Result<R, E> + Send + 'static,
        committed: impl FnOnce(&R) + Send + 'static,
    ) -> Result<R, E>
    where
        R: Send + 'static,
        E: From<StoreError> + Send + 'static,
    {
        self.inner
            .writer
            .run(move |connection| {
                let given = transaction(connection, body)?;
                committed(&given);
                Ok(given)
            })
            .await
            .map_err(E::from)?
    }

    /// Reads with `read` on `lane`'s reader: what was committed, never waiting for the writer. A store in memory has
    /// no readers, so its reads run on the writer with `query_only` on, and one that would write fails there as it
    /// would on a reader.
    pub async fn read<R: Send + 'static>(
        &self,
        lane: Lane,
        read: impl FnOnce(&Connection) -> rusqlite::Result<R> + Send + 'static,
    ) -> Result<R, StoreError> {
        match &self.inner.reads {
            Reads::Lanes {
                interactive,
                background,
            } => {
                let on = if lane == Lane::Interactive {
                    interactive
                } else {
                    background
                };
                on.run(move |connection, _| read(connection)).await
            }
            Reads::OnWriter => {
                self.inner
                    .writer
                    .run(move |connection| read_only(connection, read))
                    .await?
            }
        }
    }

    /// Where the store stands as `lane`'s reader sees it.
    pub async fn version(&self, lane: Lane) -> Result<Version, StoreError> {
        match &self.inner.reads {
            Reads::Lanes {
                interactive,
                background,
            } => {
                let on = if lane == Lane::Interactive {
                    interactive
                } else {
                    background
                };
                on.run(move |connection, opened| {
                    let data_version =
                        connection.query_row("PRAGMA data_version", [], |row| row.get(0))?;
                    Ok(Version::Lane {
                        lane,
                        connection: opened,
                        data_version,
                    })
                })
                .await
            }
            Reads::OnWriter => self
                .inner
                .writer
                .run(|connection| {
                    connection
                        .query_row("SELECT total_changes()", [], |row| row.get(0))
                        .map(Version::Writer)
                })
                .await?
                .map_err(StoreError::from),
        }
    }

    /// How many reads `lane` holds now, waiting or being read; none for a store in memory.
    pub fn held(&self, lane: Lane) -> usize {
        match &self.inner.reads {
            Reads::Lanes {
                interactive,
                background,
            } => {
                if lane == Lane::Interactive {
                    interactive.held()
                } else {
                    background.held()
                }
            }
            Reads::OnWriter => 0,
        }
    }
}

/// A read on the writer's connection, with `query_only` on for its length.
fn read_only<R>(
    connection: &mut Connection,
    read: impl FnOnce(&Connection) -> rusqlite::Result<R>,
) -> Result<R, StoreError> {
    connection.execute_batch("PRAGMA query_only = ON")?;
    let result = panic::catch_unwind(AssertUnwindSafe(|| read(connection)));
    connection.execute_batch("PRAGMA query_only = OFF")?;
    match result {
        Ok(result) => result.map_err(StoreError::from),
        Err(panicked) => panic::resume_unwind(panicked),
    }
}

/// A connection that reads and writes, made where there is none.
fn connect(filename: &Path, busy_timeout: Duration) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(filename, flags)?;
    connection.busy_timeout(busy_timeout)?;
    enable_wal(&connection, busy_timeout)?;
    connection.set_prepared_statement_cache_capacity(PREPARED);
    Ok(connection)
}

/// WAL, waiting for the database as long as any statement would: switching to it can fail as busy without waiting
/// for a lock, so it is tried again until the busy timeout has gone by, as `@effect/sql`'s client tries it.
fn enable_wal(connection: &Connection, busy_timeout: Duration) -> rusqlite::Result<()> {
    let deadline = Instant::now() + busy_timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        connection.busy_timeout(remaining)?;
        match connection.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())) {
            Err(error) if held(&error) && !remaining.is_zero() => {
                std::thread::sleep(Duration::from_millis(10))
            }
            result => {
                connection.busy_timeout(busy_timeout)?;
                return result;
            }
        }
    }
}

fn open_file(asked: &Path, options: &Options) -> Result<Store, OpenError> {
    let token = options.maintenance_token.as_deref();
    let could_not = |reason: String| OpenError::CouldNotOpen {
        filename: asked.to_owned(),
        reason,
    };
    maintenance::check(asked, token)?;
    let canonical = canonical_database(asked).map_err(|error| could_not(error.to_string()))?;
    let owner = Arc::new(own(&canonical, asked)?);
    maintenance::check(&canonical, token)?;

    let (migrated, backup) = timed("store-migrations", || {
        let in_use = |error: rusqlite::Error| {
            if held(&error) {
                OpenError::DatabaseInUse {
                    filename: asked.to_owned(),
                }
            } else {
                could_not(reason_of(&error))
            }
        };
        let mut connection = connect(&canonical, options.busy_timeout).map_err(in_use)?;
        connection
            .execute_batch("PRAGMA synchronous = NORMAL")
            .map_err(in_use)?;
        // Held so that an older build, which takes no `.owner` lock, can't open the database while it migrates.
        connection
            .query_row("PRAGMA locking_mode = EXCLUSIVE", [], |_| Ok(()))
            .map_err(in_use)?;
        connection
            .execute_batch("BEGIN IMMEDIATE; COMMIT")
            .map_err(in_use)?;
        maintenance::check(&canonical, token)?;
        let migrated = migrate(&mut connection, asked, options)?;
        connection.close().map_err(|(_, error)| in_use(error))?;
        Ok::<_, OpenError>(migrated)
    })?;

    let writer = timed("store-open", || {
        let connection = connect(&canonical, options.busy_timeout)?;
        connection.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON")?;
        Ok::<_, rusqlite::Error>(connection)
    })
    .map_err(|error| {
        if held(&error) {
            OpenError::DatabaseInUse {
                filename: asked.to_owned(),
            }
        } else {
            could_not(reason_of(&error))
        }
    })?;
    maintenance::check(&canonical, token)?;

    let readers = Readers {
        filename: canonical,
        busy_timeout: options.busy_timeout,
        keep: PREPARED,
    };
    let started = |error: std::io::Error| could_not(error.to_string());
    let reads = Reads::Lanes {
        interactive: ReadLane::start(Lane::Interactive, readers.clone())
            .map_err(started)?
            .into(),
        background: ReadLane::start(Lane::Background, readers)
            .map_err(started)?
            .into(),
    };
    let writer = Writer::start(writer, Some(Arc::clone(&owner))).map_err(started)?;
    Ok(Store {
        inner: Arc::new(Inner {
            writer,
            reads,
            filename: asked.to_owned(),
            migrated,
            backup,
            owner: Mutex::new(Some(owner)),
        }),
    })
}

fn open_memory(options: &Options) -> Result<Store, OpenError> {
    let asked = PathBuf::from(":memory:");
    let could_not = |error: rusqlite::Error| OpenError::CouldNotOpen {
        filename: asked.clone(),
        reason: reason_of(&error),
    };
    let mut connection = Connection::open_in_memory().map_err(could_not)?;
    connection
        .busy_timeout(options.busy_timeout)
        .map_err(could_not)?;
    connection.set_prepared_statement_cache_capacity(PREPARED);
    let (migrated, backup) = migrate(&mut connection, &asked, options)?;
    let writer = Writer::start(connection, None).map_err(|error| OpenError::CouldNotOpen {
        filename: asked.clone(),
        reason: error.to_string(),
    })?;
    Ok(Store {
        inner: Arc::new(Inner {
            writer,
            reads: Reads::OnWriter,
            filename: asked,
            migrated,
            backup,
            owner: Mutex::new(None),
        }),
    })
}

/// Foreign keys off (SQLite ignores the pragma inside the migrator's transaction, so it is set before), the newest
/// migration the store records against this build's, the copy, the migrations, every foreign key checked, and only
/// then foreign keys on for the rest of the connection's life: SQLite's procedure for rebuilding a table others
/// reference. Gives the migrations run and the copy made.
fn migrate(
    connection: &mut Connection,
    asked: &Path,
    options: &Options,
) -> Result<(Vec<i64>, Option<PathBuf>), OpenError> {
    let list = options
        .migrations
        .as_deref()
        .unwrap_or(migrations::migrations());
    let failed = |reason: String, backup: Option<PathBuf>| OpenError::MigrationFailed {
        filename: asked.to_owned(),
        backup,
        reason,
    };
    let sqlite = |error: rusqlite::Error| OpenError::CouldNotOpen {
        filename: asked.to_owned(),
        reason: reason_of(&error),
    };
    connection
        .execute_batch("PRAGMA foreign_keys = OFF")
        .map_err(sqlite)?;
    let tables: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [MIGRATIONS_TABLE],
            |row| row.get(0),
        )
        .map_err(sqlite)?;
    if tables > 0 {
        let applied: Option<i64> = connection
            .query_row(
                &format!("SELECT max(migration_id) FROM \"{MIGRATIONS_TABLE}\""),
                [],
                |row| row.get(0),
            )
            .map_err(sqlite)?;
        let supported = migrations::supported(list);
        if applied.unwrap_or(0) > supported {
            return Err(OpenError::DatabaseSchemaTooNew {
                filename: asked.to_owned(),
                applied: applied.unwrap_or(0),
                supported,
            });
        }
    }
    let backups = match &options.location {
        Location::File(_) => options.backups.as_deref(),
        Location::Memory => None,
    };
    let copy = match backups {
        Some(folder) => back_up_before_migrating(connection, folder, list, (options.clock)())?,
        None => None,
    };
    if migrations::duplicates(list) {
        return Err(failed(String::from("Found duplicate migration id's"), copy));
    }
    let migrated = migrations::run(connection, list)
        .map_err(|error| failed(error.to_string(), copy.clone()))?;
    let mut violations: Vec<String> = connection
        .prepare("PRAGMA foreign_key_check")
        .and_then(|mut statement| statement.query_map([], |row| row.get(0))?.collect())
        .map_err(sqlite)?;
    if !violations.is_empty() {
        violations.sort();
        violations.dedup();
        // On a later launch nothing is pending, so nothing is copied: the copy from before is the newest one.
        let backup = copy.or_else(|| backups.and_then(latest_backup));
        return Err(OpenError::ForeignKeyViolations {
            tables: violations,
            backup,
        });
    }
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .map_err(sqlite)?;
    Ok((migrated, copy))
}

/// The store is shared between threads, and every future it gives can be.
#[allow(dead_code)]
fn shared(store: &Store) {
    fn send_and_sync<T: Send + Sync>(_: &T) {}
    fn send<T: Send>(_: T) {}
    send_and_sync(store);
    send(store.write(|_| Ok::<_, StoreError>(())));
    send(store.read(Lane::Interactive, |_| Ok(())));
    send(store.version(Lane::Interactive));
}
