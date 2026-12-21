//! The renderer's `features/foot` (`apps/desktop/src/renderer/features/foot`): the status line along the window's foot,
//! its models. Not the drawn bar (`Foot.tsx`'s view, its `StatusItem`s, the drawer's drawing and its keyboard handler)
//! or the terminal widget (`TerminalSession`, xterm): those are the view's, once the kit's terminal is ported.
//!
//! - [`store`]: what a project's status line holds (`store.ts`): its runs and terminals as the runtime says them, with
//!   what the person did here shown at once; and the two pure parts of `Foot.tsx` that the store's tests stand on,
//!   [`store::terminal_names`] and [`store::toggle_terminal`].
//! - [`shown`]: whether the line shows at all (`shown.ts`), kept for the next launch.

pub mod shown;
pub mod store;
