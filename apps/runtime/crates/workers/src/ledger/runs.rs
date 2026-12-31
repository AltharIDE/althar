//! Its agents' runs on a worker, and the task folders they hold there: one run at a time in a folder, begun only for a project
//! the worker may work on, and outstanding until the worker it was given to says it ended, however long it is away.

use rusqlite::{OptionalExtension, params};

use super::states::{Move, NotDrawn, RUN, made_in, moving};
use super::{Ledger, LedgerError, written};

/// A run given to a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub run_id: String,
    pub project_id: String,
    pub provider_id: String,
    pub folder_id: String,
}

/// How a run ended, as its worker says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    Exited,
    Stopped,
    StartFailed,
}

/// A folder its worker stopped keeping, whose copy here is behind until its task opens there again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostFolder {
    pub run_id: String,
    pub worker_id: String,
    pub record: String,
}

pub(super) struct Statements {
    begin: String,
    ends: [(RunEnd, String); 3],
}

impl Statements {
    pub(super) fn new() -> Result<Self, NotDrawn> {
        let active = made_in(&RUN, "active", "begin")?;
        let ends = |to: &str| {
            let moved = Move {
                from: &["active"],
                to,
                set: Some("exit_code = ?"),
                row: "id = ? AND worker_id = ?",
                returning: None,
                by: "finish",
            };
            moving(&RUN, "agent_worker_run", &moved)
        };
        Ok(Self {
            // A run beside the worker's others: only a diagnostic or a project's command holds a worker to itself.
            begin: format!(
                "INSERT INTO agent_worker_run (id, worker_id, project_id, provider_id, workspace_id, state)
                 SELECT ?, candidate.id, ?, ?, ?, {active} FROM (
                   SELECT id FROM worker_enrollment WHERE id = ? AND revoked = 0
                     AND NOT EXISTS (SELECT 1 FROM diagnostic WHERE worker_id = worker_enrollment.id AND state IN ('queued', 'offered', 'claimed'))
                     AND NOT EXISTS (SELECT 1 FROM project_attempt WHERE worker_id = worker_enrollment.id AND state IN ('queued', 'offered', 'claimed'))
                 ) candidate
                 WHERE EXISTS (SELECT 1 FROM agent_worker_journal WHERE worker_id = candidate.id)
                   AND EXISTS (SELECT 1 FROM agent_worker_project WHERE worker_id = candidate.id AND project_id = ?)
                   AND NOT EXISTS (SELECT 1 FROM agent_worker_run WHERE workspace_id = ? AND state = 'active')
                 RETURNING id"
            ),
            ends: [
                (RunEnd::Exited, ends("exited")?),
                (RunEnd::Stopped, ends("stopped")?),
                (RunEnd::StartFailed, ends("start_failed")?),
            ],
        })
    }
}

impl Ledger {
    /// Whether a run on this worker held a folder before.
    pub fn ran_here(&self, worker_id: &str, folder_id: &str) -> Result<bool, LedgerError> {
        let sql = "SELECT 1 FROM agent_worker_run WHERE worker_id = ? AND workspace_id = ? AND state IN ('exited', 'stopped') LIMIT 1";
        self.is_there(sql, params![worker_id, folder_id])
    }

    /// Binds a worker to its journal, the one it keeps its runs in: another journal isn't the worker that was given them.
    pub fn bind(&self, worker_id: &str, journal_id: &str) -> Result<bool, LedgerError> {
        let sql = "INSERT INTO agent_worker_journal (worker_id, journal_id)
                   SELECT id, ? FROM worker_enrollment WHERE id = ? AND revoked = 0
                   ON CONFLICT(worker_id) DO UPDATE SET journal_id = excluded.journal_id
                   WHERE agent_worker_journal.journal_id = excluded.journal_id
                   RETURNING worker_id";
        let bound = written(
            &self.lock(),
            sql,
            params![journal_id, worker_id],
            |_| Ok(()),
        )?;
        Ok(bound.is_some())
    }

    /// Whether a worker may work on a project.
    pub fn permits(&self, worker_id: &str, project_id: &str) -> Result<bool, LedgerError> {
        let sql =
            "SELECT 1 FROM agent_worker_project p JOIN worker_enrollment w ON p.worker_id = w.id
                   WHERE p.worker_id = ? AND p.project_id = ? AND w.revoked = 0";
        self.is_there(sql, params![worker_id, project_id])
    }

    /// Whether a run may go on there: its project the worker's still, and never taken from it since the run began.
    pub fn permits_run(&self, worker_id: &str, run_id: &str) -> Result<bool, LedgerError> {
        let sql = "SELECT 1 FROM agent_worker_run r
                   JOIN agent_worker_project p ON p.worker_id = r.worker_id AND p.project_id = r.project_id
                   JOIN worker_enrollment w ON w.id = r.worker_id
                   WHERE r.worker_id = ? AND r.id = ? AND r.state = 'active' AND w.revoked = 0
                     AND NOT EXISTS (SELECT 1 FROM agent_worker_withdrawn WHERE run_id = r.id)";
        self.is_there(sql, params![worker_id, run_id])
    }

    /// The runs a worker may still be at, until it says each ended.
    pub fn outstanding(&self, worker_id: &str) -> Result<Vec<Run>, LedgerError> {
        let connection = self.lock();
        let sql = "SELECT id, project_id, provider_id, workspace_id FROM agent_worker_run WHERE worker_id = ? AND state = 'active' ORDER BY rowid";
        let mut read = connection.prepare_cached(sql)?;
        let runs = read.query_map([worker_id], |row| {
            Ok(Run {
                run_id: row.get(0)?,
                project_id: row.get(1)?,
                provider_id: row.get(2)?,
                folder_id: row.get(3)?,
            })
        })?;
        Ok(runs.collect::<Result<_, _>>()?)
    }

    /// Gives a worker a run: whether it did, for a project it may work on, in a folder no other run holds.
    pub fn begin(&self, worker_id: &str, run: &Run) -> Result<bool, LedgerError> {
        let Run {
            run_id,
            project_id,
            provider_id,
            folder_id,
        } = run;
        let given = params![
            run_id,
            project_id,
            provider_id,
            folder_id,
            worker_id,
            project_id,
            folder_id
        ];
        let begun = written(&self.lock(), &self.statements().runs.begin, given, |_| {
            Ok(())
        })?;
        Ok(begun.is_some())
    }

    /// Ends a run as its worker says, and forgets the folder it held: whether it was still the worker's to end.
    pub fn finish(
        &self,
        worker_id: &str,
        run_id: &str,
        end: RunEnd,
        exit_code: Option<i64>,
    ) -> Result<bool, LedgerError> {
        let ends = &self.statements().runs.ends;
        let Some((_, sql)) = ends.iter().find(|(to, _)| *to == end) else {
            return Ok(false);
        };
        // Both or neither: a busy ledger leaves the run as it was, for its frame to be taken again.
        self.together(|connection| {
            let mut finish = connection.prepare_cached(sql)?;
            let finished = finish.execute(params![exit_code, run_id, worker_id])? == 1;
            if finished {
                // One its worker stopped keeping is kept, to say the copy here is behind until its task opens there again.
                let end = "DELETE FROM agent_worker_folder WHERE run_id = ? AND lost = 0";
                connection.prepare_cached(end)?.execute([run_id])?;
            }
            Ok(finished)
        })
    }

    /// Keeps what a task's folder open on a worker needs to be taken up again after a restart, while its run is outstanding.
    pub fn keep_folder(&self, run_id: &str, record: &str) -> Result<bool, LedgerError> {
        let sql = "INSERT INTO agent_worker_folder (run_id, record) SELECT id, ? FROM agent_worker_run WHERE id = ? AND state = 'active'
                   ON CONFLICT(run_id) DO UPDATE SET record = excluded.record";
        Ok(self.lock().prepare_cached(sql)?.execute([record, run_id])? == 1)
    }

    /// What is kept of the folder a run holds.
    pub fn folder_of(&self, worker_id: &str, run_id: &str) -> Result<Option<String>, LedgerError> {
        let connection = self.lock();
        let sql =
            "SELECT f.record FROM agent_worker_folder f JOIN agent_worker_run r ON r.id = f.run_id
                   WHERE f.run_id = ? AND r.worker_id = ? AND r.state = 'active'";
        let mut read = connection.prepare_cached(sql)?;
        Ok(read
            .query_row([run_id, worker_id], |row| row.get(0))
            .optional()?)
    }

    /// Its worker stopped keeping it.
    pub fn lose_folder(&self, run_id: &str) -> Result<(), LedgerError> {
        let sql = "UPDATE agent_worker_folder SET lost = 1 WHERE run_id = ?";
        self.lock().prepare_cached(sql)?.execute([run_id])?;
        Ok(())
    }

    /// Those their workers stopped keeping, and nobody has opened again.
    pub fn lost_folders(&self) -> Result<Vec<LostFolder>, LedgerError> {
        let connection = self.lock();
        let sql = "SELECT f.run_id, r.worker_id, f.record FROM agent_worker_folder f JOIN agent_worker_run r ON r.id = f.run_id WHERE f.lost = 1";
        let mut read = connection.prepare_cached(sql)?;
        let lost = read.query_map([], |row| {
            Ok(LostFolder {
                run_id: row.get(0)?,
                worker_id: row.get(1)?,
                record: row.get(2)?,
            })
        })?;
        Ok(lost.collect::<Result<_, _>>()?)
    }

    /// Lets go of what is kept of a folder.
    pub fn drop_folder(&self, run_id: &str) -> Result<(), LedgerError> {
        let sql = "DELETE FROM agent_worker_folder WHERE run_id = ?";
        self.lock().prepare_cached(sql)?.execute([run_id])?;
        Ok(())
    }
}
