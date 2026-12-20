//! The shapes of the handlers the overlays and choosing parts keep: named once, so a part's fields read as what they
//! hold.

use std::rc::Rc;

use gpui_kit::{AnyElement, App, Window};

/// Called with a value: what was chosen, whether it is on, where it was picked.
pub(crate) type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
/// Called with nothing: a close, a step back, a reset.
pub(crate) type Then = Rc<dyn Fn(&mut Window, &mut App)>;
/// Asked as it closes whether focus goes back.
pub(crate) type Asks = Rc<dyn Fn(&App) -> bool>;
/// A part made once the frame has a window to make it in.
pub(crate) type Make = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;
