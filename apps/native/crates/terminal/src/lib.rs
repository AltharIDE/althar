//! The person's terminals (decisions: folders-and-runs, Terminals), drawn: a shell the runtime runs, its text put on a
//! grid by `alacritty_terminal` and painted by GPUI in the kit's colours and type, as xterm.js draws it on the web. The
//! kit's `TerminalView` shows one ([`Terminal::session`]), its find bar over it.
//!
//! Where it differs from xterm.js:
//!
//! - How wide a character is comes from the Unicode of today rather than version 11's, so a newer emoji is two cells
//!   here.
//! - A program that erases the whole screen (`CSI 2 J`) leaves what it showed in the history, where xterm.js drops it.
//! - A find's regular expressions are Rust's: without looking ahead or back, or matching what an earlier group did.
//! - A program is told a different name of the terminal's (`CSI c`): both say little more than that there is one.
//! - A link a program says is one (OSC 8) opens as a written one does; xterm.js asks first, in a dialog of the browser's.
//! - The mouse's old report (without SGR) says nothing past column 95, as text can't carry it.
//! - Sixel and other pictures aren't drawn, as they aren't on the web (its image addon isn't loaded).

mod boxes;
mod colours;
mod draw;
mod emulator;
mod keys;
mod pane;

pub use pane::{Options, Pane, Terminal, WeakTerminal, bind_keys};
