//! `setup/PlansAndReviews`: how plans start and what review does, as rows of a list.

use althar_kit_setup::{PlansAndReviews, PlansAndReviewsValue};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/PlansAndReviews/PlansAndReviews.tsx",
        "PlansAndReviews",
        |props, window, cx| {
            let value = props
                .get::<PlansAndReviewsValue>("value")
                .unwrap_or_default();
            rows(props, value, false, window, cx)
        },
    );
    registry.local(
        "src/setup/PlansAndReviews/PlansAndReviews.stories.tsx",
        "Rows",
        |props, window, cx| {
            let start = props
                .get::<PlansAndReviewsValue>("start")
                .unwrap_or_default();
            rows(props, start, true, window, cx)
        },
    );
}

/// `Rows`: the rows with their choices kept as Settings keeps them.
fn rows(
    props: &Props,
    start: PlansAndReviewsValue,
    keeps: bool,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::AnyElement {
    let state = window.use_keyed_state((props.id(), "value"), cx, |_, _| start);
    let value = match keeps {
        true => *state.read(cx),
        false => start,
    };
    let heard = props.handler("onChange");
    PlansAndReviews::new(props.id(), value)
        .on_change(move |change, _, cx| {
            if keeps {
                state.update(cx, |value, cx| {
                    value.countdown = change.countdown.unwrap_or(value.countdown);
                    value.rounds_out = change.rounds_out.unwrap_or(value.rounds_out);
                    cx.notify();
                });
            }
            if let Some(heard) = &heard {
                heard.call(change);
            }
        })
        .into_any_element()
}
