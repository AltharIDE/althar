//! What the person can do about the places a waiting task waits for (ADR-032; the renderer's
//! `shared/cards/Holders.tsx`): the servers tasks left running that keep one, listed under "Keeping a place" with the task
//! each is from and a Stop, so the person can free the place from where the task waits. A task 2nd or later in its
//! project's line can be put at its front from here. The tasks whose agents are at work aren't named: the count beside
//! "Waiting" says enough.

use althar_contract::{BackgroundCommand, Holder, ThreadItem};

/// A command a task left running, as the list names it: under an id of its own, since two tasks may each have left a
/// `bg-1`.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub command: BackgroundCommand,
    /// Its id in the list: its thread's, then its own.
    pub id: String,
    /// The task it is from.
    pub r#where: String,
    pub thread_id: String,
    /// Its own id on its thread.
    pub left: String,
}

/// Each command with the thread it is on, under an id of its own.
pub fn left_of(holders: Option<&[Holder]>) -> Vec<Left> {
    holders
        .unwrap_or_default()
        .iter()
        .flat_map(|holder| {
            holder.thread_id.iter().flat_map(move |thread_id| {
                holder.running.iter().map(move |command| Left {
                    command: command.clone(),
                    id: format!("{thread_id} {}", command.id),
                    r#where: holder.title.clone(),
                    thread_id: thread_id.clone(),
                    left: command.id.clone(),
                })
            })
        })
        .collect()
}

/// The thread of the newest task card waiting for a free agent, if any.
pub fn newest_waiting(items: &[ThreadItem]) -> Option<String> {
    items.iter().rev().find_map(|item| match item {
        ThreadItem::TaskItem(task) if task.content.queued.is_some() => {
            Some(task.content.thread_id.clone())
        }
        _ => None,
    })
}

/// Whether the list draws at all: commands left running, or a task that can be put at the front of its line.
pub fn shown(left: &[Left], can_front: bool) -> bool {
    !left.is_empty() || can_front
}

/// Where Stop on a command of the list goes: the thread of the task that left it running, and its id there.
pub fn stop_of<'a>(left: &'a [Left], id: &str) -> Option<(&'a str, &'a str)> {
    left.iter()
        .find(|command| command.id == id)
        .map(|command| (command.thread_id.as_str(), command.left.as_str()))
}

/// The address a command of the list answers at, to open.
pub fn url_of<'a>(left: &'a [Left], id: &str) -> Option<&'a str> {
    left.iter()
        .find(|command| command.id == id)?
        .command
        .url
        .as_deref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn holder(thread: Option<&str>, title: &str, running: &[&str]) -> Holder {
        serde_json::from_value(json!({
            "taskId": "t", "threadId": thread, "title": title, "kept": true,
            "running": running.iter().map(|id| json!({
                "id": id, "command": "npm run dev", "ended": null, "name": null, "label": null,
                "startedAt": "2026-05-12T09:00:00.000Z", "url": "http://localhost:4173/",
            })).collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    #[test]
    fn lists_each_command_under_an_id_of_its_own_with_the_thread_it_is_on() {
        let holders = [
            holder(Some("th1"), "One", &["bg-1"]),
            holder(Some("th2"), "Two", &["bg-1"]),
            holder(None, "Three", &["bg-1"]),
        ];
        let left = left_of(Some(&holders));
        assert_eq!(
            left.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(),
            ["th1 bg-1", "th2 bg-1"]
        );
        assert_eq!(stop_of(&left, "th2 bg-1"), Some(("th2", "bg-1")));
        assert_eq!(stop_of(&left, "nope"), None);
        assert_eq!(url_of(&left, "th1 bg-1"), Some("http://localhost:4173/"));
        assert!(shown(&left, false));
        assert!(!shown(&[], false));
        assert!(shown(&[], true));
        assert!(left_of(None).is_empty());
    }
}
