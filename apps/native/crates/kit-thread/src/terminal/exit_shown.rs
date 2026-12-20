//! `thread/Terminal/exitShown`: set by a host that already shows the exit code, like a failed Tool's row, so the output
//! inside it does not say it twice. Internal to the thread.

use std::rc::Rc;

use althar_kit::primitives::{Provide, provided};
use gpui_kit::IntoElement;

/// The web's `ExitShown` context: given by a host that shows the exit code itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExitShown(pub bool);

impl ExitShown {
    /// `child`, with every terminal made inside it told whether its host shows the exit code.
    pub fn provide(shown: bool, child: impl IntoElement) -> Provide {
        Provide::new(Rc::new(ExitShown(shown)), child)
    }
}

/// Whether the host of the part being made shows the exit code: the context's default, false, where none says.
pub fn exit_shown() -> bool {
    provided::<ExitShown>().is_some_and(|shown| shown.0)
}
