//! What a handler changed before it asked for the window to be drawn again ([`crate::Window::refresh`]), so that only what
//! read it is.
//!
//! `state.update(cx, …); window.refresh()` says what changed as well as `cx.notify()` would: the entity updated. It is noted
//! here from the start of each handler, or of the update a task makes, to the refresh. A handler that updated nothing, or
//! changed a global, changed something GPUI can't see read: the window is drawn whole for it, as it always was.

use crate::EntityId;
use gpui_util::collections::FxHashSet;
use std::cell::{Cell, RefCell};

thread_local! {
    static ENTITIES: RefCell<FxHashSet<EntityId>> = RefCell::default();
    static GLOBALS: Cell<bool> = const { Cell::new(false) };
    /// The handler has asked already, and what it had changed by then was told.
    static TOLD: Cell<bool> = const { Cell::new(false) };
    /// While a window is drawn, views and states are updated to be drawn, not changed.
    static DRAWING: Cell<bool> = const { Cell::new(false) };
}

/// An entity was given out to be changed.
pub(crate) fn entity(id: EntityId) {
    if !DRAWING.get() {
        ENTITIES.with_borrow_mut(|entities| entities.insert(id));
    }
}

/// A global was.
pub(crate) fn global() {
    if !DRAWING.get() {
        GLOBALS.set(true);
    }
}

/// A handler begins: what was changed before it isn't what it asks for.
pub(crate) fn begin() {
    ENTITIES.with_borrow_mut(FxHashSet::clear);
    GLOBALS.set(false);
    TOLD.set(false);
}

/// The entities changed since the handler began or last asked; none where that isn't all that may have changed. One that
/// asks again having changed nothing since, as what shuts a menu does after what the menu tells of it, asks for what it
/// told the first time: an empty set.
pub(crate) fn take() -> Option<FxHashSet<EntityId>> {
    let entities = ENTITIES.with_borrow_mut(std::mem::take);
    let known = !GLOBALS.replace(false) && (!entities.is_empty() || TOLD.get());
    if known {
        TOLD.set(true);
    }
    known.then_some(entities)
}

/// Runs `draw`, in which nothing is changed.
pub(crate) fn while_drawing<R>(draw: impl FnOnce() -> R) -> R {
    struct Drawn(bool);
    impl Drop for Drawn {
        fn drop(&mut self) {
            DRAWING.set(self.0);
        }
    }
    let _drawn = Drawn(DRAWING.replace(true));
    draw()
}
