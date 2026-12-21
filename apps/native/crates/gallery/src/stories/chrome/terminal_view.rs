//! `chrome/TerminalView` has no stories of its own. `StatusLine`'s `DrawerOnATerminal` draws it over an `EchoTerminal`,
//! a local component made of the web's xterm `TerminalSession`, which the native kit has no emulator to stand in for
//! (the view takes a [`TerminalBackend`](althar_kit_chrome::terminal_view::TerminalBackend)), so nothing is
//! registered here yet.

use crate::tree::Registry;

pub fn register(_registry: &mut Registry) {}
