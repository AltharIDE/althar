//! One session with an agent: one turn at a time, its options and mode, and what is said to it (docs/architecture/03).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{Listeners, Listening, Queue};
use serde_json::json;
use tokio::sync::{mpsc, watch};

use super::client::{Client, Inbound};
use super::events::{ConfigOption, OptionKind, SessionEvent};
use super::prompt::{PromptPart, carried_refusal, prompt_blocks};
use super::start::{Abilities, Refusals, options_in};
use super::steering::{STEER, steered_in};
use crate::failures::{
    AgentError, AgentExited, AgentRequestFailed, Classified, Failure, OptionUnavailable,
    TurnInProgress,
};
use crate::json::Texts;

/// What a turn tells whoever reads it.
pub(super) type Told = mpsc::UnboundedSender<Result<SessionEvent, AgentError>>;

/// A turn as it runs.
pub(super) struct Running {
    pub(super) told: Told,
    /// Let go of as it ends.
    pub(super) done: watch::Sender<()>,
    /// A stopping rejection or coordinator denial to explain at the next turn boundary.
    pub(super) resume_with: Option<String>,
    pub(super) refused_because: Option<String>,
    /// The last refusal with nothing done since, as the person reads it: why the turn ended, where the agent ended it
    /// then.
    pub(super) refusal: Option<String>,
    /// A rejection that stopped the turn was among those explained.
    pub(super) stopped_by_refusal: bool,
    pub(super) resumes: u32,
    pub(super) cancelled: bool,
    pub(super) failure: Option<Classified>,
    /// Althar refused one of its calls in this turn.
    pub(super) refused: bool,
    /// The agent said something to the person in this turn.
    pub(super) spoke: bool,
    /// The agent was asked to carry on after a refusal that ended its turn: where it ends again with nothing said, the
    /// thread says so.
    pub(super) recovering: bool,
}

impl Running {
    fn new(told: Told) -> Self {
        Self {
            told,
            done: watch::Sender::new(()),
            resume_with: None,
            refused_because: None,
            refusal: None,
            stopped_by_refusal: false,
            resumes: 0,
            cancelled: false,
            failure: None,
            refused: false,
            spoke: false,
            recovering: false,
        }
    }

    pub(super) fn tell(&self, event: SessionEvent) {
        // No one may be reading it any more: it is read to its own end all the same.
        let _ = self.told.send(Ok(event));
    }
}

/// How a session stands.
#[derive(Default)]
pub(super) struct Standing {
    pub(super) options: Vec<ConfigOption>,
    pub(super) mode: String,
    pub(super) turn: Option<Running>,
    /// A refusal kept for the next prompt (`Refusals::WithNext`).
    pub(super) carried: Option<String>,
    /// Why the agent's work on its worker didn't come back as its last turn ended: said once, until it does.
    pub(super) unsynced: Option<String>,
    /// A held option the agent moved and Althar couldn't set back, as it is said: the session no longer asks as it was
    /// started to, so its turn is stopped and it takes no more prompts. A new one is held from its start.
    pub(super) unheld: Option<String>,
}

/// What of a session the client puts things in and its reader takes them from.
pub(super) struct SessionState {
    pub(super) inbox: Queue<Inbound>,
    pub(super) between: Listeners<SessionEvent>,
    standing: Mutex<Standing>,
}

impl SessionState {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            inbox: Queue::unbounded(),
            between: Listeners::new(),
            standing: Mutex::default(),
        })
    }

    pub(super) fn standing(&self) -> MutexGuard<'_, Standing> {
        self.standing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn set(&self, options: Vec<ConfigOption>, mode: String) {
        let mut standing = self.standing();
        standing.options = options;
        standing.mode = mode;
    }

    /// The option the agent's mode is, where it has one.
    pub(super) fn mode_option(&self, id: Option<&str>) -> Option<ConfigOption> {
        mode_option_of(&self.standing().options, id).cloned()
    }

    /// Ends the session: nothing more is read, and whoever reads a turn of it hears that it is over.
    pub(super) fn over(&self) {
        self.inbox.close();
        self.inbox.clear();
        if let Some(turn) = self.standing().turn.take() {
            let _ = turn.told.send(Err(AgentError::Exited(AgentExited {
                code: None,
                signal: None,
                stderr: String::new(),
                reason: Some("Its session was closed.".to_owned()),
            })));
        }
    }
}

pub(super) fn mode_option_of<'a>(
    all: &'a [ConfigOption],
    id: Option<&str>,
) -> Option<&'a ConfigOption> {
    all.iter().find(|option| match id {
        None => option.category.as_deref() == Some("mode"),
        Some(id) => option.id == id,
    })
}

/// What a session was started with, for as long as it lasts.
pub(super) struct Kept {
    pub(super) id: String,
    pub(super) mode_option_id: Option<String>,
    /// What its mode is called where it is held.
    pub(super) mode_key: String,
    /// Its mode, where it is held by the agent's legacy modes.
    pub(super) held_mode: Option<String>,
    pub(super) held: Texts,
    pub(super) refusals: Refusals,
    pub(super) abilities: Abilities,
}

impl Kept {
    /// Each held option the agent offers that isn't where it is held, as it now says.
    pub(super) fn loose(&self, all: &[ConfigOption]) -> Vec<(String, String)> {
        let moved = |(id, value): &(&str, &str)| {
            let option = all.iter().find(|option| option.id == *id);
            option.is_some_and(|option| option.current_value.said() != *value)
        };
        let loose = self.held.iter().filter(moved);
        loose
            .map(|(id, value)| (id.to_owned(), value.to_owned()))
            .collect()
    }
}

/// A session with an agent. Let go of without being closed, it is closed all the same.
pub struct Session {
    pub(super) client: Arc<Client>,
    pub(super) state: Arc<SessionState>,
    pub(super) kept: Arc<Kept>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.client
            .release(&self.kept.id, self.kept.abilities.closes);
    }
}

impl Session {
    pub(super) fn new(client: Arc<Client>, state: Arc<SessionState>, kept: Arc<Kept>) -> Self {
        Self {
            client,
            state,
            kept,
        }
    }

    /// Its id, as the agent calls it.
    pub fn id(&self) -> &str {
        &self.kept.id
    }

    /// Its config options as last reported.
    pub fn options(&self) -> Vec<ConfigOption> {
        self.state.standing().options.clone()
    }

    /// The mode it is in, as last set or reported.
    pub fn mode(&self) -> String {
        self.state.standing().mode.clone()
    }

    /// Updates that arrive between turns, such as the agent changing its own mode, from now on.
    pub fn events(&self) -> Listening<SessionEvent> {
        self.state.between.listen()
    }

    /// Sends a prompt and gives the turn, which has started once this returns and can be interrupted. One turn runs at a
    /// time: a prompt while one is running fails with `TurnInProgress`. A turn is read to its own end even if whoever
    /// reads it stops early, so nothing it says reaches a later turn. Images, files and folders go after the text, in
    /// their order (`prompt_blocks`); an image only to an agent that takes them (`AgentInfo::images`): the caller says
    /// what became of any it can't.
    pub fn prompt(&self, text: &str, parts: &[PromptPart]) -> Result<Turn, AgentError> {
        let (told, turn) = mpsc::unbounded_channel();
        let carried = {
            let mut standing = self.state.standing();
            if let Some(moved) = &standing.unheld {
                return Err(AgentError::RequestFailed(AgentRequestFailed {
                    method: "session/set_config_option".to_owned(),
                    failure: Failure::Unknown,
                    message: moved.clone(),
                    resets_at: None,
                    raw: None,
                }));
            }
            if standing.turn.is_some() {
                return Err(AgentError::TurnInProgress(TurnInProgress {
                    session_id: self.kept.id.clone(),
                }));
            }
            standing.turn = Some(Running::new(told));
            standing.carried.take()
        };
        self.client.turn_begins(&self.kept.id);
        match carried {
            Some(said) => send(self, &carried_refusal(&said, text), parts),
            None => send(self, text, parts),
        }
        Ok(Turn(turn))
    }

    /// Says this in the turn running, without stopping it, where the agent takes words steered into a turn
    /// (`AgentInfo::steering`): true once it has them, and the turn goes on to answer them before it ends; false where no
    /// turn of Althar's runs, the agent doesn't steer, or it says no turn could take them now, as when the turn ended
    /// first. False, nothing was said, and the caller says it as a prompt of its own.
    pub async fn steer(&self, text: &str, parts: &[PromptPart]) -> Result<bool, AgentError> {
        let takes = {
            let standing = self.state.standing();
            // Only into a turn of Althar's, and never one stopping.
            let runs = standing.turn.as_ref().is_some_and(|turn| !turn.cancelled);
            self.kept.abilities.steering && standing.unheld.is_none() && runs
        };
        if !takes {
            return Ok(false);
        }
        let prompt = prompt_blocks(text, parts, self.kept.abilities.takes);
        // The agent is asked to keep the words where it has no turn to take them, rather than start one of its own, so a
        // turn's end it hears first leaves them unsaid, for the caller.
        let meta = json!({ "steering": { "idleBehavior": "promptRequired" } });
        let params = json!({ "sessionId": self.kept.id, "prompt": prompt, "_meta": meta });
        Ok(steered_in(&self.client.call(STEER, params).await?))
    }

    /// Asks the agent to stop the current turn; the turn then ends with `cancelled`.
    pub async fn cancel(&self) -> Result<(), AgentError> {
        cancel(&self.client, &self.state, &self.kept.id).await
    }

    /// Cancels the current turn, if there is one, and waits until it has ended. The start of interrupt-and-continue.
    pub async fn interrupt(&self) -> Result<(), AgentError> {
        let done = {
            let standing = self.state.standing();
            standing.turn.as_ref().map(|turn| turn.done.subscribe())
        };
        let Some(mut done) = done else { return Ok(()) };
        self.cancel().await?;
        // Nothing is ever sent: the turn's end lets go of it.
        let _ = done.changed().await;
        Ok(())
    }

    /// Sets a config option, such as the model, and gives every option as the agent now reports it.
    pub async fn set_option(&self, id: &str, value: &str) -> Result<Vec<ConfigOption>, AgentError> {
        set_option(&self.client, &self.state, &self.kept, id, value).await
    }

    pub(super) async fn set_mode(&self, mode: &str) -> Result<(), AgentError> {
        let params = json!({ "sessionId": self.kept.id, "modeId": mode });
        self.client.call("session/set_mode", params).await?;
        mode.clone_into(&mut self.state.standing().mode);
        Ok(())
    }

    /// Stops a command it left running; whether there was one to stop. Closing the session stops them all.
    pub async fn stop_background(&self, id: &str) -> Result<bool, AgentError> {
        self.client.stop_background(&self.kept.id, id).await
    }

    /// Closes it: what it left running is stopped, and the agent told.
    pub async fn close(self) {
        let releasing = self
            .client
            .release(&self.kept.id, self.kept.abilities.closes);
        if let Some(releasing) = releasing {
            releasing.over().await;
        }
    }
}

/// Sends a prompt; how it ends arrives in the inbox, after every update it produced.
pub(super) fn send(session: &Session, text: &str, parts: &[PromptPart]) {
    send_in(&session.client, &session.kept, text, parts);
}

pub(super) fn send_in(client: &Arc<Client>, kept: &Kept, text: &str, parts: &[PromptPart]) {
    let prompt = prompt_blocks(text, parts, kept.abilities.takes);
    let params = json!({ "sessionId": kept.id, "prompt": prompt });
    let (here, id) = (client.clone(), kept.id.clone());
    client.rpc.request("session/prompt", params, move |answer| {
        here.receive(
            &id,
            match answer {
                Ok(answer) => Inbound::Stopped(answer),
                Err(cause) => Inbound::PromptFailed(cause),
            },
        );
    });
}

pub(super) async fn cancel(
    client: &Client,
    state: &SessionState,
    id: &str,
) -> Result<(), AgentError> {
    if let Some(turn) = &mut state.standing().turn {
        turn.cancelled = true;
    }
    let told = client
        .rpc
        .notify("session/cancel", json!({ "sessionId": id }));
    if let Err(cause) = told {
        return Err(client.failure("session/cancel", cause).await);
    }
    client.let_go(id);
    Ok(())
}

pub(super) async fn set_option(
    client: &Client,
    state: &SessionState,
    kept: &Kept,
    id: &str,
    value: &str,
) -> Result<Vec<ConfigOption>, AgentError> {
    let available = {
        let standing = state.standing();
        let option = standing.options.iter().find(|option| option.id == id);
        let refuses = |option: &ConfigOption| {
            option.kind == OptionKind::Select && !option.values.iter().any(|one| one == value)
        };
        match option {
            Some(option) if refuses(option) => Some(option.values.clone()),
            Some(_) => None,
            None => Some(Vec::new()),
        }
    };
    if let Some(available) = available {
        return Err(AgentError::OptionUnavailable(OptionUnavailable {
            config_id: id.to_owned(),
            value: value.to_owned(),
            available,
        }));
    }
    let params = json!({ "sessionId": kept.id, "configId": id, "value": value });
    let answer = client.call("session/set_config_option", params).await?;
    let updated = options_in(&answer);
    let mut standing = state.standing();
    if let Some(mode) = mode_option_of(&updated, kept.mode_option_id.as_deref()) {
        standing.mode = mode.current_value.said();
    }
    standing.options.clone_from(&updated);
    Ok(updated)
}

/// A turn, as the agent says it, ending with `TurnEnded` or why it failed.
#[derive(Debug)]
pub struct Turn(mpsc::UnboundedReceiver<Result<SessionEvent, AgentError>>);

impl Turn {
    /// What comes next; none once it has ended.
    pub async fn next(&mut self) -> Option<Result<SessionEvent, AgentError>> {
        self.0.recv().await
    }

    /// All that is still to come of it, once it has ended.
    pub async fn rest(&mut self) -> Result<Vec<SessionEvent>, AgentError> {
        let mut events = Vec::new();
        while let Some(event) = self.next().await {
            events.push(event?);
        }
        Ok(events)
    }
}
