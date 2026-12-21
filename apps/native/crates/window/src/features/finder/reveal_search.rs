//! Where a search result is to be revealed once its thread is on screen (the renderer's `features/finder/revealSearch.ts`):
//! the item of a thread the person chose, kept until the destination mounts, including a cold route load.
//!
//! The renderer keeps it in a module-level variable with the listeners of a `useSyncExternalStore`; here it is a value the
//! window owns ([`Reveal`]), and whoever holds it tells its views as it changes. What is left to the view model's author
//! is the hook `useSearchReveal(threadId, show)`: it watches the target, and, as one is set for its own thread, takes it
//! ([`Reveal::take_for`]) and calls `show(itemId)`; the subscription and the effect are its own.

/// The item to reveal, in its thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub thread_id: String,
    pub item_id: String,
}

/// What is to be revealed, kept until the destination mounts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reveal {
    target: Option<Target>,
}

impl Reveal {
    /// Kept until the destination mounts, including a cold route load (`revealSearch`).
    pub fn reveal(&mut self, thread_id: &str, item_id: &str) {
        self.target = Some(Target {
            thread_id: thread_id.to_owned(),
            item_id: item_id.to_owned(),
        });
    }

    /// What is wanted now.
    pub fn wanted(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    /// The item wanted in this thread, if one is: taken, so it is revealed once.
    pub fn take_for(&mut self, thread_id: Option<&str>) -> Option<String> {
        let wanted = self.target.as_ref()?;
        if Some(wanted.thread_id.as_str()) != thread_id {
            return None;
        }
        self.target.take().map(|target| target.item_id)
    }
}
