//! Where each task was opened from (the renderer's `features/task/origin.ts`): the home, or a project on the view it was on
//! then, so Back returns there. A task opened from another task is one more step along: it has that one's origin. A tab
//! opening on the task it was last on keeps the one it had.

use std::collections::HashMap;

use super::place::{At, Place};

/// Where each task was opened from, by the task's place.
#[derive(Default)]
pub struct Origins {
    of: HashMap<(String, String), Place>,
}

fn thread_of(place: &Place) -> Option<(String, String)> {
    match &place.at {
        At::Thread { thread_id } => Some((place.workspace.clone(), thread_id.clone())),
        _ => None,
    }
}

impl Origins {
    /// Where a task was opened from, if the window knows.
    pub fn of(&self, workspace: &str, thread_id: &str) -> Option<&Place> {
        self.of.get(&(workspace.to_owned(), thread_id.to_owned()))
    }

    /// The window goes to a place, from another. With `by_tab`, a tab opens on its task, which keeps the origin it had.
    pub fn went(&mut self, from: Option<&Place>, to: &Place, by_tab: bool) {
        let Some(thread) = thread_of(to) else { return };
        if by_tab || from.and_then(thread_of).as_ref() == Some(&thread) {
            return;
        }
        let origin = from.and_then(|from| match &from.at {
            At::Home { .. } | At::Project { .. } => Some(from.clone()),
            At::Thread { .. } => self.of.get(&thread_of(from)?).cloned(),
            _ => None,
        });
        match origin {
            Some(origin) => self.of.insert(thread, origin),
            None => self.of.remove(&thread),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(origins: &Origins) -> Option<&Place> {
        origins.of("here", "task")
    }

    #[test]
    fn a_task_goes_back_where_it_was_opened_from() {
        let mut origins = Origins::default();
        let task = Place::thread("task").in_workspace("here");
        let project = Place::project("one").in_workspace("here");
        origins.went(Some(&project), &task, false);
        assert_eq!(origin(&origins), Some(&project));
        let home = Place::home().in_workspace("here");
        origins.went(Some(&home), &task, false);
        assert_eq!(origin(&origins), Some(&home));
    }

    #[test]
    fn a_task_opened_from_another_has_that_one_s_origin_and_a_tab_keeps_the_one_it_had() {
        let mut origins = Origins::default();
        let (first, task) = (
            Place::thread("first").in_workspace("here"),
            Place::thread("task").in_workspace("here"),
        );
        let project = Place::project("one").in_workspace("here");
        origins.went(Some(&project), &first, false);
        origins.went(Some(&first), &task, false);
        assert_eq!(origin(&origins), Some(&project));
        origins.went(Some(&Place::home().in_workspace("here")), &task, true);
        assert_eq!(origin(&origins), Some(&project));
        origins.went(None, &task, false);
        assert_eq!(origin(&origins), None);
    }
}
