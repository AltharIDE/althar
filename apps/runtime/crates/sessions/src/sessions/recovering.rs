//! What a launch finds of the sessions the one before it left (`recoverable`, `recoverQueued` and the undos left prepared,
//! packages/runtime/src/sessions/sessions.ts): the store has recorded each as ended already (`store::launch`). What waited in
//! their threads, and no turn ever took, goes on in a session started again; what a turn took belongs to the person, as
//! nobody can tell whether its agent has it.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, atomic::AtomicBool, atomic::Ordering};

use althar_record::rusqlite::Connection;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::{Core, locked};

/// Input that waits on a thread whose last session ended with a launch, or rested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Recoverable {
    pub thread_id: String,
    pub session_id: String,
    pub input_id: String,
    pub project_id: String,
}

/// Only input never dispatched is replayable; an uncertain delivery belongs to the person or its workflow. The first intent
/// to stop is recorded before anything of it is done, so a Stop holds even where a crash cut it short; what the person said
/// after the last of them, or after the session's end, is for an agent all the same.
fn recoverable(connection: &Connection) -> Result<Vec<Recoverable>, ReadError> {
    rows(
        connection,
        "SELECT t.id AS thread_id, s.id AS session_id, i.id AS input_id, t.project_id
        FROM threads t JOIN projects p ON p.id = t.project_id
        JOIN provider_sessions s ON s.id = (SELECT prior.id FROM provider_sessions prior WHERE prior.thread_id = t.id
          ORDER BY (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = prior.id) DESC,
            prior.started_at DESC, prior.rowid DESC LIMIT 1)
        JOIN user_inputs i ON i.thread_id = t.id AND i.state = 'queued' AND i.held_for_person = 0
        WHERE t.kind IN ('coordinator', 'task') AND p.archived_at IS NULL
          AND t.waits_for_place IS NULL
          AND NOT EXISTS (SELECT 1 FROM helpers h WHERE h.thread_id = t.id)
          AND NOT EXISTS (SELECT 1 FROM tasks k WHERE k.id = t.task_id AND k.state = 'abandoned')
          AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state IN ('running', 'suspended'))
          AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
            WHERE di.user_input_id = i.id AND d.delivered_at IS NOT NULL)
          AND ((
            NOT EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id AND f.type = 'provider_session.stop_requested'
            AND (json_extract(f.payload, '$.state') <> 'completed' OR coalesce(json_extract(f.payload, '$.reason'), '') NOT IN ('shutdown', 'idle')))
            AND ((s.state = 'completed' AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
              AND f.type = 'provider_session.completed' AND json_extract(f.payload, '$.reason') IN ('shutdown', 'idle')))
            OR (s.state IN ('lost', 'failed') AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
              AND f.type IN ('provider_session.lost', 'provider_session.failed') AND json_extract(f.payload, '$.reason') = 'runtime_restarted'))))
            OR (i.author_actor_id IN (SELECT a.id FROM actors a WHERE a.kind = 'person') AND i.sender_kind IN ('window', 'paired_device')
              AND (SELECT min(f.sequence) FROM record_events f WHERE f.aggregate_type = 'user_input' AND f.aggregate_id = i.id)
                > (SELECT coalesce(max(CASE WHEN f.type = 'provider_session.stop_requested' THEN f.sequence END), min(f.sequence))
                  FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
                  AND f.type IN ('provider_session.stop_requested', 'provider_session.completed', 'provider_session.lost', 'provider_session.failed'))))",
        [],
        |row| {
            Ok(Recoverable {
                thread_id: row.get(0)?,
                session_id: row.get(1)?,
                input_id: row.get(2)?,
                project_id: row.get(3)?,
            })
        },
    )
}

/// What waited as this launch began, read before a caller can add new work.
#[derive(Default)]
pub(super) struct Recovery {
    found: Vec<Recoverable>,
    /// The input still to carry on: a stop takes its thread's away.
    inputs: Mutex<HashSet<String>>,
    begun: AtomicBool,
}

impl Recovery {
    pub(super) fn read(connection: &Connection) -> Result<Self, ReadError> {
        let found = recoverable(connection)?;
        let inputs = found.iter().map(|one| one.input_id.clone()).collect();
        Ok(Self {
            found,
            inputs: Mutex::new(inputs),
            begun: AtomicBool::new(false),
        })
    }

    /// Calls off what of a thread's hasn't started: a stop came first.
    pub(super) fn forget(&self, thread_id: &str) {
        let mut inputs = locked(&self.inputs);
        for one in self.found.iter().filter(|one| one.thread_id == thread_id) {
            inputs.remove(&one.input_id);
        }
    }

    /// One of each thread with something to carry on, in the order they were found, the last found of each.
    fn threads(&self) -> Vec<Recoverable> {
        let mut threads: Vec<Recoverable> = Vec::new();
        for one in &self.found {
            match threads
                .iter_mut()
                .find(|had| had.thread_id == one.thread_id)
            {
                Some(had) => *had = one.clone(),
                None => threads.push(one.clone()),
            }
        }
        threads
    }
}

/// The threads with an undo left between its files and its record.
fn undos_prepared(connection: &Connection) -> Result<Vec<String>, ReadError> {
    let threads = "SELECT DISTINCT thread_id FROM turn_undo_recoveries WHERE state = 'prepared'";
    rows(connection, threads, [], |row| row.get(0))
}

impl Core {
    /// Whether input that waited there as this launch began still does, and still in the wake of that session.
    pub(super) async fn still_waits(
        &self,
        thread_id: &str,
        session_id: &str,
    ) -> Result<bool, ActError> {
        let now = self.reads.run(Lane::Interactive, recoverable).await?;
        let inputs = locked(&self.recovery.inputs);
        Ok(now.iter().any(|one| {
            one.thread_id == thread_id
                && one.session_id == session_id
                && inputs.contains(&one.input_id)
        }))
    }

    /// Restores what an undo cut short by a crash left between the files and the record, before any session can start. One that
    /// can't be is left as it is, and its thread starts nothing until the person has it recovered.
    pub(super) async fn recover_undos(&self) -> Result<(), ActError> {
        let threads = self.reads.run(Lane::Interactive, undos_prepared).await?;
        for thread in threads {
            if let Err(error) = self.undo.recover(&thread).await {
                tracing::error!(thread, %error, "An interrupted chat undo needs recovery");
            }
        }
        Ok(())
    }

    /// Carries on what waited, once: each thread's agent started again, one after the other.
    pub(super) fn recover_queued(self: &Arc<Self>) {
        if self.recovery.begun.swap(true, Ordering::SeqCst) {
            return;
        }
        let core = self.clone();
        let recovering = async move {
            for one in core.recovery.threads() {
                // What waits where no agent of this runtime's can run yet goes on waiting, for one whose can.
                if let Err(error) = core.may_run.may_run(&one.thread_id).await {
                    tracing::info!(%error, thread = one.thread_id, "What waited isn't carried on here");
                    continue;
                }
                let session = Some(one.session_id.clone());
                // A stop from here calls it off, though it hasn't the thread yet; one before took what waited away.
                let (call, since) = core.calls.asked(&one.thread_id);
                let started = core.start_last(&one.thread_id, session, None, since).await;
                drop(call);
                if let Err(error) = started {
                    tracing::warn!(%error, thread = one.thread_id, "Could not resume queued input after restart");
                    // An agent another way started on the thread has what waited there.
                    if !error.is_stopped() && core.on(&one.thread_id).is_none() {
                        core.say_waits(one).await;
                    }
                }
            }
        };
        self.background
            .fork("Sessions.recoverQueued", &self.closing, recovering);
    }

    async fn say_waits(&self, one: Recoverable) {
        let at = At {
            project_id: one.project_id,
            thread_id: one.thread_id,
            session_id: None,
            delivery_id: None,
        };
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "title" => "The waiting message could not resume.",
            "description" => "Start the agent again to carry on. Your message is still queued.",
        };
        let kept = self.ledger.write(None, move |writing| {
            add_item(writing, &at, &content).map(drop)
        });
        let kept: Result<(), ActError> = kept.await;
        if let Err(error) = kept {
            tracing::debug!(%error, "Could not say that a waiting message didn't resume");
        }
    }
}
