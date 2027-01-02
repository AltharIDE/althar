//! A step whose agent has no usage for it, or nearly none (`makeRunCapacity`, packages/runtime/src/workflow/runs/capacity.ts;
//! docs/architecture/05): as the project's rule says, another agent takes it, or it is held until the reset, or the person is
//! asked. A lead's step on a worker goes only to what its worker has ([`on_worker`]).

use althar_domain::{AggregateType, NodeAttemptState, ThreadItemKind};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Writing, fields, set};
use althar_rt_place::agents::accounts::limits::words::{
    OutStep, Taker, Then, Waits, low_words, out_words,
};
use althar_rt_place::agents::accounts::limits::{Choice, Out, Ranking, Room, Routed, Routing};
use althar_rt_place::agents::models::moves::{Moved, Step, lighter};
use althar_rt_place::workers::choice::WorkerChoice;
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use althar_wire::generated::UsageLimit;

use super::admission::Attempt;
use super::leading::{DEFAULT_LEAD, Onto};
use super::record::{Planned, Run, Steps};
use super::service::Inner;
use super::stuck::session_on_step;
use super::stuck_info::{On, StepKind, StuckInfo};

/// How long a step waits for an account whose reset nobody knows, in milliseconds.
pub(super) const UNKNOWN_RESET: i64 = 60 * 60 * 1000;

/// What a step on a worker may go to: what its worker can start, but for what didn't start there already. Any, where it runs on
/// this computer.
pub(super) fn on_worker<'a>(worker: Option<&'a WorkerChoice>, tried: &'a [Planned]) -> Accepts<'a> {
    let worker = worker?;
    Some(Box::new(move |choice| {
        let was_tried = tried.iter().any(|one| one.choice() == choice);
        !was_tried && worker.accepts(choice)
    }))
}

/// Which agents and models a step may go to.
pub(super) type Accepts<'a> = Option<Box<dyn Fn(Choice<'_>) -> bool + Send + Sync + 'a>>;

/// A step at work, or about to be, as what a limit or a failure does to it reads it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct OnStep {
    pub run: Run,
    pub step: StepKind,
    pub attempt: Attempt,
    pub output: Option<String>,
    pub input: String,
    pub round: i64,
}

impl OnStep {
    /// What it keeps, read; none where it keeps nothing.
    pub fn kept(&self) -> Option<Json> {
        self.output
            .as_deref()
            .and_then(|kept| Json::parse(kept).ok())
    }

    /// A call about it, of an agent on it.
    pub fn asks(&self, agent_id: Option<&str>, why: &str, detail: Option<&str>) -> StuckInfo {
        let on = On {
            step: self.step,
            round: self.round,
            agent_id,
        };
        StuckInfo::new(on, why, detail)
    }
}

/// Another agent for a step its planned one has no usage for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Instead {
    pub agent_id: String,
    pub model: Option<String>,
    pub account_id: String,
    /// What the thread says of it.
    pub said: String,
}

impl Instead {
    /// As the step starts on it.
    pub fn onto(self) -> Onto {
        Onto {
            agent_id: self.agent_id,
            model: self.model,
            effort: None,
            account_id: Some(self.account_id),
            said: Some((self.said, HandedOn::Limit)),
        }
    }
}

/// What Althar deals with where it says so in a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum About {
    Limit,
    Stall,
}

/// What a usage limit or a stall did, in a task's thread. A `handover` says the work went to another model, which the window
/// always shows: never a silent switch. A limit's other lines are the task's state's to show, not the chat's.
pub(super) fn out_said(title: String, about: About, handover: bool) -> Content {
    content! { Notice;
        "source" => "runtime",
        "severity" => "warning",
        "title" => title,
        "about" => match about {
            About::Limit => "limit",
            About::Stall => "stall",
        },
        "handover" if handover.then_some(true),
    }
}

/// How a step is said where a limit stops it; none for publishing, which no agent does.
pub(super) fn out_step(step: StepKind) -> Option<OutStep> {
    match step {
        StepKind::Implement => Some(OutStep::Implement),
        StepKind::Settle => Some(OutStep::Settle),
        StepKind::Review => Some(OutStep::Review),
        StepKind::Publish => None,
    }
}

/// A step's own agent: the reviewer's for a review, the lead's for the rest.
pub(super) fn planned_of(steps: &Steps, step: StepKind) -> Option<&Planned> {
    match step {
        StepKind::Review => steps.review.as_ref(),
        _ => steps.implement.as_ref(),
    }
}

/// What a thread's last session was on.
pub(super) fn last_on(connection: &Connection, thread: &str) -> Result<Option<Planned>, ReadError> {
    first(
        connection,
        "SELECT agent_id, model, effort FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1",
        [thread],
        |row| {
            Ok(Planned {
                agent_id: row.get(0)?,
                model: row.get(1)?,
                effort: row.get(2)?,
            })
        },
    )
}

/// Why a step is held for a limit, and what waits with it.
struct LimitHold<'a> {
    agent_id: &'a str,
    account_id: Option<&'a str>,
    out: Option<&'a Out>,
    why: Option<&'static str>,
    choices: Option<Json>,
    /// It was held before it started, its agent nearly out.
    low: Option<&'a Room>,
    /// What the thread says of it, in the hold's own transaction, so nothing reads the step held without it.
    said: Option<String>,
    /// The model it waits for; the step's own as it last ran, where none is given.
    model: Option<&'a str>,
}

/// A step a limit stops, as it waits or asks.
#[derive(Clone, Copy)]
pub(super) struct Stops<'a> {
    pub agent_id: &'a str,
    pub account_id: Option<&'a str>,
    pub out: Option<&'a Out>,
    /// What is left, for a new step not started.
    pub low: Option<&'a Room>,
    pub model: Option<&'a str>,
}

impl Inner {
    /// What the worker a step's agent runs on can start; none where it runs on this computer, as every review's may.
    pub async fn worker_choice(
        &self,
        run: &Run,
        step: StepKind,
    ) -> Result<Option<WorkerChoice>, ActError> {
        match (&self.workers, step) {
            (Some(choices), StepKind::Implement | StepKind::Settle) => {
                Ok(choices.of(&run.project, &run.task).await?)
            }
            _ => Ok(None),
        }
    }

    /// Who led a run's task last, and on what; else its plan's lead.
    pub async fn last_lead(&self, run: &Run) -> Result<Planned, ActError> {
        let thread = run.thread.clone();
        let last = self.read(move |connection| last_on(connection, &thread));
        if let Some(last) = last.await? {
            return Ok(last);
        }
        Ok(run.steps()?.implement.unwrap_or_else(|| Planned {
            agent_id: DEFAULT_LEAD.to_owned(),
            model: None,
            effort: None,
        }))
    }

    /// Says something in a task's thread.
    pub async fn say(&self, run: &Run, said: Content) -> Result<(), ActError> {
        let at = At::of(&run.project, &run.thread);
        self.write(move |writing| add_item(writing, &at, &said).map(drop))
            .await
    }

    /// Auto's lighter model: where the plan is nearly out, the lead's next step moves to a lighter model of the same agent,
    /// and the thread says why. The person's keep for this task holds.
    pub async fn lighter_model(
        &self,
        run: &Run,
        agent_id: &str,
        model: Option<&str>,
    ) -> Option<Moved> {
        let model = Some(model?);
        let worker = self.worker_choice(run, StepKind::Implement).await.ok()?;
        let accepts = on_worker(worker.as_ref(), &[]);
        let step = Step {
            task_id: &run.task,
            project_id: &run.project,
            thread_id: &run.thread,
            agent_id,
            model,
            accepts: accepts.as_deref(),
        };
        let moved = lighter(self.limits(), step).await.ok().flatten()?;
        let onto = Choice {
            agent_id,
            model: Some(&moved.model),
        };
        if accepts.as_ref().is_some_and(|accepts| !accepts(onto)) {
            return None;
        }
        if let Some(said) = moved.said.clone() {
            let (at, said) = (run.at(), said.text());
            let said = Content::read(ThreadItemKind::ModelMove, &said)?;
            let says = self.write(move |writing| add_item(writing, &at, &said).map(drop));
            says.await.ok()?;
        }
        Some(moved)
    }

    /// The agent on the run's other step: the lead's, for a review, as it leads now; the planned reviewer's, for the lead's
    /// steps. Work moved on goes to it only when nothing else is free, so an agent rarely reviews what it wrote.
    pub async fn other_step_of(
        &self,
        run: &Run,
        steps: &Steps,
        step: StepKind,
    ) -> Result<Option<Planned>, ActError> {
        if step != StepKind::Review {
            return Ok(steps.review.clone());
        }
        let thread = run.thread.clone();
        let lead = self
            .read(move |connection| last_on(connection, &thread))
            .await?;
        Ok(lead.or_else(|| steps.implement.clone()))
    }

    /// A planned agent that is out of usage, or nearly out, where the project moves on: the next free agent, the model it
    /// takes over on, and what the thread says of it, which it says unless `quiet`. Nearly out, it moves only to one with
    /// room; with none, the step starts on what is left. None where the planned one is fine, or nothing is free. On a worker,
    /// never one `tried` there already.
    pub async fn instead_of(
        &self,
        run: &Run,
        planned: &Planned,
        step: StepKind,
        (quiet, tried): (bool, &[Planned]),
    ) -> Result<Option<Instead>, ActError> {
        if self.usage_limit_of(run).await? != UsageLimit::Move {
            return Ok(None);
        }
        let limits = self.limits();
        let (agent_id, model) = (planned.agent_id.as_str(), planned.model.as_deref());
        let project = run.project.as_str();
        let worker = self.worker_choice(run, step).await?;
        let accepts = on_worker(worker.as_ref(), tried);
        // Its model turned off or gone on the planned agent and offered by another: it starts there as the lead, not as a
        // stand-in for a way it can't take.
        let way = limits.route(Routing {
            agent_id,
            model,
            project_id: project,
            accepts: accepts.as_deref(),
            ..Routing::default()
        });
        if let Routed::Elsewhere(..) = way.await? {
            return Ok(None);
        }
        let out = limits.out(agent_id, Some(project)).await?;
        let low = match &out {
            Some(_) => None,
            None => limits.nearly_out(agent_id, Some(project), model).await?,
        };
        if out.is_none() && low.is_none() {
            return Ok(None);
        }
        let other = self.other_step_of(run, &run.steps()?, step).await?;
        let besides = [planned.agent_id.clone()];
        let next = limits.free(Ranking {
            besides: &besides,
            accepts: accepts.as_deref(),
            project_id: Some(project),
            with_room: low.is_some(),
            planned: Some(planned.choice()),
            other: other.as_ref().map(Planned::choice),
            reviewing: step == StepKind::Review && other.is_some(),
            ..Ranking::default()
        });
        let Some(next) = next.await? else {
            return Ok(None);
        };
        let from = limits.named(agent_id, model, None).await?;
        let to = (limits.named(&next.agent_id, next.model.as_deref(), None)).await?;
        // That it is another model is said where the line names the one before.
        let taker = Taker {
            who: to.who(),
            own_work: next.own_work,
            stands_in: false,
            other_model: next.other_model && from.model.is_some(),
        };
        let (from, during) = (from.who().words(), out_step(step));
        let said = self.at_this_time(|now| match &low {
            Some(room) => low_words(&from, room, during, Some(taker), now),
            None => {
                let resets_at = out.as_ref().and_then(|out| out.resets_at.as_deref());
                out_words(&from, resets_at, during, Then::Takes(taker), now)
            }
        });
        if !quiet {
            let said = out_said(said.clone(), About::Limit, true);
            self.say(run, said).await?;
        }
        Ok(Some(Instead {
            agent_id: next.agent_id,
            model: next.model,
            account_id: next.account_id,
            said,
        }))
    }

    /// How little a new step's planned agent has left, where the project waits for resets or asks the person: to hold the step
    /// or ask, as when it runs out. None where the project moves on, and none where the agent is out already: its session
    /// finds that out at once.
    async fn low_at_start(&self, run: &Run, planned: &Planned) -> Result<Option<Room>, ActError> {
        let limits = self.limits();
        let (agent_id, project) = (planned.agent_id.as_str(), Some(run.project.as_str()));
        if self.usage_limit_of(run).await? == UsageLimit::Move
            // Turned off, its step goes elsewhere as it starts: never held for its reset.
            || limits.agent_off(agent_id).await?
            || limits.out(agent_id, project).await?.is_some()
        {
            return Ok(None);
        }
        limits
            .nearly_out(agent_id, project, planned.model.as_deref())
            .await
    }

    /// What keeps a new step on a worker from starting on its planned agent, out or nearly out, where the project moves on:
    /// nothing its worker has can take it, or what could didn't start there.
    async fn out_on_worker(
        &self,
        run: &Run,
        step: StepKind,
        planned: &Planned,
        start_failed: bool,
    ) -> Result<(Option<Out>, Option<Room>), ActError> {
        let limits = self.limits();
        let (agent_id, model) = (planned.agent_id.as_str(), planned.model.as_deref());
        // Turned off, its step goes elsewhere as it starts: never held for its reset.
        if limits.agent_off(agent_id).await? {
            return Ok((None, None));
        }
        let project = Some(run.project.as_str());
        let out = limits.out(agent_id, project).await?;
        let low = limits.nearly_out(agent_id, project, model).await?;
        if out.is_none() && low.is_none() {
            return Ok((None, None));
        }
        if !start_failed
            && (self
                .instead_of(run, planned, step, (true, &[]))
                .await?
                .is_some()
                || self.lighter_model(run, agent_id, model).await.is_some())
        {
            return Ok((None, None));
        }
        Ok((out, low))
    }

    /// A new step held, or asked about, before it starts, its planned agent nearly out where the project waits or asks, or, on
    /// a worker, out with nothing there to take it: whether it was. `start_failed`, what it was to start on there didn't.
    pub async fn held_low(
        &self,
        run: &Run,
        (step, attempt, round): (StepKind, &Attempt, i64),
        planned: &Planned,
        start_failed: bool,
    ) -> Result<bool, ActError> {
        let worker = self.worker_choice(run, step).await?;
        if start_failed && worker.is_none() {
            return Ok(false);
        }
        let moves = self.usage_limit_of(run).await? == UsageLimit::Move;
        let (out, low) = match worker {
            Some(_) if moves => {
                let out = self.out_on_worker(run, step, planned, start_failed);
                out.await?
            }
            _ => (None, self.low_at_start(run, planned).await?),
        };
        let on = OnStep {
            run: run.clone(),
            step,
            attempt: attempt.clone(),
            output: None,
            input: String::new(),
            round,
        };
        if let Some(out) = &out {
            let stops = Stops {
                agent_id: &planned.agent_id,
                account_id: Some(&out.account_id),
                out: Some(out),
                low: None,
                model: planned.model.as_deref(),
            };
            self.waits_or_asks(&on, stops).await?;
            return Ok(true);
        }
        let Some(low) = low else {
            return Ok(false);
        };
        // Out until the reset of its tightest window.
        let out = low.resets_at.clone().map(|resets_at| Out {
            agent_id: planned.agent_id.clone(),
            account_id: low.account_id.clone(),
            resets_at: Some(resets_at.clone()),
            until: resets_at,
        });
        let stops = Stops {
            agent_id: &planned.agent_id,
            account_id: Some(&low.account_id),
            out: out.as_ref(),
            low: Some(&low),
            // A plan that names no model holds on the step's own, not on none.
            model: planned.model.as_deref(),
        };
        self.waits_or_asks(&on, stops).await?;
        Ok(true)
    }

    /// The model a step's agent last ran on.
    pub async fn model_on_step(
        &self,
        run: &Run,
        step: StepKind,
        agent_id: &str,
    ) -> Result<Option<String>, ActError> {
        let (task, agent) = (run.task.clone(), agent_id.to_owned());
        let on = self
            .read(move |connection| session_on_step(connection, &task, step, &agent))
            .await?;
        Ok(on.model)
    }

    /// Holds a step until the reset of the account that stopped it: what waits for it, and what brings it back if handing it
    /// over doesn't go through.
    async fn holds_for_limit(&self, on: &OnStep, hold: LimitHold<'_>) -> Result<(), ActError> {
        // The account and model it was on, so it carries on there at the reset, after a restart too.
        let model = match hold.model {
            Some(model) => Some(model.to_owned()),
            None => (self.model_on_step(&on.run, on.step, hold.agent_id)).await?,
        };
        let known = hold.out.map(|out| out.until.clone());
        let kept = move |until: &str, agent_id: &str, account: Option<&str>| {
            fields! {
                "heldFor" => agent_id,
                "until" => until,
                "account" => account,
                "model" => model,
                "why" if hold.why,
                "choices" if hold.choices,
                "left" if hold.low.map(|low| low.left_percent),
            }
        };
        let (agent_id, account) = (hold.agent_id.to_owned(), hold.account_id);
        // Its reset; one already past still waits an hour, so nothing brings the step back mid-handover.
        let until = known.unwrap_or_else(|| iso_of_millis(self.now_millis() + UNKNOWN_RESET));
        let output = kept(&until, &agent_id, account).text();
        let (run, attempt) = (on.run.clone(), on.attempt.id.clone());
        let system = self.instance.system_id.clone();
        let said = hold.said.map(|said| out_said(said, About::Limit, false));
        self.write(move |writing| {
            let held = Move {
                to: NodeAttemptState::Held,
                set: set!("node_attempts";
                    "hold_reason" => "usage_limit".to_owned(),
                    "output" => output,
                ),
                by: "runCapacity.holdForLimit",
            };
            let revision = move_attempt(writing, &attempt, held)?;
            let of = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            let payload = fields! {
                "reason" => "usage_limit",
                "agentId" => agent_id,
                "until" => until,
            };
            run.record(writing, &system, of, ("node_attempt.held", payload))?;
            match &said {
                Some(said) => run.say(writing, said),
                None => Ok(()),
            }
        })
        .await
    }

    /// Holds a step while the next agent takes it over, so nothing that one says before it is told the step counts for it.
    pub async fn holds_for_handover(&self, on: &OnStep, stops: Stops<'_>) -> Result<(), ActError> {
        let hold = LimitHold {
            agent_id: stops.agent_id,
            account_id: stops.account_id,
            out: stops.out,
            why: None,
            choices: None,
            low: None,
            said: None,
            model: stops.model,
        };
        self.holds_for_limit(on, hold).await
    }

    /// A step a usage limit stopped, that isn't moved on: held until the reset, with who could take it over, so the person can
    /// hand it on meanwhile; where the project asks, or with no reset known, it needs the person, with who could take it over
    /// and when the agent is back. A new step not started, its agent nearly out, has starting on what is left as one of the
    /// ways on.
    pub async fn waits_or_asks(&self, on: &OnStep, stops: Stops<'_>) -> Result<(), ActError> {
        let (limits, run) = (self.limits(), &on.run);
        let resets_at = stops.out.and_then(|out| out.resets_at.as_deref());
        let model = match stops.model {
            Some(model) => Some(model.to_owned()),
            None => self.model_on_step(run, on.step, stops.agent_id).await?,
        };
        let from = limits.named(stops.agent_id, model.as_deref(), stops.account_id);
        let from = from.await?.who().words();
        let steps = run.steps()?;
        let policy = self.usage_limit_of(run).await?;
        let other = self.other_step_of(run, &steps, on.step).await?;
        let worker = self.worker_choice(run, on.step).await?;
        let accepts = on_worker(worker.as_ref(), &[]);
        let rather: Vec<String> = other.map(|other| other.agent_id).into_iter().collect();
        let given = limits.choices(
            stops.account_id.filter(|_| stops.low.is_none()),
            &run.project,
            &rather,
            planned_of(&steps, on.step).map(Planned::choice),
            accepts.as_deref(),
        );
        let given = given.await?;
        // Where the project asks but no one could take it over, there is nothing to choose: it waits for the reset, as where
        // nothing was free to move it to (DEV-173). Not started yet, nearly out, starting on what is left is a choice still.
        let could = given
            .iter()
            .map(|(agent, account, _)| (agent.clone(), account.clone()));
        let no_one = policy == UsageLimit::Ask
            && resets_at.is_some()
            && stops.low.is_none()
            && !limits.can_take_over(&could.collect::<Vec<_>>()).await?;
        let choices = Json::List(given.into_iter().map(choice_json).collect());
        // On a worker where the project moves on, it waits whatever is known of the reset: nothing there could take it.
        let waits_there = policy == UsageLimit::Move && worker.is_some();
        if (policy == UsageLimit::Ask && !no_one) || (resets_at.is_none() && !waits_there) {
            let limit = fields! {
                "accountId" => stops.account_id,
                "resetsAt" => resets_at,
                "choices" => choices,
                "left" if stops.low.map(|low| low.left_percent),
            };
            let asks = on.asks(Some(stops.agent_id), "usage_limit", None);
            let asked = self.stuck(run, Some(&on.attempt.id), asks.with("limit", limit));
            return asked.await.map(drop);
        }
        // Waiting, it says why: the project waits for resets, or nothing else was free to move it to or to ask about.
        let nothing_free = policy == UsageLimit::Move || no_one;
        let step = out_step(on.step);
        let said = self.at_this_time(|now| match stops.low {
            None => {
                let waits = Then::Waits(Waits::Step { nothing_free });
                out_words(&from, resets_at, step, waits, now)
            }
            Some(low) => {
                let words = low_words(&from, low, step, None, now);
                match waits_there {
                    true => format!("{words} No other model is ready on this worker. The step waits for the plan to reset."),
                    false => words,
                }
            }
        });
        let hold = LimitHold {
            agent_id: stops.agent_id,
            account_id: stops.account_id,
            out: stops.out,
            why: Some(if nothing_free {
                "nothing_free"
            } else {
                "waits"
            }),
            choices: Some(choices),
            low: stops.low,
            said: Some(said),
            model: stops.model,
        };
        self.holds_for_limit(on, hold).await?;
        self.touched(run).await?;
        self.holds_changed.offer(());
        Ok(())
    }

    /// Has a task's card brought up to date with what was just written of it.
    pub async fn touched(&self, run: &Run) -> Result<(), ActError> {
        let task = run.task.clone();
        self.write(move |writing: &Writing<'_>| touch_card(writing, &task))
            .await
    }
}

/// Who could take a step over, as its hold and its call keep it.
fn choice_json((agent, account, model): (String, String, Option<String>)) -> Json {
    fields! { "agentId" => agent, "accountId" => account, "model" => model }
}
