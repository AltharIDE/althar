//! Where a search result is to be revealed once its thread is on screen (the renderer's `features/finder/revealSearch.ts`):
//! the item of a thread the person chose, kept until the destination mounts, including a cold route load. A screen takes
//! what is wanted of its own thread ([`take_for`]) as it draws, and hears of one set while it shows ([`on_wanted`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

thread_local! {
    static WANTED: RefCell<Reveal> = RefCell::default();
    static LISTENERS: RefCell<Vec<Weak<dyn Fn()>>> = RefCell::default();
}

/// Kept until the thread's screen shows, and told to one that does.
pub fn reveal_search(thread_id: &str, item_id: &str) {
    WANTED.with_borrow_mut(|wanted| wanted.reveal(thread_id, item_id));
    let hearing: Vec<Rc<dyn Fn()>> = LISTENERS.with_borrow_mut(|all| {
        all.retain(|one| one.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    });
    for hears in hearing {
        hears();
    }
}

/// The item wanted in this thread, if one is: taken, so it is revealed once.
pub fn take_for(thread_id: &str) -> Option<String> {
    WANTED.with_borrow_mut(|wanted| wanted.take_for(Some(thread_id)))
}

/// Hears each item wanted until it is dropped.
pub struct Hears(#[allow(dead_code)] Rc<dyn Fn()>);

pub fn on_wanted(hears: impl Fn() + 'static) -> Hears {
    let hears: Rc<dyn Fn()> = Rc::new(hears);
    LISTENERS.with_borrow_mut(|all| all.push(Rc::downgrade(&hears)));
    Hears(hears)
}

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
