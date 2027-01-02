//! The runtime's launch (packages/runtime/src/store/instance/{instance,reconcile}.ts; docs/architecture/02): starting
//! records it and settles what an earlier launch left unfinished before anything new starts, and closing cleanly records
//! that it ended. A launch with no end recorded crashed, failed or was killed.
//!
//! A worktree a crash interrupted is settled by the layer that has git (`althar_rt_place::worktrees::cut_short`), and what was
//! being sent by the workflow's (`althar_rt_workflow::drafts`), before anyone is answered.

use std::time::Duration;

use althar_domain::{AggregateType, AttentionState, kinds};
use althar_kit::machine::groups::{ASKS, StopReport, StopSignal, Tree};
use althar_kit::machine::reader::is_gone;
use althar_record::json::Json;
use althar_record::rusqlite::types::Value;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::{Fact, Ledger, WriteError, Writing, fields, set, sql};

use crate::instance::Instance;
use crate::reads::{Lane, ReadError, Reads, first, rows};

/// How long a process an earlier launch left is given to stop.
const GRACE: Duration = Duration::from_secs(2);

/// Why a launch couldn't be recorded.
#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    /// The store refused it.
    #[error(transparent)]
    Write(#[from] WriteError),
    /// What an earlier launch left couldn't be read.
    #[error(transparent)]
    Read(#[from] ReadError),
}

/// This launch of the runtime, over the workspace it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The workspace, and who acts in it.
    pub instance: Instance,
    /// This launch: `rt_…`.
    pub id: String,
    /// The launch before this one didn't close cleanly: Althar crashed, failed on something it couldn't carry on past, or was
    /// killed, rather than quit, updated or restarted.
    pub after_crash: bool,
}

/// A process an earlier launch started, as its record has it.
struct Stale {
    id: String,
    pid: Option<u32>,
    started: Option<String>,
}

impl Launch {
    /// Records the launch, then settles what an earlier one left. A first launch makes the workspace, on this computer as
    /// it is called (`device_name`).
    pub async fn begin(
        ledger: &Ledger,
        app_version: &str,
        device_name: &str,
    ) -> Result<Self, LaunchError> {
        let (version, device) = (app_version.to_owned(), device_name.to_owned());
        let launch = ledger
            .write(None, move |writing| recorded(writing, &version, &device))
            .await?;
        launch.reconcile(ledger).await?;
        Ok(launch)
    }

    /// Records that it ended, as it closes cleanly.
    pub async fn ended(&self, ledger: &Ledger) -> Result<(), WriteError> {
        let id = self.id.clone();
        ledger
            .write(None, move |writing| {
                let at = writing.timestamp()?;
                writing
                    .run(
                        sql!("UPDATE runtime_instances SET ended_at = ?1 WHERE id = ?2"),
                        (at, id),
                    )
                    .map(|_| ())
            })
            .await
    }

    async fn reconcile(&self, ledger: &Ledger) -> Result<(), LaunchError> {
        let (device, id) = (self.instance.device_id.clone(), self.id.clone());
        let stale = Reads::new(ledger.store().clone())
            .run(Lane::Interactive, move |connection| {
                rows(
                    connection,
                    "SELECT id, pid, os_started_at FROM processes
                     WHERE state IN ('launching', 'running') AND device_id = ?1 AND runtime_instance_id <> ?2",
                    (device, id),
                    |row| {
                        Ok(Stale {
                            id: row.get(0)?,
                            pid: row.get(1)?,
                            started: row.get(2)?,
                        })
                    },
                )
            })
            .await?;
        for process in stale {
            self.settle_process(ledger, process).await?;
        }
        let (system, id) = (self.instance.system_id.clone(), self.id.clone());
        ledger
            .write(None, move |writing| settle_work(writing, &system, &id))
            .await?;
        Ok(())
    }

    /// Stops a process only where it is provably the one that was started: its pid is alive and the system gives the start
    /// recorded when it was launched, or, on Unix, its leader has gone but its group lives on, since a pid isn't reused while
    /// a group with that id exists. A pid alone may have been reused; one whose start can't be read isn't assumed ours.
    async fn settle_process(&self, ledger: &Ledger, stale: Stale) -> Result<(), WriteError> {
        let mut stop: Option<StopReport> = None;
        if let Some(pid) = stale.pid {
            let tree = Tree::recorded(pid);
            let ours = match tree.started_at() {
                None => ASKS && is_gone(pid),
                started => started == stale.started,
            };
            if ours {
                stop = Some(tree.stop(GRACE).await);
            }
        }
        if stop.as_ref().is_some_and(|stop| stop.survivors) {
            tracing::warn!(
                id = stale.id,
                pid = stale.pid,
                "A process group from an earlier launch would not stop"
            );
            return Ok(());
        }
        let signal = (stop.map(|stop| stop.signal)).filter(|signal| *signal != StopSignal::None);
        ledger
            .write(None, move |writing| {
                let ended = set!("processes";
                    "state" => if signal.is_some() { "killed" } else { "unknown" }.to_owned(),
                    "signal" => signal.map(|signal| signal.as_str().to_owned()),
                    "ended_at" => writing.timestamp()?,
                );
                writing.change(&stale.id, &ended).map(|_| ())
            })
            .await
    }
}

fn recorded(
    writing: &Writing<'_>,
    app_version: &str,
    device_name: &str,
) -> Result<Launch, LaunchError> {
    let instance = Instance::found_or_made(writing, device_name)?;
    // Read before it is reconciled: a launch that closed cleanly says when it ended.
    let before: Option<Option<String>> = writing.read::<_, LaunchError>(|connection| {
        Ok(first(
            connection,
            "SELECT ended_at FROM runtime_instances ORDER BY started_at DESC, rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )?)
    })?;
    let id = writing.id::<kinds::RuntimeInstance>()?;
    writing.insert(&set!("runtime_instances";
        "id" => id.clone(),
        "device_id" => instance.device_id.clone(),
        "pid" => i64::from(std::process::id()),
        "app_version" => app_version.to_owned(),
        "started_at" => writing.timestamp()?,
    ))?;
    Ok(Launch {
        instance,
        id,
        after_crash: before == Some(None),
    })
}

/// Sessions, turns and requests an earlier launch left: nothing is resumed or repeated. A session is marked lost, a turn
/// whose end was never seen uncertain, and a request no one answered cancelled.
fn settle_work(writing: &Writing<'_>, system: &str, launch: &str) -> Result<(), LaunchError> {
    let standing = |sql: &str| -> Result<Vec<(String, String, String)>, LaunchError> {
        writing.read(|connection| {
            Ok(rows(connection, sql, [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?)
        })
    };
    let restarted = || fields! { "reason" => "runtime_restarted" };
    let nothing = || Json::Fields(Vec::new());
    let said = |of, project: &str, id: &str, revision, kind, payload| {
        writing.record(&Fact {
            project_id: Some(project),
            aggregate_type: of,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: system,
            command_id: None,
        })
    };

    for (id, project, state) in standing(
        "SELECT id, project_id, state FROM provider_sessions
         WHERE state IN ('starting', 'active', 'waiting_approval', 'cancelling')",
    )? {
        // Every edge of its lifecycle out of a live state: one still starting failed, one cancelling is uncertain, the rest are
        // lost. The thread doesn't say so: a lead starts again when the person next writes to it.
        let (state, kind) = match state.as_str() {
            "cancelling" => ("uncertain", "provider_session.uncertain"),
            "active" | "waiting_approval" => ("lost", "provider_session.lost"),
            _ => ("failed", "provider_session.failed"),
        };
        let ended = set!("provider_sessions"; "state" => state.to_owned(), "ended_at" => writing.timestamp()?);
        let revision = writing.change(&id, &ended)?;
        said(
            AggregateType::ProviderSession,
            &project,
            &id,
            revision,
            kind,
            restarted(),
        )?;
    }

    for (id, project, state) in standing(
        "SELECT id, project_id, state FROM turn_deliveries WHERE state IN ('pending', 'delivered')",
    )? {
        // A turn sent to the agent may have acted; one never sent did nothing.
        let (state, kind) = match state.as_str() {
            "delivered" => (
                "interruption_uncertain",
                "turn_delivery.interruption_uncertain",
            ),
            _ => ("failed", "turn_delivery.failed"),
        };
        let ended = set!("turn_deliveries";
            "state" => state.to_owned(),
            "error_class" => "runtime_restarted".to_owned(),
            "ended_at" => writing.timestamp()?,
        );
        let revision = writing.change(&id, &ended)?;
        said(
            AggregateType::TurnDelivery,
            &project,
            &id,
            revision,
            kind,
            nothing(),
        )?;
    }

    for (id, project, _) in
        standing("SELECT id, project_id, state FROM permission_requests WHERE state = 'open'")?
    {
        let cancelled = set!("permission_requests"; "state" => "cancelled".to_owned());
        let revision = writing.change(&id, &cancelled)?;
        said(
            AggregateType::PermissionRequest,
            &project,
            &id,
            revision,
            "permission_request.cancelled",
            restarted(),
        )?;
    }

    for (id, project, _) in standing(
        "SELECT id, project_id, state FROM attention_requests WHERE state = 'open' AND kind = 'permission'",
    )? {
        let withdrawn = Move {
            to: AttentionState::Withdrawn,
            set: set!("attention_requests";),
            by: "reconcile.reconcile",
        };
        let revision = move_attention(writing, &id, withdrawn)?;
        said(
            AggregateType::AttentionRequest,
            &project,
            &id,
            revision,
            "attention_request.withdrawn",
            nothing(),
        )?;
    }

    let at = Value::Text(writing.timestamp()?);
    writing.run(
        sql!("UPDATE runtime_instances SET ended_at = ?1 WHERE ended_at IS NULL AND id <> ?2"),
        [at, Value::Text(launch.to_owned())],
    )?;
    Ok(())
}
