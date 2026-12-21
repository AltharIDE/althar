//! Whether the status line along the window's foot shows at all (the renderer's `features/foot/shown.ts`), as the person
//! last set it from the project's ⋯ menu: this window's own, kept across launches, and the same on every screen.
//! Hidden, it takes the bar away completely; showing it brings it back at once.
//!
//! The renderer's module-level state and `useSyncExternalStore` become a value made on the window's [`Saved`] (its
//! `localStorage`), cloned to each screen; its listeners are how a view is told. Not ported: the hook (`useFootShown`),
//! which is a view's reading of [`FootShown`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::state::Saved;

const KEY: &str = "althar.foot";

type Listener = Rc<dyn Fn()>;

struct Inner {
    saved: Saved,
    current: Cell<bool>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: Cell<u64>,
}

/// Whether the bar shows. Clones are the same.
#[derive(Clone)]
pub struct FootShown {
    inner: Rc<Inner>,
}

impl FootShown {
    /// What was kept: shown unless it was last hidden.
    pub fn new(saved: &Saved) -> FootShown {
        let current = saved.get(KEY).as_deref() != Some("false");
        FootShown {
            inner: Rc::new(Inner {
                saved: saved.clone(),
                current: Cell::new(current),
                listeners: RefCell::new(Vec::new()),
                next: Cell::new(0),
            }),
        }
    }

    /// Whether the bar shows now.
    pub fn shown(&self) -> bool {
        self.inner.current.get()
    }

    /// Shows or hides the bar, at once, and keeps it.
    pub fn set(&self, next: bool) {
        if next == self.inner.current.get() {
            return;
        }
        self.inner.current.set(next);
        self.inner.saved.set(KEY, next.to_string());
        let listeners: Vec<Listener> = self
            .inner
            .listeners
            .borrow()
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener();
        }
    }

    /// Calls `listener` each time it changes, until the id given is let go (`unlisten`).
    pub fn listen(&self, listener: impl Fn() + 'static) -> u64 {
        let id = self.inner.next.get() + 1;
        self.inner.next.set(id);
        self.inner
            .listeners
            .borrow_mut()
            .push((id, Rc::new(listener)));
        id
    }

    pub fn unlisten(&self, id: u64) {
        self.inner
            .listeners
            .borrow_mut()
            .retain(|(one, _)| *one != id);
    }
}
