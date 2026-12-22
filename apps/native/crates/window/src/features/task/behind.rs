//! What goes on behind a task, outside its conversation, as the chip over its composer shows it (the renderer's
//! `features/task/thread/behind.ts`): why it waits, the pull requests it listens to, and what was last heard from them.
//! What runs behind it is `shared/tasks/running.rs`'s.

use althar_contract::{ArrivalItem, ThreadItem, ThreadSnapshot, ThreadSnapshotTask};
use althar_kit_composer::behind::{BehindHolder, BehindWait, Heard, HeardKey, ListenSource};
use althar_words::words;
use jiff::Timestamp;

use crate::shared::models::agents::up_next_words;
use crate::shared::thread::kit;
use crate::shared::thread::view::heard_verb;
use crate::shared::words::{ago, product_brand};

/// Why it waits, where it does: where it stands in its project's line, held back for now until what frees it, and the tasks
/// that hold the places, those kept only by what they left running by its names, which can be stopped from here where its
/// thread is known.
pub fn wait_of(task: &ThreadSnapshotTask) -> Option<BehindWait> {
    if task.queued.is_none() && task.place.is_none() {
        return None;
    }
    let queued = task.queued.as_ref();
    let holders = queued.and_then(|queued| queued.holders.as_deref());
    Some(BehindWait {
        place: task.place.map(|place| up_next_words(place as f64).into()),
        held: queued
            .and_then(|queued| queued.held.as_ref())
            .map(|why| words().kit.chrome.load.frees_up(why.as_str()).into()),
        holders: holders
            .unwrap_or_default()
            .iter()
            .map(|holder| BehindHolder {
                id: holder.task_id.clone().into(),
                title: holder.title.clone().into(),
                kept_by: holder.kept.then(|| {
                    holder
                        .running
                        .iter()
                        .map(|command| {
                            command
                                .name
                                .as_ref()
                                .or(command.label.as_ref())
                                .unwrap_or(&command.command)
                                .clone()
                        })
                        .collect()
                }),
                stoppable: holder.kept && holder.thread_id.is_some() && !holder.running.is_empty(),
            })
            .collect(),
    })
}

fn arrivals(items: &[ThreadItem]) -> impl DoubleEndedIterator<Item = &ArrivalItem> {
    items.iter().filter_map(|item| match item {
        ThreadItem::ArrivalItem(arrival) => Some(arrival),
        _ => None,
    })
}

/// The task's pull requests it still listens to, each with when it last heard from it.
pub fn listening_of(
    head: &ThreadSnapshot,
    items: &[ThreadItem],
    now: Timestamp,
) -> Vec<ListenSource> {
    head.task
        .changes
        .iter()
        .filter(|change| change.listening)
        .map(|change| {
            let label = format!("{} {}{}", change.short, change.prefix, change.number.get());
            // An arrival names its pull request as the label does.
            let last = arrivals(items).rfind(|arrival| arrival.content.r#where == label);
            ListenSource {
                id: change.url.clone().into(),
                mark: kit::brand(&format!("{:?}", product_brand(change.product))),
                label: label.into(),
                place: Some(change.repository.clone().into()),
                what: Some(words().app.task.behind.listens_for.into()),
                last: last.map(|arrival| ago(&arrival.created_at, now).into()),
            }
        })
        .collect()
}

/// The last thing heard while the task is open, for the pill to say for a moment; nothing for what had arrived before it
/// opened (`useHeard`).
#[derive(Default)]
pub struct Hearing {
    /// The newest arrival when the thread was first read: none for no arrival, unset before it was read.
    first: Option<Option<String>>,
}

impl Hearing {
    pub fn heard(&mut self, items: &[ThreadItem]) -> Option<Heard> {
        let latest = arrivals(items).next_back();
        let first = self
            .first
            .get_or_insert_with(|| latest.map(|arrival| arrival.id.clone()));
        let latest = latest.filter(|latest| first.as_ref() != Some(&latest.id))?;
        let content = &latest.content;
        Some(Heard {
            key: HeardKey::Text(latest.id.clone()),
            text: words()
                .app
                .task
                .behind
                .heard(
                    content.from.as_deref(),
                    &heard_verb(content),
                    Some(&content.r#where),
                )
                .into(),
        })
    }
}
