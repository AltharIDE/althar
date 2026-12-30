//! A step's agent ended its turn, with its step still open: what is done about it, in the order it is looked for (`watch`,
//! packages/runtime/src/workflow/runs/runs.ts).

use althar_record::json::Json;
use althar_record::{Writing, fields, set};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::follow_ups::TurnEnd;
use althar_rt_store::items::last_done::{Ended, Failed, last_done};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, content};

use super::super::capacity::OnStep;
use super::super::service::Runs;
use super::super::stuck_info::StepKind;
use super::super::watching::last_agent;
use super::reads::{RanIn, another_comes, is_queued, latest_session, past_turn, ran_in};
use super::went_through;

/// How often a step's agent cut off by its own limit on a turn carries on before it is reminded to report.
const CONTINUES: i64 = 3;

/// What it is told when it was cut off so.
const CONTINUING: &str = "Your last turn stopped at the agent's own limit on a turn's output or steps. Carry on from where you were.";

const LEAD: &str = "Your step isn't done until you call Althar's finish_step tool. If you have done it, call finish_step now with your summary. If you can't go on without the person, call wait_for_person with your question and end your turn; don't call finish_step for work that waits on them. If finish_step isn't among your tools, say so in a line, with the tools you have, and end your turn.";
const ROUND: &str = "Your step isn't done until you call Althar's finish_step tool: you changed the task's work since the person last wrote to you. If you have done what they asked, call finish_step now with your summary and your evidence. If you can't go on without the person, call wait_for_person with your question and end your turn; don't call finish_step for work that waits on them. If finish_step isn't among your tools, say so in a line, with the tools you have, and end your turn.";
const REVIEWER: &str = "Your review isn't done until you call Althar's report_review tool. Call it now with your verdict, a summary and your findings. If report_review isn't among your tools, say so in a line, with the tools you have, and end your turn.";

/// What an agent whose turn ended without its report is reminded of, once.
fn reminder(on: &OnStep) -> &'static str {
    match on.step {
        StepKind::Review => REVIEWER,
        StepKind::Implement if on.run.plan.is_none() => ROUND,
        _ => LEAD,
    }
}

/// How a review's turn that was stopped is said: in its notice, and on its call. As the person's only where they stopped it, and
/// as whoever else stopped it named it; in neutral words where nothing said, or its agent ended it.
fn stopped_words(by: Option<&str>) -> (&'static str, &'static str) {
    match by {
        Some("person") => ("you interrupted it", "You interrupted it."),
        Some("task_stop") => (
            "its turn was stopped with stop_task",
            "Its turn was stopped with stop_task, by the coordinator or a lead.",
        ),
        Some("stall") => (
            "Althar stopped its turn to tell it something",
            "Althar stopped its turn to tell it something, before it reported.",
        ),
        Some("loop") => (
            "it kept repeating a command",
            "It kept repeating a command, so Althar stopped its turn.",
        ),
        Some("connection") => (
            "its agent couldn't reach its service",
            "Althar stopped its turn while its agent couldn't reach its service, before it reported.",
        ),
        _ => (
            "its turn was stopped before it reported",
            "Its turn was stopped before it reported.",
        ),
    }
}

impl Runs {
    /// A turn stopped: a round of work it left with nothing new goes back where it was, and a review needs the person.
    pub(super) async fn interrupted(
        &self,
        turn: &TurnEnd,
        on: Option<OnStep>,
    ) -> Result<(), ActError> {
        let (thread, id) = (turn.thread_id.clone(), turn.turn_id.clone());
        let read = self.0.read(move |connection| {
            Ok((
                ran_in(connection, &id)?,
                latest_session(connection, &thread)?,
                is_queued(connection, &thread)?,
            ))
        });
        let (ended, newer, queued) = read.await?;
        // Another agent is taking the thread over: its own session ending says so, and the step carries on there.
        if let (Some(ended), Some(newer)) = (&ended, newer)
            && ended.session_id != newer
        {
            return Ok(());
        }
        let Some(on) = on else {
            return Ok(());
        };
        if on.step != StepKind::Review {
            return self.quietly(&on, None).await.map(drop);
        }
        // A person's message waiting in the queue interrupts the turn only to carry on: the review reads it next.
        if queued {
            return Ok(());
        }
        let (title, detail) = stopped_words(turn.stopped_by.as_deref());
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("The review stopped: {title}. It waits for you to start it again."),
        };
        let run = on.run.clone();
        let says = self.0.write(move |writing| run.say(writing, &said));
        says.await?;
        let agent = ended.as_ref().map(|ended| ended.agent_id.as_str());
        let asks = on.asks(agent, "session_ended", Some(detail));
        let asked = self.0.stuck(&on.run, Some(&on.attempt.id), asks);
        asked.await.map(drop)
    }

    /// The session a turn ran in, where it is the one on the thread now: only the live session's turn speaks for the thread; one
    /// another agent took over from is history.
    async fn live_one(&self, turn: &TurnEnd) -> Result<Option<RanIn>, ActError> {
        let id = turn.turn_id.clone();
        let ran = self
            .0
            .read(move |connection| ran_in(connection, &id))
            .await?;
        let live = self.0.sessions.on(&turn.thread_id);
        Ok(ran.filter(|ran| live.is_some_and(|live| live.session_id == ran.session_id)))
    }

    async fn is_past(&self, on: &OnStep, turn: &TurnEnd) -> Result<bool, ActError> {
        let (thread, id) = (turn.thread_id.clone(), turn.turn_id.clone());
        let attempt = on.attempt.id.clone();
        let past = move |connection: &_| past_turn(connection, (&thread, &id), &attempt);
        self.0.read(past).await
    }

    pub(super) async fn step_turn_ended(
        &self,
        on: OnStep,
        turn: &TurnEnd,
    ) -> Result<(), SessionError> {
        let failed = turn.error_class.as_deref();
        if matches!(failed, Some("usage_limit" | "transient")) {
            let Some(ran) = self.live_one(turn).await? else {
                return Ok(());
            };
            let whose = (ran.agent_id.as_str(), ran.account_id.as_deref());
            if failed == Some("usage_limit") {
                return self.0.out_of_usage(&on, whose).await;
            }
            // Its connection or its service failed: not a missing report, so it isn't reminded. It waits, and is tried again.
            let failure = turn.failure.as_deref();
            return Ok(self.0.unavailable(&on, whose, failure).await?);
        }
        Ok(self.owes_report(on, turn).await?)
    }

    /// A step's agent's turn ended, its account and its service aside, without the step's report.
    async fn owes_report(&self, on: OnStep, turn: &TurnEnd) -> Result<(), ActError> {
        let inner = &self.0;
        let (thread, id) = (turn.thread_id.clone(), turn.turn_id.clone());
        let read = inner.read(move |connection| {
            Ok((
                last_agent(connection, &thread)?,
                ran_in(connection, &id)?,
                another_comes(connection, &thread)?,
            ))
        });
        let (agent, ran, another) = read.await?;
        // A turn of a session another agent has taken over from is that session's last, not the step's.
        let live = inner.sessions.on(&turn.thread_id);
        if let (Some(live), Some(ran)) = (&live, &ran)
            && live.session_id != ran.session_id
        {
            return Ok(());
        }
        // Another turn comes, which may yet report; or one came already, or the step reported.
        if another || self.is_past(&on, turn).await? {
            return Ok(());
        }
        if went_through(turn) {
            let in_a_row = self.blanks(turn).await?;
            if in_a_row > 0 {
                return self.blank_turn(on, turn, (in_a_row, agent)).await;
            }
        }
        // A round whose lead made nothing new, as for a question answered, ends there: the task is back where it was (ADR-034).
        if self.quietly(&on, Some(&turn.turn_id)).await? {
            return Ok(());
        }
        // Seeing what the round made took a while: the step may have reported meanwhile, or the lead's next turn begun.
        if self.is_past(&on, turn).await? {
            return Ok(());
        }
        // Signed out, or refused, it won't go on however it's reminded.
        let agent_id = agent.as_deref();
        if turn.error_class.as_deref() == Some("auth_required") {
            return self.signed_out(&on, turn, agent_id).await;
        }
        let stopped = turn.stop_reason.as_deref();
        if stopped == Some("refusal") {
            let asks = on.asks(agent_id, "refused", None);
            let asked = inner.stuck(&on.run, Some(&on.attempt.id), asks);
            return asked.await.map(drop);
        }
        // A turn that went through after its service failed starts the count of its failures again (ADR-060).
        let mut output = on.kept().unwrap_or_else(|| fields! {});
        output.remove("tries");
        // Cut off by the agent's own limit on a turn, it carries on where it was, a few times, before it is reminded.
        let continued = match output.get("continued") {
            Some(Json::Number(continued)) => *continued as i64,
            _ => 0,
        };
        let cut_off = matches!(stopped, Some("max_tokens" | "max_turn_requests"));
        if cut_off && turn.error_class.is_none() && continued < CONTINUES {
            output.set_before("continued", continued + 1, &[]);
            self.keeps_output(&on, output).await?;
            let told = (self.tells(&on, turn, "continued", CONTINUING)).await;
            return self.no_report_where_untold(&on, agent_id, told).await;
        }
        // An aside answered in its turn: no report is asked of it, nor any reminder to give one.
        if went_through(turn) && self.aside_answered(&on, &turn.turn_id).await? {
            return Ok(());
        }
        // Reminded already, it ended again without its report: the step goes to another model, or needs the person.
        if output.get("reminded") == Some(&Json::Bool(true)) {
            let did = self.last_did(&on, turn).await;
            // A refusal that ended its turn says more than what it last did.
            let detail = (turn.refused.clone()).or(did).or(turn.failure.clone());
            return Box::pin(self.no_report(&on, output, (ran, agent), detail)).await;
        }
        output.set_before("reminded", true, &[]);
        self.keeps_output(&on, output).await?;
        let told = self.tells(&on, turn, "reminder", reminder(&on)).await;
        self.no_report_where_untold(&on, agent_id, told).await
    }

    async fn tells(
        &self,
        on: &OnStep,
        turn: &TurnEnd,
        name: &str,
        words: &str,
    ) -> Result<(), ActError> {
        self.tells_quietly(&turn.thread_id, (name, &on.attempt.id), words)
            .await
    }

    async fn keeps_output(&self, on: &OnStep, output: Json) -> Result<(), ActError> {
        let attempt = on.attempt.id.clone();
        let keeps = move |writing: &Writing<'_>| {
            writing.change(&attempt, &set!("node_attempts"; "output" => output.text()))?;
            Ok(())
        };
        self.0.write(keeps).await
    }

    /// Its agent was signed out of its service. On an agent that reaches several providers, it is one provider's sign-in that
    /// was refused: the turn's model says which.
    async fn signed_out(
        &self,
        on: &OnStep,
        turn: &TurnEnd,
        agent_id: Option<&str>,
    ) -> Result<(), ActError> {
        let id = turn.turn_id.clone();
        let model = self.0.read(move |connection| {
            let model = "SELECT model FROM turn_deliveries WHERE id = ?1";
            let model: Option<Option<String>> = first(connection, model, [&id], |row| row.get(0))?;
            Ok(model.flatten())
        });
        let model = model.await?;
        let agent = agent_id.and_then(|agent_id| self.0.agents.base.agents.find(agent_id));
        let providers = (agent.as_ref()).and_then(|agent| agent.sign_in.providers.as_ref());
        let provider = (model.as_deref().zip(providers))
            .and_then(|(model, providers)| providers.of(model).map(str::to_owned));
        let mut asks = on.asks(agent_id, "signed_out", turn.failure.as_deref());
        if let (Some(model), Some(provider)) = (model, provider) {
            asks = asks.with("model", model).with("provider", provider);
        }
        let asked = self.0.stuck(&on.run, Some(&on.attempt.id), asks);
        asked.await.map(drop)
    }

    /// What its agent last did, said on the card and in the task's thread: its own thread, a review's, is out of sight
    /// (DEV-311).
    async fn last_did(&self, on: &OnStep, turn: &TurnEnd) -> Option<String> {
        let (attempt, turn) = (on.attempt.id.clone(), turn.clone());
        let did = self.0.read(move |connection| {
            let failed = Failed {
                attempt_id: &attempt,
                turn_id: &turn.turn_id,
            };
            let ended = Ended {
                error_class: turn.error_class.as_deref(),
                failure: turn.failure.as_deref(),
                stop_reason: turn.stop_reason.as_deref(),
            };
            last_done(connection, &turn.thread_id, failed, ended)
        });
        did.await.ok().flatten()
    }
}
