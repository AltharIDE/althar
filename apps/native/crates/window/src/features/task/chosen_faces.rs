//! The face the person picked for each task, kept while the app is open: for the tasks picked in last.

use std::cell::RefCell;

use indexmap::IndexMap;

use super::standing::Face;

/// How many tasks' faces are kept: one long left opens on its own again.
const KEPT: usize = 200;

thread_local! {
    static CHOSEN: RefCell<IndexMap<String, Face>> = RefCell::default();
}

pub fn chosen_face(task_id: &str) -> Option<Face> {
    CHOSEN.with_borrow(|chosen| chosen.get(task_id).copied())
}

/// Keeps the face picked for a task, as the latest picked.
pub fn choose_face(task_id: &str, face: Face) {
    CHOSEN.with_borrow_mut(|chosen| {
        chosen.shift_remove(task_id);
        chosen.insert(task_id.to_owned(), face);
        while chosen.len() > KEPT {
            chosen.shift_remove_index(0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Face, KEPT, choose_face, chosen_face};

    #[test]
    fn keeps_the_faces_of_the_tasks_picked_in_last() {
        choose_face("first", Face::Out);
        choose_face("again", Face::Out);
        for at in 0..KEPT - 1 {
            choose_face(&format!("task-{at}"), Face::Graph);
        }
        assert_eq!(chosen_face("first"), None);
        assert_eq!(chosen_face("again"), Some(Face::Out));
        choose_face("again", Face::Talk);
        assert_eq!(chosen_face("again"), Some(Face::Talk));
        choose_face("last", Face::Out);
        assert_eq!(chosen_face("task-0"), None);
        assert_eq!(chosen_face("again"), Some(Face::Talk));
    }
}
