//! How a task working Local is said (`shared/tasks/local.ts`): in the person's own checkout, one task at a time, rather
//! than in a worktree of its own; and what one waiting for it waits for.

use althar_contract::CheckoutWait;
use althar_words::args::{Wait, WorkerTasksItem};
use althar_words::words;

fn waiting<R>(wait: &CheckoutWait, said: impl FnOnce(&Wait<'_>) -> R) -> R {
    match wait {
        CheckoutWait::Taken(taken) => said(&Wait {
            why: "taken",
            by: Some(WorkerTasksItem {
                title: &taken.by.title,
            }),
            ..Wait::default()
        }),
        CheckoutWait::Changes(changes) => {
            let overwrites: Option<Vec<&str>> = changes
                .overwrites
                .as_ref()
                .map(|files| files.iter().map(String::as_str).collect());
            said(&Wait {
                why: "changes",
                repository: Some(&changes.repository),
                overwrites: overwrites.as_deref(),
                midway: changes.midway.as_ref().map(|midway| midway.as_str()),
                ..Wait::default()
            })
        }
    }
}

/// Up next, what it waits for, in place of its place in line.
pub fn after(wait: &CheckoutWait) -> String {
    waiting(wait, |wait| words().app.shared.local.after(wait))
}

/// On a card or in the header, what it waits for.
pub fn waits(wait: &CheckoutWait) -> String {
    waiting(wait, |wait| words().app.shared.local.waits(wait))
}
