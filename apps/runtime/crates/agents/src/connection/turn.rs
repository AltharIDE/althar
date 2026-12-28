//! Reading what reaches a session, in order: each update passed to the turn it belongs to, and a turn ended once the
//! agent's work and what was refused in it have been seen to (docs/architecture/03, ADR-019).

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol_schema::v1::ToolCallStatus;
use althar_kit::js;
use serde_json::Value;

use super::client::{Answered, Client, Inbound};
use super::events::{SessionEvent, StoppedItself};
use super::normalize::{normalize, normalize_usage};
use super::session::{
    Kept, Running, Session, SessionState, Standing, cancel, mode_option_of, send_in, set_option,
};
use super::start::Refusals;
use crate::failures::{
    Classified, Failure, Severity, StructuredFailure, classify, structured_failure,
};

/// How many times one turn is resumed after rejections that stopped it, before it is left stopped.
const MAX_RESUMES: u32 = 3;

/// How long an agent that answers one request at a time may take to put back what it moved.
const RESTORED_WITHIN: Duration = Duration::from_secs(10);

/// The most of what was refused that is said at once, in JavaScript's units.
const EXPLAINED: usize = 8000;

/// What an agent is told when a refusal ended its turn with nothing said, and Althar has no reason of its own to give.
const SILENT_AFTER_REFUSAL: &str = "Althar's rules refused this call of yours, and your turn ended without a reply. Carry on without it, and tell the person.";

/// Reads a session's inbox for as long as it lasts. It reads everything, so a turn always reads to its own end.
pub(super) fn read(session: &Session) {
    let reader = Reader {
        client: session.client.clone(),
        state: session.state.clone(),
        kept: session.kept.clone(),
    };
    let client = &session.client;
    client
        .background
        .run("an agent's session", &client.work, |looping| async move {
            while let Ok(inbound) = looping.take(&reader.state.inbox).await {
                reader.heard(inbound).await;
            }
        });
}

struct Reader {
    client: Arc<Client>,
    state: Arc<SessionState>,
    kept: Arc<Kept>,
}

fn notice(severity: &str, title: String, description: Option<String>) -> SessionEvent {
    SessionEvent::Notice {
        severity: severity.to_owned(),
        title,
        description,
        server: None,
    }
}

impl Reader {
    async fn heard(&self, inbound: Inbound) {
        match inbound {
            Inbound::Update(update) => {
                for event in self.interpret(update).await {
                    self.deliver(event);
                }
            }
            Inbound::Event(event) => self.deliver(*event),
            Inbound::Answered(answered) => self.answered(*answered),
            Inbound::Stopped(answer) => self.stopped(&answer).await,
            Inbound::PromptFailed(cause) => {
                if self.state.standing().turn.is_none() {
                    return;
                }
                let error = self.client.failure("session/prompt", cause).await;
                if let Some(turn) = self.state.standing().turn.take() {
                    let _ = turn.told.send(Err(error));
                }
            }
        }
    }

    /// Does something to the turn running, where one is.
    fn turn(&self, change: impl FnOnce(&mut Running)) {
        if let Some(turn) = &mut self.state.standing().turn {
            change(turn);
        }
    }

    /// Passes an event to the current turn, or to whoever listens between turns.
    fn deliver(&self, event: SessionEvent) {
        let mut standing = self.state.standing();
        let Some(turn) = &mut standing.turn else {
            drop(standing);
            return self.state.between.tell(event);
        };
        match &event {
            SessionEvent::AgentMessage { .. } => turn.spoke = true,
            // A tool call done since it was carried on past a refusal: at work, as an action allowed says (below). A
            // stop after it is no longer the refusal's.
            SessionEvent::ToolCallUpdate(update)
                if update.status == Some(ToolCallStatus::Completed) =>
            {
                turn.resumes = 0;
                turn.refusal = None;
            }
            _ => {}
        }
        turn.tell(event);
    }

    /// A permission request answered: what its turn has to know of it, then the event.
    fn answered(&self, answered: Answered) {
        self.turn(|turn| {
            turn.refused_because = answered.refused_because.or(turn.refused_because.take());
            turn.refusal = answered.refusal.or(turn.refusal.take());
            // Allowed something since it was last carried on past a refusal, it is at work: what it is carried on past
            // counts afresh, so only a run of refusals with nothing done between leaves its turn stopped. A stop after it
            // is no longer the refusal's either.
            if answered.allowed {
                turn.resumes = 0;
                turn.refusal = None;
            } else {
                turn.refused = true;
            }
            if let Some(why) = answered.resume_with {
                let before = turn.resume_with.take();
                let all = before.map_or(why.clone(), |before| format!("{before}\n{why}"));
                turn.resume_with = Some(js::slice_to(&all, EXPLAINED).to_owned());
                turn.stopped_by_refusal |= answered.stops;
            }
        });
        self.deliver(answered.event);
    }

    /// What an update means here: the mode it changes, and a failure the agent reported in structured form.
    async fn interpret(&self, update: Value) -> Vec<SessionEvent> {
        // ACP's own way of saying so is its session's info, which says nothing else Althar knows.
        let info =
            update.get("sessionUpdate").and_then(Value::as_str) == Some("session_info_update");
        let reported = update.get("_meta").filter(|_| info);
        let reported = reported.and_then(|meta| structured_failure(meta, &self.client.now()));
        if let Some(StructuredFailure {
            severity,
            classified,
            connection_lost,
        }) = reported
        {
            if severity == Severity::Error {
                self.turn(|turn| turn.failure = Some(classified.clone()));
            }
            return vec![SessionEvent::AgentFailure {
                severity,
                classified,
                connection_lost: connection_lost.then_some(true),
            }];
        }
        let event = normalize(update);
        match &event {
            SessionEvent::AgentMessage { text, .. } => {
                self.failed_in_text(text);
                vec![event]
            }
            SessionEvent::OptionsChanged { options } => {
                self.state.standing().options.clone_from(options);
                let moved = self.kept.loose(options);
                let mut events = vec![event];
                self.options_changed(moved, &mut events).await;
                events
            }
            SessionEvent::ModeChanged { mode_id, .. } => {
                let mode = mode_id.clone();
                self.mode_changed(mode, event).await
            }
            _ => vec![event],
        }
    }

    /// A failure an agent says as a message, its turn ending as if done: the turn fails with it, as with an error.
    fn failed_in_text(&self, text: &str) {
        let start = self.client.fails_in_text.as_deref();
        let Some(said) = start.and_then(|start| text.strip_prefix(start)) else {
            return;
        };
        let classified = classify(&Value::from(said), &self.client.now());
        if classified.failure != Failure::Unknown {
            self.turn(|turn| turn.failure = Some(classified));
        }
    }

    /// A held option the agent moved goes back before anything else it says is read, for as long as an agent that
    /// answers one request at a time may take; nothing Althar answers waits on this reader meanwhile.
    async fn options_changed(&self, moved: Vec<(String, String)>, events: &mut Vec<SessionEvent>) {
        for (id, value) in moved {
            let set = set_option(&self.client, &self.state, &self.kept, &id, &value);
            let restored = self.client.within(RESTORED_WITHIN, set).await;
            // Set back only where the agent says it is: a yes that leaves it where it was is no.
            let back = |now: &Vec<_>| !self.kept.loose(now).iter().any(|(one, _)| *one == id);
            if matches!(&restored, Some(Ok(now)) if back(now)) {
                events.push(set_back(&id, &value));
            } else {
                // Left where it approves without asking, it goes no further: the turn fails, and nothing more is sent.
                events.push(self.let_go(&id, &value).await);
            }
        }
        let mut standing = self.state.standing();
        let mode = mode_option_of(&standing.options, self.kept.mode_option_id.as_deref());
        let mode = mode.map(|mode| mode.current_value.said());
        if let Some(mode) = mode.filter(|mode| *mode != standing.mode) {
            standing.mode.clone_from(&mode);
            events.push(SessionEvent::ModeChanged {
                mode_id: mode,
                by_agent: true,
            });
        }
    }

    async fn mode_changed(&self, mode: String, event: SessionEvent) -> Vec<SessionEvent> {
        if mode == self.state.standing().mode {
            return Vec::new();
        }
        let held = self.kept.held_mode.as_ref().filter(|held| **held != mode);
        let Some(held) = held else {
            self.state.standing().mode = mode;
            return vec![event];
        };
        let params = serde_json::json!({ "sessionId": self.kept.id, "modeId": held });
        let set = self.client.call("session/set_mode", params);
        if matches!(self.client.within(RESTORED_WITHIN, set).await, Some(Ok(_))) {
            self.state.standing().mode.clone_from(held);
            return vec![set_back(&self.kept.mode_key, held)];
        }
        self.state.standing().mode = mode;
        vec![event, self.let_go(&self.kept.mode_key, held).await]
    }

    /// Leaves the session unheld: its turn fails and stops, and it takes no more prompts.
    async fn let_go(&self, id: &str, value: &str) -> SessionEvent {
        let said = {
            let mut standing = self.state.standing();
            let said = standing.unheld.get_or_insert_with(|| {
                format!("The agent's {id} moved, and Althar couldn't set it back to {value}, so it stopped the session.")
            });
            let said = said.clone();
            if let Some(turn) = &mut standing.turn {
                turn.failure = Some(Classified {
                    failure: Failure::Unknown,
                    message: said.clone(),
                    resets_at: None,
                });
            }
            said
        };
        let _ = cancel(&self.client, &self.state, &self.kept.id).await;
        notice("error", said, None)
    }

    /// The agent stopped: what was refused is explained before the turn ends. ACP's permission response has no portable
    /// reason field.
    async fn stopped(&self, answer: &Value) {
        let stop_reason = answer.get("stopReason").and_then(Value::as_str);
        let stop_reason = stop_reason.unwrap_or_default().to_owned();
        let silent = {
            let mut standing = self.state.standing();
            let Some(turn) = &mut standing.turn else {
                return;
            };
            // Cut short after a refusal with no word to the person, a turn is never left so: the agent is asked once
            // more, where refusals go with the next prompt too. Asked once, one that ends again with nothing said,
            // however it ends, isn't asked again: the thread says so.
            let silent = !turn.cancelled && turn.refused && !turn.spoke;
            if let Some(why) = self.again(turn, silent, &stop_reason) {
                turn.resumes += 1;
                turn.recovering |= turn.refused;
                turn.tell(SessionEvent::Resumed {
                    reason: why.clone(),
                });
                drop(standing);
                return send_in(&self.client, &self.kept, &why, &[]);
            }
            if self.kept.refusals == Refusals::WithNext {
                // No turn of its own: one that stopped the turn goes with the next prompt, one it carried on past is
                // dropped.
                let why = turn.resume_with.take();
                let stopped = !turn.cancelled && turn.stopped_by_refusal;
                standing.carried = why.filter(|_| stopped);
            }
            silent
        };
        // Its work on its worker brought back before the turn ends. Where it can't come now (a worker that dropped, a
        // stream that timed out), the turn has answered all the same: its work stays on the worker and comes back as soon
        // as it can, as the worker's own sync brings it, and the thread says why once, not at each turn.
        let unsent = match &self.client.checkpoint {
            Some(checkpoint) => self.brought_back(checkpoint).await.err(),
            None => None,
        };
        // Claude Code and Codex end a turn that failed as any other, `end_turn`, with the failure on the response itself.
        let meta = answer.get("_meta");
        let reported = meta.and_then(|meta| structured_failure(meta, &self.client.now()));
        let usage = normalize_usage(answer.get("usage"));

        let mut standing = self.state.standing();
        let Standing { turn, unsynced, .. } = &mut *standing;
        let Some(mut turn) = turn.take() else { return };
        let say_unsent = unsent.clone().filter(|why| unsynced.as_ref() != Some(why));
        *unsynced = unsent;
        if let Some(reported) = reported.filter(|one| one.severity == Severity::Error) {
            turn.failure = Some(reported.classified);
        }
        if silent {
            let title = "A command was refused and the agent stopped without saying anything.";
            let ask =
                || "Ask it to carry on, and it will go on without what was refused.".to_owned();
            let why = turn.refused_because.take().unwrap_or_else(ask);
            turn.tell(notice("warning", title.to_owned(), Some(why)));
        }
        if let Some(why) = say_unsent {
            let title = "What the agent did on its worker hasn’t come back yet.";
            let why = format!("{why} It stays on the worker, and comes back as soon as it can.");
            turn.tell(notice("warning", title.to_owned(), Some(why)));
        }
        // Cut short with no stop of Althar's: the agent's own end, on the refusal it ended on where there was one.
        let itself = stop_reason == "cancelled" && !turn.cancelled;
        let refused = turn.refusal.take();
        let ended = SessionEvent::TurnEnded {
            stop_reason,
            usage,
            failure: turn.failure.take(),
            stopped_itself: itself.then_some(StoppedItself { refused }),
        };
        turn.tell(ended);
    }

    /// What a turn that stopped is asked again with, where it is to carry on past what was refused.
    fn again(&self, turn: &mut Running, silent: bool, stop_reason: &str) -> Option<String> {
        if turn.cancelled || turn.resumes >= MAX_RESUMES {
            return None;
        }
        if self.kept.refusals == Refusals::Resume {
            return turn.resume_with.take();
        }
        let cut_short = silent && (stop_reason == "cancelled" || !turn.recovering);
        cut_short.then(|| {
            let why = turn.resume_with.take();
            why.unwrap_or_else(|| SILENT_AFTER_REFUSAL.to_owned())
        })
    }

    /// Has the agent's work on its worker brought back, or why it wasn't.
    async fn brought_back(&self, checkpoint: &super::Checkpoint) -> Result<(), String> {
        let apart = althar_kit::background::Scope::new();
        let checkpoint = checkpoint.clone();
        let work = async move { checkpoint().await };
        let work = self
            .client
            .background
            .fork("a turn's checkpoint", &apart, work);
        match work.join().await.done() {
            Some(done) => done.map_err(|error| error.message),
            None => Err("The worker didn’t answer.".to_owned()),
        }
    }
}

fn set_back(id: &str, value: &str) -> SessionEvent {
    notice(
        "info",
        format!("Althar set the agent's {id} back to {value}."),
        None,
    )
}
