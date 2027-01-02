//! The composer's field: the words, the consumer's history of them, and where its caret is.

use std::rc::Rc;

use althar_kit::foundations::keys;
use gpui_kit::{
    App, AppContext as _, Div, ElementId, Entity, InteractiveElement as _, KeyDownEvent,
    SharedString, Stateful, Subscription, Window,
    base::input::{InputEvent, TextareaState},
    px,
};

use super::{On, SharedHistory, history};

/// How tall the field grows before it scrolls, its padding of [`ABOVE`] and all: as the web's script holds it at its
/// `scrollHeight`, `Math.min(el.scrollHeight, 200)`.
const MOST: f32 = 200.;
/// The field's padding over its first line.
const ABOVE: f32 = 1.;
/// More lines of 13.5 × 1.55 than are ever that tall.
const MAX_ROWS: usize = 10;

/// Where a composer's caret is and whether its field has the focus, as it was last drawn: for what is said to land there,
/// and for the shortcut that dictates where the person is. Clones are the same.
#[derive(Clone, Default)]
pub struct ComposerField(Rc<std::cell::Cell<Option<(usize, bool)>>>);

impl ComposerField {
    /// Where the caret is, a byte of the words; none before it was drawn.
    pub fn caret(&self) -> Option<usize> {
        self.0.get().map(|(caret, _)| caret)
    }

    pub fn focused(&self) -> bool {
        self.0.get().is_some_and(|(_, focused)| focused)
    }

    /// Says where it is, as the composer does as it is drawn.
    pub fn set(&self, caret: usize, focused: bool) {
        self.0.set(Some((caret, focused)));
    }
}

/// An ask for the focus, taken as the composer is drawn: none where none was asked, else where the caret goes in its words
/// (a byte), none for after them.
pub type TakesFocus = Rc<dyn Fn() -> Option<Option<usize>>>;

/// What the field keeps across frames: its input, the value the consumer last gave, and the subscription that hears it.
pub(super) struct Field {
    pub(super) state: Entity<TextareaState>,
    given: SharedString,
    placeholder: SharedString,
    on_change: Option<On<SharedString>>,
    /// What Enter does, told whether ⌘ (Ctrl) was down: sends, now or queued.
    pub(super) on_enter: Option<On<bool>>,
    _subscription: Option<Subscription>,
    /// The consumer's history of the words and attachments, where it keeps one.
    history: Option<SharedHistory>,
    /// The words and caret as last seen, for the history's step from them.
    last: history::ComposerWords,
    /// The change on its way isn't typing (pasted, cut, a word taken off whole): a step of its own.
    whole: bool,
}

impl Field {
    /// The field the composer keeps, as this frame gives it: its words and hint the consumer's, each change of its own
    /// told to `on_change` and to the history, and words put in from outside it a step of theirs.
    pub(super) fn of(
        id: &ElementId,
        value: &SharedString,
        placeholder: &SharedString,
        on_change: Option<On<SharedString>>,
        history: Option<&SharedHistory>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Field> {
        let field = window.use_keyed_state((id.clone(), "field"), cx, |window, cx| {
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, MAX_ROWS)
                    .grow_by_scroll_height(px(ABOVE), px(MOST))
                    .submit_on_enter(true)
                    .placeholder(placeholder.clone())
                    .default_value(value.clone())
            });
            // A draft taken back up: the caret after what is there, to carry on from it.
            let end = value.len();
            state.update(cx, |input, cx| input.set_selected_range(end..end, cx));
            Field {
                state,
                given: value.clone(),
                placeholder: placeholder.clone(),
                on_change: None,
                on_enter: None,
                _subscription: None,
                history: None,
                last: history::ComposerWords::caret_at_end(value.to_string()),
                whole: false,
            }
        });
        let state = field.read(cx).state.clone();
        if field.read(cx).placeholder != *placeholder {
            state.update(cx, |input, cx| {
                input.set_placeholder(placeholder.clone(), window, cx)
            });
        }
        // Words the consumer puts in from outside the field (dictated, a message given back): a step of their own.
        let from_outside = {
            let kept = field.read(cx);
            (kept.given != *value && kept.state.read(cx).value() != *value).then(|| value.clone())
        };
        if field.read(cx)._subscription.is_none() {
            let kept = field.downgrade();
            let subscription = window.subscribe(&state, cx, move |state, event, window, cx| {
                if let InputEvent::PressEnter {
                    secondary,
                    shift: false,
                } = event
                {
                    let secondary = *secondary;
                    let on = kept
                        .upgrade()
                        .and_then(|kept| kept.read(cx).on_enter.clone());
                    if let Some(on) = on {
                        on(secondary, window, cx);
                    }
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value();
                    let Some(kept) = kept.upgrade() else { return };
                    // The step, from the words as they were: typing on in one run joins the last.
                    let now = {
                        let input = state.read(cx);
                        let range = input.selected_range();
                        history::ComposerWords {
                            text: value.to_string(),
                            start: range.start,
                            end: range.end,
                        }
                    };
                    kept.update(cx, |kept, _| {
                        let before = std::mem::replace(&mut kept.last, now.clone());
                        let whole = std::mem::take(&mut kept.whole);
                        if let Some(history) = &kept.history {
                            let typing = match now.text.len().cmp(&before.text.len()) {
                                _ if whole => None,
                                std::cmp::Ordering::Greater => {
                                    Some(history::ComposerTyping::Insert)
                                }
                                std::cmp::Ordering::Less => Some(history::ComposerTyping::Delete),
                                std::cmp::Ordering::Equal => None,
                            };
                            history.borrow_mut().wrote(before, now, typing);
                        }
                    });
                    kept.update(cx, |kept, _| kept.given = value.clone());
                    if let Some(on) = kept.read(cx).on_change.clone() {
                        on(value, window, cx);
                    }
                }
            });
            field.update(cx, |kept, _| kept._subscription = Some(subscription));
        }
        field.update(cx, |kept, _| {
            kept.given = value.clone();
            kept.placeholder = placeholder.clone();
            kept.on_change = on_change;
            kept.history = history.cloned();
        });
        if let Some(value) = from_outside {
            let words = history::ComposerWords::caret_at_end(value.to_string());
            // Emptied as its message is sent, the history knows no words: these are where it begins, and Undo brings
            // back none of those that went.
            let sent = history.filter(|history| history.borrow().known().is_none());
            put_words(&field, words.clone(), sent.is_none(), window, cx);
            if let Some(history) = sent {
                history.borrow_mut().wrote(words.clone(), words, None);
            }
        } else if let Some(history) = history {
            // Where the caret is in the words, for what is put in from outside the field to go there, as the web
            // keeps it as the field is left.
            let input = state.read(cx);
            let range = input.selected_range();
            let now = history::ComposerWords {
                text: input.value().to_string(),
                start: range.start,
                end: range.end,
            };
            if history
                .borrow()
                .known()
                .is_none_or(|known| known.text == now.text)
            {
                history.borrow_mut().wrote(now.clone(), now, None);
            }
        }
        field
    }
}

/// Whether a key is Undo (`Some(true)`) or Redo (`Some(false)`), as the web's `historyKey` reads one: ⌘Z and ⇧⌘Z,
/// or Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y.
pub(super) fn history_key(event: &KeyDownEvent) -> Option<bool> {
    let pressed = &event.keystroke;
    if !keys::command_down(&event.keystroke.modifiers) || pressed.modifiers.alt {
        return None;
    }
    match pressed.key.as_str() {
        "z" => Some(!pressed.modifiers.shift),
        "y" if !cfg!(target_os = "macos") && !pressed.modifiers.shift => Some(false),
        _ => None,
    }
}

/// Undo or Redo, as the composer's history has them: the words put back in the field, the caret where it was, and the
/// consumer told; an attachment's step is the consumer's own to put back.
pub(super) fn step_history(
    history: &SharedHistory,
    field: &Entity<Field>,
    back: bool,
    dictating: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let mut put = None;
    {
        let mut history = history.borrow_mut();
        let mut take = |words: &history::ComposerWords| put = Some(words.clone());
        // While dictation writes into the field its words stay as they are, for what is said to land where it was
        // meant to: an attachment alone is put back.
        let put: Option<&mut dyn FnMut(&history::ComposerWords)> =
            if dictating { None } else { Some(&mut take) };
        if back {
            history.undo(put, cx);
        } else {
            history.redo(put, cx);
        }
    }
    if let Some(words) = put {
        put_words(field, words, false, window, cx);
    }
    window.refresh();
}

/// What `A` changes in the field is a step of its own, never joined to the typing before it, as a paste is on the web.
pub(super) fn whole_step<A: gpui_kit::Action>(
    host: Stateful<Div>,
    field: &Entity<Field>,
) -> Stateful<Div> {
    let field = field.clone();
    host.capture_action(move |_: &A, window, cx| {
        field.update(cx, |kept, _| kept.whole = true);
        // Where it changed nothing, what is typed next is typing all the same.
        let field = field.clone();
        window.on_next_frame(move |_, cx| field.update(cx, |kept, _| kept.whole = false));
        cx.propagate();
    })
}

/// Puts words in the field from outside its typing (a command, a pick, Undo), the caret or selection where they say,
/// and tells the consumer; `record`, as a step of the history of their own, which typing on doesn't join.
pub(super) fn put_words(
    field: &Entity<Field>,
    words: history::ComposerWords,
    record: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let (state, on_change) = {
        let kept = field.read(cx);
        (kept.state.clone(), kept.on_change.clone())
    };
    field.update(cx, |kept, _| {
        let before = std::mem::replace(&mut kept.last, words.clone());
        if let (true, Some(history)) = (record, &kept.history) {
            history.borrow_mut().wrote(before, words.clone(), None);
        }
    });
    state.update(cx, |input, cx| {
        input.set_value(words.text.clone(), window, cx);
        input.set_selected_range(words.start..words.end, cx);
    });
    if let Some(on) = on_change {
        on(words.text.into(), window, cx);
    }
}
