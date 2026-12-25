//! Where each task was opened from (the renderer's `features/task/origin.ts`): the home, or a project on the view it was on
//! then, so Back returns there. A task opened from another task is one more step along: it has that one's origin. A tab
//! opening on the task it was last on keeps the one it had.

use std::collections::HashMap;

use super::place::{At, Place, ProjectSearch};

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

/// A project's place on the view it is on, not the one its address first asked for: `room`, as the tabs keep it. The
/// automation `open` stays with it in Automations alone.
pub fn on_view(from: &Place, room: Option<String>, open: Option<String>) -> Place {
    let mut place = from.clone();
    if let (At::Project { search, .. }, Some(room)) = (&mut place.at, room) {
        let automation = open.filter(|_| room == "automations");
        *search = ProjectSearch {
            room: Some(room),
            section: None,
            automation,
        };
    }
    place
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_back_to_the_view_the_project_was_on_not_the_one_its_address_asked_for() {
        let asked = |room: &str, automation: Option<&str>| Place {
            workspace: "here".into(),
            at: At::Project {
                project_id: "p".into(),
                search: ProjectSearch {
                    room: Some(room.into()),
                    section: None,
                    automation: automation.map(str::to_owned),
                },
            },
        };
        let artifacts = asked("artifacts", None);
        assert_eq!(
            on_view(&artifacts, Some("both".into()), None),
            asked("both", None)
        );
        assert_eq!(on_view(&artifacts, None, None), artifacts);
        let automation = asked("automations", Some("a1"));
        let on =
            |room: &str, open: &str| on_view(&automation, Some(room.into()), Some(open.into()));
        assert_eq!(on("automations", "a1"), automation);
        // Opened since from the tab, or none.
        assert_eq!(on("automations", "new"), asked("automations", Some("new")));
        assert_eq!(
            on_view(&automation, Some("automations".into()), None),
            asked("automations", None)
        );
        assert_eq!(on("board", "a1"), asked("board", None));
    }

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
