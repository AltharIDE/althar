//! Light or dark: the window follows its scheme, which the main process sets from Settings › Appearance.
//!
//! Not ported: the cases of main's own scheme handling (`themeSourceFor`, `desktopScheme`, `firstScheme`, `openingScheme`,
//! `keptSchemeIn`, `windowOptions`' paper), which are the Electron main process's (`src/main/windows/colorScheme.ts`),
//! and "reads the window's own scheme where it is given nothing" (the page's `matchMedia`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_window::shared::window::scheme::{SchemeSource, Theme, follow_scheme};

type Listeners = Rc<RefCell<Vec<(u32, Rc<dyn Fn(bool)>)>>>;

/// A scheme whose answer the test turns.
#[derive(Clone, Default)]
struct Scheme {
    dark: Rc<Cell<bool>>,
    listeners: Listeners,
    next: Rc<Cell<u32>>,
}

impl Scheme {
    fn turn(&self, to: bool) {
        self.dark.set(to);
        let listeners: Vec<_> = self
            .listeners
            .borrow()
            .iter()
            .map(|(_, one)| one.clone())
            .collect();
        for listener in listeners {
            listener(to);
        }
    }
}

impl SchemeSource for Scheme {
    fn dark(&self) -> bool {
        self.dark.get()
    }

    fn on_change(&self, listener: Box<dyn Fn(bool)>) -> Box<dyn FnOnce()> {
        let id = self.next.get();
        self.next.set(id + 1);
        self.listeners.borrow_mut().push((id, Rc::from(listener)));
        let listeners = self.listeners.clone();
        Box::new(move || listeners.borrow_mut().retain(|(one, _)| *one != id))
    }
}

#[test]
fn takes_it_at_once_follows_it_as_it_turns_and_stops_when_told() {
    let root = Rc::new(Cell::new(None::<Theme>));
    let scheme = Scheme::default();
    scheme.dark.set(true);
    let set = root.clone();
    let stop = follow_scheme(&scheme, move |theme| set.set(Some(theme)));
    assert_eq!(root.get(), Some(Theme::Dark));
    scheme.turn(false);
    assert_eq!(root.get(), Some(Theme::Light));
    scheme.turn(true);
    assert_eq!(root.get(), Some(Theme::Dark));
    stop();
    assert!(scheme.listeners.borrow().is_empty());
    scheme.turn(false);
    assert_eq!(root.get(), Some(Theme::Dark));
}
