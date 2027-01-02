//! `thread/RateLimit`: `<RateLimit runtime resets step? options? affects? onSwap? onWait? onAgain? onSkip? held? pick?
//! defaultPick? result? defaultResult? text?>`.

use althar_kit::{css::El, primitives::ModelInfo};
use althar_kit_thread::{
    part::IntoEl as _,
    rate_limit::{PausedWork, RateLimit, RateLimitOption, RateLimitResult},
};
use gpui_kit::{App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

const LIMIT: &str = "src/thread/RateLimit/RateLimit.tsx";

/// What the held story says of the limit in place of the kit's words: a function in the story, which its data holds
/// by name only.
const HELD_WHAT: &str = "Claude Code ran out of usage during the review. No other model was free, so the review waits until 14:00, when Claude Code is back. Pick one now to carry on.";

pub fn register(registry: &mut Registry) {
    registry.component(LIMIT, "RateLimit", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

/// How a story gave its answer: `{ kind, model? }`.
fn result_of(props: &Props) -> Option<RateLimitResult> {
    Some(match props.str("kind")? {
        "moved" => RateLimitResult::Moved {
            model: Box::new(props.get::<ModelInfo>("model").unwrap_or_default()),
        },
        "waiting" => RateLimitResult::Waiting,
        "again" => RateLimitResult::Again,
        _ => RateLimitResult::Skipped,
    })
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut limit = RateLimit::new(
        props.id(),
        props.text("runtime"),
        props
            .str("resets")
            .map(|resets| SharedString::from(resets.to_owned())),
    )
    .options(
        props
            .get::<Vec<RateLimitOption>>("options")
            .unwrap_or_default(),
    )
    .affects(props.get::<Vec<PausedWork>>("affects").unwrap_or_default())
    .held(props.bool("held"));
    if let Some(step) = props.str("step") {
        limit = limit.step(step.to_owned());
    }
    if let Some(swap) = props.handler("onSwap") {
        limit = limit.on_swap(move |id, _, _| swap.call(id.to_string()));
    }
    if let Some(wait) = props.handler("onWait") {
        limit = limit.on_wait(move |_, _| wait.call(()));
    }
    if let Some(again) = props.handler("onAgain") {
        limit = limit.on_again(move |_, _| again.call(()));
    }
    if let Some(skip) = props.handler("onSkip") {
        limit = limit.on_skip(move |_, _| skip.call(()));
    }
    if let Some(pick) = props.str("pick") {
        limit = limit.pick(pick.to_owned());
    }
    if let Some(pick) = props.str("defaultPick") {
        limit = limit.default_pick(pick.to_owned());
    }
    if let Some(result) = props.at("result") {
        limit = limit.result(result_of(&result));
    }
    if let Some(result) = props.at("defaultResult") {
        limit = limit.default_result(result_of(&result));
    }
    if props
        .at("text")
        .is_some_and(|text| text.raw("what").is_some())
    {
        limit = limit.what(HELD_WHAT);
    }
    limit.into_el(window, cx)
}
