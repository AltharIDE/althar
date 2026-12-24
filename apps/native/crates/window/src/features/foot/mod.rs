//! The renderer's `features/foot` (`apps/desktop/src/renderer/features/foot`): the status line along the window's foot,
//! the project's runs and terminals, a press raising the drawer on one.
//!
//! - [`view`]: the line and its drawer, as the kit draws them (`Foot.tsx`).
//! - [`store`]: what a project's status line holds (`store.ts`): its runs and terminals as the runtime says them, with
//!   what the person did here shown at once; and the line's pure parts,
//!   [`store::terminal_names`] and [`store::TerminalKey`].
//! - [`shown`]: whether the line shows at all (`shown.ts`), kept for the next launch.
//! - [`terminals`]: the terminals themselves, each drawn by `althar_terminal` on the store's shell.

pub mod shown;
pub mod store;
#[cfg(feature = "views")]
pub mod terminals;
#[cfg(feature = "views")]
pub mod view;
