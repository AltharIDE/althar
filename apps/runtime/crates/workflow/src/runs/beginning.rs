//! What is kept as a turn of a task's lead begins (`onPersonsTurn`, packages/runtime/src/workflow/runs/runs.ts, and
//! `onLeadTurn`, its workflow/changes/changes.ts), before its agent reads anything: what the person committed by hand is
//! held for Ship, and where each worktree stands, so what the turn commits can wait for Ship, after a restart too. A step
//! under way takes the person's words into itself: nothing is kept of where it stands.

use std::sync::{Arc, OnceLock};

use althar_record::set;
use althar_rt_sessions::sessions::ports::PersonsTurn;
use althar_rt_store::ActError;

use super::service::{Inner, Runs};
use super::watching::Called;
use crate::failed::Failed;

/// The runs, once there are any: the sessions are made before them. Cloning it shares it.
#[derive(Clone, Default)]
pub struct TurnsBegin(Arc<OnceLock<Called>>);

impl TurnsBegin {
    /// The runtime has its runs.
    pub fn is(&self, runs: &Runs) {
        // The runtime makes them once; others would change nothing.
        let _ = self.0.set(runs.called());
    }

    fn runs(&self) -> Option<Runs> {
        self.0.get()?.runs()
    }

    /// A lead's turn is about to go out: what the person committed by hand since its last is held before it reads anything.
    pub async fn lead_turn(&self, task_id: &str) {
        if let Some(runs) = self.runs() {
            runs.0.changes.hold_hands(task_id).await;
        }
    }

    /// What the person said is in a turn of a task's lead.
    pub async fn persons_turn(&self, turn: PersonsTurn) {
        let Some(runs) = self.runs() else {
            return;
        };
        if let Err(error) = runs.0.persons_turn(turn).await {
            tracing::warn!(%error, "Could not keep where the person’s turn began");
        }
    }
}

impl Inner {
    async fn persons_turn(&self, turn: PersonsTurn) -> Result<(), Failed> {
        if let Some(run) = self.current(&turn.task_id).await? {
            self.release_external(&turn.thread_id, "person").await?;
            // Ship's review reads a copy: a separate person turn still owns anything it commits, even after Ship ends.
            if !run.steps()?.ships {
                return Ok(());
            }
        }
        let heads = self.changes.heads_now(&turn.task_id).await?;
        let keep = set!("turn_deliveries"; "heads" => heads.text());
        let kept =
            self.write(move |writing| Ok::<_, ActError>(writing.change(&turn.turn_id, &keep)?));
        kept.await?;
        Ok(())
    }
}
