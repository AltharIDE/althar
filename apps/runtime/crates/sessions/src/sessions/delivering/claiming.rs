//! A turn made its input's own: recorded, with what its agent is told, in one transaction that reads again what waits, so
//! a message taken back or sent while it was made ready is never lost, nor sent twice.

use std::sync::Arc;

use althar_domain::{AggregateType, kinds};
use althar_kit::background::Latch;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::super::running::{Running, TurnNow};
use super::super::{Core, locked};
use super::choosing::Input;
use super::telling::Ready;
use crate::briefs::news::{Told, coordinator_news};
use crate::goals::runnable_goal;
use crate::state::thread::ThreadContext;

/// A turn whose input is its own.
#[derive(Clone, Debug)]
pub(super) struct Claimed {
    pub turn_id: String,
    /// The model its session is on.
    pub model: Option<String>,
    /// What its agent is told.
    pub prompt: String,
    /// Open once its agent has it, or never will.
    pub sent: Arc<Latch>,
}

/// What still waits on a thread, by id, but for what is left aside.
fn still_waits(connection: &Connection, running: &Running) -> Result<Vec<String>, ReadError> {
    let waiting: Vec<String> = rows(
        connection,
        "SELECT id FROM user_inputs WHERE thread_id = ?1 AND state IN ('queued', 'noted') ORDER BY sequence",
        [running.thread_id()],
        |row| row.get(0),
    )?;
    let now = running.now();
    Ok((waiting.into_iter())
        .filter(|id| !now.is_blocked(id))
        .collect())
}

impl Core {
    /// Claims what was chosen for a turn. None where it no longer stands as it was chosen: it is chosen again. With no room
    /// for it, it waits here until there is: nothing of it is lost, and it goes by itself.
    pub(super) async fn claim(
        self: &Arc<Self>,
        running: &Arc<Running>,
        ready: &Arc<Ready>,
    ) -> Result<Option<Claimed>, ActError> {
        let claimed = self.reserve.kept(|| async move {
            let (core, of, ready) = (self.clone(), running.clone(), ready.clone());
            let claimed = self
                .ledger
                .write(None, move |writing| core.claims(writing, &of, &ready));
            let claimed = claimed.await;
            match &claimed {
                Err(_) => running.now().turn = None,
                Ok(Some(_)) => running.now().stop_next = None,
                Ok(None) => {}
            }
            claimed
        });
        claimed.await
    }

    fn claims(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        ready: &Ready,
    ) -> Result<Option<Claimed>, ActError> {
        let chosen = &ready.chosen;
        let (project_id, thread_id) = (running.project_id(), running.thread_id());
        let as_chosen = writing.read(|connection| {
            // Not once an undo takes the thread back. The whole burst again, with one whose attachments are still being
            // prepared.
            if locked(&self.undoing).contains_key(thread_id)
                || self.batches.pending(thread_id)
                || (chosen.idle && !self.idle_can_start(connection, running)?)
                || still_waits(connection, running)? != chosen.waited
            {
                return Ok(false);
            }
            let Some(goal) = &chosen.goal else {
                return Ok(true);
            };
            let now = runnable_goal(connection, thread_id)?;
            Ok::<_, ActError>(now.map(|now| now.revision) == Some(goal.revision))
        })?;
        if !as_chosen {
            return Ok(None);
        }
        let news =
            writing.read(|connection| Ok::<_, ActError>(self.news(connection, running, ready)))?;
        let on: Option<(Option<String>, Option<String>)> = writing.read(|connection| {
            let on = "SELECT model, effort FROM provider_sessions WHERE id = ?1";
            first(connection, on, [&running.session_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(ActError::from)
        })?;
        let (model, effort) = on.unwrap_or_default();
        let turn_id = writing.id::<kinds::TurnDelivery>()?;
        let prompt = ready.prompt(running, &turn_id, news);
        let origin = if ready.has_persons_word() {
            "person"
        } else if chosen.inputs.iter().any(|input| input.news) {
            "news"
        } else {
            "system"
        };
        writing.insert(&set!("turn_deliveries";
            "id" => turn_id.clone(),
            "project_id" => project_id.to_owned(),
            "thread_id" => thread_id.to_owned(),
            "provider_session_id" => running.session_id.clone(),
            "controller_generation" => 1,
            "model" => model.clone(),
            "effort" => effort,
            // What the agent is told, kept so it can always be read back (docs/architecture/03).
            "prompt" => prompt.clone(),
            "goal_revision" => chosen.goal.as_ref().map(|goal| goal.revision),
            "goal_round" => i64::from(chosen.goal_round),
            "state" => "pending".to_owned(),
            "origin" => origin.to_owned(),
            "requested_at" => writing.timestamp()?,
        ))?;
        for (position, input) in (1_i64..).zip(&chosen.inputs) {
            writing.insert(&set!("turn_delivery_inputs";
                "project_id" => project_id.to_owned(),
                "delivery_id" => turn_id.clone(),
                "user_input_id" => input.id.clone(),
                "position" => position,
            ))?;
        }
        let inputs: Vec<String> = chosen
            .inputs
            .iter()
            .map(|input: &Input| input.id.clone())
            .collect();
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::TurnDelivery,
            aggregate_id: &turn_id,
            revision: 1,
            kind: "turn_delivery.requested",
            payload: fields! { "inputs" => inputs, "briefed" => ready.is_briefed() },
            actor_id: &self.instance.system_id,
            command_id: None,
        })?;
        // It is the thread's turn in the same step, though its prompt goes out later: a stop from here finds it.
        let sent = Arc::new(Latch::default());
        let mut now = running.now();
        let stop = now.stop_next.filter(|stop| chosen.is_called_off(*stop));
        now.turn = Some(TurnNow {
            id: turn_id.clone(),
            prompt_sent: sent.clone(),
            stop_asked: stop.is_some(),
            // Althar's own look at an idle context is nothing the person said, which nothing of theirs waits for.
            stopped_by: stop.and_then(|stop| stop.by).filter(|_| !chosen.idle),
            stopped_after: stop.map(|stop| stop.after),
            out: false,
            recording: None,
            started_at: self.now(),
            inputs: chosen.inputs.iter().map(Input::given).collect(),
            steerable: false,
            split: false,
            by_person: matches!(running.thread, ThreadContext::Task(_)) && ready.is_shown(),
            goal_round: chosen.goal_round,
        });
        drop(now);
        Ok(Some(Claimed {
            turn_id,
            model,
            prompt,
            sent,
        }))
    }

    /// What became of the coordinator's plans since it last spoke, which only the cards show the person: read with the
    /// turn's record, so none falls between two turns.
    fn news(&self, connection: &Connection, running: &Running, ready: &Ready) -> Option<String> {
        let told = Told {
            instance: &self.instance,
            models: ready.named()?,
            tracker: &*self.tracker,
        };
        let (thread_id, project_id) = (running.thread_id(), running.project_id());
        let news = coordinator_news(connection, thread_id, project_id, told);
        news.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read what changed for the coordinator");
            None
        })
    }
}
