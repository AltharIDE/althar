//! `screens/Launch`: `<Launch ready quick>{behind}</Launch>`, and the stories' own `Once`, one launch whose behind is
//! ready after `after` milliseconds: a page of the window standing in for the app, whose cards arrive one by one.

use std::time::{Duration, Instant};

use althar_kit::css::El;
use althar_kit::motion::{arrive::arrives, now};
use althar_kit::observe::ObservePart as _;
use althar_kit_screens::launch::Launch;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/screens/Launch/Launch.tsx";
const STORIES: &str = "src/screens/Launch/Launch.stories.tsx";
/// What the launch opens onto, as the stories have it.
const CARDS: [&str; 4] = ["Ready to accept", "Running", "Running", "Since you looked"];

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "Launch", launch);
    registry.local(STORIES, "Once", once);
}

/// The veil alone, over whatever holds it.
fn launch(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Launch::new(props.id())
        .ready(props.bool("ready"))
        .quick(props.bool("quick"))
        .into_any_element()
}

/// When it was first drawn, and when what is behind was ready.
struct Timed {
    began: Instant,
    due: Option<Instant>,
}

fn once(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let timed = window.use_keyed_state((props.id(), "timed"), cx, |_, cx| Timed {
        began: now(cx),
        due: None,
    });
    let after = Duration::from_millis(props.get("after").unwrap_or_default());
    // The timer's word is drawn in a frame of its own, and the launch reads it as the next one comes.
    let at = now(cx);
    let ready = timed.update(cx, |timed, _| {
        if at.saturating_duration_since(timed.began) >= after {
            timed.due.get_or_insert(at);
        }
        timed.due.is_some_and(|due| due < at)
    });
    if !ready {
        window.request_animation_frame();
    }
    let cards = arrives((props.id(), "cards"), false, window, cx);
    let behind = El::new()
        .style("height", "100%")
        .style("padding", "72px 0")
        .style("background", "var(--n-2)")
        .element(
            div()
                .flex()
                .flex_col()
                .gap(gpui_kit::px(10.))
                .w(gpui_kit::relative(0.9))
                .max_w(gpui_kit::px(560.))
                .mx_auto()
                .children(CARDS.iter().enumerate().map(|(at, card)| {
                    let card = div().child(self::card(card)).part("behind div");
                    cards.piece(at.to_string(), div().child(card))
                })),
        );
    div()
        .relative()
        .size_full()
        .child(cards.within(behind))
        .child(
            Launch::new(props.id())
                .ready(ready)
                .quick(props.bool("quick")),
        )
        .into_any_element()
}

fn card(words: &'static str) -> El {
    El::new()
        .style("padding", "16px 18px")
        .style("border-radius", "var(--r)")
        .style("background", "var(--n-1)")
        .style("box-shadow", "var(--lift-card)")
        .style("font", "500 13px/1.5 var(--font)")
        .style("color", "var(--t-2)")
        .text(words)
}
