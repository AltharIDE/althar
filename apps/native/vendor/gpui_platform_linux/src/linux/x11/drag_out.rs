//! A drag out of the app on X11, for other apps to take (XDND, version 5, as its source): the window with the button down
//! goes on hearing the pointer wherever it is, tells the window under it what is dragged, and hands it over as it is let
//! go there.

use gpui::{FileDropEvent, PlatformInput};
use x11rb::{
    connection::Connection as _,
    protocol::xproto::{
        self, Atom, AtomEnum, ClientMessageData, ClientMessageEvent, ConnectionExt as _, EventMask,
        PropMode, SelectionNotifyEvent, SelectionRequestEvent,
    },
    wrapper::ConnectionExt as _,
};

use super::{X11Client, XcbAtoms, get_reply};
use gpui_util::ResultExt as _;

/// The version of the protocol this speaks.
const VERSION: u32 = 5;

/// What is dragged out, from when it leaves its window until it was taken, or let go over nothing.
pub(crate) struct DragOut {
    /// The window it left, which speaks for it.
    source: xproto::Window,
    /// What it is, each by the atom of its type.
    offers: Vec<(Atom, Vec<u8>)>,
    over: Option<Over>,
    /// Let go: the pointer is no longer its own.
    dropped: bool,
}

/// The window under the pointer that takes drags.
struct Over {
    window: xproto::Window,
    version: u32,
    /// Whether it would take it, as it last said.
    takes: bool,
    /// It was told where the pointer is and hasn't answered: where the pointer went since waits.
    asked: bool,
    moved: Option<(i16, i16, u32)>,
    /// Let go meanwhile, at that time.
    let_go: Option<u32>,
}

impl X11Client {
    pub(super) fn start_drag_out(
        &self,
        source: xproto::Window,
        offered: Vec<(&'static str, Vec<u8>)>,
    ) -> bool {
        let mut state = self.0.borrow_mut();
        let xcb = state.xcb_connection.clone();
        let offers: Option<Vec<_>> = (offered.into_iter())
            .map(|(kind, bytes)| {
                let atom = get_reply(
                    || "Failed to name a dragged type",
                    xcb.intern_atom(false, kind.as_bytes()),
                );
                Some((atom.log_err()?.atom, bytes))
            })
            .collect();
        let Some(offers) = offers.filter(|offers| !offers.is_empty()) else {
            return false;
        };
        let kinds: Vec<Atom> = offers.iter().map(|(kind, _)| *kind).collect();
        let atoms = state.atoms;
        let owns = xcb
            .set_selection_owner(source, atoms.XdndSelection, x11rb::CURRENT_TIME)
            .and_then(|_| {
                xcb.change_property32(
                    PropMode::REPLACE,
                    source,
                    atoms.XdndTypeList,
                    AtomEnum::ATOM,
                    &kinds,
                )
            });
        if owns.log_err().is_none() {
            return false;
        }
        xcb.flush().log_err();
        state.drag_out = Some(DragOut {
            source,
            offers,
            over: None,
            dropped: false,
        });
        true
    }

    /// The pointer moved, there on the screen: whether a drag out has it, so no window hears it.
    pub(super) fn drag_out_moves(&self, x: i16, y: i16, time: u32) -> bool {
        let mut state = self.0.borrow_mut();
        let state = &mut *state;
        let Some(drag) = (state.drag_out.as_mut()).filter(|drag| !drag.dropped) else {
            return false;
        };
        let speaks = Speaks {
            xcb: &state.xcb_connection,
            atoms: &state.atoms,
            source: drag.source,
        };
        let under = speaks.under(
            state.xcb_connection.setup().roots[state.x_root_index].root,
            x,
            y,
        );
        if drag.over.as_ref().map(|over| over.window) != under.map(|(window, _)| window) {
            if let Some(left) = drag.over.take() {
                speaks.say(left.window, state.atoms.XdndLeave, [0; 4]);
            }
            drag.over = under.map(|(window, version)| {
                let first = |at: usize| drag.offers.get(at).map_or(0, |(kind, _)| *kind);
                let more = u32::from(drag.offers.len() > 3);
                let says = [version << 24 | more, first(0), first(1), first(2)];
                speaks.say(window, state.atoms.XdndEnter, says);
                Over {
                    window,
                    version,
                    takes: false,
                    asked: false,
                    moved: None,
                    let_go: None,
                }
            });
        }
        if let Some(over) = &mut drag.over {
            over.moved = Some((x, y, time));
            speaks.goes_on(over);
        }
        true
    }

    /// The button was let go: whether a drag out had it. What is under it takes it, once it says that it would.
    pub(super) fn drag_out_falls(&self, time: u32) -> bool {
        let source = {
            let mut state = self.0.borrow_mut();
            let state = &mut *state;
            let Some(drag) = (state.drag_out.as_mut()).filter(|drag| !drag.dropped) else {
                return false;
            };
            drag.dropped = true;
            let source = drag.source;
            let speaks = Speaks {
                xcb: &state.xcb_connection,
                atoms: &state.atoms,
                source,
            };
            let goes = match &mut drag.over {
                Some(over) => {
                    over.let_go = Some(time);
                    speaks.goes_on(over)
                }
                None => false,
            };
            if !goes {
                state.drag_out = None;
            }
            source
        };
        if let Some(window) = self.get_window(source) {
            window.handle_input(PlatformInput::FileDrop(FileDropEvent::Ended));
        }
        true
    }

    /// The window under it says whether it would take it, or that it has.
    pub(super) fn drag_out_answered(&self, kind: Atom, target: xproto::Window, says: u32) {
        let mut state = self.0.borrow_mut();
        let state = &mut *state;
        let Some(drag) = &mut state.drag_out else {
            return;
        };
        let speaks = Speaks {
            xcb: &state.xcb_connection,
            atoms: &state.atoms,
            source: drag.source,
        };
        let Some(over) = (drag.over.as_mut()).filter(|over| over.window == target) else {
            return;
        };
        if kind == state.atoms.XdndStatus {
            over.asked = false;
            over.takes = says & 1 != 0;
            if !speaks.goes_on(over) {
                state.drag_out = None;
            }
        } else {
            state.drag_out = None;
        }
    }

    /// The window under it asks for what is dragged, as one of its types.
    pub(super) fn drag_out_asked(&self, asked: SelectionRequestEvent) {
        let state = self.0.borrow();
        let offers = (state.drag_out.as_ref())
            .filter(|_| asked.selection == state.atoms.XdndSelection)
            .map_or(&[][..], |drag| &drag.offers);
        // One that names no property is an old one's, whose property is the type.
        let property = match asked.property {
            x11rb::NONE => asked.target,
            property => property,
        };
        let given = (offers.iter())
            .find(|(kind, _)| *kind == asked.target)
            .and_then(|(kind, bytes)| {
                state
                    .xcb_connection
                    .change_property8(PropMode::REPLACE, asked.requestor, property, *kind, bytes)
                    .log_err()
            })
            .is_some();
        let answer = SelectionNotifyEvent {
            response_type: xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: asked.time,
            requestor: asked.requestor,
            selection: asked.selection,
            target: asked.target,
            property: if given { property } else { x11rb::NONE },
        };
        state
            .xcb_connection
            .send_event(false, asked.requestor, EventMask::NO_EVENT, answer)
            .log_err();
        state.xcb_connection.flush().log_err();
    }
}

/// What the source of a drag says to the windows it goes over.
struct Speaks<'a> {
    xcb: &'a x11rb::xcb_ffi::XCBConnection,
    atoms: &'a XcbAtoms,
    source: xproto::Window,
}

impl Speaks<'_> {
    fn say(&self, window: xproto::Window, kind: Atom, [a, b, c, d]: [u32; 4]) {
        let message = ClientMessageEvent {
            format: 32,
            window,
            type_: kind,
            data: ClientMessageData::from([self.source, a, b, c, d]),
            sequence: 0,
            response_type: xproto::CLIENT_MESSAGE_EVENT,
        };
        self.xcb
            .send_event(false, window, EventMask::NO_EVENT, message)
            .log_err();
        self.xcb.flush().log_err();
    }

    /// Says what it waited to: where the pointer went, then that it was let go. Whether anything is still to come of it.
    fn goes_on(&self, over: &mut Over) -> bool {
        if over.asked {
            return true;
        }
        if let Some((x, y, time)) = over.moved.take() {
            let at = (x as u16 as u32) << 16 | y as u16 as u32;
            let says = [0, at, time, self.atoms.XdndActionCopy];
            self.say(over.window, self.atoms.XdndPosition, says);
            over.asked = true;
            return true;
        }
        let Some(time) = over.let_go.take() else {
            return true;
        };
        if over.takes {
            self.say(over.window, self.atoms.XdndDrop, [0, time, 0, 0]);
        } else {
            self.say(over.window, self.atoms.XdndLeave, [0; 4]);
        }
        over.takes
    }

    /// The window under a point of the screen that takes drags, and the version it speaks: the outermost, which a window
    /// manager's frame isn't.
    fn under(&self, root: xproto::Window, x: i16, y: i16) -> Option<(xproto::Window, u32)> {
        let mut window = root;
        loop {
            let under = self.xcb.translate_coordinates(root, window, x, y).ok()?;
            window = under.reply().ok()?.child;
            if window == x11rb::NONE {
                return None;
            }
            let aware = self
                .xcb
                .get_property(false, window, self.atoms.XdndAware, AtomEnum::ANY, 0, 1)
                .ok()?;
            let aware = aware.reply().ok();
            let version = aware.and_then(|aware| aware.value32()?.next());
            if let Some(version) = version {
                return Some((window, version.min(VERSION)));
            }
        }
    }
}
