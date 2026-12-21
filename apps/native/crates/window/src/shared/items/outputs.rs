//! Commands' output on a thread as far as it has come, while they run (the renderer's `shared/items/useOutputs.ts`). It
//! streams to the window as `Output`, only while the window listens; so what a running command printed before then is
//! read: as the thread shows, as a new command starts running, and whenever the watch starts listening again after it
//! broke, heard before or not. A read that began before something was heard never puts back less than was heard. A
//! command that ended is read from what was kept, by its tool call, so it goes from here. It is held apart from the
//! screen ([`super::heard`]): what shows a command's output reads it, and the screen isn't drawn again as it prints.
//!
//! This is the state of it. The reads themselves are the model's: it asks [`Outputs::show`] and
//! [`Outputs::rewatched`] which commands to read (`ReadOutput`), and gives each answer to [`Outputs::read_landed`].

use std::collections::{BTreeMap, HashMap};

use althar_contract::ThreadItem;

use super::handed::{OutputSoFar, outputs_caught_up, with_output};
use super::heard::Hearing;
use super::model::{id_of, tool_call};

/// A tool call that runs a command now: one the store hasn't seen end, on a thread whose turn runs.
fn running_commands(items: &[ThreadItem], turn_running: bool) -> Vec<String> {
    if !turn_running {
        return Vec::new();
    }
    items
        .iter()
        .filter(|item| {
            tool_call(item).is_some_and(|call| {
                call.tool_kind == "execute"
                    && call.output.is_none()
                    && call.status != "completed"
                    && call.status != "failed"
            })
        })
        .map(|item| id_of(item).to_owned())
        .collect()
}

/// A read of a running command's output that began: its answer goes to [`Outputs::read_landed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub thread_id: String,
    pub item_id: String,
    began: u64,
}

/// Commands' output on one thread at a time: another thread's commands aren't this one's.
#[derive(Default)]
pub struct Outputs {
    thread_id: Option<String>,
    outputs: Hearing<OutputSoFar>,
    /// A clock of what was heard and read, so a late read never undoes what came after it began.
    now: u64,
    heard: HashMap<String, u64>,
    running: Vec<String>,
}

impl Outputs {
    pub fn new() -> Self {
        Self::default()
    }

    /// What is held, to hear and to read.
    pub fn hearing(&self) -> &Hearing<OutputSoFar> {
        &self.outputs
    }

    /// The thread shows these items: the commands to read now, where the running ones changed, and what the store has
    /// whole goes from what streamed.
    pub fn show(
        &mut self,
        thread_id: Option<&str>,
        items: &[ThreadItem],
        turn_running: bool,
    ) -> Vec<Read> {
        if self.thread_id.as_deref() != thread_id {
            // Another thread's commands aren't this one's: each has its own.
            self.thread_id = thread_id.map(str::to_owned);
            self.outputs = Hearing::default();
            self.heard.clear();
            self.running.clear();
        }
        let running = running_commands(items, turn_running);
        let changed = running != self.running;
        self.running = running;
        // A command the store has seen end shows what was kept; what streamed of it goes.
        self.outputs
            .change(|current| match outputs_caught_up(current, items) {
                std::borrow::Cow::Borrowed(_) => None,
                std::borrow::Cow::Owned(kept) => Some(kept),
            });
        if changed {
            self.read_running()
        } else {
            Vec::new()
        }
    }

    /// The watch listens again, as it does after it broke: the running commands are read again.
    pub fn rewatched(&mut self) -> Vec<Read> {
        self.read_running()
    }

    fn read_running(&mut self) -> Vec<Read> {
        let Some(thread_id) = self.thread_id.clone() else {
            return Vec::new();
        };
        let running = self.running.clone();
        running
            .into_iter()
            .map(|item_id| {
                self.now += 1;
                Read {
                    thread_id: thread_id.clone(),
                    item_id,
                    began: self.now,
                }
            })
            .collect()
    }

    /// What a read of a command's output answered: kept unless something was heard after it began. A read that failed
    /// (nothing to read yet, or the call ended meanwhile) needs no word: what streams, or what was kept, shows it.
    pub fn read_landed(&mut self, read: &Read, text: &str, dropped: f64) {
        if self.thread_id.as_deref() != Some(&read.thread_id) {
            return;
        }
        if self.heard.get(&read.item_id).copied().unwrap_or(0) > read.began {
            return;
        }
        self.outputs
            .change(|current| Some(with_output(current, &read.item_id, text, dropped)));
    }

    /// An `Output` event of the watch: a command's output so far.
    pub fn heard(&mut self, thread_id: &str, item_id: &str, text: &str, dropped: f64) {
        if self.thread_id.as_deref() != Some(thread_id) {
            return;
        }
        self.now += 1;
        self.heard.insert(item_id.to_owned(), self.now);
        // Only what runs is read again: what was heard of the rest goes.
        let running = &self.running;
        self.heard
            .retain(|each, _| each == item_id || running.contains(each));
        self.outputs
            .change(|current| Some(with_output(current, item_id, text, dropped)));
    }
}

/// Commands' output on a thread as far as it has come, but what the store has seen end.
pub fn printed(
    outputs: &BTreeMap<String, OutputSoFar>,
    items: &[ThreadItem],
) -> BTreeMap<String, OutputSoFar> {
    outputs_caught_up(outputs, items).into_owned()
}
