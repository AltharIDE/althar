//! The workspace's ledger of its workers (packages/runtime/src/api/workerWorkspace/store.ts), a SQLite file of its own in the
//! profile's private `workers` folder, `ledger.sqlite`, which either runtime reads: who was enrolled, by the fingerprint of its key
//! or certificate, the projects it may work on, when it was last connected, and what each was given.
//!
//! An operator's command opens it beside the workspace. Neither waits for the other: a write that finds it held says so
//! ([`LedgerError::is_busy`]), and whoever asked asks again.

mod attempts;
mod runs;
mod schema;
mod states;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_kit::files::{PrivateFileError, create_private, is_alone, private_directory};
use althar_kit::js;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Params, Row, params};

pub use self::attempts::{
    Attempt, Command, Ended, LEASE, Log, MOST_CHUNK, MOST_OUTPUT, MOST_PROJECT_LOG, Offer, RENEWAL,
};
pub use self::runs::{LostFolder, Run, RunEnd};
use crate::{WorkersError, WorkersErrorCode, is_protocol_id, new_id};

/// How many statements are kept prepared.
const KEPT_PREPARED: usize = 64;

/// Why the ledger didn't do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    #[error(transparent)]
    Refused(#[from] WorkersError),
    #[error(transparent)]
    Private(#[from] PrivateFileError),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    NotDrawn(#[from] states::NotDrawn),
}

impl LedgerError {
    /// Whether another connection held the ledger for a moment: nothing was written, and it may be asked again.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Sqlite(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy))
    }
}

/// How often an operator's command tries a busy ledger again, and how far apart.
const TRIES: u32 = 40;
const APART: Duration = Duration::from_millis(25);

/// What an operator's own process does with a workspace's ledger beside the one running (`withWorkerStore`): tried again while the
/// workspace holds it, never holding the workspace up. It blocks.
pub fn as_operator<T>(mut asks: impl FnMut() -> Result<T, LedgerError>) -> Result<T, LedgerError> {
    for _ in 0..TRIES {
        match asks() {
            Err(error) if error.is_busy() => std::thread::sleep(APART),
            done => return done,
        }
    }
    asks().map_err(|error| match error.is_busy() {
        true => {
            let why = "The worker ledger is busy. Try the command again.";
            WorkersError::new(WorkersErrorCode::StorageUnavailable, why).into()
        }
        false => error,
    })
}

/// When a worker was last connected: since `connected_at`, and until `left_at` where it has left since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub connected_at: i64,
    pub left_at: Option<i64>,
}

/// A worker the workspace enrolled and hasn't revoked, and the projects it may work on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrolledWorker {
    pub worker_id: String,
    pub project_ids: Vec<String>,
    /// As the person added it: its computer's name or its SSH address; none for one enrolled by command.
    pub name: Option<String>,
    /// The SSH address it was set up at, where it was.
    pub ssh: Option<String>,
    /// When it was last connected: none within for one that has never connected, and none at all where the ledger can't say, as for
    /// one enrolled before it kept this.
    pub seen: Option<Option<Seen>>,
}

struct Statements {
    attempts: attempts::Kinds,
    runs: runs::Statements,
}

/// The ledger, open. Cloning it shares it.
#[derive(Clone)]
pub struct Ledger(Arc<Open>);

struct Open {
    connection: Mutex<Connection>,
    statements: Statements,
    clock: SharedClock,
}

/// The row a write returns, once the write has committed: the statement is run to its end, where a ledger another connection
/// holds says so, rather than stepped once for the row of a write SQLite then takes back.
fn written<T>(
    connection: &Connection,
    sql: &str,
    given: impl Params,
    read: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Option<T>, LedgerError> {
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(given)?;
    let mut first = None;
    while let Some(row) = rows.next()? {
        if first.is_none() {
            first = Some(read(row)?);
        }
    }
    Ok(first)
}

/// Where the ledger is kept, its folder made private and a file made for it where there was none.
fn file(profile: &Path) -> Result<PathBuf, LedgerError> {
    let folder = private_directory(&profile.join("workers"))?;
    let path = folder.join("ledger.sqlite");
    let system = |error: std::io::Error| PrivateFileError::from(error);
    let alone = match is_alone(&path).map_err(system)? {
        Some(alone) => alone,
        None => {
            create_private(&path, b"").map_err(system)?;
            is_alone(&path).map_err(system)? == Some(true)
        }
    };
    if alone {
        return Ok(path);
    }
    let why = "The worker ledger must be a private file owned by the workspace user";
    Err(WorkersError::new(WorkersErrorCode::UnsafePermissions, why).into())
}

impl Ledger {
    /// Opens a workspace's ledger, made where there is none. It blocks on the disk.
    pub fn open(
        profile: &Path,
        workspace_id: &str,
        clock: SharedClock,
    ) -> Result<Self, LedgerError> {
        if !is_protocol_id(workspace_id, "home_") {
            let why = "The worker store needs an initialized workspace";
            return Err(WorkersError::invalid(why).into());
        }
        let mut connection = Connection::open(file(profile)?)?;
        // Contention is left to whoever asked: a worker must never hold the workspace up on another writer.
        connection.busy_timeout(Duration::ZERO)?;
        connection.set_prepared_statement_cache_capacity(KEPT_PREPARED);
        connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = EXTRA;")?;
        let version = |connection: &Connection| -> rusqlite::Result<i64> {
            connection.query_row("PRAGMA user_version", [], |row| row.get(0))
        };
        if version(&connection)? == 0 {
            let making =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            if version(&making)? == 0 {
                making.execute_batch(schema::FIRST)?;
                making.execute("INSERT INTO worker_home VALUES (1, ?)", [workspace_id])?;
            }
            making.commit()?;
        }
        let of = "SELECT home_id FROM worker_home WHERE key = 1";
        let is_own = version(&connection)? == 1 && {
            let home: Option<String> = connection.query_row(of, [], |row| row.get(0)).optional()?;
            home.as_deref() == Some(workspace_id)
        };
        if !is_own {
            let why =
                "The worker ledger belongs to another workspace or uses an unsupported format";
            return Err(WorkersError::invalid(why).into());
        }
        connection.execute_batch(schema::ADDED)?;
        // Since when it keeps when workers were seen: one enrolled before then may have connected all the same.
        let since = "INSERT OR IGNORE INTO worker_seen_since VALUES (1, ?)";
        connection.execute(since, [clock.now_millis()])?;
        // A worker runs tasks side by side: an older ledger held one run at a time.
        connection.execute_batch("DROP INDEX IF EXISTS agent_worker_active")?;
        let lost = "SELECT 1 FROM pragma_table_info('agent_worker_folder') WHERE name = 'lost'";
        if connection
            .query_row(lost, [], |_| Ok(()))
            .optional()?
            .is_none()
        {
            connection.execute_batch(schema::LOST)?;
        }
        Ok(Self(Arc::new(Open {
            connection: Mutex::new(connection),
            statements: Statements {
                attempts: attempts::Kinds::new()?,
                runs: runs::Statements::new()?,
            },
            clock,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A write that panicked left no transaction open: `together` takes back what it hadn't committed.
        self.0
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn statements(&self) -> &Statements {
        &self.0.statements
    }

    fn now(&self) -> i64 {
        self.0.clock.now_millis()
    }

    fn is_there(&self, sql: &str, given: impl Params) -> Result<bool, LedgerError> {
        let connection = self.lock();
        let mut read = connection.prepare_cached(sql)?;
        Ok(read.exists(given)?)
    }

    /// Several writes as one: all of them, or none.
    fn together<T>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, LedgerError>,
    ) -> Result<T, LedgerError> {
        let mut connection = self.lock();
        let writing =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let done = work(&writing)?;
        writing.commit()?;
        Ok(done)
    }

    /// The enrolled worker of a fingerprint, its certificate's or its key's.
    pub fn worker_for(&self, fingerprint: &str) -> Result<Option<String>, LedgerError> {
        Ok(worker_for(&self.lock(), fingerprint)?)
    }

    /// Whether the person removed the worker of this fingerprint, and hasn't added it again: it is told so as it connects.
    pub fn is_removed(&self, fingerprint: &str) -> Result<bool, LedgerError> {
        let sql = "SELECT 1 FROM worker_enrollment WHERE fingerprint = ? AND revoked = 1";
        self.is_there(sql, [fingerprint])
    }

    /// Every worker enrolled and not revoked, in the order it was enrolled, with the projects it may work on.
    pub fn workers(&self) -> Result<Vec<EnrolledWorker>, LedgerError> {
        let connection = self.lock();
        let sql = "SELECT w.id, p.project_id, f.name, f.ssh, s.connected_at, s.left_at,
              (s.worker_id IS NULL AND f.enrolled_at >= (SELECT at FROM worker_seen_since WHERE key = 1)) AS never
            FROM worker_enrollment w
            LEFT JOIN agent_worker_project p ON p.worker_id = w.id LEFT JOIN worker_profile f ON f.worker_id = w.id
            LEFT JOIN worker_seen s ON s.worker_id = w.id
            WHERE w.revoked = 0 ORDER BY w.rowid, p.project_id";
        let mut read = connection.prepare_cached(sql)?;
        let mut rows = read.query([])?;
        let mut workers: Vec<EnrolledWorker> = Vec::new();
        while let Some(row) = rows.next()? {
            let worker_id: String = row.get(0)?;
            if workers
                .last()
                .is_none_or(|last| last.worker_id != worker_id)
            {
                let connected_at: Option<i64> = row.get(4)?;
                let never: Option<bool> = row.get(6)?;
                let left_at = row.get(5)?;
                let seen = connected_at.map(|connected_at| Seen {
                    connected_at,
                    left_at,
                });
                workers.push(EnrolledWorker {
                    worker_id,
                    project_ids: Vec::new(),
                    name: row.get(2)?,
                    ssh: row.get(3)?,
                    seen: (seen.is_some() || never == Some(true)).then_some(seen),
                });
            }
            if let (Some(worker), Some(project)) = (workers.last_mut(), row.get(1)?) {
                worker.project_ids.push(project);
            }
        }
        Ok(workers)
    }

    /// A worker's stream opened.
    pub fn connected(&self, worker_id: &str) -> Result<(), LedgerError> {
        let sql = "INSERT INTO worker_seen (worker_id, connected_at, left_at)
                   SELECT id, ?, NULL FROM worker_enrollment WHERE id = ? AND revoked = 0
                   ON CONFLICT(worker_id) DO UPDATE SET connected_at = excluded.connected_at, left_at = NULL";
        let given = params![self.now(), worker_id];
        self.lock().prepare_cached(sql)?.execute(given)?;
        Ok(())
    }

    /// It closed.
    pub fn left(&self, worker_id: &str) -> Result<(), LedgerError> {
        let sql = "UPDATE worker_seen SET left_at = ? WHERE worker_id = ? AND left_at IS NULL";
        let given = params![self.now(), worker_id];
        self.lock().prepare_cached(sql)?.execute(given)?;
        Ok(())
    }

    /// Enrolls a worker by the key the workspace signed for the person adding it, named as they know it, with the SSH address it was
    /// set up at. Again with the same key, the same worker, renamed.
    pub fn enroll_named(
        &self,
        fingerprint: &str,
        name: &str,
        ssh: Option<&str>,
    ) -> Result<String, LedgerError> {
        let id = new_id("wrk")?;
        let name = match js::slice_to(name, 80) {
            name if name.is_empty() => "Worker".to_owned(),
            name => name,
        };
        self.together(|connection| {
            // Removed before, and added again by the person: a new worker for the same key. The removed one keeps its history under a
            // fingerprint no key matches, so it stays out.
            let aside = "UPDATE worker_enrollment SET fingerprint = 'removed:' || id || ':' || fingerprint WHERE fingerprint = ? AND revoked = 1";
            connection.execute(aside, [fingerprint])?;
            enroll(connection, &id, fingerprint)?;
            let worker_id = worker_for(connection, fingerprint)?.ok_or_else(|| {
                WorkersError::invalid("This worker was removed. Add it again to make it a new key")
            })?;
            let sql = "INSERT INTO worker_profile (worker_id, name, ssh, enrolled_at) VALUES (?, ?, ?, ?)
                       ON CONFLICT(worker_id) DO UPDATE SET name = excluded.name, ssh = coalesce(excluded.ssh, worker_profile.ssh)";
            connection.execute(sql, params![worker_id, name, ssh, self.now()])?;
            Ok(worker_id)
        })
    }

    /// Enrolls a worker by its operator's certificate, for a project where one is named.
    pub fn enroll(
        &self,
        fingerprint: &str,
        project_id: Option<&str>,
    ) -> Result<String, LedgerError> {
        let id = new_id("wrk")?;
        self.together(|connection| {
            enroll(connection, &id, fingerprint)?;
            let worker_id = worker_for(connection, fingerprint)?.ok_or_else(|| {
                WorkersError::invalid(
                    "This certificate was revoked. Enroll a replacement certificate",
                )
            })?;
            if let Some(project_id) = project_id {
                permit(connection, &worker_id, project_id)?;
            }
            Ok(worker_id)
        })
    }

    /// The projects a worker may work on, as the person picked them: those it loses stop their runs there.
    pub fn assign(&self, worker_id: &str, project_ids: &[String]) -> Result<(), LedgerError> {
        if project_ids.iter().any(|id| !is_protocol_id(id, "proj_")) {
            return Err(WorkersError::invalid("Choose projects of this workspace").into());
        }
        self.together(|connection| {
            let enrolled = "SELECT 1 FROM worker_enrollment WHERE id = ? AND revoked = 0";
            if !connection.prepare_cached(enrolled)?.exists([worker_id])? {
                return Err(WorkersError::invalid("No worker has that identity").into());
            }
            let sql = "SELECT project_id FROM agent_worker_project WHERE worker_id = ?";
            let mut read = connection.prepare_cached(sql)?;
            let had = read.query_map([worker_id], |row| row.get(0))?;
            let had: Vec<String> = had.collect::<Result<_, _>>()?;
            for gone in had.iter().filter(|id| !project_ids.contains(id)) {
                withdraw(connection, worker_id, gone)?;
            }
            for project_id in project_ids {
                permit(connection, worker_id, project_id)?;
            }
            Ok(())
        })
    }

    /// Takes a project from a worker: its runs there stop.
    pub fn unassign(&self, worker_id: &str, project_id: &str) -> Result<(), LedgerError> {
        self.together(|connection| withdraw(connection, worker_id, project_id))
    }

    /// Removes a worker: its key opens nothing from here on, and what it was at beside its runs ends unknown.
    pub fn revoke(&self, worker_id: &str) -> Result<(), LedgerError> {
        self.together(|connection| {
            let sql = "UPDATE worker_enrollment SET revoked = 1 WHERE id = ?";
            if connection.execute(sql, [worker_id])? != 1 {
                return Err(WorkersError::invalid("No worker has that identity").into());
            }
            for ends in self.statements().attempts.revoke() {
                connection.prepare_cached(ends)?.execute([worker_id])?;
            }
            Ok(())
        })
    }
}

fn worker_for(connection: &Connection, fingerprint: &str) -> rusqlite::Result<Option<String>> {
    let sql = "SELECT id FROM worker_enrollment WHERE fingerprint = ? AND revoked = 0";
    let mut read = connection.prepare_cached(sql)?;
    read.query_row([fingerprint], |row| row.get(0)).optional()
}

fn enroll(connection: &Connection, id: &str, fingerprint: &str) -> rusqlite::Result<usize> {
    let sql = "INSERT INTO worker_enrollment (id, fingerprint) VALUES (?, ?) ON CONFLICT(fingerprint) DO NOTHING";
    connection.execute(sql, [id, fingerprint])
}

fn permit(connection: &Connection, worker_id: &str, project_id: &str) -> rusqlite::Result<usize> {
    let sql = "INSERT INTO agent_worker_project (worker_id, project_id) VALUES (?, ?) ON CONFLICT DO NOTHING";
    connection.execute(sql, [worker_id, project_id])
}

/// Takes a project from a worker, its runs of it there no longer permitted, even where the project is given back.
fn withdraw(connection: &Connection, worker_id: &str, project_id: &str) -> Result<(), LedgerError> {
    let runs = "INSERT OR IGNORE INTO agent_worker_withdrawn SELECT id FROM agent_worker_run
                WHERE worker_id = ? AND project_id = ? AND state = 'active'";
    connection
        .prepare_cached(runs)?
        .execute([worker_id, project_id])?;
    let sql = "DELETE FROM agent_worker_project WHERE worker_id = ? AND project_id = ?";
    connection
        .prepare_cached(sql)?
        .execute([worker_id, project_id])?;
    Ok(())
}
