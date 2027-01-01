//! What the record keeps of a session and of the process its agent runs as (packages/runtime/src/sessions/{sessions,
//! sessionConnections}.ts): made before anything starts, so a crash in between leaves a trace to reconcile, and moved along
//! as they start, run and end, each in the transaction of what it follows from.

use althar_agents::connection::ProcessInfo;
use althar_agents::processes::ProcessExit;
use althar_domain::{AggregateType, ProviderSessionState, TurnDeliveryState, kinds};
use althar_kit::machine::groups::{StopReport, StopSignal};
use althar_record::json::Json;
use althar_record::{Fact, Set, WriteError, Writing, fields, set};
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::policy::permissions::move_session;
use althar_rt_store::ActError;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::redact::redact;

use super::loading::in_live_project;
use super::running::{Running, StopRequest};
use crate::stand_in::StandIn;
use crate::state::thread::ThreadContext;

/// A session about to start.
#[derive(Clone, Debug)]
pub struct Starting<'a> {
    pub thread: &'a ThreadContext,
    pub agent_id: &'a str,
    pub account: &'a Account,
    /// The model asked for, so it is named by it from the first.
    pub model: Option<&'a str>,
    /// The effort asked for, so a start that fails is made again on it: the one it takes is kept as it starts.
    pub effort: Option<&'a str>,
    /// Who it stands in for, where a usage limit handed it the thread.
    pub stands_in: Option<&'a StandIn>,
}

/// Who writes what a session does: Althar itself, on this device, in this launch.
#[derive(Clone, Debug)]
pub struct Keeper {
    pub system_id: String,
    pub device_id: String,
    pub launch_id: String,
}

impl Keeper {
    /// A fact of a session's.
    pub fn session_fact(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        session_id: &str,
        revision: i64,
        kind: &'static str,
        payload: Json,
    ) -> Result<(), WriteError> {
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::ProviderSession,
            aggregate_id: session_id,
            revision,
            kind,
            payload,
            actor_id: &self.system_id,
            command_id: None,
        })?;
        Ok(())
    }

    /// Records a new session, still starting, on the account it runs on. Whether its project is still there is checked
    /// where the session is written: a removal is a transaction too, so it either sees this session and stops it, or came
    /// first and this one never starts.
    pub fn create(
        &self,
        writing: &Writing<'_>,
        starting: &Starting<'_>,
    ) -> Result<String, ActError> {
        let thread = starting.thread;
        writing.read(|connection| {
            Ok::<_, ActError>(in_live_project(connection, thread.thread_id())?)
        })?;
        let id = writing.id::<kinds::ProviderSession>()?;
        writing.insert(&set!("provider_sessions";
            "id" => id.clone(),
            "project_id" => thread.project_id().to_owned(),
            "thread_id" => thread.thread_id().to_owned(),
            "agent_id" => starting.agent_id.to_owned(),
            "account_id" => starting.account.id.clone(),
            "controller_generation" => 1,
            "state" => "starting".to_owned(),
            "model" if starting.model.map(str::to_owned),
            "effort" if starting.effort.map(str::to_owned),
            "started_at" => writing.timestamp()?,
        ))?;
        // On the given lead's own agent, a lead given no model of its own has none to go back to: it doesn't stand in.
        let stands_in = (starting.stands_in)
            .filter(|one| one.agent_id != starting.agent_id || one.model.is_some());
        let payload = fields! {
            "agentId" => starting.agent_id.to_owned(),
            "accountId" => starting.account.id.clone(),
            "standsIn" if stands_in.map(stands_in_said),
        };
        let kind = "provider_session.starting";
        self.session_fact(writing, thread.project_id(), &id, 1, kind, payload)?;
        Ok(id)
    }

    /// Ends a session that never took its thread, where it still starts.
    pub fn failed(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        session_id: &str,
        payload: Json,
    ) -> Result<(), ActError> {
        let ended = set!("provider_sessions"; "ended_at" => writing.timestamp()?);
        let to = ProviderSessionState::Failed;
        let revision = move_session(writing, session_id, to, ended, "a start that failed")?;
        let kind = "provider_session.failed";
        self.session_fact(writing, project_id, session_id, revision, kind, payload)?;
        Ok(())
    }

    /// Ends a session that started but never took over its thread: recorded as active already, it went; still starting, it
    /// failed.
    pub fn never_took(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        session_id: &str,
        reason: &str,
    ) -> Result<(), ActError> {
        let payload = fields! { "reason" => reason.to_owned() };
        match state_of(writing, session_id)?.as_deref() {
            Some("starting") => self.failed(writing, project_id, session_id, payload),
            Some("active") => {
                let ended = set!("provider_sessions"; "ended_at" => writing.timestamp()?);
                let to = ProviderSessionState::Lost;
                let revision = move_session(writing, session_id, to, ended, "a start that failed")?;
                let kind = "provider_session.lost";
                self.session_fact(writing, project_id, session_id, revision, kind, payload)?;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Records a process about to be started for a session: before it is, so a crash in between leaves a trace.
    pub fn launching(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        session_id: &str,
        launching: Launching,
    ) -> Result<String, WriteError> {
        let id = writing.id::<kinds::Process>()?;
        let args = launching.args.iter().map(|one| Json::from(redact(one)));
        let args = args.collect();
        writing.insert(&set!("processes";
            "id" => id.clone(),
            "project_id" => project_id.to_owned(),
            "device_id" => self.device_id.clone(),
            "runtime_instance_id" => self.launch_id.clone(),
            "provider_session_id" => session_id.to_owned(),
            "purpose" => launching.purpose.to_owned(),
            "executable" => launching.command,
            "args_redacted" => Json::List(args).text(),
            "controller_generation" => 1,
            "state" => "launching".to_owned(),
            "launched_at" => writing.timestamp()?,
        ))?;
        Ok(id)
    }
}

/// A process as its record names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launching {
    /// `agent`, or `other` for one Althar's own agent starts.
    pub purpose: &'static str,
    pub command: String,
    pub args: Vec<String>,
}

fn stands_in_said(stand_in: &StandIn) -> Json {
    let said = serde_json::to_string(stand_in).unwrap_or_default();
    Json::parse(&said).unwrap_or(Json::Null)
}

/// A process that runs now.
pub fn process_runs(
    writing: &Writing<'_>,
    process_id: &str,
    process: &ProcessInfo,
) -> Result<(), WriteError> {
    let pid = i64::from(process.pid);
    writing.change(
        process_id,
        &set!("processes";
            "pid" => pid,
            "process_group_id" => pid,
            "os_started_at" => process.os_started_at.clone(),
            "environment_digest" => process.environment_digest.clone(),
            "state" => "running".to_owned(),
        ),
    )?;
    Ok(())
}

/// A process whose end isn't known: its start failed.
pub fn process_unknown(writing: &Writing<'_>, process_id: &str) -> Result<(), WriteError> {
    let at = writing.timestamp()?;
    let ended = set!("processes"; "state" => "unknown".to_owned(), "ended_at" => at);
    writing.change(process_id, &ended)?;
    Ok(())
}

/// The session's own process has gone: how, as far as it was seen. One that left something of its own that wouldn't stop
/// stays as one running, as the record has no better word for it: the next launch looks for it, and stops it then
/// (`store::launch`).
pub fn process_gone(
    writing: &Writing<'_>,
    session_id: &str,
    stop: Option<StopReport>,
    exit: Option<&ProcessExit>,
) -> Result<(), ActError> {
    if stop.is_some_and(|stop| stop.survivors) {
        tracing::warn!(session_id, "What an agent started would not all stop");
        return Ok(());
    }
    let Some(process) = newest_process(writing, session_id)? else {
        return Ok(());
    };
    let stopped = stop.filter(|stop| stop.signal != StopSignal::None);
    let signal = match stopped {
        Some(stop) => Some(stop.signal.as_str().to_owned()),
        None => exit.and_then(|exit| exit.signal.clone()),
    };
    writing.change(
        &process,
        &set!("processes";
            "state" => if stopped.is_some() { "killed" } else { "exited" }.to_owned(),
            "exit_code" => exit.and_then(|exit| exit.code),
            "signal" => signal,
            "ended_at" => writing.timestamp()?,
        ),
    )?;
    Ok(())
}

/// How a stop went, as a session's end says it.
pub fn stop_said(stop: StopReport) -> Json {
    fields! { "signal" => stop.signal.as_str(), "survivors" => stop.survivors }
}

/// Whether a session's last turn was cut short by its end: one still open, or one whose failure was recorded as its agent
/// went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CutShort(pub bool);

/// Ends the turns a session leaves open: one cut short by the agent going leaves no end of its own. One stopped before it
/// went out was interrupted, and so was one the person interrupted whose agent never answered: stopped with its session, it
/// is their stop all the same. Any other failed with its agent. The input each was given stays as it was: what was dispatched
/// is never sent again by itself.
pub fn end_turns(
    writing: &Writing<'_>,
    keeper: &Keeper,
    running: &Running,
    stopped: bool,
) -> Result<CutShort, ActError> {
    let session_id = running.session_id.as_str();
    type Last = Option<(String, Option<String>)>;
    let (open, last): (Vec<(String, String)>, Last) = writing.read(|connection| {
        let open = rows(
            connection,
            "SELECT id, state FROM turn_deliveries WHERE provider_session_id = ?1 AND state IN ('pending', 'delivered')",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        // The prompt's exit may have been recorded as its failure before supervision got here.
        let last = first(
            connection,
            "SELECT state, error_class FROM turn_deliveries WHERE provider_session_id = ?1
            ORDER BY requested_at DESC, rowid DESC LIMIT 1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok::<_, ActError>((open, last))
    })?;
    let failed_with_it = last.is_some_and(|(state, class)| {
        state == "failed" && class.as_deref() == Some("agent_exited")
    });
    let cut_short = !open.is_empty() || failed_with_it;
    let interrupted = (running.now().turn.as_ref())
        .filter(|turn| stopped && turn.stopped_by == Some(TurnStopper::Person))
        .map(|turn| turn.id.clone());
    for (turn, state) in open {
        let by_person = interrupted.as_ref() == Some(&turn);
        let cut_by_stop = by_person || (state == "pending" && stopped);
        let (to, kind) = if cut_by_stop {
            (TurnDeliveryState::Interrupted, "turn_delivery.interrupted")
        } else {
            (TurnDeliveryState::Failed, "turn_delivery.failed")
        };
        let error_class = (!cut_by_stop).then_some("agent_exited");
        tracing::warn!(
            turn,
            thread = running.thread_id(),
            session = session_id,
            agent = running.agent.id,
            state = to.as_str(),
            error_class,
            "Turn ended"
        );
        let revision = writing.change(
            &turn,
            &set!("turn_deliveries";
                "state" => to.as_str().to_owned(),
                "error_class" => error_class.map(str::to_owned),
                "ended_at" => writing.timestamp()?,
            ),
        )?;
        writing.record(&Fact {
            project_id: Some(running.project_id()),
            aggregate_type: AggregateType::TurnDelivery,
            aggregate_id: &turn,
            revision,
            kind,
            payload: fields! { "stoppedBy" if by_person.then_some(TurnStopper::Person.as_str()) },
            actor_id: &keeper.system_id,
            command_id: None,
        })?;
    }
    Ok(CutShort(cut_short))
}

/// Records how a session ended, with what stopping its process took.
pub fn session_ended(
    writing: &Writing<'_>,
    keeper: &Keeper,
    running: &Running,
    request: &StopRequest,
    stop: Option<StopReport>,
) -> Result<(), ActError> {
    let mut set: Set = set!("provider_sessions"; "ended_at" => writing.timestamp()?);
    let (to, kind) = match request {
        StopRequest::Completed(_) => (
            ProviderSessionState::Completed,
            "provider_session.completed",
        ),
        StopRequest::Lost => (ProviderSessionState::Lost, "provider_session.lost"),
        StopRequest::Superseded(by) => {
            set = set.with("superseded_by_session_id", by.clone());
            (
                ProviderSessionState::Superseded,
                "provider_session.superseded",
            )
        }
    };
    let id = running.session_id.as_str();
    let revision = move_session(writing, id, to, set, "a session's end")?;
    let reason = match request {
        StopRequest::Completed(reason) => Some(reason.as_str()),
        StopRequest::Lost | StopRequest::Superseded(_) => None,
    };
    let payload = fields! { "stop" if stop.map(stop_said), "reason" if reason };
    keeper.session_fact(writing, running.project_id(), id, revision, kind, payload)?;
    Ok(())
}

fn newest_process(writing: &Writing<'_>, session_id: &str) -> Result<Option<String>, ActError> {
    writing.read(|connection| {
        let newest = "SELECT id FROM processes WHERE provider_session_id = ?1 ORDER BY launched_at DESC LIMIT 1";
        Ok(first(connection, newest, [session_id], |row| row.get(0))?)
    })
}

pub(super) fn state_of(
    writing: &Writing<'_>,
    session_id: &str,
) -> Result<Option<String>, ActError> {
    writing.read(|connection| {
        let now = "SELECT state FROM provider_sessions WHERE id = ?1";
        Ok(first(connection, now, [session_id], |row| row.get(0))?)
    })
}

/// Whether a session still starts.
pub fn still_starting(writing: &Writing<'_>, session_id: &str) -> Result<bool, ActError> {
    Ok(state_of(writing, session_id)?.as_deref() == Some("starting"))
}

/// Records the first intent to stop a session, before anything of it is stopped: a crash while its turn is cut short
/// leaves it standing.
pub fn stop_requested(
    writing: &Writing<'_>,
    keeper: &Keeper,
    running: &Running,
    request: &StopRequest,
) -> Result<(), ActError> {
    let id = running.session_id.as_str();
    let Some(state) = state_of(writing, id)? else {
        return Ok(());
    };
    // Where it stands doesn't move: only that it is to end is kept.
    let revision = writing.change(id, &set!("provider_sessions"; "state" => state))?;
    let kind = "provider_session.stop_requested";
    let project = running.project_id();
    keeper.session_fact(writing, project, id, revision, kind, request.said())?;
    Ok(())
}
