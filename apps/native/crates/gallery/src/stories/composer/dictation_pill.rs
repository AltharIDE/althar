//! `composer/DictationPill`: `<DictationPill phase to elapsed? levels? words onChange? said? onStop? onDiscard? onBack?
//! onKeep? onRetry? send? move? place? onThrow? error? kbd? />`.

use std::time::Duration;

use althar_kit_composer::dictation_pill::{DictationPill, DictationPillProps};
use gpui_kit::{AnyElement, App, IntoElement, Task, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/DictationPill/DictationPill.tsx",
        "DictationPill",
        dictation_pill,
    );
}

const WIDTH_HOLDS: &str = "composer-dictationpill--width-holds";

/// What `WidthHolds` says: its words, one more every 120 ms, from the start again once all are said.
const SAID: &str = "so the scroll on this task jumps back to the top every time a new message arrives, can you check \
                    whether the lead changed how the thread keeps its place";

/// `WidthHolds`' words as they come in, and the interval that brings them.
struct Coming {
    words: usize,
    _interval: Option<Task<()>>,
}

/// `WidthHolds`' own words, as its render's state and interval keep them: one word, then one more every 120 ms.
fn coming(props: &Props, window: &mut Window, cx: &mut App) -> String {
    let kept = window.use_keyed_state((props.id(), "coming"), cx, |_, _| Coming {
        words: 1,
        _interval: None,
    });
    if kept.read(cx)._interval.is_none() {
        let weak = kept.downgrade();
        let interval = window.spawn(cx, async move |cx| {
            let Ok(begun) = cx.update(|_, cx| althar_kit::motion::now(cx)) else {
                return;
            };
            let mut due = Duration::ZERO;
            loop {
                // From when it began, as an interval keeps its beat: a wait that ends late makes the next one shorter.
                due += Duration::from_millis(120);
                let Ok(now) = cx.update(|_, cx| althar_kit::motion::now(cx)) else {
                    return;
                };
                cx.background_executor()
                    .timer(due.saturating_sub(now.saturating_duration_since(begun)))
                    .await;
                let Some(kept) = weak.upgrade() else { return };
                let all = SAID.split(' ').count();
                let going = cx.update(|window, cx| {
                    kept.update(cx, |kept, _| kept.words = kept.words % all + 1);
                    window.refresh();
                });
                if going.is_err() {
                    return;
                }
            }
        });
        kept.update(cx, |kept, _| kept._interval = Some(interval));
    }
    // The page goes on changing from its script for as long as it is shown: while the gallery samples motion it
    // never comes to rest, as the web's window runs to its end.
    if althar_kit::foundations::loops::sampled() {
        window.request_animation_frame();
    }
    let words = kept.read(cx).words;
    SAID.split(' ').take(words).collect::<Vec<_>>().join(" ")
}

pub fn dictation_pill(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut de = props.de::<DictationPillProps>();
    if props.story() == WIDTH_HOLDS {
        de.words = coming(props, window, cx).into();
    }
    let mut pill = DictationPill::new(props.id(), de);
    if let Some(on) = props.handler("onChange") {
        pill = pill.on_change(move |text, _, _| on.call(text.to_string()));
    }
    type Wire = fn(DictationPill, crate::tree::Handler) -> DictationPill;
    let plain: [(&str, Wire); 6] = [
        ("onStop", |pill, on| pill.on_stop(move |_, _| on.call(()))),
        ("onDiscard", |pill, on| {
            pill.on_discard(move |_, _| on.call(()))
        }),
        ("onBack", |pill, on| pill.on_back(move |_, _| on.call(()))),
        ("onKeep", |pill, on| pill.on_keep(move |_, _| on.call(()))),
        ("onRetry", |pill, on| pill.on_retry(move |_, _| on.call(()))),
        ("onThrow", |pill, on| pill.on_throw(move |_, _| on.call(()))),
    ];
    for (key, set) in plain {
        if let Some(on) = props.handler(key) {
            pill = set(pill, on);
        }
    }
    for (key, at, set) in [
        (
            "onSend",
            "send",
            (|pill: DictationPill, on: crate::tree::Handler| pill.on_send(move |_, _| on.call(())))
                as fn(DictationPill, crate::tree::Handler) -> DictationPill,
        ),
        ("onMove", "move", |pill, on| {
            pill.on_move(move |_, _| on.call(()))
        }),
        ("onPlace", "place", |pill, on| {
            pill.on_place(move |_, _| on.call(()))
        }),
    ] {
        if let Some(on) = props.at(at).and_then(|at| at.handler(key)) {
            pill = set(pill, on);
        }
    }
    pill.into_any_element()
}
