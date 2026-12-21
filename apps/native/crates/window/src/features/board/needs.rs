//! What waits on the person in a project, as the bar's count previews it: every call, a task's once, then what waits on
//! issues to file, then work ready to accept, in the board's order. Each opens its task (`thread_id`), where it is
//! answered or accepted; the count itself opens the first. On a task's screen (`here`, its thread), that task is listed
//! but opens nothing, and the count opens the first of the others.

use super::cards::calls::{call_card_of, call_kind_of};
use super::lanes::Lanes;
use crate::shared::calls::where_of;
use crate::shared::tasks::waiting::{ReadyTask, issues_word_of, ready_word_of};

/// One thing that waits on the person, as the bar lists it.
// kit: chrome/WorkNeed once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkNeed {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub meta: Option<String>,
    pub at: Option<String>,
    /// The task on screen: listed, but it opens nothing.
    pub here: bool,
    /// The thread it opens, where it is answered or accepted (`onOpen`).
    pub thread_id: String,
}

/// What waits, each kind in its turn: the calls of a waiting task, the calls no task waits on, the tasks that wait on
/// issues, and the work ready to accept. `now` is the time its calls' ages are said from.
pub fn needs_of(
    lanes: &Lanes,
    name: &dyn Fn(Option<&str>) -> String,
    here: Option<&str>,
    now: &str,
) -> Vec<WorkNeed> {
    let is_here = |thread_id: &str| here == Some(thread_id);
    let mut needs = Vec::new();
    for waiting in &lanes.waiting {
        let card = call_card_of(&waiting.call, name, false, now);
        needs.push(WorkNeed {
            id: waiting.call.id.clone(),
            kind: call_kind_of(&waiting.call).to_owned(),
            title: card.title,
            meta: Some(waiting.task.title.clone()),
            at: Some(card.at),
            here: is_here(&waiting.task.thread_id),
            thread_id: waiting.task.thread_id.clone(),
        });
    }
    for call in &lanes.calls {
        let card = call_card_of(call, name, false, now);
        needs.push(WorkNeed {
            id: call.id.clone(),
            kind: card.kind,
            title: card.title,
            meta: Some(where_of(call.task_title.as_deref())),
            at: Some(card.at),
            here: is_here(&call.thread_id),
            thread_id: call.thread_id.clone(),
        });
    }
    for work in &lanes.issues {
        needs.push(WorkNeed {
            id: work.task_id.clone(),
            kind: issues_word_of(work.issues.as_ref()).to_owned(),
            title: work.title.clone(),
            meta: None,
            at: None,
            here: is_here(&work.thread_id),
            thread_id: work.thread_id.clone(),
        });
    }
    for work in &lanes.ready {
        // A review drafted: their pull request; else its own, or its branch.
        let meta = match (&work.reviewing, &work.change) {
            (Some(reviewing), _) => Some(
                althar_words::words()
                    .app
                    .projects
                    .board_needs
                    .reviewing(reviewing.number as f64, &reviewing.author),
            ),
            (None, None) => work.branch.clone(),
            (None, Some(change)) => Some(format!(
                "{} {}{}",
                change.short,
                change.prefix,
                super::cards::whole(change.number.get())
            )),
        };
        needs.push(WorkNeed {
            id: work.task_id.clone(),
            kind: ready_word_of(&ReadyTask::of(work)),
            title: work.title.clone(),
            meta: work
                .checks_back
                .clone()
                .or_else(|| work.handed_back.clone())
                .or(meta),
            at: None,
            here: is_here(&work.thread_id),
            thread_id: work.thread_id.clone(),
        });
    }
    needs
}

/// The thread of the first thing that waits on the person, as the count opens it: never `here`, the one already on
/// screen.
pub fn first_need_of(lanes: &Lanes, here: Option<&str>) -> Option<String> {
    lanes
        .waiting
        .iter()
        .map(|waiting| waiting.task.thread_id.as_str())
        .chain(lanes.calls.iter().map(|call| call.thread_id.as_str()))
        .chain(lanes.issues.iter().map(|work| work.thread_id.as_str()))
        .chain(lanes.ready.iter().map(|work| work.thread_id.as_str()))
        .find(|thread_id| here != Some(*thread_id))
        .map(str::to_owned)
}
