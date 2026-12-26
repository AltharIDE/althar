//! The foot's terminals, each drawn on the store's shell (`FootStore.sessionOf` and its `TerminalSession`): made as it is
//! first shown, sized as it is drawn, which starts its shell, and kept while it is open, so another project's screen and
//! back shows it as it was.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_kit_chrome::terminal_view::TerminalSession;
use althar_terminal::{Options, Terminal};
use gpui_kit::{App, Window};

use super::store::FootStore;

/// Opens a link pressed in a terminal, as the screen on show opens a run's.
pub type OpensLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A project's terminals as they are drawn, by id. Clones are the same.
#[derive(Clone)]
pub struct Terminals {
    store: FootStore,
    opens: OpensLink,
    /// Each with the store's session it draws: one attached afresh is drawn afresh.
    kept: Rc<RefCell<HashMap<String, (u64, Terminal)>>>,
}

impl Terminals {
    pub fn new(store: FootStore, opens: OpensLink) -> Terminals {
        Terminals {
            store,
            opens,
            kept: Rc::default(),
        }
    }

    /// The terminal `id`, for the kit's `TerminalView` to show.
    pub fn session(&self, id: &str, cx: &mut App) -> TerminalSession {
        self.terminal(id, cx).session()
    }

    /// The terminal `id` as it was last drawn.
    pub fn kept(&self, id: &str) -> Option<Terminal> {
        Some(self.kept.borrow().get(id)?.1.clone())
    }

    /// The terminal `id` as it is drawn. Those the store has let go of are let go of here.
    pub fn terminal(&self, id: &str, cx: &mut App) -> Terminal {
        let session = self.store.session_of(id);
        self.kept
            .borrow_mut()
            .retain(|kept, _| self.store.has_session(kept));
        if let Some((kept, terminal)) = self.kept.borrow().get(id)
            && *kept == session
        {
            return terminal.clone();
        }
        let terminal = self.made(id, cx);
        self.kept
            .borrow_mut()
            .insert(id.to_owned(), (session, terminal.clone()));
        terminal
    }

    fn made(&self, id: &str, cx: &mut App) -> Terminal {
        let (typed, sized) = (self.store.clone(), self.store.clone());
        let (types, sizes) = (id.to_owned(), id.to_owned());
        let options = Options {
            on_data: Rc::new(move |data, _| typed.typed(&types, data)),
            on_resize: Rc::new(move |cols, rows, _| {
                sized.resized(&sizes, cols as i64, rows as i64);
                sized.drawn(&sizes, cols as i64, rows as i64);
            }),
            on_link: Some(self.opens.clone()),
        };
        let terminal = Terminal::new(options, cx);
        // The store holds what draws it, which holds the store: the terminal is kept here alone.
        let (draws, app) = (terminal.downgrade(), cx.to_async());
        // What it printed so far comes now, while the app is at work; each piece after it, on its own.
        let so_far: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(Some(String::new())));
        let first = so_far.clone();
        self.store.draw_on(
            id,
            Rc::new(move |printed| {
                if let Some(so_far) = first.borrow_mut().as_mut() {
                    return so_far.push_str(printed);
                }
                app.update(|cx| draws.write(printed, cx));
            }),
        );
        if let Some(so_far) = so_far.borrow_mut().take()
            && !so_far.is_empty()
        {
            terminal.write(&so_far, cx);
        }
        terminal
    }
}
