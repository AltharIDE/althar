//! `thread/Terminal/exitShown`: set by a host that already shows the exit code, like a failed tool's row, so the
//! output does not say it twice. Internal to the thread.

use std::rc::Rc;

use althar_kit::primitives::provide::{Provide, provided};
use gpui_kit::IntoElement;

/// Whether what the output is drawn in already shows its exit code.
pub struct ExitShown(pub bool);

impl ExitShown {
    /// `child`, told whether its host shows the exit code.
    pub fn provide(shown: bool, child: impl IntoElement) -> Provide {
        Provide::new(Rc::new(ExitShown(shown)), child)
    }

    /// Whether the part being made is inside a host that shows it.
    pub fn get() -> bool {
        provided::<ExitShown>().is_some_and(|shown| shown.0)
    }
}
