//! `thread/SelectedWords`: `<SelectedWords within onQuote? onAsk? />`. On the web it stands beside the conversation it is
//! of and reads the page's selection; here the conversation is drawn in it (`althar_kit_thread::selecting`), so the
//! stories' `Conversation` is drawn whole, and the task's face is given it (`task_face`). Where a story draws it by
//! itself it is nothing.

use althar_kit::{css::El, text::Selection};
use althar_kit_thread::selecting::Selecting;
use gpui_kit::{App, AppContext as _, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/SelectedWords/SelectedWords.tsx",
        "SelectedWords",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
    #[cfg(feature = "composer")]
    registry.local(
        "src/thread/SelectedWords/SelectedWords.stories.tsx",
        "Conversation",
        conversation::draw,
    );
}

pub fn part(_: &Props, _: &mut Window, _: &mut App) -> El {
    El::new().style("display", "none")
}

/// What a story's `onQuote` and `onAsk` do with the words selected.
pub fn selecting(args: &Props, window: &mut Window, cx: &mut App) -> Selecting {
    let selection = window.use_keyed_state((args.id(), "selection"), cx, |_, cx| {
        cx.new(|_| Selection::new())
    });
    let selection = selection.read(cx).clone();
    let mut selecting = Selecting::new(&selection);
    if let Some(on) = args.handler("onQuote") {
        selecting = selecting.on_quote(move |words, _, _| on.call(words));
    }
    if let Some(on) = args.handler("onAsk") {
        selecting = selecting.on_ask(move |words, _, _| on.call(words));
    }
    selecting
}

#[cfg(feature = "composer")]
mod conversation {
    use std::cell::Cell;
    use std::rc::Rc;

    use althar_kit::{css::El, foundations::HalftoneMark};
    use althar_kit_composer::composer::{
        Composer, ComposerHandlers, ComposerProps, SharedHistory, quote::quote_into,
    };
    use althar_kit_reads::markdown::Markdown;
    use althar_kit_thread::{
        part::{Held, IntoEl as _},
        thread::Thread,
        turn::Turn,
        you::You,
    };
    use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

    use crate::tree::Props;

    const SAID: &str = "There are three ways to keep the retries apart:\n\n1. Back off in the client, as the SDK does.\n2. Queue them, and retry from the worker.\n3. Both, with the client giving up after two tries.\n\nThe third is safest, but it needs the queue's table to know when to try again:\n\n```sql\nalter table retries add column next_at integer;\n```";

    /// What the story keeps of its composer: its words and their history, and the caret a quote asks the focus for.
    #[derive(Default)]
    struct Kept {
        value: SharedString,
        history: SharedHistory,
        focus: Rc<Cell<Option<usize>>>,
    }

    /// The stories' `Conversation`: what was asked and what its agent said, and, with `composer`, the composer Quote
    /// puts the words in, as a screen keeps it.
    pub fn draw(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = props.id();
        let kept = window.use_keyed_state((id.clone(), "composer"), cx, |_, _| Kept::default());
        let said = Markdown::new((id.clone(), "said"), SAID).into_el(window, cx);
        let turn = match props.bool("coordinator") {
            true => Turn::voice((id.clone(), "turn"), "Coordinator").mark(
                HalftoneMark::new((id.clone(), "mark"))
                    .size(15.)
                    .rise(false),
            ),
            false => {
                let opus = (crate::stories::composer::model_pick::models().into_iter())
                    .find(|one| one.id.as_ref() == "claude-opus-5")
                    .unwrap_or_default();
                Turn::model((id.clone(), "turn"), opus)
            }
        };
        let you = You::new((id.clone(), "you"))
            .said("Which way would you keep the retries apart?")
            .at("2m ago");
        let held = [
            Held::part(you, window, cx),
            Held::part(turn.at("2m ago").held([Held::El(said)]), window, cx),
        ];
        let thread = Thread::new((id.clone(), "thread"), "Conversation")
            .held(held)
            .into_el(window, cx);
        let mut talk = El::new().child(thread);
        let mut selecting = super::selecting(props, window, cx);
        if props.bool("composer") {
            let (value, history, focus) = {
                let kept = kept.read(cx);
                (kept.value.clone(), kept.history.clone(), kept.focus.clone())
            };
            let quoted = props.handler("onQuote");
            let quotes = kept.clone();
            selecting = selecting.on_quote(move |words, window, cx| {
                if let Some(on) = &quoted {
                    on.call(words);
                }
                quotes.update(cx, |kept, _| {
                    let put = quote_into(&mut kept.history.borrow_mut(), &kept.value, words);
                    kept.focus.set(Some(put.start));
                    kept.value = put.text.into();
                });
                window.refresh();
            });
            let props = ComposerProps {
                value,
                placeholder: "Tell the lead".into(),
                ..ComposerProps::default()
            };
            let (writes, sends) = (kept.clone(), kept.clone());
            let composer = Composer::new((id.clone(), "field"), props)
                .handlers(ComposerHandlers {
                    on_change: Some(Rc::new(move |value, window, cx| {
                        writes.update(cx, |kept, _| kept.value = value);
                        window.refresh();
                    })),
                    on_submit: Some(Rc::new(move |_, window, cx| {
                        sends.update(cx, |kept, _| kept.value = SharedString::default());
                        window.refresh();
                    })),
                    ..ComposerHandlers::default()
                })
                .history(history)
                .takes_focus(move || focus.take().map(Some));
            talk = talk.element(composer);
        }
        crate::storybook::thread_frame::framed(selecting.over((id, "talk"), talk))
            .into_any_element()
    }
}
