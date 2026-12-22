//! An artifact asked to open as itself, in its project's Artifacts (`opening.ts`): from a canvas beside a conversation, a
//! thread's picture of it or its card on the board, which take the person to the artifact. The Artifacts view takes the
//! ask as it shows, or as it is asked while it shows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// A project, by its workspace and its id.
type At = (String, String);

thread_local! {
    static ASKED: RefCell<HashMap<At, String>> = RefCell::default();
    static LISTENERS: RefCell<Vec<Weak<dyn Fn()>>> = RefCell::default();
}

/// Asks the project's Artifacts view to open `artifact` as itself: a canvas, or one still drawing its first version by its
/// chat's task.
pub fn ask_to_open(workspace: &str, project_id: &str, artifact: &str) {
    ASKED.with_borrow_mut(|asked| {
        asked.insert(
            (workspace.to_owned(), project_id.to_owned()),
            artifact.to_owned(),
        )
    });
    let hearing: Vec<Rc<dyn Fn()>> = LISTENERS.with_borrow_mut(|all| {
        all.retain(|one| one.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    });
    for hears in hearing {
        hears();
    }
}

/// What was asked to open in this project's Artifacts, taken: it opens once.
pub fn take_asked(workspace: &str, project_id: &str) -> Option<String> {
    ASKED.with_borrow_mut(|asked| asked.remove(&(workspace.to_owned(), project_id.to_owned())))
}

/// Hears each ask until it is dropped, to take it while the view shows.
pub struct Asks(#[allow(dead_code)] Rc<dyn Fn()>);

pub fn on_asked(hears: impl Fn() + 'static) -> Asks {
    let hears: Rc<dyn Fn()> = Rc::new(hears);
    LISTENERS.with_borrow_mut(|all| all.push(Rc::downgrade(&hears)));
    Asks(hears)
}
