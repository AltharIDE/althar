//! Bringing a window forward (apps/desktop/src/main/windows/bringForward.ts): asking for Althar from the edge, the dock
//! or the tray shows the window the person used last, restored if it was minimized and in front, or opens a new one
//! where none is left. A quiet request shows it without taking focus. Windows that have begun closing, or that are gone,
//! are never the one chosen, though they stay tracked until they have closed.

/// What bringing a window forward needs of it: the OS window's own operations, and whether it can still answer.
pub trait Forwardable {
    /// Whether it is minimized.
    fn is_minimized(&self) -> bool;
    /// Brings it back from minimized.
    fn restore(&self);
    /// Shows it without taking focus.
    fn show_inactive(&self);
    /// Shows it.
    fn show(&self);
    /// Takes focus.
    fn focus(&self);
    /// Whether it can still answer an activation: neither the window nor its contents are destroyed.
    fn is_available(&self) -> bool;
}

/// A window brought forward, and whether it had to be opened for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forwarded<T> {
    /// The window now in front.
    pub window: T,
    /// Opened for this, none being there to use.
    pub fresh: bool,
}

/// The windows are kept in focus order, with the most recently focused window last: this one is, now.
pub fn focused_last<T: PartialEq>(windows: &mut Vec<T>, window: &T) {
    if let Some(at) = windows.iter().position(|one| one == window) {
        let one = windows.remove(at);
        windows.push(one);
    }
}

/// A closing or destroyed window may still be tracked until it has closed, but it can no longer answer an activation:
/// the windows that can, in the order given.
pub fn available_windows<T: Forwardable + Clone + PartialEq>(
    windows: &[T],
    closing: &[T],
) -> Vec<T> {
    windows
        .iter()
        .filter(|window| !closing.contains(window) && window.is_available())
        .cloned()
        .collect()
}

/// Opens something, then settles it: the sheet it was asked from hides once the window is up.
pub fn open_from_edge(open: impl FnOnce(), settle: impl FnOnce()) {
    open();
    settle();
}

/// Shows the window used last, or the one `open` makes where there is none: restored if minimized, then (unless
/// `quiet`) after `activate` brings the app forward, shown and focused; a quiet one is shown without focus.
pub fn bring_forward<T: Forwardable + Clone>(
    windows: &[T],
    open: impl FnOnce() -> T,
    activate: impl FnOnce(),
    quiet: bool,
) -> Forwarded<T> {
    let existing = windows.last().cloned();
    let fresh = existing.is_none();
    let window = existing.unwrap_or_else(open);
    if window.is_minimized() {
        window.restore();
    }
    if quiet {
        window.show_inactive();
    } else {
        activate();
        window.show();
        window.focus();
    }
    Forwarded { window, fresh }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    type Calls = Rc<RefCell<Vec<String>>>;

    /// A window recording what is done to it, as the TS tests' fakes do. Two are the same window by name.
    #[derive(Clone, Debug)]
    struct Fake {
        name: &'static str,
        calls: Calls,
        minimized: bool,
        destroyed: bool,
        contents_destroyed: bool,
    }

    impl PartialEq for Fake {
        fn eq(&self, other: &Self) -> bool {
            self.name == other.name
        }
    }

    impl Fake {
        fn new(name: &'static str, calls: &Calls) -> Fake {
            Fake {
                name,
                calls: calls.clone(),
                minimized: false,
                destroyed: false,
                contents_destroyed: false,
            }
        }

        fn record(&self, what: &str) {
            self.calls
                .borrow_mut()
                .push(format!("{}:{what}", self.name));
        }
    }

    impl Forwardable for Fake {
        fn is_minimized(&self) -> bool {
            self.minimized
        }
        fn restore(&self) {
            self.record("restore");
        }
        fn show_inactive(&self) {
            self.record("inactive");
        }
        fn show(&self) {
            self.record("show");
        }
        fn focus(&self) {
            self.record("focus");
        }
        fn is_available(&self) -> bool {
            !self.destroyed && !self.contents_destroyed
        }
    }

    #[test]
    fn uses_another_window_or_opens_a_new_one_when_the_focused_window_has_begun_closing_but_is_still_tracked()
     {
        let calls: Calls = Rc::default();
        let first = Fake::new("first", &calls);
        let focused = Fake::new("focused", &calls);
        let fresh = Fake::new("fresh", &calls);
        let destroyed = Fake {
            destroyed: true,
            ..Fake::new("destroyed", &calls)
        };
        let renderer_gone = Fake {
            contents_destroyed: true,
            ..Fake::new("renderer_gone", &calls)
        };
        let windows = vec![
            first.clone(),
            focused.clone(),
            destroyed.clone(),
            renderer_gone.clone(),
        ];
        let mut closing = vec![focused.clone()];
        let raise = |closing: &[Fake]| {
            bring_forward(
                &available_windows(&windows, closing),
                || fresh.clone(),
                || {},
                false,
            )
        };
        assert_eq!(
            raise(&closing),
            Forwarded {
                window: first.clone(),
                fresh: false
            }
        );
        closing.push(first.clone());
        assert_eq!(
            raise(&closing),
            Forwarded {
                window: fresh.clone(),
                fresh: true
            }
        );
        // Ownership and closed-event cleanup still see both windows until they actually close.
        assert_eq!(windows, vec![first, focused, destroyed, renderer_gone]);
    }

    #[test]
    fn chooses_the_last_focused_window_and_activates_before_hiding_the_sheet() {
        let calls: Calls = Rc::default();
        let make = |name| Fake {
            minimized: true,
            ..Fake::new(name, &calls)
        };
        let first = make("first");
        let second = make("second");
        let mut windows = vec![first.clone(), second];
        focused_last(&mut windows, &first);
        open_from_edge(
            || {
                let raised = bring_forward(
                    &windows,
                    || make("new"),
                    || calls.borrow_mut().push("activate".to_string()),
                    false,
                );
                assert_eq!(
                    raised,
                    Forwarded {
                        window: first.clone(),
                        fresh: false
                    }
                );
            },
            || calls.borrow_mut().push("hide".to_string()),
        );
        assert_eq!(
            *calls.borrow(),
            vec![
                "first:restore",
                "activate",
                "first:show",
                "first:focus",
                "hide"
            ]
        );
    }

    #[test]
    fn opens_a_fresh_window_without_activation_in_quiet_mode_and_still_settles() {
        let calls: Calls = Rc::default();
        let window = Fake::new("", &calls);
        open_from_edge(
            || {
                let raised = bring_forward(
                    &[],
                    || window.clone(),
                    || calls.borrow_mut().push("activate".to_string()),
                    true,
                );
                assert!(raised.fresh);
            },
            || calls.borrow_mut().push("hide".to_string()),
        );
        assert_eq!(*calls.borrow(), vec![":inactive", "hide"]);
    }
}
