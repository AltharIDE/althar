//! A step's agent out of usage in the middle of it (`outOfUsage`, packages/runtime/src/workflow/runs/capacity.ts;
//! docs/architecture/05): where the project moves on and an agent is free, the step goes to it, as when the person hands it
//! over; otherwise it waits, or asks ([`Inner::waits_or_asks`]).

use std::sync::Arc;

use althar_record::fields;
use althar_rt_place::agents::accounts::limits::words::{Taker, Then, out_words};
use althar_rt_place::agents::accounts::limits::{Choice, Out, Pick, Ranking, Takeover};
use althar_rt_place::workers::choice::WorkerChoice;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::ActError;
use althar_wire::generated::UsageLimit;

use super::capacity::{OnStep, Stops, on_worker, out_step, planned_of};
use super::carrying::{Carrying, Picked, StepAnswer};
use super::record::Planned;
use super::service::Inner;
use super::stuck_info::StepKind;

impl Inner {
    /// A step's agent is out of usage. One the person turned off is never waited for, nor asked about: its work moves on
    /// whatever the project's rule says.
    pub(super) async fn out_of_usage(
        self: &Arc<Self>,
        on: &OnStep,
        (agent_id, account_id): (&str, Option<&str>),
    ) -> Result<(), SessionError> {
        let limits = self.limits();
        let model = self.model_on_step(&on.run, on.step, agent_id).await?;
        let out = match account_id {
            Some(account) => limits.out_account(account).await?,
            None => limits.out(agent_id, Some(&on.run.project)).await?,
        };
        let stops = Stops {
            agent_id,
            account_id,
            out: out.as_ref(),
            low: None,
            model: None,
        };
        let off = limits.agent_off(agent_id).await?;
        if !off && self.usage_limit_of(&on.run).await? != UsageLimit::Move {
            return Ok(self.waits_or_asks(on, stops).await?);
        }
        let from = Choice {
            agent_id,
            model: model.as_deref(),
        };
        // What its worker couldn't start, where it runs on one: the next is tried there.
        let mut tried = Vec::new();
        loop {
            let worker = self.worker_choice(&on.run, on.step).await?;
            let next = self
                .next_on(on, from, (off, worker.as_ref(), &tried))
                .await?;
            if next.is_some() && !self.is_going(&on.run).await? {
                return Ok(());
            }
            let onto = next.as_ref().map(|next| Planned {
                agent_id: next.agent_id.clone(),
                model: next.model.clone(),
                effort: None,
            });
            let moving = (next, off, tried.is_empty());
            match self.moves_on(on, (from, stops), moving).await {
                Err(SessionError::Failed(failed)) if worker.is_some() && !failed.quit => {
                    let Some(onto) = onto else {
                        return Err(SessionError::Failed(failed));
                    };
                    if !self.is_going(&on.run).await? {
                        return Ok(());
                    }
                    tried.push(onto);
                }
                done => return done,
            }
        }
    }

    /// Hands a step on to who takes it over; or has it wait, or ask, where none does.
    async fn moves_on(
        self: &Arc<Self>,
        on: &OnStep,
        (from, stops): (Choice<'_>, Stops<'_>),
        (next, off, first): (Option<Takeover>, bool, bool),
    ) -> Result<(), SessionError> {
        let agent_id = from.agent_id;
        let (onto, model, said) = match next {
            Some(next) => {
                let said = self.moved_words(on, (from, stops), &next).await?;
                // The same agent's own next account is picked as it starts.
                let account_id = (next.agent_id != agent_id).then_some(next.account_id);
                let onto = Picked {
                    agent_id: next.agent_id,
                    account_id,
                    ..Picked::default()
                };
                (onto, next.model, Some((said, HandedOn::Limit)))
            }
            // Off, with nothing free to take it: never a hold for its reset nor a question about its usage. The step goes on
            // as a start on it would, which doesn't start, and says plainly that the agent is off and nothing else has room.
            None if off => {
                let onto = Picked {
                    agent_id: agent_id.to_owned(),
                    ..Picked::default()
                };
                (onto, from.model.map(str::to_owned), None)
            }
            None => return Ok(self.waits_or_asks(on, stops).await?),
        };
        // Held while the next agent takes over, so nothing it says before it is told the step counts for the step.
        if first {
            self.holds_for_handover(on, stops).await?;
        }
        let payload = fields! { "threadId" => &on.run.thread, "usageLimit" => &on.attempt.id };
        let carrying = Carrying {
            model: Some(model),
            said,
            itself: true,
            ..Carrying::of(StepAnswer::Retry(onto), self.sends_by(payload).await?, None)
        };
        let info = on.asks(Some(agent_id), "usage_limit", None);
        let carried = self.carries_on(&on.run, Some(&on.attempt.id), &info, carrying);
        let carried = Box::pin(carried).await;
        // Where it couldn't take over, its hold brings the step back at the reset: looked at from now on.
        if carried.is_err() {
            self.holds_changed.offer(());
        }
        carried
    }

    /// Who takes a step over: the same agent's next account first, on the same model, where the project turned that on, unless
    /// the agent is off; then the next free agent.
    async fn next_on(
        &self,
        on: &OnStep,
        from: Choice<'_>,
        (off, worker, tried): (bool, Option<&WorkerChoice>, &[Planned]),
    ) -> Result<Option<Takeover>, ActError> {
        let (limits, project) = (self.limits(), on.run.project.as_str());
        // A worker's agents run on accounts of its own.
        let rotates = !off
            && worker.is_none()
            && limits.rotates(project).await?
            && limits.out(from.agent_id, Some(project)).await?.is_none();
        if rotates {
            let picked = limits.pick(Pick {
                agent_id: from.agent_id,
                project_id: Some(project),
                thread_id: Some(&on.run.thread),
                account_id: None,
                prefer_account_id: None,
                model: from.model,
                reserve: None,
            });
            return Ok(Some(Takeover {
                agent_id: from.agent_id.to_owned(),
                model: from.model.map(str::to_owned),
                own_work: false,
                account_id: picked.await?.id,
                other_model: false,
            }));
        }
        let steps = on.run.steps()?;
        let other = self.other_step_of(&on.run, &steps, on.step).await?;
        let besides = [from.agent_id.to_owned()];
        let accepts = on_worker(worker, tried);
        let ranking = Ranking {
            besides: &besides,
            accepts: accepts.as_deref(),
            project_id: Some(project),
            planned: planned_of(&steps, on.step).map(Planned::choice),
            from: Some(from),
            other: other.as_ref().map(Planned::choice),
            reviewing: on.step == StepKind::Review && other.is_some(),
            ..Ranking::default()
        };
        limits.free(ranking).await
    }

    /// What the thread says as another takes a step over. Another model stands in until this one's reset; the same model, on
    /// another agent or account, just carries on as the lead, as a stand-in on the task's own model isn't one.
    async fn moved_words(
        &self,
        on: &OnStep,
        (from, stops): (Choice<'_>, Stops<'_>),
        next: &Takeover,
    ) -> Result<String, ActError> {
        let limits = self.limits();
        let was = limits.named(from.agent_id, from.model, stops.account_id);
        let was = was.await?;
        let to_account = (next.agent_id == from.agent_id).then_some(next.account_id.as_str());
        let to = limits.named(&next.agent_id, next.model.as_deref(), to_account);
        let to = to.await?;
        let taken = Choice {
            agent_id: &next.agent_id,
            model: next.model.as_deref(),
        };
        let taker = Taker {
            who: to.who(),
            own_work: next.own_work,
            stands_in: !limits.same_model(taken, from).await?,
            other_model: next.other_model && was.model.is_some(),
        };
        let resets_at = stops.out.and_then(|out: &Out| out.resets_at.as_deref());
        let (was, step) = (was.who().words(), out_step(on.step));
        Ok(self.at_this_time(|now| out_words(&was, resets_at, step, Then::Takes(taker), now)))
    }
}
