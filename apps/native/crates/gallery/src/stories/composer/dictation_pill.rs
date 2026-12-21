//! `composer/DictationPill`: `<DictationPill phase to elapsed? levels? words onChange? said? onStop? onDiscard? onBack?
//! onKeep? onRetry? send? move? place? onThrow? error? kbd? />`.

use althar_kit_composer::dictation_pill::{DictationPill, DictationPillProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/DictationPill/DictationPill.tsx",
        "DictationPill",
        dictation_pill,
    );
}

pub fn dictation_pill(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut pill = DictationPill::new(props.id(), props.de::<DictationPillProps>());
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
