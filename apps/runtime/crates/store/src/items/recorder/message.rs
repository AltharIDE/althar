//! The message an agent is saying, or thinking, as it streams: one item, placed when its first words arrive, so the thread
//! keeps the order things happened in.

use althar_agents::connection::Handed;
use althar_domain::ThreadItemKind;
use althar_kit::js;
use althar_record::fields;

use super::{Inner, Recorder};
use crate::acts::ActError;
use crate::artifacts::handed::HandedNow;
use crate::items::{Content, update_item, update_quietly};

/// How often a message being streamed is written: every so many characters, or so many milliseconds, so a crash loses only
/// its last few seconds. Those saves go on no log: clients watching have it from the live lane as it streams.
pub const WRITE_EVERY_CHARACTERS: usize = 2_000;
const WRITE_EVERY_MILLIS: i64 = 2_000;

/// What a card shows of an agent's message: its first line, to 400 characters. A save while it streams goes on the log only
/// where this moved, so a card read meanwhile says what the item says.
pub fn shown_of_message(text: &str) -> String {
    let first = js::trim(text).split('\n').next().unwrap_or_default();
    js::slice_to(first, 400)
}

/// The message being gathered.
#[derive(Clone, Debug)]
pub(super) struct Message {
    kind: ThreadItemKind,
    id: String,
    sequence: i64,
    /// The id the agent gave this message, where it gives one.
    message_id: Option<String>,
    /// It is the agent's answer, or a word on the way, where the agent says.
    answer: Option<bool>,
    text: String,
    /// How long it is, in JavaScript's units, and was as last written.
    length: usize,
    written: usize,
    written_at: i64,
    /// What a card shows of it, as the log last said it.
    shown: String,
    /// Pictures and files it handed back between its words.
    handed: HandedNow,
}

/// What a message says, whether it is the agent's answer where it says, and what was handed back with it.
fn content_of(
    kind: ThreadItemKind,
    text: &str,
    answer: Option<bool>,
    handed: &HandedNow,
) -> Content {
    let (pictures, files) = handed.kept();
    let said = fields! {
        "text" => text,
        "answer" if answer,
        "pictures" if pictures,
        "files" if files,
    };
    Content::made(kind, said)
}

impl Message {
    fn content(&self) -> Content {
        content_of(self.kind, &self.text, self.answer, &self.handed)
    }
}

/// The message being gathered, as far as it has come: what a watching client shows while it streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    pub id: String,
    /// Where the thread places it, which a window reads against the view's mark.
    pub sequence: i64,
    pub kind: ThreadItemKind,
    pub text: String,
}

impl Recorder {
    /// The message being gathered, as far as it has come.
    pub fn current(&self) -> Option<Current> {
        let state = self.0.state();
        state.gathering.as_ref().map(|open| Current {
            id: open.id.clone(),
            sequence: open.sequence,
            kind: open.kind,
            text: open.text.clone(),
        })
    }
}

impl Inner {
    pub(super) async fn message(
        &self,
        text: &str,
        message_id: Option<&str>,
        answer: Option<bool>,
    ) -> Result<(), ActError> {
        let kind = ThreadItemKind::AgentMessage;
        self.gather(kind, text, message_id, answer).await
    }

    pub(super) async fn thought(&self, text: &str) -> Result<(), ActError> {
        self.gather(ThreadItemKind::AgentThought, text, None, None)
            .await
    }

    /// Writes the message being gathered. It is let go once written, or failed; a write cut short leaves it to be written
    /// again.
    pub(super) async fn flush_message(&self) -> Result<(), ActError> {
        let open = self
            .state()
            .gathering
            .as_ref()
            .map(|open| (open.id.clone(), open.content()));
        let Some((id, content)) = open else {
            return Ok(());
        };
        let wrote = self.update(&id, content).await;
        self.state().gathering = None;
        wrote
    }

    /// The message being gathered, or a new one of this text: whether it is new.
    async fn gathered(
        &self,
        kind: ThreadItemKind,
        text: &str,
        message_id: Option<&str>,
        answer: Option<bool>,
    ) -> Result<bool, ActError> {
        // A different kind, or a message id other than the open one's, starts a new item; without ids, chunks run on.
        let another = |open: &Message| {
            let ids = open.message_id.as_deref().zip(message_id);
            open.kind != kind || ids.is_some_and(|(open, said)| open != said)
        };
        let open = self.state().gathering.as_ref().map(another);
        match open {
            Some(false) => return Ok(false),
            Some(true) => self.flush_message().await?,
            None => {}
        }
        let content = content_of(kind, text, answer, &HandedNow::default());
        let added = self.add(content).await?;
        let length = js::length(text);
        self.state().gathering = Some(Message {
            kind,
            id: added.id,
            sequence: added.sequence,
            message_id: message_id.map(str::to_owned),
            answer,
            text: text.to_owned(),
            length,
            written: length,
            written_at: self.millis(),
            shown: shown_of_message(text),
            handed: HandedNow::default(),
        });
        Ok(true)
    }

    async fn gather(
        &self,
        kind: ThreadItemKind,
        text: &str,
        message_id: Option<&str>,
        answer: Option<bool>,
    ) -> Result<(), ActError> {
        if self.gathered(kind, text, message_id, answer).await? {
            return Ok(());
        }
        let now = self.millis();
        let due = {
            let mut state = self.state();
            let Some(open) = &mut state.gathering else {
                return Ok(());
            };
            if open.message_id.is_none() {
                open.message_id = message_id.map(str::to_owned);
            }
            open.answer = open.answer.or(answer);
            open.text.push_str(text);
            open.length += js::length(text);
            // A long message is written as it grows, so a crash loses only its last few seconds; logged only where what a
            // card shows of a message moved, as it is when it is made and once written whole. A thought no card shows.
            let due = open.length - open.written >= WRITE_EVERY_CHARACTERS
                || now - open.written_at >= WRITE_EVERY_MILLIS;
            due.then(|| {
                let moved = shown_of_message(&open.text) != open.shown;
                let logged = open.kind == ThreadItemKind::AgentMessage && moved;
                (open.id.clone(), open.content(), logged)
            })
        };
        let Some((id, content, logged)) = due else {
            return Ok(());
        };
        let project_id = self.place.at.project_id.clone();
        let save = move |writing: &althar_record::Writing<'_>| {
            if logged {
                update_item(writing, &project_id, &id, &content)
            } else {
                update_quietly(writing, &id, &content)
            }
        };
        self.writes.ledger.write(None, save).await?;
        self.saved(now);
        Ok(())
    }

    /// What is gathered is written, as far as it has come.
    fn saved(&self, at: i64) {
        if let Some(open) = &mut self.state().gathering {
            open.written = open.length;
            open.written_at = at;
            open.shown = shown_of_message(&open.text);
        }
    }

    /// A picture or a file in what the agent says: kept with the message it is in, and written at once.
    pub(super) async fn handed_in(
        &self,
        content: &Handed,
        message_id: Option<&str>,
    ) -> Result<(), ActError> {
        let kind = ThreadItemKind::AgentMessage;
        self.gathered(kind, "", message_id, None).await?;
        let open = self.state().gathering.as_ref().map(|open| open.id.clone());
        let Some(id) = open else {
            return Ok(());
        };
        let now = self.keeper.handed(&self.beside(&id), content).await;
        if now.is_empty() {
            return Ok(());
        }
        let content = {
            let mut state = self.state();
            let Some(open) = &mut state.gathering else {
                return Ok(());
            };
            open.handed = std::mem::take(&mut open.handed).and(now);
            open.content()
        };
        self.update(&id, content).await?;
        self.saved(self.millis());
        Ok(())
    }
}
