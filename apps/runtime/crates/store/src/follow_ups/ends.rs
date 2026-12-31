//! What something follows from, and what its work item keeps of it: the JSON is the TypeScript's to the byte, as either
//! runtime gives again what the other owed.

use althar_record::fields;
use althar_record::json::Json;
use serde::{Deserialize, Deserializer};

/// A turn's end.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnEnd {
    /// Whose turn: the thread's.
    pub thread_id: String,
    /// The turn: a `turn_delivery`.
    pub turn_id: String,
    /// The state it ended in.
    pub state: String,
    /// It compacted its agent's context, and no more.
    #[serde(default, deserialize_with = "only_true")]
    pub compacting: bool,
    /// What kind of failure ended it, where one did.
    #[serde(default, deserialize_with = "said")]
    pub error_class: Option<String>,
    /// What the agent said went wrong.
    #[serde(default, deserialize_with = "said")]
    pub failure: Option<String>,
    /// Why the agent stopped, as it said.
    #[serde(default, deserialize_with = "said")]
    pub stop_reason: Option<String>,
    /// Who stopped it, where it was interrupted and something said.
    #[serde(default, deserialize_with = "stopper")]
    pub stopped_by: Option<String>,
    /// The refusal that ended it, where one did. It is kept and never read again, as the TypeScript reads none.
    #[serde(skip)]
    pub refused: Option<String>,
}

/// A session's end.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEnd {
    /// Its thread.
    pub thread_id: String,
    /// The session.
    pub session_id: String,
    /// The state it ended in.
    pub state: String,
    /// Why it was stopped, where it was. None in what an older release owed.
    #[serde(default, deserialize_with = "why_stopped")]
    pub reason: Option<String>,
    /// Who stopped it, where it was `stopped`; none where Althar did for work of its own.
    #[serde(default, deserialize_with = "who_stopped")]
    pub stopped_by: Option<String>,
}

/// How a call for the person closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// They answered it.
    Answered,
    /// It was taken back.
    Withdrawn,
}

/// What the person said of what an agent set aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// It goes through.
    Allow,
    /// It doesn't.
    Reject,
}

/// A request its agent went on without, answered.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SetAside {
    /// What it was.
    pub title: String,
    /// The answer.
    pub decision: Decision,
}

/// A call for the person closed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallClosed {
    /// Its thread.
    pub thread_id: String,
    /// The call: an `attention_request`.
    pub attention_id: String,
    /// How it closed.
    pub outcome: Outcome,
    /// What its lead is told, where it went on without the answer.
    #[serde(default, deserialize_with = "said")]
    pub set_aside: Option<SetAside>,
}

/// The person's words to a thread, accepted.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonSaid {
    /// The thread.
    pub thread_id: String,
    /// Their words: a `user_input`.
    pub input_id: String,
}

/// The start of a turn that carries the person's word.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStart {
    /// Its thread.
    pub thread_id: String,
    /// The turn: a `turn_delivery`.
    pub turn_id: String,
    /// It carries a message the person sees as theirs.
    #[serde(default, deserialize_with = "said")]
    pub by_person: Option<bool>,
    /// It carries what they sent from a window or a paired device.
    #[serde(default, deserialize_with = "said")]
    pub persons_word: Option<bool>,
}

/// A task's pull request heard closed on its host.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeClosed {
    /// The task's thread.
    pub thread_id: String,
    /// The task.
    pub task_id: String,
    /// The pull request: an `external_link`.
    pub link_id: String,
}

/// An aside its lead waited only to have made a task, made one.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsideMade {
    /// Its thread.
    pub thread_id: String,
    /// The command that made it.
    pub command_id: String,
    /// The call it answers, where one is open.
    #[serde(deserialize_with = "Option::deserialize")]
    pub attention_id: Option<String>,
}

/// What a draft of a lead's was of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DraftAbout {
    /// An issue.
    IssueDraft,
    /// Changes to issues.
    IssueChanges,
}

impl DraftAbout {
    /// Its word, as what its lead is told names the draft by.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IssueDraft => "issueDraft",
            Self::IssueChanges => "issueChanges",
        }
    }
}

/// What became of a draft of a lead's, in the words it is told: told by the command it keeps, so once.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftTold {
    /// Its thread.
    pub thread_id: String,
    /// What was drafted.
    pub about: DraftAbout,
    /// The draft.
    pub draft_id: String,
    /// The command it is told by.
    pub command_id: String,
    /// What it is told.
    pub words: String,
}

/// What something follows from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// A turn ended.
    TurnEnded(TurnEnd),
    /// A session ended.
    SessionEnded(SessionEnd),
    /// A call for the person closed.
    AttentionClosed(CallClosed),
    /// The person said something.
    PersonSaid(PersonSaid),
    /// A turn that carries their word started.
    TurnStarted(TurnStart),
    /// A pull request closed.
    ChangeClosed(ChangeClosed),
    /// An aside was made a task.
    AsideMade(AsideMade),
    /// A lead is told what became of a draft of its.
    DraftTold(DraftTold),
}

/// The kinds of work item an end owes, one for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndKind {
    /// `turn_ended`.
    TurnEnded,
    /// `session_ended`.
    SessionEnded,
    /// `call_closed`.
    AttentionClosed,
    /// `person_said`.
    PersonSaid,
    /// `turn_started`.
    TurnStarted,
    /// `change_closed`.
    ChangeClosed,
    /// `aside_made`.
    AsideMade,
    /// `draft_told`.
    DraftTold,
}

impl EndKind {
    /// Every kind.
    pub const ALL: [Self; 8] = [
        Self::TurnEnded,
        Self::SessionEnded,
        Self::AttentionClosed,
        Self::PersonSaid,
        Self::TurnStarted,
        Self::ChangeClosed,
        Self::AsideMade,
        Self::DraftTold,
    ];

    /// The work item's kind.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TurnEnded => "turn_ended",
            Self::SessionEnded => "session_ended",
            Self::AttentionClosed => "call_closed",
            Self::PersonSaid => "person_said",
            Self::TurnStarted => "turn_started",
            Self::ChangeClosed => "change_closed",
            Self::AsideMade => "aside_made",
            Self::DraftTold => "draft_told",
        }
    }

    /// The kind of that name.
    pub fn of_str(kind: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == kind)
    }

    /// The reactions of the whole runtime to it, by name (each `followUps.after` of the TypeScript's). While one isn't
    /// here yet, an end of the kind isn't done with once those that are have had it: it stays owed, for the TypeScript.
    pub fn followed_by(self) -> &'static [&'static str] {
        match self {
            Self::TurnEnded => &[
                "Runs.followUp",
                "Changes.afterEnd",
                "Helpers.afterEnd",
                "Coordinator.unplanned",
                "MergeReviews.watched",
            ],
            Self::SessionEnded => &[
                "Runs.followUp",
                "Changes.afterEnd",
                "Helpers.afterEnd",
                "Busy.sessionEnded",
                "MergeReviews.watched",
            ],
            Self::AttentionClosed => &["Situations.answered"],
            Self::PersonSaid | Self::TurnStarted => &["Runs.followUp"],
            Self::ChangeClosed => &["Changes.followUpstream"],
            Self::AsideMade => &["Shelves.carryOn"],
            Self::DraftTold => &["Drafts.tellLead"],
        }
    }

    /// What it is of, as `subject_type` says it.
    pub(super) fn subject_type(self) -> &'static str {
        match self {
            Self::TurnEnded | Self::TurnStarted => "turn_delivery",
            Self::SessionEnded => "provider_session",
            Self::AttentionClosed => "attention_request",
            Self::PersonSaid => "user_input",
            Self::ChangeClosed => "external_link",
            Self::AsideMade | Self::DraftTold => "thread",
        }
    }

    /// One, in the words of a line in the log.
    pub(super) fn one(self) -> &'static str {
        match self {
            Self::TurnEnded => "a turn’s end",
            Self::SessionEnded => "a session’s end",
            Self::AttentionClosed => "a call closed",
            Self::PersonSaid => "the person’s words",
            Self::TurnStarted => "a turn’s start",
            Self::ChangeClosed => "a pull request closed",
            Self::AsideMade => "an aside made a task",
            Self::DraftTold => "what became of a draft",
        }
    }

    /// Several, after how many.
    fn many(self) -> &'static str {
        match self {
            Self::TurnEnded => "turns’ ends",
            Self::SessionEnded => "sessions’ ends",
            Self::AttentionClosed => "calls closed",
            Self::PersonSaid => "times the person’s words",
            Self::TurnStarted => "turns’ starts",
            Self::ChangeClosed => "pull requests closed",
            Self::AsideMade => "asides made tasks",
            Self::DraftTold => "drafts whose lead is told",
        }
    }
}

/// How many ends of each kind, in the words of a line in the log: `2 turns’ ends and a session’s end`.
pub(super) fn counted(ends: &[EndKind]) -> String {
    let said: Vec<String> = (EndKind::ALL.into_iter())
        .filter_map(|kind| {
            let count = ends.iter().filter(|one| **one == kind).count();
            match count {
                0 => None,
                1 => Some(kind.one().to_owned()),
                _ => Some(format!("{count} {}", kind.many())),
            }
        })
        .collect();
    match said.split_last() {
        Some((last, before)) if !before.is_empty() => format!("{} and {last}", before.join(", ")),
        Some((only, _)) => only.clone(),
        None => String::new(),
    }
}

impl End {
    /// The reactions of the whole runtime with something to do for this very end, where they are fewer than its kind's
    /// ([`EndKind::followed_by`]): a coordinator's thread has no task, so nothing of a task's runs, changes, helpers, reviews
    /// or place among the agents follows from its turns and its sessions.
    pub fn followed_by(&self, of_thread: Option<&str>) -> &'static [&'static str] {
        if of_thread != Some("coordinator") {
            // A task's lead told what was answered may have ended since: its runs start it again to read it.
            if matches!(self, Self::AttentionClosed(_)) {
                return &["Situations.answered", "Runs.answered"];
            }
            return self.kind().followed_by();
        }
        match self {
            // Its agent out of usage, another may take the thread over.
            Self::TurnEnded(turn) if turn.error_class.as_deref() == Some("usage_limit") => {
                &["Runs.followUp", "Coordinator.unplanned"]
            }
            Self::TurnEnded(_) => &["Coordinator.unplanned"],
            Self::SessionEnded(_) | Self::TurnStarted(_) => &[],
            _ => self.kind().followed_by(),
        }
    }

    /// Its kind.
    pub fn kind(&self) -> EndKind {
        match self {
            Self::TurnEnded(_) => EndKind::TurnEnded,
            Self::SessionEnded(_) => EndKind::SessionEnded,
            Self::AttentionClosed(_) => EndKind::AttentionClosed,
            Self::PersonSaid(_) => EndKind::PersonSaid,
            Self::TurnStarted(_) => EndKind::TurnStarted,
            Self::ChangeClosed(_) => EndKind::ChangeClosed,
            Self::AsideMade(_) => EndKind::AsideMade,
            Self::DraftTold(_) => EndKind::DraftTold,
        }
    }

    /// The thread it is on.
    pub fn thread_id(&self) -> &str {
        match self {
            Self::TurnEnded(end) => &end.thread_id,
            Self::SessionEnded(end) => &end.thread_id,
            Self::AttentionClosed(end) => &end.thread_id,
            Self::PersonSaid(end) => &end.thread_id,
            Self::TurnStarted(end) => &end.thread_id,
            Self::ChangeClosed(end) => &end.thread_id,
            Self::AsideMade(end) => &end.thread_id,
            Self::DraftTold(end) => &end.thread_id,
        }
    }

    /// What its work item is of.
    pub(super) fn subject_id(&self) -> &str {
        match self {
            Self::TurnEnded(end) => &end.turn_id,
            Self::SessionEnded(end) => &end.session_id,
            Self::AttentionClosed(end) => &end.attention_id,
            Self::PersonSaid(end) => &end.input_id,
            Self::TurnStarted(end) => &end.turn_id,
            Self::ChangeClosed(end) => &end.link_id,
            Self::AsideMade(end) => &end.thread_id,
            Self::DraftTold(end) => &end.thread_id,
        }
    }

    /// What its work item keeps of it: all but its kind, in the order the TypeScript makes each in.
    pub fn kept(&self) -> Json {
        match self {
            Self::TurnEnded(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "turnId" => end.turn_id.as_str(),
                "state" => end.state.as_str(),
                "compacting" if end.compacting.then_some(true),
                "errorClass" if end.error_class.as_deref(),
                "failure" if end.failure.as_deref(),
                "stopReason" if end.stop_reason.as_deref(),
                "stoppedBy" if end.stopped_by.as_deref(),
                "refused" if end.refused.as_deref(),
            },
            Self::SessionEnded(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "sessionId" => end.session_id.as_str(),
                "state" => end.state.as_str(),
                "reason" if end.reason.as_deref(),
                "stoppedBy" if end.stopped_by.as_deref(),
            },
            Self::AttentionClosed(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "attentionId" => end.attention_id.as_str(),
                "outcome" => match end.outcome {
                    Outcome::Answered => "answered",
                    Outcome::Withdrawn => "withdrawn",
                },
                "setAside" if end.set_aside.as_ref().map(|aside| fields! {
                    "title" => aside.title.as_str(),
                    "decision" => match aside.decision {
                        Decision::Allow => "allow",
                        Decision::Reject => "reject",
                    },
                }),
            },
            Self::PersonSaid(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "inputId" => end.input_id.as_str(),
            },
            Self::TurnStarted(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "turnId" => end.turn_id.as_str(),
                "byPerson" if end.by_person,
                "personsWord" if end.persons_word,
            },
            Self::ChangeClosed(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "taskId" => end.task_id.as_str(),
                "linkId" => end.link_id.as_str(),
            },
            Self::AsideMade(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "commandId" => end.command_id.as_str(),
                "attentionId" => end.attention_id.as_deref(),
            },
            Self::DraftTold(end) => fields! {
                "threadId" => end.thread_id.as_str(),
                "about" => end.about.as_str(),
                "draftId" => end.draft_id.as_str(),
                "commandId" => end.command_id.as_str(),
                "words" => end.words.as_str(),
            },
        }
    }

    /// An end as its work item keeps it, read by its kind.
    pub fn read(kind: EndKind, payload: &str) -> Result<Self, serde_json::Error> {
        // Serde takes a list for a struct, its fields in order, which nothing here ever kept.
        if !payload.trim_start().starts_with('{') {
            return Err(serde::de::Error::custom("not an object"));
        }
        Ok(match kind {
            EndKind::TurnEnded => Self::TurnEnded(serde_json::from_str(payload)?),
            EndKind::SessionEnded => Self::SessionEnded(serde_json::from_str(payload)?),
            EndKind::AttentionClosed => Self::AttentionClosed(serde_json::from_str(payload)?),
            EndKind::PersonSaid => Self::PersonSaid(serde_json::from_str(payload)?),
            EndKind::TurnStarted => Self::TurnStarted(serde_json::from_str(payload)?),
            EndKind::ChangeClosed => Self::ChangeClosed(serde_json::from_str(payload)?),
            EndKind::AsideMade => Self::AsideMade(serde_json::from_str(payload)?),
            EndKind::DraftTold => Self::DraftTold(serde_json::from_str(payload)?),
        })
    }
}

/// A fact that may be left out, and is never null where it is there.
fn said<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// A word that may be left out, and is one of `known` where it is there.
fn one_of<'de, D: Deserializer<'de>>(
    from: D,
    known: &'static [&'static str],
) -> Result<Option<String>, D::Error> {
    let word = String::deserialize(from)?;
    if known.contains(&word.as_str()) {
        return Ok(Some(word));
    }
    Err(serde::de::Error::unknown_variant(&word, known))
}

fn stopper<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    let known = &[
        "person",
        "task_stop",
        "stall",
        "loop",
        "connection",
        "agent",
    ];
    one_of(from, known)
}

/// Who stops a turn or a session.
fn who_stopped<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    one_of(
        from,
        &["person", "task_stop", "stall", "loop", "connection"],
    )
}

fn why_stopped<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    one_of(from, &["stopped", "shutdown", "settled", "idle"])
}

/// A flag said only where it is so.
fn only_true<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    if bool::deserialize(from)? {
        Ok(true)
    } else {
        Err(serde::de::Error::custom("said only where it is so"))
    }
}
