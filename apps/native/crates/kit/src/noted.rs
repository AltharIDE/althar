//! What is noted for the app as it runs, and nothing is drawn from: which card shows now, where the pointer rests. A global
//! that is changed says the whole window may have (`Window::refresh`), which a press shouldn't have it do for a note.

use std::cell::RefCell;

use gpui_kit::App;

struct Noted<T>(RefCell<T>);

impl<T: 'static> gpui_kit::Global for Noted<T> {}

/// Reads or changes the app's one `T`, nothing at first. What is drawn from it is asked for by who changes it.
pub fn noted<T: Default + 'static, R>(cx: &mut App, with: impl FnOnce(&mut T) -> R) -> R {
    if !cx.has_global::<Noted<T>>() {
        cx.set_global(Noted(RefCell::new(T::default())));
    }
    with(&mut cx.global::<Noted<T>>().0.borrow_mut())
}
