//! `composer/MergingPill`: `<MergingPill rows branch? open? defaultOpen? onOpenChange? leaving? />` and
//! `<MergingBack rows />`, and the stories' own `Edge`: a composer with the run chip and the pill on its edge, one of
//! them open at a time, as the app holds them.

use std::rc::Rc;

use althar_kit_composer::{
    behind::{Behind, BehindProps},
    composer::{Composer, ComposerHandlers, ComposerProps},
    merging_pill::{MergingBack, MergingPill, MergingPillProps, MergingRow},
    running::RunningProcess,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const STORIES: &str = "src/composer/MergingPill/MergingPill.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/MergingPill/MergingPill.tsx",
        "MergingPill",
        merging_pill,
    );
    registry.component(
        "src/composer/MergingPill/MergingPill.tsx",
        "MergingBack",
        merging_back,
    );
    registry.local(STORIES, "Edge", edge);
}

/// What is open on the edge: one thing at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Merging,
    Runs,
}

/// A merge pill, as a story's props make it. Where the story's own wrapper isn't drawn by hand, it holds the open
/// state the story's `open` says and its handler hears, as the wrapper's `useState` does.
pub fn merging_pill(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let de = props.de::<MergingPillProps>();
    let first = de.open.unwrap_or(de.default_open);
    let open = window.use_keyed_state((props.id(), "open"), cx, move |_, _| first);
    let now = *open.read(cx);
    let on = props.handler("onOpenChange");
    MergingPill::new(
        props.id(),
        MergingPillProps {
            open: Some(now),
            ..de
        },
    )
    .on_open_change(move |next, window, cx| {
        open.update(cx, |open, _| *open = next);
        if let Some(on) = &on {
            on.call(next);
        }
        window.refresh();
    })
    .into_any_element()
}

pub fn merging_back(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    MergingBack::new(props.get::<Vec<MergingRow>>("rows").unwrap_or_default()).into_any_element()
}

/// `Edge`: on a composer's edge, beside the run chip, at a width: one of them open at a time, as the app holds them.
fn edge(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let width = props.f32("width").unwrap_or(640.);
    let de = props.de::<MergingPillProps>();
    let first = props.get::<bool>("open").unwrap_or(false);
    let open = window.use_keyed_state((id.clone(), "which"), cx, move |_, _| {
        first.then_some(Open::Merging)
    });
    let now = *open.read(cx);
    let opens = |which: Open| {
        let open = open.clone();
        move |next: bool, window: &mut Window, cx: &mut App| {
            open.update(cx, |open, _| {
                *open = if next {
                    Some(which)
                } else if *open == Some(which) {
                    None
                } else {
                    *open
                }
            });
            window.refresh();
        }
    };
    let site = RunningProcess {
        id: "site".into(),
        name: Some("Site dev server".into()),
        command: "bun run dev".into(),
        url: Some("localhost:5173".into()),
        since: Some("41m".into()),
        ..RunningProcess::default()
    };
    let sent_back = de
        .rows
        .iter()
        .any(|row| row.state == althar_kit::foundations::merge_line::MergeLineState::SentBack);
    let rows = de.rows.clone();
    let above = div()
        .flex()
        .flex_wrap_reverse()
        .max_w_full()
        .gap(px(6.))
        .child(
            Behind::new(
                (id.clone(), "behind"),
                BehindProps {
                    processes: vec![site],
                    open: Some(now == Some(Open::Runs)),
                    ..BehindProps::default()
                },
            )
            .on_open_change(opens(Open::Runs)),
        )
        .child(
            MergingPill::new(
                (id.clone(), "merging"),
                MergingPillProps {
                    open: Some(now == Some(Open::Merging)),
                    ..de
                },
            )
            .on_open_change(opens(Open::Merging)),
        );
    let mut composer = Composer::new(
        (id.clone(), "composer"),
        ComposerProps {
            placeholder: "Ask the coordinator".into(),
            ..ComposerProps::default()
        },
    )
    .handlers(ComposerHandlers {
        on_change: Some(Rc::new(|_, _, _| {})),
        on_submit: Some(Rc::new(|_, _, _| {})),
        ..ComposerHandlers::default()
    })
    .above(above);
    if now != Some(Open::Merging) && sent_back {
        composer = composer.notice([MergingBack::new(rows)]);
    }
    div()
        .w(px(width))
        .pt(px(300.))
        .child(composer)
        .into_any_element()
}
