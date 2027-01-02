//! The lead on a review's findings (`settle` and `settleOn`, packages/runtime/src/workflow/runs/runs.ts, `steerSettle` and
//! `roomierAccount`, capacity.ts): in its own session, once it has a place among the agents at work on this computer: the
//! reviewer's, unless what the reviewer left running still runs. Without one it waits for one, and is then told what is still
//! open.

use althar_record::fields;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::Pick;
use althar_rt_place::agents::accounts::limits::words::{Taker, low_words};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::super::admission::Attempt;
use super::super::capacity::{Instead, out_step};
use super::super::leading::{Onto, session_on};
use super::super::record::{Planned, Run};
use super::super::service::Inner;
use super::super::stuck_info::{On, StepKind, StuckInfo};
use super::findings::{Found, settling};
use crate::busy::{Entering, Follows};

/// Whether a session is where a usage limit moved its thread's work: its line says so, or, where none is of a session yet, no
/// other choice was said in this one.
fn moved_there(connection: &Connection, thread: &str, session: &str) -> Result<bool, ReadError> {
    let moved = "SELECT 1 FROM thread_items WHERE thread_id = ?1 AND kind = 'notice'
        AND json_extract(content, '$.about') = 'limit'
        AND (provider_session_id = ?2 OR (provider_session_id IS NULL AND NOT EXISTS (
          SELECT 1 FROM thread_items chosen WHERE chosen.provider_session_id = ?2
            AND chosen.kind = 'notice' AND coalesce(json_extract(chosen.content, '$.about'), '') <> 'limit'
        ))) LIMIT 1";
    let moved = first(connection, moved, [thread, session], |_| Ok(()));
    Ok(moved?.is_some())
}

/// How the lead settling a review goes on.
enum Steered {
    /// Where it is.
    Stays,
    Onto(Onto),
    /// To what stands in for it, out of usage.
    Instead(Instead),
    /// Held, or asked about, before it starts.
    Held,
}

impl Inner {
    /// The lead settles what the review found, once it has a place.
    pub(in crate::runs) async fn settle(
        &self,
        run: &Run,
        round: i64,
        found: &[Found],
    ) -> Result<(), ActError> {
        let before = self.changes.digest_all(&run.task).await?;
        let config = run.steps()?.implement_config.unwrap_or_else(|| fields! {});
        let asked = Entering {
            follows: Some(Follows::Review),
            order: Order::Underway,
            ..Entering::first(&run.task)
        };
        let (its, admits) = (run.clone(), self.own());
        let admitted = self.write(move |writing| {
            let room = admits.enter(writing, &asked)?;
            let (admitting, input) = (admits.admitting(), fields! { "before" => before });
            let at = (StepKind::Settle.as_str(), round);
            let Some(attempt) = admitting.admit(writing, &its, at, &config, &input)? else {
                return Ok(None);
            };
            if room.is_none() {
                let place = fields! { "how" => "next" };
                admitting.wait_for_place(writing, &its, &attempt.id, place, None)?;
            }
            Ok(Some((attempt, room)))
        });
        let Some((attempt, room)) = admitted.await? else {
            return Ok(());
        };
        let Some(_place) = room else {
            self.touch(&run.task).await;
            return Ok(());
        };
        self.settle_on(run, (round, &attempt), found).await
    }

    /// The lead told what to settle, on the settle step admitted for it; one that can't start needs the person.
    pub(in crate::runs) async fn settle_on(
        &self,
        run: &Run,
        (round, attempt): (i64, &Attempt),
        found: &[Found],
    ) -> Result<(), ActError> {
        if let Err(error) = self.settles(run, round, attempt, found).await {
            // Only Althar closing called it off: its step stays as it stands, for the next launch to carry on.
            if error.is_quit() {
                return Ok(());
            }
            let implement = run.steps()?.implement;
            if let Some(lead) = &implement {
                let step = (StepKind::Settle, attempt, round);
                if self.waits_unstarted(run, step, lead, &error).await? {
                    return Ok(());
                }
            }
            let on = On {
                step: StepKind::Settle,
                round,
                agent_id: implement.as_ref().map(|lead| lead.agent_id.as_str()),
            };
            let detail = self.summarized(error);
            let asks = StuckInfo::new(on, "failed_to_start", detail.as_deref());
            let asks = asks.with("open", found.len() as i64);
            self.stuck(run, Some(&attempt.id), asks).await?;
        }
        self.touched(run).await
    }

    async fn settles(
        &self,
        run: &Run,
        round: i64,
        attempt: &Attempt,
        found: &[Found],
    ) -> Result<(), SessionError> {
        // Nearly out, the lead goes on elsewhere, or the fixes wait or ask, as the project says.
        let mut tried = Vec::new();
        let payload = fields! { "threadId" => &run.thread, "round" => round, "settle" => true };
        let session = loop {
            let (onto, instead) = match self.steers_settle(run, (round, attempt), &tried).await? {
                Steered::Held => return Ok(()),
                Steered::Stays => (None, None),
                Steered::Onto(onto) => (Some(onto), None),
                Steered::Instead(instead) => {
                    let onto = instead.clone().onto();
                    (Some(onto), Some(instead))
                }
            };
            let starting: BoxFuture<'_, Result<String, SessionError>> = Box::pin(async {
                let session = self.lead_on(run, onto).await?;
                let envelope = self.sends_by(payload.clone()).await?;
                let mut message = Message::of(envelope, &run.thread, &settling(found));
                message.quiet = true;
                self.sessions.send(message).await?;
                Ok(session)
            });
            let started = self.sessions.starting_told(&run.thread, starting).await;
            match (started, instead) {
                (Ok(session), _) => break session,
                // On a worker, the next of what it has is tried.
                (Err(SessionError::Failed(failed)), Some(instead))
                    if !failed.quit
                        && self.worker_choice(run, StepKind::Settle).await?.is_some()
                        && self.is_going(run).await? =>
                {
                    tried.push(Planned {
                        agent_id: instead.agent_id,
                        model: instead.model,
                        effort: None,
                    });
                }
                (Err(error), _) => return Err(error),
            }
        };
        let on = (session.as_str(), run.thread.as_str());
        self.begins(run, &attempt.id, on, false).await?;
        Ok(())
    }

    /// How the lead settling a review goes on where it is nearly out, as any new step (docs/architecture/05): a usage takeover
    /// ends at the step's boundary when the planned lead has room again. Otherwise the lead at work on the thread, on its model,
    /// else the plan's. Its account nearly out, where the project rotates and another of the agent's has room, it goes on there;
    /// the agent nearly out on every account, the project's rule goes: moved to an agent with room, or held or asked about before
    /// it starts. What runs on is never stopped: the lead between its steps is.
    async fn steers_settle(
        &self,
        run: &Run,
        (round, attempt): (i64, &Attempt),
        tried: &[Planned],
    ) -> Result<Steered, ActError> {
        let implement = run.steps()?.implement;
        let worker = self.worker_choice(run, StepKind::Settle).await?;
        let live = self.sessions.on(&run.thread);
        let live = live.filter(|live| !live.summary().stopping);
        let lead = match &live {
            None => implement,
            Some(live) => {
                let (agent, session) = (live.agent.id.as_str(), live.session_id.as_str());
                let takes_back = |plans: &Planned| {
                    let there = worker.as_ref();
                    tried.is_empty()
                        && plans.agent_id != agent
                        && there.is_none_or(|worker| worker.accepts(plans.choice()))
                };
                if let Some(plans) = implement.filter(takes_back)
                    && self.is_back(run, session, &plans).await?
                {
                    return Ok(Steered::Onto(Onto {
                        agent_id: plans.agent_id,
                        model: plans.model,
                        effort: plans.effort,
                        ..Onto::default()
                    }));
                }
                let id = session.to_owned();
                let on = self.read(move |connection| session_on(connection, &id));
                let on = on.await?;
                let lead = Planned {
                    agent_id: agent.to_owned(),
                    model: on.as_ref().and_then(|on| on.model.clone()),
                    effort: on.and_then(|on| on.effort),
                };
                let now = (agent, live.account.id.as_str(), lead.model.as_deref());
                let roomier = self.roomier_account(run, StepKind::Settle, now, &run.thread);
                if let Some((account_id, said)) = roomier.await? {
                    return Ok(Steered::Onto(Onto {
                        agent_id: lead.agent_id,
                        model: lead.model,
                        effort: lead.effort,
                        account_id: Some(account_id),
                        said: Some((said, HandedOn::Limit)),
                    }));
                }
                Some(lead)
            }
        };
        let Some(lead) = lead else {
            return Ok(Steered::Stays);
        };
        let instead = self.instead_of(run, &lead, StepKind::Settle, (true, tried));
        if let Some(instead) = instead.await? {
            return Ok(Steered::Instead(instead));
        }
        let step = (StepKind::Settle, attempt, round);
        Ok(
            match self.held_low(run, step, &lead, !tried.is_empty()).await? {
                true => Steered::Held,
                false => Steered::Stays,
            },
        )
    }

    /// Whether the plan's lead has usage again, where a limit is why another leads.
    async fn is_back(&self, run: &Run, session: &str, plans: &Planned) -> Result<bool, ActError> {
        let (thread, session) = (run.thread.clone(), session.to_owned());
        let moved = self.read(move |connection| moved_there(connection, &thread, &session));
        if !moved.await? {
            return Ok(false);
        }
        let (limits, project) = (self.limits(), Some(run.project.as_str()));
        if limits.out(&plans.agent_id, project).await?.is_some() {
            return Ok(false);
        }
        let low = limits.nearly_out(&plans.agent_id, project, plans.model.as_deref());
        Ok(low.await?.is_none())
    }

    /// A session kept for a new step whose account is nearly out for the model, where the project rotates: another of the agent's
    /// accounts with room for it, and what the thread says of the move. None where the others are nearly out too, so the
    /// project's rule goes as for the agent nearly out, and none where the account is out: its handover goes as any (ADR-012).
    pub(super) async fn roomier_account(
        &self,
        run: &Run,
        step: StepKind,
        (agent_id, account_id, model): (&str, &str, Option<&str>),
        thread_id: &str,
    ) -> Result<Option<(String, String)>, ActError> {
        // A worker's agents run on accounts of its own.
        if self.worker_choice(run, step).await?.is_some() {
            return Ok(None);
        }
        let limits = self.limits();
        let room = limits.room(account_id, model).await?;
        let Some(room) = room.filter(|room| room.low()) else {
            return Ok(None);
        };
        if limits.out_account(account_id).await?.is_some() || !limits.rotates(&run.project).await? {
            return Ok(None);
        }
        let next = limits.pick(Pick {
            agent_id,
            project_id: Some(&run.project),
            thread_id: Some(thread_id),
            model,
            ..Pick::default()
        });
        let next = next.await?;
        let theirs = limits.room(&next.id, model).await?;
        if next.id == account_id || theirs.is_some_and(|room| room.low()) {
            return Ok(None);
        }
        let from = limits.named(agent_id, None, Some(account_id)).await?;
        let to = limits.named(agent_id, None, Some(&next.id)).await?;
        let taker = Taker {
            who: to.who(),
            own_work: false,
            stands_in: false,
            other_model: false,
        };
        let from = from.who().words();
        let said =
            self.at_this_time(|now| low_words(&from, &room, out_step(step), Some(taker), now));
        Ok(Some((next.id, said)))
    }
}
