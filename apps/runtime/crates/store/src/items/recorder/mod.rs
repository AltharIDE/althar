//! One session's events as its thread's items (`recorder`, packages/runtime/src/store/threads/threads.ts).
//!
//! An agent's message arrives in chunks and becomes one item, written when something else happens or the turn ends, so the
//! store isn't written for every few words. A tool call is one item, updated as it runs ([`calls`]). [`Recorder::record`]
//! takes each event as it streams; [`Recorder::flush`] writes the message being gathered, and what is held of tool calls,
//! and is called when the turn ends.
//!
//! What it holds changes only once the write it goes with is done, so one cut short, as when a session ends while it is
//! under way, leaves the message to be written again.

mod between;
mod calls;
mod compactions;
mod marks;
mod message;
mod skills;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::connection::{SessionEvent, ToolCallUpdate};
use althar_agents::servers::ServerStatus;
use althar_kit::background::{Background, Scope};
use althar_record::json::Json;
use althar_record::{Ledger, fields};
use serde::Serialize;

use crate::acts::ActError;
use crate::artifacts::Artifacts;
use crate::artifacts::handed::{Keeper, Place as HandedPlace};
use crate::artifacts::output::Output;
use crate::items::{At, Content, add_item, update_item};

pub use between::{BetweenTurns, QUIET};
pub use compactions::{Compaction, ContextTrail, SUMMARY_KEPT, compacted_span, tokens_word};
pub use message::{Current, WRITE_EVERY_CHARACTERS, shown_of_message};

use calls::Call;
use compactions::Known;
use message::Message;

/// How long what changes of a running tool call, other than where it stands, is gathered before it is written: what a
/// window shows of it lags by no more. A call that starts, moves on, ends or fails is written at once.
pub const TOOL_GATHER: Duration = Duration::from_millis(150);

/// Whose events are recorded, and where: `at.session_id` names the session.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub at: At,
    /// The folders the agent works in: a picture a link points at is read only from inside them.
    pub folders: Vec<String>,
    /// A sandbox holds its shell commands (ADR-071): what one says it couldn't do there, the sandbox refused.
    pub sandboxed: bool,
    /// A task's lead, by its agent's name: the thread says which skills it could see.
    pub lead: Option<String>,
    /// The same agent's id, so a line about it can lead to its sign-in.
    pub lead_id: Option<String>,
}

/// What a recorder writes with, and where its gathered writes wait.
#[derive(Clone)]
pub struct Writes {
    pub ledger: Ledger,
    pub artifacts: Artifacts,
    pub background: Background,
    /// The turn's, or the session's: a gathered write goes with it, what it held left for `flush`.
    pub scope: Arc<Scope>,
    /// How long what a running call says is held before it is written ([`TOOL_GATHER`]).
    pub gather: Duration,
}

/// A command's output as far as it has come, for a client watching it: by the item it is, its last lines, and how many
/// came before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputSoFar {
    pub item_id: String,
    pub text: String,
    pub dropped: usize,
}

/// Turns one session's events into items. Cloning it shares it.
#[derive(Clone)]
pub struct Recorder(Arc<Inner>);

struct Inner {
    place: Place,
    session_id: String,
    writes: Writes,
    keeper: Keeper,
    /// What the agent said of how full its context is, kept for the whole session.
    trail: ContextTrail,
    /// Events, and writing what was held of tool calls, take turns: a gathered write never meets an event midway.
    turn: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

/// What a recorder holds between events. Changed only by whoever has the turn, but for what a client was told of outputs.
#[derive(Default)]
struct State {
    gathering: Option<Message>,
    /// The plan's item.
    plan: Option<String>,
    /// Commands' output as it comes, by tool call, until each ends.
    outputs: InOrder<Output>,
    /// Commands that ended, whose output is kept.
    finished: HashSet<String>,
    /// The person's MCP servers the agent said are down in this session, and how: a call to one that fails says so.
    down: HashMap<String, &'static str>,
    /// Which of the person's servers each call went to, from the event that named it: an update that only says it failed
    /// doesn't.
    servers: HashMap<String, String>,
    /// Each compaction the agent reported, by its id.
    compactions: HashMap<String, Arc<Mutex<Known>>>,
    /// The compaction reported last.
    last_compaction: Option<Arc<Mutex<Known>>>,
    /// Each tool call as last written, by its id, while it runs.
    calls: InOrder<Call>,
    /// Whether a gathered write of what is held of tool calls is on its way.
    write_due: bool,
}

/// Values by a key, in the order they came.
struct InOrder<T>(Vec<(String, T)>);

impl<T> Default for InOrder<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> InOrder<T> {
    fn get(&self, key: &str) -> Option<&T> {
        self.0
            .iter()
            .find(|(known, _)| known == key)
            .map(|(_, value)| value)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        let found = self.0.iter_mut().find(|(known, _)| known == key);
        found.map(|(_, value)| value)
    }

    fn set(&mut self, key: &str, value: T) {
        match self.get_mut(key) {
            Some(there) => *there = value,
            None => self.0.push((key.to_owned(), value)),
        }
    }

    fn take(&mut self, key: &str) -> Option<T> {
        let at = self.0.iter().position(|(known, _)| known == key)?;
        Some(self.0.remove(at).1)
    }
}

fn locked<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The word the wire has for one of the agent's own.
fn word_of(word: &impl Serialize) -> String {
    match serde_json::to_value(word) {
        Ok(serde_json::Value::String(word)) => word,
        _ => String::new(),
    }
}

/// Anything the wire carries, as an item keeps it.
fn json_of(value: &impl Serialize) -> Json {
    serde_json::to_value(value).map_or(Json::Null, Json::from)
}

impl Recorder {
    /// A recorder for a turn, or for what comes between turns; `trail` is its session's.
    pub fn new(place: Place, writes: Writes, trail: ContextTrail) -> Self {
        Self(Arc::new(Inner {
            session_id: place.at.session_id.clone().unwrap_or_default(),
            keeper: Keeper {
                artifacts: writes.artifacts.clone(),
                ledger: writes.ledger.clone(),
            },
            place,
            writes,
            trail,
            turn: tokio::sync::Mutex::default(),
            state: Mutex::default(),
        }))
    }

    /// Takes an event as it streams.
    pub async fn record(&self, event: &SessionEvent) -> Result<(), ActError> {
        let _turn = self.0.turn.lock().await;
        self.taken(event).await
    }

    /// Writes the message being gathered, and what is held of tool calls: the thread as far as it has come.
    pub async fn flush(&self) -> Result<(), ActError> {
        let _turn = self.0.turn.lock().await;
        self.0.flush().await
    }

    /// Ends what the turn left open: a command's output, kept as far as it came, as when the turn was stopped.
    pub async fn end(&self) -> Result<(), ActError> {
        let _turn = self.0.turn.lock().await;
        self.0.flush().await?;
        self.0.end_outputs().await
    }

    /// Commands' output that grew since this was last asked, each as far as it has come.
    pub fn outputs_so_far(&self) -> Vec<OutputSoFar> {
        let mut state = self.0.state();
        let outputs = state.outputs.0.iter_mut().map(|(_, output)| output);
        let grew = outputs.filter(|output| output.changed);
        grew.map(|output| {
            output.changed = false;
            so_far(output)
        })
        .collect()
    }

    /// A command's output as far as it has come, while it runs, by its item.
    pub fn output_of(&self, item_id: &str) -> Option<OutputSoFar> {
        let state = self.0.state();
        let mut outputs = state.outputs.0.iter().map(|(_, output)| output);
        outputs.find(|output| output.item_id == item_id).map(so_far)
    }

    async fn taken(&self, event: &SessionEvent) -> Result<(), ActError> {
        let inner = &self.0;
        match event {
            SessionEvent::AgentMessage {
                text,
                message_id,
                answer,
            } => inner.message(text, message_id.as_deref(), *answer).await,
            SessionEvent::AgentThought { text } => inner.thought(text).await,
            SessionEvent::AgentContent {
                content,
                message_id,
            } => inner.handed_in(content, message_id.as_deref()).await,
            SessionEvent::ToolCall(call) => {
                // A call as it starts says all an update does, and its kind.
                let said = ToolCallUpdate {
                    tool_call_id: call.tool_call_id.clone(),
                    status: Some(call.status),
                    title: Some(call.title.clone()),
                    raw_input: call.raw_input.clone(),
                    raw_output: call.raw_output.clone(),
                    says: call.says.clone(),
                };
                self.tool_call(&said, Some(word_of(&call.kind))).await
            }
            SessionEvent::ToolCallUpdate(said) => self.tool_call(said, None).await,
            SessionEvent::Compaction {
                compaction_id,
                status,
                summary,
                error,
            } => {
                let said = compactions::Said::Stands {
                    status: *status,
                    summary: summary.as_deref(),
                    error: error.as_deref(),
                };
                inner.compacted(compaction_id, said).await
            }
            SessionEvent::CompactionSummary {
                compaction_id,
                text,
            } => {
                let said = compactions::Said::More(text);
                inner.compacted(compaction_id, said).await
            }
            // How full the context is, as the agent says: where a compaction began from, or what it took it to.
            SessionEvent::ContextUsage { used, .. } => inner.used(*used).await,
            // What it left running is read from its call next: written now, as far as it has come.
            SessionEvent::BackgroundStarted {
                tool_call_id: Some(tool_call_id),
                ..
            } => inner.write_call(tool_call_id).await,
            SessionEvent::Plan { entries } => inner.plan(json_of(entries)).await,
            // Of its commands, only the skills it says it could see are kept here; the rest are its running session's.
            SessionEvent::SkillsSeen { skills }
            | SessionEvent::CommandsSeen {
                skills: Some(skills),
                ..
            } => match &inner.place.lead {
                Some(lead) => {
                    inner.flush_message().await?;
                    inner.saw_skills(lead, skills).await
                }
                None => Ok(()),
            },
            SessionEvent::Notice {
                severity,
                title,
                description,
                server,
            } => {
                if let Some(server) = server {
                    let down = match server.status {
                        ServerStatus::NeedsAuth => Some("needs-auth"),
                        ServerStatus::Failed => Some("failed"),
                        _ => None,
                    };
                    let mut state = inner.state();
                    match down {
                        Some(how) => state.down.insert(server.name.clone(), how),
                        None => state.down.remove(&server.name),
                    };
                }
                let description = description.as_deref();
                inner
                    .notice(crate::content!(Notice;
                        "source" => "agent",
                        "severity" => severity,
                        "title" => title,
                        "description" if description,
                    ))
                    .await
            }
            SessionEvent::AgentFailure {
                severity,
                classified,
                ..
            } => {
                inner
                    .notice(crate::content!(Notice;
                        "source" => "agent",
                        "severity" => word_of(severity),
                        "title" => &classified.message,
                        "failure" => word_of(&classified.failure),
                    ))
                    .await
            }
            SessionEvent::ModeChanged {
                mode_id,
                by_agent: true,
            } => {
                inner
                    .notice(crate::content!(Notice;
                        "source" => "runtime",
                        "severity" => "info",
                        "title" => format!("The agent moved to its {mode_id} mode."),
                    ))
                    .await
            }
            // On a resumed turn the agent is told why; the person reads it on the refused call, not as a notice of its own.
            _ => Ok(()),
        }
    }
}

fn so_far(output: &Output) -> OutputSoFar {
    let (text, dropped) = output.tail();
    OutputSoFar {
        item_id: output.item_id.clone(),
        text,
        dropped,
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    fn millis(&self) -> i64 {
        self.writes.ledger.making().millis()
    }

    /// Where what is handed back with an item is kept.
    fn beside(&self, item_id: &str) -> HandedPlace {
        HandedPlace {
            project_id: self.place.at.project_id.clone(),
            item_id: item_id.to_owned(),
            folders: self.place.folders.clone(),
        }
    }

    async fn add(&self, content: Content) -> Result<super::Added, ActError> {
        let at = self.place.at.clone();
        let ledger = &self.writes.ledger;
        ledger
            .write(None, move |writing| add_item(writing, &at, &content))
            .await
    }

    async fn update(&self, id: &str, content: Content) -> Result<(), ActError> {
        let (project_id, id) = (self.place.at.project_id.clone(), id.to_owned());
        let ledger = &self.writes.ledger;
        ledger
            .write(None, move |writing| {
                update_item(writing, &project_id, &id, &content).map(|_| ())
            })
            .await
    }

    async fn flush(&self) -> Result<(), ActError> {
        self.flush_message().await?;
        self.write_held().await;
        Ok(())
    }

    async fn notice(&self, content: Content) -> Result<(), ActError> {
        self.flush_message().await?;
        self.add(content).await.map(|_| ())
    }

    /// The agent's plan, whole each time: one item, kept as it last said it.
    async fn plan(&self, entries: Json) -> Result<(), ActError> {
        self.flush_message().await?;
        let content = Content::made(
            althar_domain::ThreadItemKind::Plan,
            fields! { "entries" => entries },
        );
        let known = self.state().plan.clone();
        match known {
            Some(plan) => self.update(&plan, content).await,
            None => {
                let added = self.add(content).await?;
                self.state().plan = Some(added.id);
                Ok(())
            }
        }
    }
}
