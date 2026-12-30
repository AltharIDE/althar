//! The commands agents leave running past the call that started them (`makeBackgroundCommands`, packages/runtime/src/
//! sessions/backgroundCommands.ts): told to the windows, looked at for where each answers, and stopped, cleared and read as
//! the person asks. What an agent says of them is heard in `hearing`.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use althar_agents::registry::Source;
use althar_kit::background::Loop;
use althar_kit::machine::ports::{Found, holding, port_for, ports_below, tree_of_command};
use althar_record::Cause;
use althar_rt_place::launches::printed::uncoloured;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::ActError;
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::ReadError;

use super::Core;
use super::left_running::{LeftRunning, address_of, serving_at, tail_of};
use super::running::{Running, stop_left};
use super::service::Sessions;
use super::start_words::agent_said;
use crate::state::limits::{BASELINE_WITHIN, PORTS_EVERY, SERVING_EVERY, SERVING_TRIES};

/// What the person is told where the agent says nothing to being asked to stop one.
const UNANSWERED: &str = "The agent didn’t answer.";
/// And where it says it stopped nothing, and what it left may run still.
const NOT_STOPPED: &str = "The agent didn’t stop it. It may still be running.";

/// What one has printed: its file, where the agent says, else what came on its tool call.
pub(super) async fn printed_by(left: &LeftRunning) -> String {
    let Some(path) = left.output_path.clone() else {
        return left.printed.clone();
    };
    on_disk(move || tail_of(Path::new(&path)))
        .await
        .unwrap_or_default()
}

/// The port of an address one answers at, where it names one.
fn port_in(url: &str) -> Option<u16> {
    let (_, rest) = url.split_once("//")?;
    let host = rest.split('/').next()?;
    host.rsplit_once(':')?.1.parse().ok()
}

impl Running {
    fn left_command(&self, id: &str) -> Option<LeftRunning> {
        let now = self.now();
        now.background.iter().find(|left| left.id == id).cloned()
    }

    /// Its agent's process, where it has one of its own.
    fn agent_pid(&self) -> Option<u32> {
        self.process.as_ref().map(|process| process.pid)
    }
}

impl Core {
    /// Tells watching clients what a session has left running, whole.
    pub(super) fn tell_background(&self, running: &Running) {
        let background = running
            .now()
            .background
            .iter()
            .map(LeftRunning::shown)
            .collect();
        self.live.tell(LiveEvent::Background {
            thread_id: running.thread_id().to_owned(),
            background,
        });
    }

    /// Reads where the agent's tree listens as its turn begins. The turn waits for it, a moment, before the prompt goes: a
    /// server it starts must not be in what listened before. Bounded, for a lookup that hangs.
    pub(super) async fn note_listening(&self, running: &Running) {
        let agent: Vec<u32> = running.agent_pid().into_iter().collect();
        let ports = tokio::select! {
            ports = ports_below(self.spawner.as_ref(), &agent) => ports,
            () = self.background.clock().sleep(BASELINE_WITHIN) => Vec::new(),
        };
        running.now().listening_before = Arc::new(ports.into_iter().collect());
    }

    /// The port one listens on, found from the processes it started: those holding the file its output goes to (Claude Code),
    /// whose tree is its own; else the agent's whole tree, where only one new port with no other command left without an
    /// address is taken as it (`port_for`). `known` is what the agent's tree listened on before the turn the command began in,
    /// not when it was reported: Codex reports one after the turn, by when a quiet server is already listening.
    async fn listening_port(
        &self,
        running: &Running,
        left: &LeftRunning,
        known: &BTreeSet<u16>,
    ) -> Option<u16> {
        let held = match &left.output_path {
            Some(path) => holding(self.spawner.as_ref(), path)
                .await
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let own = !held.is_empty();
        let roots = match own {
            true => held,
            false => running.agent_pid().into_iter().collect(),
        };
        let ports = ports_below(self.spawner.as_ref(), &roots).await;
        // Taken after the lookup, which others ran at the same time: a port is claimed by one only.
        let now = running.now();
        let others = || now.background.iter().filter(|other| other.id != left.id);
        port_for(&Found {
            ports,
            claimed: others()
                .filter_map(|other| port_in(other.url.as_deref()?))
                .collect(),
            own,
            known: known.clone(),
            rivals: others()
                .filter(|other| other.ended.is_none() && other.url.is_none())
                .count(),
        })
    }

    /// Reads what one prints, now and then, and where its processes listen, until what it prints says where it answers, it
    /// ends, or ten minutes go by. An address from a port stands until its output says another.
    pub(super) async fn watch_serving(
        &self,
        looping: &Loop,
        running: &Running,
        id: &str,
        known: &BTreeSet<u16>,
    ) {
        for tries in 0..SERVING_TRIES {
            let left = running.left_command(id);
            let Some(left) = left.filter(|left| left.ended.is_none()) else {
                return;
            };
            let printed = printed_by(&left).await;
            let looks = left.url.is_none()
                && serving_at(&printed).is_none()
                && tries % PORTS_EVERY == PORTS_EVERY - 1;
            let port = match looks {
                true => self.listening_port(running, &left, known).await,
                false => None,
            };
            let found = {
                let mut now = running.now();
                let going = |left: &&mut LeftRunning| left.id == id && left.ended.is_none();
                let Some(left) = now.background.iter_mut().find(going) else {
                    return;
                };
                let found = address_of(left, &printed, port);
                if let Some((url, inferred)) = &found {
                    left.url = Some(url.clone());
                    left.inferred = *inferred;
                }
                found
            };
            if let Some((_, inferred)) = found {
                self.tell_background(running);
                if !inferred {
                    return;
                }
            }
            looping.sleep(SERVING_EVERY).await;
        }
    }

    /// Stops one. The agent ends its shell only: what the shell started is stopped after it, whatever the agent answers, and
    /// where it doesn't answer in time. One the agent says it didn't stop stays in the list, unless it is known to have gone.
    async fn stop_command(&self, running: &Running, id: &str) -> Result<(), ActError> {
        let Some(left) = running.left_command(id) else {
            return Ok(());
        };
        // Ended by itself, there is nothing to stop. Gone already as the agent tells it, it goes from the list all the same.
        if left.ended.is_none() {
            let (path, agent) = (left.output_path.as_deref(), running.agent_pid());
            let tree = tree_of_command(self.spawner.as_ref(), path, agent).await;
            let stopped = tokio::select! {
                stopped = running.session.stop_background(id) => match stopped {
                    Ok(stopped) => Ok(stopped),
                    Err(error) => {
                        tracing::warn!(%error, "An agent did not stop what it left running");
                        Err(agent_said(&error, running.agent.source == Source::Bundled))
                    }
                },
                () = self.background.clock().sleep(self.times.stop_grace) => {
                    tracing::warn!(session = running.session_id, "An agent did not answer a stop of what it left running");
                    Err(UNANSWERED.to_owned())
                }
            };
            let gone = match &tree {
                Some(tree) => stop_left(tree).await,
                None => false,
            };
            let refused = match stopped {
                Ok(stopped) if stopped || gone => None,
                Ok(_) => Some(NOT_STOPPED.to_owned()),
                Err(words) => Some(words),
            };
            if let Some(words) = refused {
                let by = "AgentRequestFailed";
                return Err(ReadError::Refused { by, words }.into());
            }
        }
        running.now().background.retain(|left| left.id != id);
        self.tell_background(running);
        Ok(())
    }
}

impl Sessions {
    /// Stops a command a thread's agent left running, by the person or an agent of theirs: gone from what its session left
    /// running, whoever told it to. By work of its own, so a caller that gives up never leaves half of it running.
    pub async fn stop_background(&self, thread_id: &str, id: &str) -> Result<(), ActError> {
        let Some(running) = self.on(thread_id) else {
            return Ok(());
        };
        let (core, id) = (self.0.clone(), id.to_owned());
        let stop = Cause::carried(async move { core.stop_command(&running, &id).await });
        let stop = (self.0.background).fork("Sessions.stopBackground", &self.0.closing, stop);
        // Cut off only as the runtime closes, which stops all of it.
        stop.join().await.done().unwrap_or(Ok(()))
    }

    /// Takes one that has ended off the list.
    pub fn clear_background(&self, thread_id: &str, id: &str) {
        let Some(running) = self.on(thread_id) else {
            return;
        };
        let cleared = {
            let left = &mut running.now().background;
            let before = left.len();
            left.retain(|left| left.id != id || left.ended.is_none());
            left.len() < before
        };
        if cleared {
            self.0.tell_background(&running);
        }
    }

    /// What one has printed so far, as text.
    pub async fn background_output(&self, thread_id: &str, id: &str) -> Result<String, ActError> {
        let left = self
            .on(thread_id)
            .and_then(|running| running.left_command(id));
        let left = left.ok_or_else(|| ActError::not_found("background command", id))?;
        Ok(uncoloured(&printed_by(&left).await))
    }
}
