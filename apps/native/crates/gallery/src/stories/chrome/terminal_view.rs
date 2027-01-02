//! `chrome/TerminalView` has no stories of its own. `StatusLine`'s `DrawerOnATerminal` draws it over an `EchoTerminal`:
//! a terminal that echoes what is typed, as a shell would, which the export holds only as that it is one, so what it
//! printed is written here as the story writes it.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use althar_kit_chrome::terminal_view::TerminalView;
use althar_terminal::{Options, Terminal};
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    Styled as _, Window, div,
};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/TerminalView/TerminalView.tsx";

const PRINTED: &str = concat!(
    "\x1b[32m~/althar\x1b[0m $ bun install\r\n\x1b[2mbun install v1.3.4\x1b[0m\r\n\r\n",
    "\x1b[32m+\x1b[0m @xterm/xterm@6.0.0\r\n\x1b[32m+\x1b[0m node-pty@1.1.0\r\n\r\n",
    " \x1b[1m2847\x1b[0m packages installed \x1b[2m[1.92s]\x1b[0m\r\n",
    "\x1b[32m~/althar\x1b[0m $ ",
);

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "TerminalView", terminal_view);
}

fn terminal_view(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let echo = window.use_keyed_state(props.id(), cx, |_, cx| echoing(cx));
    let session = echo.read(cx).session();
    let find = session.clone();
    div()
        .size_full()
        // The stories are a Mac's whatever they are drawn on, and the terminal knows only its own system's keys.
        .capture_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.platform && event.keystroke.key == "f" {
                find.ask_find();
                window.refresh();
                cx.stop_propagation();
            }
        })
        .child(
            TerminalView::new(props.id(), session)
                .auto_focus(props.get("autoFocus").unwrap_or_default())
                .h_full(),
        )
        .into_any_element()
}

/// Held here alone: what it echoes through holds it weakly.
fn echoing(cx: &mut App) -> Rc<Terminal> {
    let itself: Rc<RefCell<Weak<Terminal>>> = Rc::default();
    let hears = itself.clone();
    let made = Rc::new(Terminal::new(
        Options {
            on_data: Rc::new(move |data, cx| {
                let echoed = if data == "\r" {
                    "\r\n\x1b[32m~/althar\x1b[0m $ "
                } else {
                    data
                };
                let Some(terminal) = hears.borrow().upgrade() else {
                    return;
                };
                let echoed = echoed.to_owned();
                // Once what typed it is done with the terminal.
                cx.defer(move |cx| terminal.write(&echoed, cx));
            }),
            on_resize: Rc::new(|_, _, _| {}),
            on_link: None,
        },
        cx,
    ));
    *itself.borrow_mut() = Rc::downgrade(&made);
    made.write(PRINTED, cx);
    made
}
