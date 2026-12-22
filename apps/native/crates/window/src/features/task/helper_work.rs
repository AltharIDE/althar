//! A helper's work, opened in place under its row in its lead's thread (the renderer's `thread/HelperWork.tsx`): what it
//! said and what it ran, from its own thread, the latest last, read again every few seconds while it is open.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey, Workspace};
use althar_contract::{
    AgentTextItemKind, GetThreadPayload, Lane, ThreadItem, ThreadSnapshot, calls,
};
use althar_words::words;
use indexmap::IndexMap;

use crate::model::{Scope, Task};
use crate::shared::items::model::id_of;
use crate::shared::thread::parts::notice_words;

/// How many of its latest items it shows.
const SHOWN: i64 = 40;
/// How often it is read again while open.
const EVERY: u64 = 3_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Spoke,
    Ran,
    Said,
}

/// One of a helper's items as a line: what it said, the first lines; a tool it ran, by its title; what Althar said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub kind: LineKind,
    pub words: String,
}

pub fn lines_of(items: &[ThreadItem]) -> Vec<Line> {
    items
        .iter()
        .filter_map(|item| {
            let (kind, words) = match item {
                ThreadItem::AgentTextItem(said) if said.kind == AgentTextItemKind::AgentMessage => {
                    let first: Vec<&str> = said.content.text.trim().split('\n').take(3).collect();
                    (LineKind::Spoke, first.join(" "))
                }
                ThreadItem::ToolCallItem(call) => {
                    let ran = words().app.task.helper_work.ran(&call.content.title);
                    (LineKind::Ran, ran)
                }
                ThreadItem::NoticeItem(notice) => (LineKind::Said, notice_words(&notice.content).0),
                _ => return None,
            };
            (!words.is_empty()).then(|| Line {
                id: id_of(item).to_owned(),
                kind,
                words,
            })
        })
        .collect()
}

/// What is shown under a helper's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shows {
    /// Being read, couldn't be, or nothing yet: a line that says so.
    Line(&'static str),
    Work(Vec<Line>),
}

struct Open {
    watch: Watch<ThreadSnapshot>,
    _poll: Task,
}

/// The helpers whose work is open, by their threads. Clones are the same.
#[derive(Clone)]
pub struct HelperWork {
    workspace: Rc<Workspace>,
    scope: Scope,
    open: Rc<RefCell<IndexMap<String, Open>>>,
}

impl HelperWork {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> HelperWork {
        HelperWork {
            workspace,
            scope: scope.clone(),
            open: Rc::default(),
        }
    }

    /// Opens a helper's work, or closes it.
    pub fn toggle(&self, thread_id: &str) {
        let closed = self.open.borrow_mut().shift_remove(thread_id).is_some();
        if !closed {
            let open = self.read(thread_id);
            self.open.borrow_mut().insert(thread_id.to_owned(), open);
        }
        self.scope.changed();
    }

    fn read(&self, thread_id: &str) -> Open {
        let read = Read::call::<calls::GetThread>(
            ReadKey::new("helper-work").and(thread_id),
            GetThreadPayload {
                thread_id: thread_id.to_owned(),
                limit: Some(SHOWN),
                ..Default::default()
            },
        )
        .stale_after(Some(0));
        let (reads, told) = (self.workspace.reads().clone(), self.scope.clone());
        let watch = reads.watch(&read, true, move || told.changed());
        let (sleeper, key) = (self.scope.clone(), read.key.clone());
        let poll = self.scope.spawn(async move {
            loop {
                sleeper.sleep(EVERY).await;
                reads.refetch(&key, Lane::Background);
            }
        });
        Open { watch, _poll: poll }
    }

    /// What is under a helper's row: nothing while it is closed.
    pub fn shows(&self, thread_id: &str) -> Option<Shows> {
        let text = &words().app.task.helper_work;
        let open = self.open.borrow();
        let read = &open.get(thread_id)?.watch;
        Some(match read.data() {
            None if read.failed().is_some() => Shows::Line(text.failed),
            None => Shows::Line(text.loading),
            Some(thread) => match lines_of(&thread.items) {
                lines if lines.is_empty() => Shows::Line(text.nothing),
                lines => Shows::Work(lines),
            },
        })
    }
}
