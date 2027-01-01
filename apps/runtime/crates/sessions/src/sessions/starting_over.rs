//! A start that failed: whether it is made again, and what is said once it isn't (`connecting`, `modelReturns` and what
//! `connectOnce` says of a failure, packages/runtime/src/sessions/sessionConnections.ts). It is made once more, afresh, where
//! it failed in a way that may pass; once the program Althar brings for its agent has arrived; and every so often for a
//! bounded while where its agent doesn't list its model just now but did lately. Nothing waits on the person: a start that
//! fails again says why, as any does.

use std::path::Path;
use std::time::Duration;

use althar_agents::failures::{AgentError, AgentRequestFailed};
use althar_agents::system::Variables;
use althar_record::fields;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::redact::redact;
use althar_rt_store::{ActError, content};

use super::Core;
use super::calls::StartCall;
use super::connecting::{Connected, Connecting, Failed, Unstarted};
use super::errors::{STOPPED_STARTING, SessionError, SessionFailed};
use super::keeping::{process_unknown, still_starting};
use super::on_worker::taken;
use super::start_words::{
    SIGN_IN_ENDED, agent_said, folder_gone, model_gone, model_missing, starts_again,
};
use super::starting::Asked;

/// How much of what an exited agent wrote goes with why it didn't start, in UTF-16 units.
const STDERR_KEPT: usize = 2_000;

/// What a start waiting for its model says once it is stopped.
const STOPPED_WAITING: &str = "Stopped while it waited for its agent to list its model again.";

/// Which try of a start it is.
enum Try<'a> {
    First,
    /// Once more, whatever failed: it fails as any start does.
    Again,
    /// Asked again for a model its agent listed lately, by its name then.
    Asked,
    /// The last time it is asked: a model still missing is gone.
    Last {
        name: &'a str,
    },
}

/// What a failed try leads to.
enum Next {
    /// The program Althar brings isn't there yet, as this launch looks for it.
    Arriving(Variables),
    Again,
    /// Its model isn't listed just now.
    Missing,
    Over(SessionError),
}

/// The agent's whole answer to the request that failed its start, for the log and the record.
fn answer_of(error: &AgentError) -> Option<String> {
    match error {
        AgentError::RequestFailed(AgentRequestFailed { raw, .. }) => raw.as_deref().map(redact),
        // One that exited as it started answered only on its stderr: its end, which says why.
        AgentError::Exited(exited) if !exited.stderr.trim().is_empty() => {
            let said = redact(&exited.stderr);
            Some(althar_kit::js::slice_last(said.trim(), STDERR_KEPT))
        }
        _ => None,
    }
}

/// A while as Effect writes one: `2m`, `1h 16m`.
fn span_words(span: Duration) -> String {
    let minutes = span.as_secs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

impl Unstarted {
    /// Everything that went wrong, for the log.
    fn reason(&self, agent: &str) -> String {
        match self {
            Self::CalledOff => STOPPED_STARTING.to_owned(),
            Self::TimedOut(after) => format!(
                "Timed out after {} waiting for {agent} to set up a session.",
                span_words(*after)
            ),
            Self::Taken(reason) => reason.clone(),
            Self::Agent(error) => error.to_string(),
            Self::SwitchedOff(failed) => failed.reason.clone(),
            Self::Fit(failed) => failed.to_string(),
        }
    }

    /// Whether the agent refused the model it was put on.
    fn refused_model(&self, connecting: &Connecting) -> bool {
        matches!(self, Self::Agent(AgentError::OptionUnavailable(option))
            if option.config_id == connecting.agent.options.model)
    }
}

impl Core {
    /// Starts the agent and its session, made again as often as it is worth, until its thread's stop calls it off.
    pub(super) async fn connect(
        &self,
        connecting: &Connecting,
        call: &StartCall,
    ) -> Result<Connected, SessionError> {
        let next = match self.attempt(connecting, Try::First, call).await? {
            Ok(connected) => return Ok(connected),
            Err(next) => next,
        };
        let agent = connecting.agent.as_ref();
        match next {
            Next::Over(error) => return Err(error),
            Next::Missing => return self.model_returns(connecting, call).await,
            Next::Again => {
                tracing::info!(
                    agent = agent.id,
                    session = connecting.session_id,
                    thread = connecting.thread().thread_id(),
                    "Starting the agent again, afresh"
                );
                self.agents.refresh(&agent.id).await;
            }
            Next::Arriving(launched) => {
                if self.brought(connecting, call).await {
                    self.agents.refresh(&agent.id).await;
                } else {
                    self.wait_for_program(connecting, &launched, call).await;
                }
            }
        }
        match self.attempt(connecting, Try::Again, call).await? {
            Ok(connected) => Ok(connected),
            Err(Next::Over(error)) => Err(error),
            Err(Next::Missing) => self.model_returns(connecting, call).await,
            // It is asked as one made again, which neither waits nor starts over.
            Err(Next::Again | Next::Arriving(_)) => {
                Err(SessionFailed::said(&agent.id, NOT_STARTED).into())
            }
        }
    }

    /// Its agent's own program, where Althar downloads it, brought at its first use: whether it was. One already on its way,
    /// another session's start or the Settings' download, is waited for instead. A stop doesn't wait for the download.
    async fn brought(&self, connecting: &Connecting, call: &StartCall) -> bool {
        let agent = connecting.agent.as_ref();
        if agent.cli.as_ref().is_none_or(|cli| cli.download.is_none()) {
            return false;
        }
        tracing::info!(
            agent = agent.id,
            session = connecting.session_id,
            "Downloading the agent’s own program, at its first use"
        );
        let brought = tokio::select! {
            biased;
            () = call.off() => Ok(false),
            brought = self.agents.install(agent) => brought,
        };
        brought.unwrap_or_else(|error| {
            tracing::warn!(
                agent = agent.id, session = connecting.session_id, %error,
                "The agent’s own program couldn’t be downloaded"
            );
            false
        })
    }

    /// Looks for the program every so often, for a bounded while: an install of Althar unpacks it in minutes, and one under
    /// way when a start comes is usually done well within a minute of it.
    async fn wait_for_program(
        &self,
        connecting: &Connecting,
        launched: &Variables,
        call: &StartCall,
    ) {
        let agent = connecting.agent.as_ref();
        let problem = self.program_problem(agent, launched).unwrap_or_default();
        tracing::info!(
            agent = agent.id,
            session = connecting.session_id,
            problem = redact(&problem),
            "Waiting for the agent’s own program, which isn’t there yet"
        );
        let waits = self.times.program_wait;
        for _ in 0..waits.tries() {
            if call.is_off() || self.program_problem(agent, launched).is_none() {
                return;
            }
            self.unless_called_off(waits.every, call).await;
        }
    }

    async fn unless_called_off(&self, wait: std::time::Duration, call: &StartCall) {
        tokio::select! {
            () = call.off() => {}
            () = self.background.clock().sleep(wait) => {}
        }
    }

    /// A start whose agent doesn't list its model just now, where it listed it lately: an agent's list can come back short
    /// for a while, so it is asked again, a new process of it each time, what Althar holds of the agent read again first. The
    /// thread says so once, as the start takes longer than a start does. Its last try that still finds the model missing
    /// fails with it gone, which hands the work to the same model on another agent, or else says what happened.
    async fn model_returns(
        &self,
        connecting: &Connecting,
        call: &StartCall,
    ) -> Result<Connected, SessionError> {
        let agent = connecting.agent.as_ref();
        let waits = self.times.model_wait;
        // Its name as listed now, while what Althar holds of the agent still has it: the agent's next list may not.
        let model = connecting.model.as_deref();
        let named = self.agents.named(&agent.id, model).await;
        let name = named.model.as_deref().or(model).unwrap_or("its model");
        tracing::info!(
            agent = agent.id,
            session = connecting.session_id,
            model,
            thread = connecting.thread().thread_id(),
            "The agent doesn’t list its model just now; asking it again"
        );
        let title = model_missing(&named.agent, name, waits.within);
        self.notice(connecting, "info", title, None).await;
        let tries = waits.tries();
        for tried in 1..=tries {
            if call.is_off() {
                break;
            }
            self.agents.refresh(&agent.id).await;
            self.unless_called_off(waits.every, call).await;
            if call.is_off() {
                break;
            }
            let which = if tried == tries {
                Try::Last { name }
            } else {
                Try::Asked
            };
            match self.attempt(connecting, which, call).await? {
                // Stopped while that try started: it never takes the thread.
                Ok(connected) if call.is_off() => {
                    self.discard(connected, STOPPED_WAITING, call.is_quit())
                        .await;
                    break;
                }
                Ok(connected) => return Ok(connected),
                Err(Next::Missing) => {}
                Err(Next::Over(error)) if call.is_off() => {
                    tracing::debug!(%error, "Stopped as it was asked again for its model");
                    break;
                }
                Err(Next::Over(error)) => return Err(error),
                Err(Next::Again | Next::Arriving(_)) => {
                    return Err(SessionFailed::said(&agent.id, NOT_STARTED).into());
                }
            }
        }
        if call.is_quit() {
            return Err(call.failure(&agent.id, STOPPED_WAITING).into());
        }
        // Stopped as it waited: no agent starts again, here or elsewhere, and its session ends as one that didn't start.
        let (keeper, session) = (self.keeper.clone(), connecting.session_id.clone());
        let project = connecting.thread().project_id().to_owned();
        let kept = self.ledger.write(None, move |writing| {
            if still_starting(writing, &session)? {
                let payload = fields! { "reason" => STOPPED_WAITING, "stopped" => true };
                keeper.failed(writing, &project, &session, payload)?;
            }
            Ok::<_, ActError>(())
        });
        kept.await?;
        Err(call.failure(&agent.id, STOPPED_WAITING).into())
    }

    /// One try, and what follows where it failed.
    async fn attempt(
        &self,
        connecting: &Connecting,
        which: Try<'_>,
        call: &StartCall,
    ) -> Result<Result<Connected, Next>, SessionError> {
        Ok(match self.connect_once(connecting, call).await? {
            Ok(connected) => Ok(connected),
            Err(failed) => Err(self.failed(connecting, which, failed, call).await?),
        })
    }

    /// What a failed try leads to: said and recorded, unless it is made again.
    async fn failed(
        &self,
        connecting: &Connecting,
        which: Try<'_>,
        failed: Failed,
        call: &StartCall,
    ) -> Result<Next, SessionError> {
        let agent = connecting.agent.as_ref();
        let (session, thread) = (connecting.session_id.as_str(), connecting.thread());
        // Called off: it ends as a start that didn't happen, with nothing said as a failure.
        if matches!(failed.why, Unstarted::CalledOff) {
            tracing::info!(
                agent = agent.id,
                session,
                thread = thread.thread_id(),
                "A stop called off an agent’s start"
            );
            let over = call.failure(&agent.id, STOPPED_STARTING);
            if over.quit {
                // It stays as one still starting, which the next launch takes up with what waits for it.
                self.process_over(failed.process_id).await?;
            } else {
                let payload = fields! { "reason" => STOPPED_STARTING, "stopped" => true };
                self.never_took(connecting, failed.process_id, payload)
                    .await?;
            }
            return Ok(Next::Over(over.into()));
        }
        // Its worker taken by another run between looking and asking: no failure to say, and what waits for it isn't unsent.
        if let Unstarted::Taken(reason) = &failed.why {
            tracing::info!(
                agent = agent.id,
                session,
                thread = thread.thread_id(),
                reason,
                "The worker was taken before the agent could start there"
            );
            self.never_took(connecting, failed.process_id, taken(reason))
                .await?;
            return Ok(Next::Over(SessionFailed::worker_taken(reason).into()));
        }
        let first = matches!(which, Try::First);
        // An error's words may quote a command: no credential in them reaches the log or the record.
        let why = redact(&failed.why.reason(&agent.name));
        let answer = match &failed.why {
            Unstarted::Agent(error) => answer_of(error),
            _ => None,
        };
        tracing::warn!(
            cause = why,
            agent = agent.id,
            session,
            thread = thread.thread_id(),
            worker = failed.worker,
            answer,
            "{}",
            if first {
                "Agent could not start"
            } else {
                "Agent could not start again"
            }
        );
        let reason = match &answer {
            Some(answer) => format!("{why}\nIt answered: {answer}"),
            None => why,
        };
        // A folder gone from under it fails its start as a missing command would: said as the folder, never that an agent
        // that is there isn't installed.
        let folder = thread.cwd().to_owned();
        let looked = folder.clone();
        let there = on_disk(move || Path::new(&looked).exists())
            .await
            .unwrap_or(false);
        let refused = failed.why.refused_model(connecting);
        // A signed-out agent may list fewer models while it still says it is signed in, so its model missing is how its ended
        // sign-in shows: said as the sign-in, which its call offers making again.
        let signed_out = there && refused && self.agents.sign_in_fault(&connecting.account).await;
        if let (true, Some(_)) = (first, &failed.program) {
            self.process_over(failed.process_id).await?;
            return Ok(Next::Arriving(failed.launched));
        }
        let model = connecting.model.as_deref();
        let asked_again = matches!(which, Try::Asked | Try::Last { .. });
        let missing = match model.filter(|_| there && !signed_out && refused) {
            Some(model) => asked_again || self.agents.listed_lately(&agent.id, model).await,
            None => false,
        };
        let last = match which {
            Try::Last { name } => Some(name),
            _ => None,
        };
        if missing && last.is_none() {
            self.process_over(failed.process_id).await?;
            return Ok(Next::Missing);
        }
        let passes = matches!(&failed.why, Unstarted::Agent(error) if starts_again(error));
        if first && there && !signed_out && passes {
            self.process_over(failed.process_id).await?;
            return Ok(Next::Again);
        }
        let gone = last.filter(|_| missing);
        if let (Some(_), Some(model)) = (gone, model) {
            self.agents.model_gone(&connecting.account, model).await;
        }
        let summary = if !there {
            folder_gone(&folder)
        } else if signed_out {
            SIGN_IN_ENDED.to_owned()
        } else if let Some(name) = gone {
            model_gone(name, self.times.model_wait.within)
        } else {
            match &failed.why {
                // Whose copy to put right: Althar's, unless this launch drives the person's own.
                Unstarted::Agent(error) => {
                    let bundled = agent.source == althar_agents::registry::Source::Bundled;
                    agent_said(error, bundled && !failed.own_copy)
                }
                other => redact(&other.reason(&agent.name)),
            }
        };
        self.never_started(connecting, failed.process_id, &reason, &summary)
            .await?;
        let model = connecting.model.clone();
        Ok(Next::Over(
            SessionFailed {
                agent_id: agent.id.clone(),
                reason,
                summary,
                model_gone: model.clone().filter(|_| gone.is_some()),
                // Refused its model, whether Althar knew it listed lately or not: handing on goes past it.
                model_refused: model.filter(|_| !signed_out && refused),
                ..SessionFailed::default()
            }
            .into(),
        ))
    }

    /// The process a try was started as is over: how isn't known.
    async fn process_over(&self, process_id: Option<String>) -> Result<(), ActError> {
        let Some(id) = process_id else {
            return Ok(());
        };
        let kept = self.ledger.write(None, move |writing| {
            Ok::<_, ActError>(process_unknown(writing, &id)?)
        });
        kept.await
    }

    async fn never_took(
        &self,
        connecting: &Connecting,
        process_id: Option<String>,
        payload: althar_record::json::Json,
    ) -> Result<(), ActError> {
        let (keeper, session) = (self.keeper.clone(), connecting.session_id.clone());
        let project = connecting.thread().project_id().to_owned();
        let kept = self.ledger.write(None, move |writing| {
            if let Some(id) = &process_id {
                process_unknown(writing, id)?;
            }
            keeper.failed(writing, &project, &session, payload)
        });
        kept.await
    }

    /// Records that its session never started, and says in the thread why nothing happened, as well as to the call that
    /// asked: with what it was started on, as Try again starts it so again.
    async fn never_started(
        &self,
        connecting: &Connecting,
        process_id: Option<String>,
        reason: &str,
        summary: &str,
    ) -> Result<(), ActError> {
        let agent = &connecting.agent;
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "title" => format!("{} couldn't start.", agent.name),
            "description" if (!summary.is_empty()).then(|| summary.to_owned()),
            "startFailed" => fields! {
                "agentId" => agent.id.clone(),
                "model" => connecting.model.clone(),
                "effort" => connecting.effort.clone(),
            },
        };
        let (keeper, at) = (self.keeper.clone(), at_of(connecting));
        let payload = fields! { "reason" => reason.to_owned() };
        let kept = self.ledger.write(None, move |writing| {
            if let Some(id) = &process_id {
                process_unknown(writing, id)?;
            }
            let session = at.session_id.as_deref().unwrap_or_default();
            keeper.failed(writing, &at.project_id, session, payload)?;
            add_item(writing, &at, &content)?;
            Ok::<_, ActError>(())
        });
        kept.await
    }

    /// A start that failed before its session was recorded: said in the thread, in `words`, as a start that failed, with what it
    /// was started on, so what waits for it shows as unsent and Try again starts it so again.
    pub(super) async fn say_unstarted(&self, asked: &Asked, words: String) {
        let agent = self.agents.agent(&asked.agent_id);
        let name = agent.map_or_else(|_| asked.agent_id.clone(), |agent| agent.name.clone());
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "title" => format!("{name} couldn't start."),
            "description" if (!words.is_empty()).then_some(words),
            "startFailed" => althar_record::fields! {
                "agentId" => asked.agent_id.clone(),
                "model" => asked.model.clone(),
                "effort" => asked.effort.clone(),
            },
        };
        let thread = asked.thread_id.clone();
        let kept = self.ledger.write(None, move |writing| {
            let project: Option<String> = writing.read(|connection| {
                let project = "SELECT project_id FROM threads WHERE id = ?1";
                Ok::<_, ActError>(first(connection, project, [&thread], |row| row.get(0))?)
            })?;
            let Some(project_id) = project else {
                return Ok(());
            };
            let at = At {
                project_id,
                thread_id: thread,
                session_id: None,
                delivery_id: None,
            };
            add_item(writing, &at, &content).map(drop)
        });
        let kept: Result<(), ActError> = kept.await;
        if let Err(error) = kept {
            tracing::warn!(%error, "Could not say a start failed");
        }
    }

    /// Says something of a start in its thread. One that couldn't be is only logged: the start goes on.
    pub(super) async fn notice(
        &self,
        connecting: &Connecting,
        severity: &'static str,
        title: String,
        description: Option<String>,
    ) {
        let at = at_of(connecting);
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => severity,
            "title" => title,
            "description" if description,
        };
        let kept = self
            .ledger
            .write(None, move |writing| add_item(writing, &at, &content));
        if let Err(error) = kept.await {
            tracing::warn!(%error, "A start couldn't say something in its thread");
        }
    }
}

/// What a start that was made as often as it is says, should it still not say why.
const NOT_STARTED: &str = "The agent couldn't start.";

pub(super) fn at_of(connecting: &Connecting) -> At {
    let thread = connecting.thread();
    At {
        project_id: thread.project_id().to_owned(),
        thread_id: thread.thread_id().to_owned(),
        session_id: Some(connecting.session_id.clone()),
        delivery_id: None,
    }
}
