//! What looking for tasks' conflicts found that the record doesn't say, kept while Althar runs (`unsent`, `cleanHere`,
//! `looking`, packages/runtime/src/workflow/changes/changes.ts, conflicts/changeConflicts.ts): the cards say it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Why a task whose branch conflicts wasn't asked of its lead, or one that couldn't be looked at for a conflict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsent {
    pub why: String,
    /// It was looked at, and conflicts.
    pub checked: bool,
}

/// A pull request whose branch here merged cleanly with what it goes into, as it was last looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clean {
    pub head: Option<String>,
    /// Its host said all the same that it conflicts.
    pub host_said: bool,
}

#[derive(Debug, Default)]
struct Kept {
    /// By its task.
    unsent: HashMap<String, Unsent>,
    /// By its link.
    clean: HashMap<String, Clean>,
    /// The looks the person asked for that are under way, by their task.
    asked: HashMap<String, usize>,
}

#[derive(Debug, Default)]
pub struct LookedFor(Mutex<Kept>);

impl LookedFor {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn unsent(&self, task_id: &str) -> Option<Unsent> {
        self.kept().unsent.get(task_id).cloned()
    }

    /// What a task's card says of its conflict from here on, or nothing; whether that is new.
    pub fn say(&self, task_id: &str, unsent: Option<Unsent>) -> bool {
        let mut kept = self.kept();
        match unsent {
            Some(unsent) => {
                let was = kept.unsent.insert(task_id.to_owned(), unsent.clone());
                was != Some(unsent)
            }
            None => kept.unsent.remove(task_id).is_some(),
        }
    }

    /// Whether a pull request merged cleanly here at this head though its host said it conflicts.
    pub fn is_clean(&self, link_id: &str, head: Option<&str>) -> bool {
        let kept = self.kept();
        let clean = kept.clean.get(link_id);
        clean.is_some_and(|clean| clean.host_said && clean.head.as_deref() == head)
    }

    /// A pull request merged cleanly here, or conflicts; whether it merging cleanly is new.
    pub fn merged(&self, link_id: &str, clean: Option<Clean>) -> bool {
        let mut kept = self.kept();
        match clean {
            Some(clean) => {
                let was = kept.clean.insert(link_id.to_owned(), clean.clone());
                was != Some(clean)
            }
            None => {
                kept.clean.remove(link_id);
                false
            }
        }
    }

    /// Whether a look at the task that the person asked for is under way.
    pub fn is_asked(&self, task_id: &str) -> bool {
        self.kept().asked.contains_key(task_id)
    }

    /// Such a look begins, until `looked`.
    pub fn looking(&self, task_id: &str) {
        *self.kept().asked.entry(task_id.to_owned()).or_default() += 1;
    }

    pub fn looked(&self, task_id: &str) {
        let mut kept = self.kept();
        match kept.asked.get_mut(task_id) {
            Some(left) if *left > 1 => *left -= 1,
            _ => {
                kept.asked.remove(task_id);
            }
        }
    }
}
