//! What looking for tasks' conflicts found that the record doesn't say, kept while Althar runs (`unsent`, `cleanHere`,
//! `looking`, packages/runtime/src/workflow/changes/changes.ts, conflicts/changeConflicts.ts): the cards say it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Why a conflict wasn't asked of its lead, or a branch couldn't be looked at for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsent {
    pub why: String,
    /// It was looked at, and conflicts.
    pub checked: bool,
    /// On its card; else only in the log.
    shown: bool,
    /// Said of the person's Resolve now: it stays, though the rules leave the conflict to them, until it is answered.
    pressed: bool,
}

impl Unsent {
    /// Of one looked at that conflicts, for its card.
    pub fn conflicts(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            checked: true,
            shown: true,
            pressed: false,
        }
    }

    pub fn checked(self, checked: bool) -> Self {
        Self { checked, ..self }
    }

    pub fn shown(self, shown: bool) -> Self {
        Self { shown, ..self }
    }

    pub fn pressed(self, pressed: bool) -> Self {
        Self { pressed, ..self }
    }
}

/// What a reason about a repository's branch merging here is kept by; one about a pull request, by its link.
pub fn here_of(slug: &str, base: &str) -> String {
    format!("{slug}:{base}")
}

/// What keeping a reason changed.
pub struct Said {
    /// It isn't what was said of it last.
    pub is_new: bool,
    /// The task's card says something else from it.
    pub shows: bool,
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
    /// By its task, then by what each is about, in the order they were found: what is found of one says nothing of another.
    unsent: HashMap<String, Vec<(String, Unsent)>>,
    /// By its link.
    clean: HashMap<String, Clean>,
    /// The looks the person asked for that are under way, by their task.
    asked: HashMap<String, usize>,
    /// The rounds that wait for what their lead did on its worker, by their task, each with why.
    waits_back: HashMap<String, (String, String)>,
}

impl Kept {
    /// What a task's card says, the first that stands: of what conflicts, before what couldn't be looked at.
    fn says(&self, task_id: &str) -> Option<&Unsent> {
        let shown = || {
            let all = self.unsent.get(task_id).into_iter().flatten();
            all.map(|(_, one)| one).filter(|one| one.shown)
        };
        shown().find(|one| one.checked).or_else(|| shown().next())
    }

    fn of(&self, task_id: &str, about: &str) -> Option<&Unsent> {
        let mut all = self.unsent.get(task_id)?.iter();
        all.find(|(of, _)| of == about).map(|(_, one)| one)
    }

    /// Changes what is kept of a task; whether its card says something else from it.
    fn change(&mut self, task_id: &str, change: impl FnOnce(&mut Vec<(String, Unsent)>)) -> bool {
        let as_said = |one: &Unsent| (one.why.clone(), one.checked);
        let was = self.says(task_id).map(as_said);
        let mut all = self.unsent.remove(task_id).unwrap_or_default();
        change(&mut all);
        if !all.is_empty() {
            self.unsent.insert(task_id.to_owned(), all);
        }
        was != self.says(task_id).map(as_said)
    }
}

#[derive(Debug, Default)]
pub struct LookedFor(Mutex<Kept>);

impl LookedFor {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a task's card says of its conflict.
    pub fn unsent(&self, task_id: &str) -> Option<Unsent> {
        self.kept().says(task_id).cloned()
    }

    /// Whether anything on its card is about this.
    pub fn is_said(&self, task_id: &str, about: &str) -> bool {
        self.kept().of(task_id, about).is_some_and(|one| one.shown)
    }

    /// Whether what is kept about this was said of the person's Resolve now.
    pub fn is_pressed(&self, task_id: &str, about: &str) -> bool {
        self.kept()
            .of(task_id, about)
            .is_some_and(|one| one.pressed)
    }

    /// Keeps why, in the place of what was said of it before.
    pub fn say(&self, task_id: &str, about: &str, unsent: Unsent) -> Said {
        let mut kept = self.kept();
        let was = kept.of(task_id, about);
        let is_new = was.is_none_or(|was| was.why != unsent.why);
        let pressed = unsent.pressed || was.is_some_and(|was| was.pressed);
        let unsent = unsent.pressed(pressed);
        let shows = kept.change(task_id, |all| {
            match all.iter_mut().find(|(of, _)| of == about) {
                Some((_, one)) => *one = unsent,
                None => all.push((about.to_owned(), unsent)),
            }
        });
        Said { is_new, shows }
    }

    /// Nothing to say of it any more; whether the task's card says something else from it.
    pub fn forget(&self, task_id: &str, about: &str) -> bool {
        self.kept()
            .change(task_id, |all| all.retain(|(of, _)| of != about))
    }

    /// Of what the task has still, and nothing else; whether its card says something else from it.
    pub fn only(&self, task_id: &str, still: &[String]) -> bool {
        self.kept()
            .change(task_id, |all| all.retain(|(of, _)| still.contains(of)))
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

    /// Why a round waits for its lead's work on its worker to come in, where it does.
    pub fn waits_back(&self, task_id: &str) -> Option<(String, String)> {
        self.kept().waits_back.get(task_id).cloned()
    }

    /// Keeps that a round waits for that, and why; whether that is new.
    pub fn wait_back(&self, task_id: &str, round_id: &str, why: String) -> bool {
        let waits = (round_id.to_owned(), why);
        let was = self
            .kept()
            .waits_back
            .insert(task_id.to_owned(), waits.clone());
        was != Some(waits)
    }

    /// It came in, or the round no longer waits for it.
    pub fn came_back(&self, task_id: &str) {
        self.kept().waits_back.remove(task_id);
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

#[cfg(test)]
mod tests {
    use super::{LookedFor, Unsent};

    #[test]
    fn a_reason_is_kept_by_what_it_is_about_and_the_first_that_conflicts_is_said() {
        let kept = LookedFor::default();
        let says = |why: Option<&str>| {
            assert_eq!(kept.unsent("task").map(|one| one.why).as_deref(), why);
        };
        let say = |about: &str, unsent: Unsent| {
            let said = kept.say("task", about, unsent);
            (said.is_new, said.shows)
        };
        let unlooked = Unsent::conflicts("Couldn’t look.").checked(false);
        assert_eq!(say("one", unlooked), (true, true));
        assert_eq!(say("two", Unsent::conflicts("Stopped.")), (true, true));
        assert_eq!(say("three", Unsent::conflicts("No lead.")), (true, false));
        says(Some("Stopped."));
        assert_eq!(say("two", Unsent::conflicts("Stopped.")), (false, false));
        // One that is clean takes nothing from another.
        assert!(!kept.forget("task", "three"));
        assert!(kept.forget("task", "two"));
        says(Some("Couldn’t look."));
        assert!(kept.only("task", &[]));
        says(None);
    }

    #[test]
    fn what_was_said_of_a_press_stays_so_as_it_is_said_again() {
        let kept = LookedFor::default();
        kept.say("task", "one", Unsent::conflicts("Stopped.").pressed(true));
        kept.say("task", "one", Unsent::conflicts("It’s off."));
        assert!(kept.is_pressed("task", "one"));
        kept.forget("task", "one");
        assert!(!kept.is_pressed("task", "one"));
    }
}
