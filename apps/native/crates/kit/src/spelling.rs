//! Chromium's spell checking, as the web's fields have it (`spellcheck`): the words a field holds that the computer's
//! checker doesn't know are marked, from when it is first focused, all but the one being typed. The app says which
//! checker with [`set_checker`]; without one, as in the gallery and the tests, nothing is checked.
//!
//! A checker answers at once with what it knows, a word it hasn't looked up yet counted right, and says with
//! [`found_more`] that the fields are to ask again.

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, BorrowAppContext as _, ElementId, Entity, Global, Hsla, Subscription,
    Window,
    base::input::{DiagnosticColors, InputBaseState, InputModeKind, SpellChecker},
    rgb,
};

/// The checker the app gave.
#[derive(Default)]
struct Checker {
    checker: Option<Rc<dyn SpellChecker>>,
}

impl Global for Checker {}

/// Check every field with `checker`, or with none.
pub fn set_checker(checker: Option<Rc<dyn SpellChecker>>, cx: &mut App) {
    cx.set_global(Checker { checker });
}

/// The checker knows more than when the fields asked: they ask again.
pub fn found_more(cx: &mut App) {
    if cx.has_global::<Checker>() {
        cx.update_global::<Checker, _>(|_, _| {});
    }
}

/// The colours a field's marks are drawn in: Chromium's red, whatever the theme.
pub fn marks() -> DiagnosticColors {
    DiagnosticColors {
        error: Hsla::from(rgb(0xff0000)),
        ..DiagnosticColors::default()
    }
}

/// What a field keeps of its checking: none until it is first focused.
#[derive(Default)]
struct Checked {
    checks: bool,
    typing: Option<Entity<crate::editing::Typing>>,
    _more: Option<Subscription>,
}

/// Has the field `state` keeps checked, as it is drawn, unless it says it isn't to be (`spellCheck={false}`).
pub fn follow<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    checks: bool,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let kept = window.use_keyed_state(
        ElementId::from(("spelling", state.entity_id())),
        cx,
        |_, _| Checked::default(),
    );
    let typing = kept.update(cx, |kept, cx| {
        (kept.typing)
            .get_or_insert_with(|| cx.new(|_| crate::editing::Typing::default()))
            .clone()
    });
    crate::editing::follow(state, focused, &typing, window, cx);
    let was = kept.read(cx).checks;
    let now = checks && (was || focused);
    if was == now {
        return;
    }
    let more = now.then(|| {
        let field = state.downgrade();
        cx.observe_global::<Checker>(move |cx| {
            let checker = given(cx);
            field
                .update(cx, |field, cx| field.set_spell_checker(checker, cx))
                .ok();
        })
    });
    kept.update(cx, |kept, _| {
        kept.checks = now;
        kept._more = more;
    });
    let checker = given(cx).filter(|_| now);
    state.update(cx, |field, cx| field.set_spell_checker(checker, cx));
}

fn given(cx: &App) -> Option<Rc<dyn SpellChecker>> {
    cx.try_global::<Checker>()?.checker.clone()
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, ops::Range};

    use gpui_kit::{IntoElement as _, ParentElement as _, SharedString, Styled as _, div, px};

    use super::*;
    use crate::{
        harness::{app, frame, keys, open},
        primitives::Field,
    };

    /// Finds nothing wrong, and keeps what it was asked.
    #[derive(Clone, Default)]
    struct Asked(Rc<RefCell<Vec<String>>>);

    impl SpellChecker for Asked {
        fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
            self.0.borrow_mut().push(text.to_owned());
            Vec::new()
        }

        fn guesses(&self, _: &str, _: &App) -> Vec<SharedString> {
            Vec::new()
        }

        fn learn(&self, _: &str, _: &mut App) {}
    }

    /// A field is checked from when it is focused, a line and an area alike, and asks again as the checker knows more;
    /// one told not to be never is.
    #[test]
    fn a_field_is_checked_once_it_is_focused() {
        let mut app = app();
        let asked = Asked::default();
        app.update(|cx| set_checker(Some(Rc::new(asked.clone())), cx));
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(200.))
                .child(Field::new("name").default_value("A line"))
                .child(Field::area("notes").default_value("An area"))
                .child(
                    Field::new("branch")
                        .spell_check(false)
                        .default_value("A branch"),
                )
                .into_any_element()
        });
        let taken = move |cx: &mut gpui_kit::VisualTestContext| {
            frame(cx);
            frame(cx);
            let mut taken = std::mem::take(&mut *asked.0.borrow_mut());
            taken.dedup();
            taken
        };
        assert_eq!(taken(cx), Vec::<String>::new());
        keys("tab", cx);
        assert_eq!(taken(cx), ["A line"]);
        // As it is drawn again, it isn't asked again of the same words.
        assert_eq!(taken(cx), Vec::<String>::new());
        keys("tab", cx);
        assert_eq!(taken(cx), ["An area"]);
        keys("tab", cx);
        assert_eq!(taken(cx), Vec::<String>::new());
        cx.update(|_, cx| found_more(cx));
        assert_eq!(taken(cx), ["A line", "An area"]);
        cx.update(|_, cx| set_checker(None, cx));
        assert_eq!(taken(cx), Vec::<String>::new());
    }
}
