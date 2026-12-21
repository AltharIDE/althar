//! `thread/SmallChange`: `<SmallChange title started changed checks merge review explain? team? onTeam? onOpen?
//! onMerge? onBypassQueue? onReview? onFindings? onOpenReview? busy? text? />`.

use althar_kit_thread::small_change::{SmallChange, SmallChangeProps, SmallChangeReviewWhen};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/SmallChange/SmallChange.tsx",
        "SmallChange",
        small_change,
    );
}

fn small_change(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut given = props.de::<SmallChangeProps>();
    // A story that keeps when its review reads in its own state (Choosing) writes a handler of its own, not a mock:
    // what the card says is kept here from frame to frame, as its `useState` does.
    let held = props
        .function("onReview")
        .filter(|review| !review.mock)
        .map(|_| window.use_keyed_state((props.id(), "review when"), cx, |_, _| given.review.when));
    if let Some(held) = &held {
        given.review.when = *held.read(cx);
    }
    let mut card = SmallChange::new(props.id(), given);
    let then = |name: &str| props.handler(name);
    if let Some(on) = then("onTeam") {
        card = card.on_team(move |_, _| on.call(()));
    }
    if let Some(on) = then("onOpen") {
        card = card.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = then("onMerge") {
        card = card.on_merge(move |_, _| on.call(()));
    }
    if let Some(on) = then("onBypassQueue") {
        card = card.on_bypass_queue(move |_, _| on.call(()));
    }
    if let Some(on) = then("onFindings") {
        card = card.on_findings(move |_, _| on.call(()));
    }
    if let Some(on) = then("onOpenReview") {
        card = card.on_open_review(move |_, _| on.call(()));
    }
    if let Some(on) = then("onReview") {
        card = card.on_review(move |when: SmallChangeReviewWhen, _, cx| {
            on.call(when.as_str());
            if let Some(held) = &held {
                held.update(cx, |held, cx| {
                    *held = when;
                    cx.notify();
                });
            }
        });
    }
    card.into_any_element()
}
