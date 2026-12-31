//! What a worker is asked beside its agents' runs: a diagnostic, or a project's command its operator named. One at a time a
//! worker, offered as it asks for work, claimed on a lease it renews, its output taken as it comes, and ended once, each step
//! held to the fence it was offered under.

use rusqlite::{OptionalExtension, Row, params};

use super::states::{ATTEMPT, Move, NotDrawn, made_in, moving};
use super::{Ledger, LedgerError, written};
use crate::{WorkersError, is_protocol_id, new_id};

/// How long an offer, and a claim of a worker that doesn't renew, lasts, in milliseconds.
pub const LEASE: i64 = 15_000;
/// How long a renewed lease lasts.
pub const RENEWAL: i64 = 2_000;
/// How much a diagnostic says, and any attempt's result.
pub const MOST_OUTPUT: usize = 1024;
/// How much a project's command says.
pub const MOST_PROJECT_LOG: usize = 64 * 1024;
/// How much of either comes at once.
pub const MOST_CHUNK: usize = 256;

const NONE: &str = "No worker run has that attempt identity";

/// A project's command, by the name the worker's operator gave it: no path or arguments are ever sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub project_id: String,
    pub name: String,
}

/// An attempt offered to its worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub attempt_id: String,
    pub fence: String,
    /// How long it may be claimed for; none once it was.
    pub claimable_for: i64,
    pub command: Option<Command>,
}

/// How an attempt ended, as its worker says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Succeeded,
    Failed,
    Unknown,
    Cancelled,
}

/// An attempt as it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub attempt_id: String,
    pub worker_id: String,
    pub state: String,
    pub output: Option<String>,
}

/// What an attempt said from an offset on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Log {
    pub state: String,
    pub next_offset: usize,
    pub bytes: Vec<u8>,
}

/// The statements of one kind of attempt.
pub(super) struct Statements {
    offer: String,
    active: String,
    claim: String,
    renew: String,
    ends: [(Ended, String); 4],
    result: String,
    revoke: String,
    append: String,
    log: String,
}

/// Both kinds', and what only a project's command has.
pub(super) struct Kinds {
    diagnostic: Statements,
    project: Statements,
    enqueue_diagnostic: String,
    enqueue_project: String,
    cancel_unclaimed: String,
}

const ACTIVE: &str = "state IN ('queued', 'offered', 'claimed')";
const NOT_REVOKED: &str = "EXISTS (SELECT 1 FROM worker_enrollment WHERE id = ? AND revoked = 0)";

impl Statements {
    fn of(table: &str, logs: &str) -> Result<Self, NotDrawn> {
        let ends = |to: &str, from: &[&str]| {
            let row = format!("id = ? AND worker_id = ? AND fence = ? AND {NOT_REVOKED}");
            let moved = Move {
                from,
                to,
                set: Some("output = ?"),
                row: &row,
                returning: None,
                by: "complete",
            };
            moving(&ATTEMPT, table, &moved)
        };
        let not_cancelled = if table == "project_attempt" {
            "AND cancel_requested = 0"
        } else {
            ""
        };
        Ok(Self {
            offer: moving(
                &ATTEMPT,
                table,
                &Move {
                    from: &["queued"],
                    to: "offered",
                    set: Some("lease_until = ?"),
                    row: "worker_id = ?",
                    returning: Some("id, fence, state, lease_until"),
                    by: "next",
                },
            )?,
            active: format!(
                "SELECT id, fence, state, lease_until FROM {table} WHERE worker_id = ? AND {ACTIVE}"
            ),
            claim: moving(
                &ATTEMPT,
                table,
                &Move {
                    from: &["offered"],
                    to: "claimed",
                    set: Some("lease_until = min(lease_until, ?)"),
                    row: &format!(
                        "id = ? AND worker_id = ? AND fence = ? AND lease_until > ? AND {NOT_REVOKED}"
                    ),
                    returning: Some("lease_until"),
                    by: "claim",
                },
            )?,
            renew: format!(
                "UPDATE {table} SET lease_until = ? WHERE id = ? AND worker_id = ? AND fence = ? AND state = 'claimed'
                   AND lease_until > ? {not_cancelled} AND {NOT_REVOKED} RETURNING lease_until"
            ),
            ends: [
                (Ended::Succeeded, ends("succeeded", &["claimed"])?),
                (Ended::Failed, ends("failed", &["claimed"])?),
                (Ended::Cancelled, ends("cancelled", &["claimed"])?),
                // Said unknown, from as it was offered too.
                (Ended::Unknown, ends("unknown", &["claimed", "offered"])?),
            ],
            result: format!("SELECT id, worker_id, state, output FROM {table} WHERE id = ?"),
            revoke: moving(
                &ATTEMPT,
                table,
                &Move {
                    from: &["queued", "offered", "claimed"],
                    to: "unknown",
                    set: None,
                    row: "worker_id = ?",
                    returning: None,
                    by: "revoke",
                },
            )?,
            append: format!(
                "INSERT INTO {logs} (attempt_id, output)
                 SELECT d.id, ? FROM {table} d JOIN worker_enrollment w ON w.id = d.worker_id
                 WHERE d.id = ? AND d.worker_id = ? AND d.fence = ? AND d.state = 'claimed' AND d.lease_until > ? AND w.revoked = 0
                   AND coalesce((SELECT length(output) FROM {logs} WHERE attempt_id = d.id), 0) = ?
                 ON CONFLICT(attempt_id) DO UPDATE SET output = CAST({logs}.output || excluded.output AS BLOB)"
            ),
            log: format!(
                "SELECT d.state, l.output FROM {table} d LEFT JOIN {logs} l ON l.attempt_id = d.id WHERE d.id = ?"
            ),
        })
    }
}

impl Kinds {
    pub(super) fn new() -> Result<Self, NotDrawn> {
        let free = format!(
            "SELECT id FROM worker_enrollment WHERE id = ? AND revoked = 0
               AND NOT EXISTS (SELECT 1 FROM diagnostic WHERE worker_id = worker_enrollment.id AND {ACTIVE})
               AND NOT EXISTS (SELECT 1 FROM project_attempt WHERE worker_id = worker_enrollment.id AND {ACTIVE})
               AND NOT EXISTS (SELECT 1 FROM agent_worker_run WHERE worker_id = worker_enrollment.id AND state = 'active')"
        );
        let queued = made_in(&ATTEMPT, "queued", "enqueue")?;
        Ok(Self {
            diagnostic: Statements::of("diagnostic", "diagnostic_log")?,
            project: Statements::of("project_attempt", "project_log")?,
            enqueue_diagnostic: format!(
                "INSERT INTO diagnostic (worker_id, id, fence, state) SELECT id, ?, ?, {queued} FROM ({free}) RETURNING id"
            ),
            enqueue_project: format!(
                "INSERT INTO project_attempt (worker_id, id, fence, project_id, command_name, state)
                 SELECT id, ?, ?, ?, ?, {queued} FROM ({free}) RETURNING id"
            ),
            cancel_unclaimed: moving(
                &ATTEMPT,
                "project_attempt",
                &Move {
                    from: &["queued", "offered"],
                    to: "cancelled",
                    set: None,
                    row: "id = ?",
                    returning: None,
                    by: "cancel",
                },
            )?,
        })
    }

    fn of(&self, attempt_id: &str) -> &Statements {
        match is_command(attempt_id) {
            true => &self.project,
            false => &self.diagnostic,
        }
    }

    /// Ends what a worker removed was at: nobody can tell how it went.
    pub(super) fn revoke(&self) -> [&str; 2] {
        [&self.diagnostic.revoke, &self.project.revoke]
    }
}

fn is_command(attempt_id: &str) -> bool {
    is_protocol_id(attempt_id, "wpr_")
}

struct Active {
    id: String,
    fence: String,
    state: String,
    lease_until: Option<i64>,
}

fn active(row: &Row<'_>) -> rusqlite::Result<Active> {
    Ok(Active {
        id: row.get(0)?,
        fence: row.get(1)?,
        state: row.get(2)?,
        lease_until: row.get(3)?,
    })
}

impl Ledger {
    /// Queues a diagnostic, or a project's command, for a worker with nothing outstanding.
    pub fn enqueue(
        &self,
        worker_id: &str,
        command: Option<&Command>,
    ) -> Result<String, LedgerError> {
        let attempt_id = new_id(if command.is_some() { "wpr" } else { "watt" })?;
        let fence = new_id("wfn")?;
        let connection = self.lock();
        let kinds = &self.statements().attempts;
        let queued: Option<String> = match command {
            None => {
                let given = params![attempt_id, fence, worker_id];
                written(&connection, &kinds.enqueue_diagnostic, given, |row| {
                    row.get(0)
                })?
            }
            Some(Command { project_id, name }) => {
                let given = params![attempt_id, fence, project_id, name, worker_id];
                written(&connection, &kinds.enqueue_project, given, |row| row.get(0))?
            }
        };
        match queued {
            Some(_) => Ok(attempt_id),
            None => {
                let why = "Choose an enrolled worker with no outstanding attempt";
                Err(WorkersError::invalid(why).into())
            }
        }
    }

    /// The person's cancel of a project's command: one not claimed yet is cancelled at once, and one claimed, its worker is asked
    /// to stop it. How it stands, and whether its worker was asked.
    pub fn cancel(&self, attempt_id: &str) -> Result<(String, bool), LedgerError> {
        let unclaimed = &self.statements().attempts.cancel_unclaimed;
        // Both or neither, and read as they leave it.
        let stands = self.together(|connection| {
            connection.prepare_cached(unclaimed)?.execute([attempt_id])?;
            let ask = "UPDATE project_attempt SET cancel_requested = 1 WHERE id = ? AND state = 'claimed'";
            connection.prepare_cached(ask)?.execute([attempt_id])?;
            let sql = "SELECT state, cancel_requested = 1 FROM project_attempt WHERE id = ?";
            let mut read = connection.prepare_cached(sql)?;
            let stands = read.query_row([attempt_id], |row| Ok((row.get(0)?, row.get(1)?)));
            Ok(stands.optional()?)
        })?;
        stands
            .ok_or_else(|| WorkersError::invalid("No project run has that attempt identity").into())
    }

    /// Whether the person asked for a claimed command to stop.
    pub fn cancellation_requested(
        &self,
        worker_id: &str,
        attempt_id: &str,
        fence: &str,
    ) -> Result<bool, LedgerError> {
        let sql = "SELECT 1 FROM project_attempt WHERE worker_id = ? AND id = ? AND fence = ? AND state = 'claimed' AND cancel_requested = 1";
        self.is_there(sql, params![worker_id, attempt_id, fence])
    }

    /// An attempt as it stands.
    pub fn result(&self, attempt_id: &str) -> Result<Attempt, LedgerError> {
        let connection = self.lock();
        let sql = &self.statements().attempts.of(attempt_id).result;
        let mut read = connection.prepare_cached(sql)?;
        let found = read.query_row([attempt_id], |row| {
            let output: Option<Vec<u8>> = row.get(3)?;
            Ok(Attempt {
                attempt_id: row.get(0)?,
                worker_id: row.get(1)?,
                state: row.get(2)?,
                output: output.map(|output| String::from_utf8_lossy(&output).into_owned()),
            })
        });
        (found.optional()?).ok_or_else(|| WorkersError::invalid(NONE).into())
    }

    /// What a worker is to be offered: what waits for it, or what it was offered already.
    pub fn next(
        &self,
        worker_id: &str,
        takes_commands: bool,
    ) -> Result<Option<Offer>, LedgerError> {
        let connection = self.lock();
        let at = self.now();
        let kinds = &self.statements().attempts;
        let next = |of: &Statements| -> Result<Option<Active>, LedgerError> {
            let offered = written(
                &connection,
                &of.offer,
                params![at + LEASE, worker_id],
                active,
            )?;
            if offered.is_some() {
                return Ok(offered);
            }
            let mut read = connection.prepare_cached(&of.active)?;
            Ok(read.query_row([worker_id], active).optional()?)
        };
        let found = match next(&kinds.diagnostic)? {
            None if takes_commands => next(&kinds.project)?,
            found => found,
        };
        let Some(found) = found else {
            return Ok(None);
        };
        let command = if is_command(&found.id) {
            let sql = "SELECT project_id, command_name FROM project_attempt WHERE id = ?";
            let mut read = connection.prepare_cached(sql)?;
            let command = read.query_row([&found.id], |row| {
                Ok(Command {
                    project_id: row.get(0)?,
                    name: row.get(1)?,
                })
            });
            command.optional()?
        } else {
            None
        };
        let left = (found.lease_until.unwrap_or(at) - at).clamp(0, LEASE);
        Ok(Some(Offer {
            attempt_id: found.id,
            fence: found.fence,
            claimable_for: if found.state == "offered" { left } else { 0 },
            command,
        }))
    }

    /// Claims an attempt offered, once: how long its worker has, none where it can't start it.
    pub fn claim(
        &self,
        worker_id: &str,
        attempt_id: &str,
        fence: &str,
        most: i64,
    ) -> Result<i64, LedgerError> {
        let at = self.now();
        let given = params![at + most, attempt_id, worker_id, fence, at, worker_id];
        let sql = &self.statements().attempts.of(attempt_id).claim;
        self.lease(sql, given, LEASE)
    }

    /// Renews a lease still held: how long it has now, none where it ran out, was cancelled or isn't this one.
    pub fn renew(
        &self,
        worker_id: &str,
        attempt_id: &str,
        fence: &str,
        most: i64,
    ) -> Result<i64, LedgerError> {
        let at = self.now();
        let until = at + most.min(RENEWAL);
        let given = params![until, attempt_id, worker_id, fence, at, worker_id];
        let sql = &self.statements().attempts.of(attempt_id).renew;
        self.lease(sql, given, RENEWAL)
    }

    fn lease(
        &self,
        sql: &str,
        given: &[&dyn rusqlite::ToSql],
        most: i64,
    ) -> Result<i64, LedgerError> {
        let until: Option<i64> = written(&self.lock(), sql, given, |row| row.get(0))?;
        Ok(until.map_or(0, |until| (until - self.now()).clamp(0, most)))
    }

    /// Keeps more of what an attempt says, where it goes on from what is kept: whether it did.
    pub fn append_log(
        &self,
        worker_id: &str,
        attempt_id: &str,
        fence: &str,
        offset: usize,
        output: &[u8],
    ) -> Result<bool, LedgerError> {
        let most = if is_command(attempt_id) {
            MOST_PROJECT_LOG
        } else {
            MOST_OUTPUT
        };
        let past = offset.checked_add(output.len());
        if output.is_empty() || output.len() > MOST_CHUNK || past.is_none_or(|past| past > most) {
            return Ok(false);
        }
        // Within what a log holds, as checked.
        let offset = offset as i64;
        let given = params![output, attempt_id, worker_id, fence, self.now(), offset];
        let sql = &self.statements().attempts.of(attempt_id).append;
        Ok(self.lock().prepare_cached(sql)?.execute(given)? == 1)
    }

    /// What an attempt said from an offset on.
    pub fn log(&self, attempt_id: &str, offset: usize) -> Result<Log, LedgerError> {
        let connection = self.lock();
        let sql = &self.statements().attempts.of(attempt_id).log;
        let mut read = connection.prepare_cached(sql)?;
        let found = read.query_row([attempt_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<Vec<u8>>>(1)?))
        });
        let (state, said) = (found.optional()?).ok_or_else(|| WorkersError::invalid(NONE))?;
        let said = said.unwrap_or_default();
        let rest = said.get(offset..).ok_or_else(|| {
            WorkersError::invalid("The log offset is outside the received output")
        })?;
        Ok(Log {
            state,
            next_offset: said.len(),
            bytes: rest.to_vec(),
        })
    }

    /// Ends an attempt as its worker says: whether it was still the worker's to end so.
    pub fn complete(
        &self,
        worker_id: &str,
        attempt_id: &str,
        fence: &str,
        ended: Ended,
        output: &[u8],
    ) -> Result<bool, LedgerError> {
        if ended == Ended::Cancelled
            && !self.cancellation_requested(worker_id, attempt_id, fence)?
        {
            return Ok(false);
        }
        let ends = &self.statements().attempts.of(attempt_id).ends;
        let Some((_, sql)) = ends.iter().find(|(to, _)| *to == ended) else {
            return Ok(false);
        };
        let given = params![output, attempt_id, worker_id, fence, worker_id];
        Ok(self.lock().prepare_cached(sql)?.execute(given)? == 1)
    }
}
