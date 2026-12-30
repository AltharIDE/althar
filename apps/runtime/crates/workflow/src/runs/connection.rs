//! A step whose agent can't reach its service (`unavailable`, `reconnecting`, `holdForConnection` and `stopsHere`,
//! packages/runtime/src/workflow/runs/capacity.ts, and `backOnline`, recovery.ts there; ADR-060). Where the service doesn't
//! answer, the computer offline or the service out of reach, the step waits for the connection, however long that takes, and
//! none of it counts. Where it answers, the step is tried again after a pause that grows; once those are spent, it needs the
//! person, with what the service said. A reason on this computer, which no retry helps, stops it at once (DEV-285).

use std::collections::HashSet;
use std::sync::PoisonError;
use std::time::Duration;

use althar_domain::{AggregateType, NodeAttemptState};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{fields, set};
use althar_rt_place::agents::installs::start_cause::diagnose;
use althar_rt_place::connections::services::{EVERY, PAUSES};
use althar_rt_store::cards::touch_card;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::capacity::OnStep;
use super::service::{Inner, Runs};
use super::watching::step_on;

/// A pause before a step tries its service again, as a thread says it.
fn pause_words(pause: Duration) -> String {
    let seconds = pause.as_secs_f64().round() as i64;
    if seconds < 60 {
        return format!("{seconds} seconds");
    }
    match (seconds as f64 / 60.0).round() as i64 {
        1 => "a minute".to_owned(),
        minutes => format!("{minutes} minutes"),
    }
}

/// How often in a row the service failed a step's agent, as the step keeps it.
pub(super) fn tries_of(kept: Option<&Json>) -> i64 {
    match kept.and_then(|kept| kept.get("tries")) {
        Some(Json::Number(tries)) => *tries as i64,
        _ => 0,
    }
}

/// How long a step waits for its service, and what it says of it.
struct ServiceHold {
    until: String,
    offline: bool,
    tries: i64,
    failure: Option<String>,
}

/// What came of looking for a reason on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Here {
    /// The step stopped for one now.
    Stopped,
    /// It was stopped, or moved on, meanwhile: the agent's warning and its turn's end both look into one failure.
    Already,
    /// Nothing here is the cause.
    No,
}

fn revision_of(connection: &Connection, attempt: &str) -> Result<Option<i64>, ReadError> {
    let revision = "SELECT revision FROM node_attempts WHERE id = ?1";
    first(connection, revision, [attempt], |row| row.get(0))
}

impl Inner {
    /// Whether an agent's service answers now: never while the computer is offline.
    pub(super) async fn service_answers(&self, agent_id: &str) -> bool {
        let agent = self.agents.base.agents.find(agent_id);
        let service = agent.as_ref().and_then(|agent| agent.service.as_ref());
        let url = service.map(|service| service.url.as_str());
        self.services.answers(url).await
    }

    /// Its service's name, where the registry names one: none where it depends on the provider the person picks.
    fn service_name(&self, agent_id: &str) -> Option<String> {
        let agent = self.agents.base.agents.find(agent_id)?;
        Some(agent.service.as_ref()?.name.clone())
    }

    /// Holds a step for the connection, as a usage limit holds one for its reset: it gives up its place among the agents at
    /// work here, and asks for one again as it carries on. False where the step isn't running any more.
    async fn holds_for_connection(
        &self,
        on: &OnStep,
        (agent_id, account_id): (&str, Option<&str>),
        held: ServiceHold,
    ) -> Result<bool, ActError> {
        let service = match self.service_name(agent_id) {
            Some(service) => service,
            None => {
                let agent = self.limits().named(agent_id, None, None).await?.agent;
                format!("{agent}'s service")
            }
        };
        let model = self.model_on_step(&on.run, on.step, agent_id).await?;
        let title = match held.offline {
            true => format!("Lost the connection to {service}."),
            false => {
                let pause = usize::try_from(held.tries - 1).ok();
                let pause = pause.and_then(|tried| PAUSES.get(tried).copied());
                let pause = pause_words(pause.unwrap_or(EVERY));
                format!("{service} failed. Trying again in {pause}.")
            }
        };
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "description" if held.failure.clone(),
        };
        let hold = fields! {
            "heldFor" => agent_id,
            "until" => &held.until,
            "account" => account_id,
            "model" => model,
            "offline" => held.offline,
            "tries" => held.tries,
            "service" => service,
            "failure" => held.failure,
        };
        let payload = fields! {
            "reason" => "agent_unavailable",
            "agentId" => agent_id,
            "until" => held.until,
            "offline" => held.offline,
        };
        let (run, attempt) = (on.run.clone(), on.attempt.id.clone());
        let system = self.instance.system_id.clone();
        let done = self.write(move |writing| {
            if run.state_of(writing, &attempt)?.as_deref() != Some("running")
                || !run.reads_going(writing)?
            {
                return Ok(false);
            }
            let waits = Move {
                to: NodeAttemptState::Held,
                set: set!("node_attempts";
                    "hold_reason" => "agent_unavailable".to_owned(),
                    "output" => hold.text(),
                ),
                by: "runCapacity.holdForConnection",
            };
            let revision = move_attempt(writing, &attempt, waits)?;
            let of = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            run.record(writing, &system, of, ("node_attempt.held", payload))?;
            run.say(writing, &said)?;
            touch_card(writing, &run.task)?;
            Ok(true)
        });
        let done = done.await?;
        if done {
            self.holds_changed.offer(());
        }
        Ok(done)
    }

    /// Whether a step whose agent seemed to fail at its service failed for a reason on this computer instead: a file where it
    /// reads a folder, settings that don't parse. Then it needs the person, or the coordinator for them, with that reason, and
    /// isn't retried.
    async fn stops_here(&self, on: &OnStep, agent_id: &str, said: &str) -> Result<Here, ActError> {
        let revision = || {
            let attempt = on.attempt.id.clone();
            self.read(move |connection| revision_of(connection, &attempt))
        };
        let before = revision().await?;
        let (base, accounts) = (&self.agents.base, &self.agents.accounts);
        let Some(local) = diagnose(base, accounts, &on.run.task, agent_id, said).await else {
            return Ok(Here::No);
        };
        // Looking takes a while: a step that moved on meanwhile, held and carried on with the cause gone, isn't stopped for
        // the turn that failed before.
        if revision().await? != before {
            return Ok(Here::Already);
        }
        let cause = fields! { "key" => local.key, "path" if local.path };
        let asks = on.asks(Some(agent_id), "local_cause", Some(&local.words));
        let asks = asks.with("cause", cause);
        let stopped = self.stuck(&on.run, Some(&on.attempt.id), asks).await?;
        Ok(if stopped {
            Here::Stopped
        } else {
            Here::Already
        })
    }

    /// A step's turn failed on its connection or its service: it waits for the one, or a while for the other, or needs the
    /// person once it was tried as often as it is.
    pub(super) async fn unavailable(
        &self,
        on: &OnStep,
        (agent_id, account_id): (&str, Option<&str>),
        failure: Option<&str>,
    ) -> Result<(), ActError> {
        if self
            .stops_here(on, agent_id, failure.unwrap_or_default())
            .await?
            != Here::No
        {
            return Ok(());
        }
        let answers = self.service_answers(agent_id).await;
        let tries = tries_of(on.kept().as_ref());
        let pause = usize::try_from(tries)
            .ok()
            .and_then(|tried| PAUSES.get(tried));
        let pause = match (answers, pause) {
            (true, None) => {
                let asks = on.asks(Some(agent_id), "transient", failure);
                let asks = asks.with_some("service", self.service_name(agent_id));
                self.stuck(&on.run, Some(&on.attempt.id), asks).await?;
                return Ok(());
            }
            (true, Some(pause)) => pause.as_millis() as i64,
            (false, _) => 0,
        };
        let held = ServiceHold {
            until: iso_of_millis(self.now_millis() + pause),
            offline: !answers,
            tries: if answers { tries + 1 } else { tries },
            failure: failure.map(str::to_owned),
        };
        self.holds_for_connection(on, (agent_id, account_id), held)
            .await
            .map(drop)
    }

    /// Whether a step is still held for its service, and waits on it a while more, offline as far as its agent sees.
    pub(super) async fn waits_for_service(
        &self,
        (task_id, attempt_id): (&str, &str),
        mut hold: Json,
    ) -> Result<(), ActError> {
        let was_offline = hold.get("offline") == Some(&Json::Bool(true));
        let (task, attempt) = (task_id.to_owned(), attempt_id.to_owned());
        self.write(move |writing| {
            let still = writing.read(|connection| {
                let still = "SELECT 1 FROM node_attempts WHERE id = ?1 AND state = 'held' AND hold_reason = 'agent_unavailable'";
                first(connection, still, [&attempt], |_| Ok(())).map_err(ActError::from)
            })?;
            if still.is_none() {
                return Ok(());
            }
            let until = iso_of_millis(writing.millis() + EVERY.as_millis() as i64);
            hold.set_before("until", until, &[]);
            hold.set_before("offline", true, &[]);
            writing.change(&attempt, &set!("node_attempts"; "output" => hold.text()))?;
            // It waits for the connection now, rather than for a try again: its card says so.
            match was_offline {
                true => Ok(()),
                false => touch_card(writing, &task),
            }
        })
        .await
    }
}

/// The threads whose agent's warning is looked into, each once at a time, however that ends.
struct Looking<'a> {
    inner: &'a Inner,
    thread_id: &'a str,
}

impl Inner {
    fn looked(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.looking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn looks_into<'a>(&'a self, thread_id: &'a str) -> Option<Looking<'a>> {
        let first = self.looked().insert(thread_id.to_owned());
        first.then_some(Looking {
            inner: self,
            thread_id,
        })
    }
}

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        self.inner.looked().remove(self.thread_id);
    }
}

impl Runs {
    /// A step's agent says it is trying its service again, in the middle of its turn. Where the service answers, its own retry
    /// may get through, and it is left to it. Where it doesn't, the step waits for the connection now, and the turn that would
    /// only wait on it, or fail, is stopped: Codex, offline, waits for the network without ending its turn, and Claude Code
    /// tries for three minutes before it gives up.
    pub(super) fn reconnecting(&self, thread_id: &str, said: &str) {
        let (runs, thread, said) = (self.clone(), thread_id.to_owned(), said.to_owned());
        let looks = async move {
            let Some(_looking) = runs.0.looks_into(&thread) else {
                return;
            };
            if let Err(error) = runs.0.looks_into_warning(&thread, &said).await {
                tracing::warn!(%error, "Could not look into a step’s connection");
            }
        };
        drop((self.0.background).fork("Runs.reconnecting", &self.0.scope, looks));
    }
}

impl Inner {
    async fn looks_into_warning(&self, thread_id: &str, said: &str) -> Result<(), ActError> {
        let thread = thread_id.to_owned();
        let on = self.read(move |connection| step_on(connection, &thread));
        let (Some(on), Some(live)) = (on.await?, self.sessions.on(thread_id)) else {
            return Ok(());
        };
        let (agent_id, account_id) = (live.agent.id.as_str(), live.account.id.as_str());
        // Retrying what fails on this computer, as Codex does five times a turn, never helps: the step stops for it. Its turn
        // is stopped only where this stopped the step: one stopped meanwhile, as its turn ended, is left as it is.
        let stops = match self.stops_here(&on, agent_id, said).await? {
            Here::Already => return Ok(()),
            Here::Stopped => true,
            Here::No => {
                if self.service_answers(agent_id).await {
                    return Ok(());
                }
                let held = ServiceHold {
                    until: iso_of_millis(self.now_millis()),
                    offline: true,
                    tries: tries_of(on.kept().as_ref()),
                    failure: Some(said.to_owned()),
                };
                let on_it = (agent_id, Some(account_id));
                self.holds_for_connection(&on, on_it, held).await?
            }
        };
        if stops {
            let by = Some(TurnStopper::Connection);
            if let Err(error) = self.sessions.interrupt(thread_id, by, false).await {
                tracing::debug!(%error, thread = thread_id, "A turn that waits on its service wasn't stopped");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_a_pause_as_a_thread_does() {
        let says = |seconds| pause_words(Duration::from_secs(seconds));
        assert_eq!(says(15), "15 seconds");
        assert_eq!(says(60), "a minute");
        assert_eq!(says(240), "4 minutes");
    }
}
