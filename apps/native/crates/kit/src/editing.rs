//! What a Mac's Edit menu does with words beyond editing them, as Chromium does it for the web's: reads aloud what is
//! selected ([`to_speak`]), and puts quotes, dashes and the person's own replacements in as they type
//! ([`set_substitutes`]). The app says who substitutes; without one, as anywhere but on a Mac, nothing is.

use std::{future::Future, ops::Range, pin::Pin, rc::Rc};

use gpui_kit::{
    App, Entity, EntityInputHandler as _, FocusHandle, Focusable as _, Global, Subscription,
    WeakEntity, Window,
    base::input::{InputBaseState, InputEvent, InputModeKind},
};

use crate::text::selection::Selection;

/// What is put for what was typed: where it is in the words asked of, and what goes there.
pub type Substituted = Option<(Range<usize>, String)>;

/// Who knows what the person has put for what they type.
pub trait Substitutes {
    /// Whether any kind is on.
    fn on(&self) -> bool;
    /// What goes for the end of `typed`, a line up to the caret.
    fn asked(&self, typed: &str) -> Pin<Box<dyn Future<Output = Substituted>>>;
}

/// What of a part with the focus may be read aloud: what is selected in it, and all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub selected: String,
    pub whole: String,
}

type Says = Rc<dyn Fn(&App) -> Said>;

#[derive(Default)]
struct Editing {
    substitutes: Option<Rc<dyn Substitutes>>,
    /// The part that last had the focus and holds words.
    focused: Option<(FocusHandle, Says)>,
    /// The words last selected of what is only read.
    selection: Option<WeakEntity<Selection>>,
}

impl Global for Editing {}

/// Has what is typed substituted by `substitutes`.
pub fn set_substitutes(substitutes: Rc<dyn Substitutes>, cx: &mut App) {
    cx.default_global::<Editing>().substitutes = Some(substitutes);
}

/// The part with the focus says its words by `says`.
pub fn focused(focus: &FocusHandle, says: impl Fn(&App) -> Said + 'static, cx: &mut App) {
    cx.default_global::<Editing>().focused = Some((focus.clone(), Rc::new(says)));
}

/// `selection` has words selected.
pub(crate) fn selected(selection: &Entity<Selection>, cx: &mut App) {
    let last = selection.downgrade();
    if cx.default_global::<Editing>().selection.as_ref() != Some(&last) {
        cx.default_global::<Editing>().selection = Some(last);
    }
}

/// What to read aloud, as Chromium has it: what is selected where the focus is, or in what is read; else all that is in the
/// field with the focus.
pub fn to_speak(window: &Window, cx: &App) -> Option<String> {
    let editing = cx.try_global::<Editing>()?;
    let focused = (editing.focused.as_ref())
        .filter(|(focus, _)| focus.is_focused(window))
        .map(|(_, says)| says(cx))
        .unwrap_or_default();
    let read = (editing.selection.as_ref())
        .and_then(WeakEntity::upgrade)
        .map(|selection| selection.read(cx).text())
        .unwrap_or_default();
    [focused.selected, read, focused.whole]
        .into_iter()
        .find(|words| !words.trim().is_empty())
}

/// What a field keeps to know what was typed in it.
#[derive(Default)]
pub(crate) struct Typing {
    /// How long its text was.
    was: usize,
    heard: Option<Subscription>,
}

/// Has the field `state` keeps substituted as it is typed in, and read aloud while it has the focus.
pub(crate) fn follow<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    has: bool,
    typing: &Entity<Typing>,
    window: &mut Window,
    cx: &mut App,
) {
    if cx
        .try_global::<Editing>()
        .is_none_or(|editing| editing.substitutes.is_none())
    {
        return;
    }
    if has {
        let focus = state.read(cx).focus_handle(cx);
        let already = (cx.global::<Editing>().focused.as_ref()).is_some_and(|(at, _)| *at == focus);
        if !already {
            let field = state.downgrade();
            focused(
                &focus,
                move |cx| {
                    let Some(field) = field.upgrade() else {
                        return Said::default();
                    };
                    let field = field.read(cx);
                    Said {
                        selected: field.selected_text().to_string(),
                        whole: field.text().to_string(),
                    }
                },
                cx,
            );
        }
    }
    if typing.read(cx).heard.is_some() {
        return;
    }
    let kept = typing.downgrade();
    let heard = window.subscribe(state, cx, move |state, event: &InputEvent, window, cx| {
        if matches!(event, InputEvent::Change)
            && let Some(kept) = kept.upgrade()
        {
            typed(&state, &kept, window, cx);
        }
    });
    let now = state.read(cx).text().len();
    typing.update(cx, |typing, _| {
        typing.was = now;
        typing.heard = Some(heard);
    });
}

/// How many bytes one key may type: a letter with its marks.
const A_KEY: usize = 8;

/// The field's text changed: where a key was typed at the caret, what goes for it is asked, and put where nothing before
/// the caret has changed since.
fn typed<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    typing: &Entity<Typing>,
    window: &mut Window,
    cx: &mut App,
) {
    let length = state.read(cx).text().len();
    let was = typing.update(cx, |typing, _| std::mem::replace(&mut typing.was, length));
    let field = state.read(cx);
    let caret = field.cursor();
    let by_a_key = (1..=A_KEY).contains(&length.saturating_sub(was));
    let asks = (cx.try_global::<Editing>())
        .and_then(|editing| editing.substitutes.clone())
        .filter(|substitutes| by_a_key && !field.is_composing() && substitutes.on());
    let Some(asks) = asks else { return };
    let before = field.text().to_string()[..caret].to_owned();
    let line = before.rfind('\n').map_or(0, |at| at + 1);
    let answer = asks.asked(&before[line..]);
    let field = state.downgrade();
    window
        .spawn(cx, async move |cx| {
            let Some((range, puts)) = answer.await else {
                return;
            };
            let _ = field.update_in(cx, |field, window, cx| {
                let text = field.text().to_string();
                let units = |at: usize| text[..at].encode_utf16().count();
                let (from, to) = (line + range.start, line + range.end);
                // Typed on meanwhile, what is before it is still the same.
                if field.is_composing() || !text.starts_with(&before) || to > before.len() {
                    return;
                }
                let (at, selected) = (field.cursor(), field.selected_range());
                if !selected.is_empty() || at < to {
                    return;
                }
                let after = at - to + from + puts.len();
                field.replace_text_in_range(Some(units(from)..units(to)), &puts, window, cx);
                field.set_selected_range(after..after, cx);
            });
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div, px};

    use super::*;
    use crate::{
        harness::{app, frame, keys, open},
        primitives::Field,
    };

    /// Curls the quote typed, and says a Mac's own "omw".
    struct Curls(Rc<Cell<bool>>);

    impl Substitutes for Curls {
        fn on(&self) -> bool {
            self.0.get()
        }

        fn asked(&self, typed: &str) -> Pin<Box<dyn Future<Output = Substituted>>> {
            let end = typed.len();
            let puts = if typed.ends_with('"') {
                Some((end - 1..end, "\u{201c}".to_owned()))
            } else if typed.ends_with("omw ") {
                Some((end - 4..end - 1, "On my way!".to_owned()))
            } else {
                None
            };
            Box::pin(async move { puts })
        }
    }

    #[test]
    fn what_is_typed_is_substituted_where_it_is_on_and_read_aloud_where_it_has_the_focus() {
        let mut app = app();
        let on = Rc::new(Cell::new(true));
        let curls = Rc::new(Curls(on.clone()));
        app.update(|cx| set_substitutes(curls, cx));
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(Field::area("notes").default_value("an é: "))
                .into_any_element()
        });
        frame(cx);
        let speaks =
            |cx: &mut gpui_kit::VisualTestContext| cx.update(|window, cx| to_speak(window, cx));
        assert_eq!(speaks(cx), None);
        keys("tab", cx);
        frame(cx);
        keys("end", cx);
        // Each answer comes before the next key, as it does to a person.
        for typed in ["\"", "omw", " ", "now"] {
            cx.simulate_input(typed);
            cx.run_until_parked();
        }
        assert_eq!(speaks(cx).as_deref(), Some("an é: \u{201c}On my way! now"));
        on.set(false);
        cx.simulate_input("\"");
        cx.run_until_parked();
        assert_eq!(
            speaks(cx).as_deref(),
            Some("an é: \u{201c}On my way! now\"")
        );
        keys("shift-left shift-left", cx);
        assert_eq!(speaks(cx).as_deref(), Some("w\""));
    }
}
