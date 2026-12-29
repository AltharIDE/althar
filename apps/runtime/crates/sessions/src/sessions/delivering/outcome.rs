//! How an agent's work on a turn went, and how the turn ended by it, as its record and what follows from it say it.

use althar_agents::failures::{AgentError, Failure};
use althar_rt_store::follow_ups::TurnEnd;
use althar_rt_store::live::TurnStopper;

use super::super::running::{Held, Running};
use super::giving::Ended;
use crate::state::options::error_class_of;
use crate::turns::times::ToolClock;

/// The class of a turn the disk had no room for.
pub(super) const DISK_FULL: &str = "disk_full";

/// The class of a prompt its agent refused, at another still.
const TURN_IN_PROGRESS: &str = "turn_in_progress";

/// What a thread says of a turn Althar itself broke down in: which of its parts did is for the log.
const BROKE_DOWN: &str = "Something went wrong in Althar in this turn.";

/// How an agent's work on a turn went.
#[derive(Default)]
pub(super) struct Went {
    /// It never went out: a stop, a takeover or a move came first.
    pub prevented: bool,
    /// Althar itself broke down in it.
    pub broke: bool,
    /// Its agent has its prompt.
    pub received: bool,
    pub ended: Option<Ended>,
    pub failed: Option<AgentError>,
    /// The store had no room for something of it.
    pub unsaved: bool,
    pub compact_failed: bool,
    /// How long the model took before it said anything.
    pub first: Option<i64>,
    pub tools: ToolClock,
}

impl Went {
    pub fn prevented(mut self) -> Self {
        self.prevented = true;
        self
    }

    /// What went wrong, as a class for the record.
    fn error_class(&self) -> Option<&'static str> {
        if self.broke {
            return Some(Failure::Unknown.as_str());
        }
        if self.unsaved && !self.prevented {
            return Some(DISK_FULL);
        }
        if let Some(error) = &self.failed {
            return Some(error_class_of(error));
        }
        let failure = self.ended.as_ref()?.failure.as_ref()?;
        Some(failure.failure.as_str())
    }

    /// What the agent said went wrong.
    fn said(&self) -> Option<String> {
        if self.broke {
            return Some(BROKE_DOWN.to_owned());
        }
        let said = match (&self.failed, &self.ended) {
            (Some(AgentError::RequestFailed(failed)), _) => failed.message.clone(),
            (Some(AgentError::TurnInProgress(_)), _) => String::new(),
            (Some(error), _) => error.to_string(),
            (None, Some(ended)) => ended.failure.as_ref()?.message.clone(),
            (None, None) => return None,
        };
        (!said.is_empty()).then_some(said)
    }

    /// When the limit it ran into is lifted, where the agent said.
    pub fn resets_at(&self) -> Option<String> {
        match (&self.failed, &self.ended) {
            (Some(AgentError::RequestFailed(failed)), _) => failed.resets_at.clone(),
            (_, Some(ended)) => ended.failure.as_ref()?.resets_at.clone(),
            _ => None,
        }
    }
}

/// How a turn ended, as its record and what follows from it say it.
pub(super) struct Outcome {
    pub went: Went,
    pub state: &'static str,
    pub error_class: Option<&'static str>,
    pub said: Option<String>,
    /// Why nothing more goes to its agent until what carries the work on says so, or the person does.
    pub held: Option<Held>,
    pub stopped_by: Option<TurnStopper>,
    /// Where the thread's line stood as it was asked to stop (`TurnNow::stopped_after`).
    pub stopped_after: Option<i64>,
    pub compacting: bool,
}

/// Who stopped a turn, and where the thread's line stood as they did.
pub(super) type Stopped = (Option<TurnStopper>, Option<i64>);

impl Outcome {
    pub fn of(mut went: Went, compacting: bool, (stopped_by, stopped_after): Stopped) -> Self {
        // Refused, its agent never had it: stopped by the person meanwhile, it is called off as one that never went out,
        // rather than tried again.
        if went.error_class() == Some(TURN_IN_PROGRESS) && stopped_by == Some(TurnStopper::Person) {
            went.prevented = true;
            went.failed = None;
            went.ended = None;
        }
        let error_class = went.error_class();
        let cancelled = |ended: &Ended| ended.stop_reason == "cancelled";
        let state = if went.prevented && !went.broke {
            "interrupted"
        } else if error_class.is_some() {
            "failed"
        } else if went.ended.as_ref().is_some_and(cancelled) {
            "interrupted"
        } else {
            "completed"
        };
        let is = |failure: Failure| error_class == Some(failure.as_str());
        let held = if is(Failure::UsageLimit) {
            Some(Held::UsageLimit)
        } else {
            (!compacting && is(Failure::Transient)).then_some(Held::Transient)
        };
        Self {
            state,
            said: went.said(),
            error_class,
            held,
            stopped_by,
            stopped_after,
            compacting,
            went,
        }
    }

    /// The person stopped it before its prompt went out: its agent never had what they said, which waits for their own word.
    pub fn is_called_off(&self) -> bool {
        self.went.prevented && self.stopped_by == Some(TurnStopper::Person)
    }

    /// Whether an input at `sequence` in the thread's line waits for the person's own word now: they called off the turn after
    /// it was said.
    pub fn calls_off(&self, sequence: i64) -> bool {
        self.is_called_off() && self.stopped_after.is_none_or(|after| sequence <= after)
    }

    /// The agent refused the prompt: nothing was delivered.
    pub fn is_refused(&self) -> bool {
        self.error_class == Some(TURN_IN_PROGRESS)
    }

    /// The agent no longer has the session, as Claude Code's adapter drops one whose process died: nothing was delivered, so
    /// a fresh session takes what waits, briefed from Althar's records.
    pub fn is_lost(&self) -> bool {
        self.error_class == Some(Failure::SessionLost.as_str())
    }

    /// The turn's end, as Live says it and what follows from it is given it.
    pub fn end(&self, running: &Running, turn_id: &str) -> TurnEnd {
        let mut end = TurnEnd {
            thread_id: running.thread_id().to_owned(),
            turn_id: turn_id.to_owned(),
            state: self.state.to_owned(),
            compacting: self.compacting,
            error_class: self.error_class.map(str::to_owned),
            failure: self.error_class.and_then(|_| self.said.clone()),
            stop_reason: (self.went.ended.as_ref()).map(|ended| ended.stop_reason.clone()),
            stopped_by: None,
            refused: None,
        };
        // Who stopped it, as they named themselves stopping it, or the agent ending its turn itself (on a refusal, say);
        // nobody where nothing said.
        if self.state == "interrupted" {
            if let Some(by) = self.stopped_by {
                end.stopped_by = Some(by.as_str().to_owned());
            } else if let Some(ended) = self.went.ended.as_ref().filter(|_| !self.went.prevented)
                && let Some(refused) = &ended.stopped_itself
            {
                end.stopped_by = Some("agent".to_owned());
                end.refused.clone_from(refused);
            }
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use althar_agents::failures::TurnInProgress;

    use super::*;

    /// How a turn whose prompt its agent refused, at another still, ended.
    fn refused(stopped_by: Option<TurnStopper>) -> Outcome {
        let error = TurnInProgress {
            session_id: "session".to_owned(),
        };
        let went = Went {
            failed: Some(AgentError::TurnInProgress(error)),
            ..Went::default()
        };
        Outcome::of(went, false, (stopped_by, Some(3)))
    }

    #[test]
    fn a_refused_prompt_is_tried_again_unless_the_person_stopped_its_turn() {
        let ended = refused(None);
        assert_eq!((ended.state, ended.is_refused()), ("failed", true));
        assert!(!ended.is_called_off());
        let ended = refused(Some(TurnStopper::Person));
        assert_eq!((ended.state, ended.is_refused()), ("interrupted", false));
        assert_eq!(ended.error_class, None);
        assert!(ended.calls_off(3) && !ended.calls_off(4));
    }
}
