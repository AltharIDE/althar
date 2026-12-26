//! What streams to the window on a thread while it listens, an agent's words as it writes them and a command's output as
//! it prints it, held apart from the screen the thread is on (the renderer's `shared/items/heard.ts`): what hears it
//! writes here (`outputs`, `streamed`), and only what shows it reads it. A word streamed, twenty a second while an agent
//! writes, draws the thread, not the screen around it: its header, its composer, its board.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// What is held of a thread's streams, by item.
pub type Held<T> = Rc<BTreeMap<String, T>>;

struct Inner<T> {
    held: Held<T>,
    listeners: Vec<(u64, Rc<dyn Fn()>)>,
    next: u64,
}

/// What hears a thread's streams: it changes what is held, and those reading it hear so.
pub struct Hearing<T> {
    inner: Rc<RefCell<Inner<T>>>,
}

impl<T> Clone for Hearing<T> {
    fn clone(&self) -> Self {
        Hearing {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Default for Hearing<T> {
    fn default() -> Self {
        Hearing {
            inner: Rc::new(RefCell::new(Inner {
                held: Rc::new(BTreeMap::new()),
                listeners: Vec::new(),
                next: 0,
            })),
        }
    }
}

/// A listener's hold on what it hears: it stops hearing as this is dropped.
pub struct Listening<T> {
    hearing: Hearing<T>,
    id: u64,
}

impl<T> Drop for Listening<T> {
    fn drop(&mut self) {
        self.hearing
            .inner
            .borrow_mut()
            .listeners
            .retain(|(id, _)| *id != self.id);
    }
}

impl<T> Hearing<T> {
    /// What is held now: the same `Rc` while nothing changed it.
    pub fn read(&self) -> Held<T> {
        self.inner.borrow().held.clone()
    }

    /// Hears each change of what is held.
    pub fn subscribe(&self, listener: impl Fn() + 'static) -> Listening<T> {
        let mut inner = self.inner.borrow_mut();
        inner.next += 1;
        let id = inner.next;
        inner.listeners.push((id, Rc::new(listener)));
        Listening {
            hearing: self.clone(),
            id,
        }
    }

    /// Changes what is held; `None` is what was there, which changes nothing and tells nobody.
    pub fn change(&self, next: impl FnOnce(&BTreeMap<String, T>) -> Option<BTreeMap<String, T>>) {
        let now = {
            let held = self.read();
            next(&held)
        };
        let Some(now) = now else { return };
        let listeners: Vec<Rc<dyn Fn()>> = {
            let mut inner = self.inner.borrow_mut();
            inner.held = Rc::new(now);
            inner.listeners.iter().map(|(_, one)| one.clone()).collect()
        };
        for listener in listeners {
            listener();
        }
    }
}
