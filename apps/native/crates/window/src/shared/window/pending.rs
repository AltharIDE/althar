//! What a place shows while what it shows is read (`shared/window/Pending.tsx`), when that takes longer than a glance:
//! under the window's bar, the shape of what is coming, never a spinner and never an empty screen that might read as
//! nothing there. Its words are for those who can't see it. The shapes are the view's (the kit's skeletons); what a
//! screen reader hears of each is here.

use althar_words::words;

/// What a place is waiting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending<'a> {
    /// A place with a thread: a task's, or a project's coordinator.
    Thread,
    /// The home: what waits on the person, as cards, and the projects beside it.
    Workspace,
    /// A page of settings or rules: its heading and a few lines.
    Page,
    /// A part of a screen, as the screen says it.
    Part(&'a str),
}

/// The words a screen reader hears of what is coming.
pub fn pending_label(pending: Pending<'_>) -> String {
    let text = words().app.shared.pending;
    match pending {
        Pending::Thread => text.thread.to_string(),
        Pending::Workspace => text.home.to_string(),
        Pending::Page => text.page.to_string(),
        Pending::Part(label) => label.to_string(),
    }
}
