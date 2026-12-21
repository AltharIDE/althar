//! `setup/ReviewSeal`: the review on a pull request as the code host shows it, and its seal's looks. The stories' own
//! `Kept` keeps `on` and the look as a consumer's page does, with its switch beside it.

use althar_kit::{primitives::Switch, seal::SealStyle};
use althar_kit_setup::{ReviewSeal, ReviewSealSample};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div};

use std::rc::Rc;

use crate::{
    data::{FnRef, Value},
    tree::{Props, Registry},
};

const SEAL: &str = "src/setup/ReviewSeal/ReviewSeal.tsx";
const STORIES: &str = "src/setup/ReviewSeal/ReviewSeal.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(SEAL, "ReviewSeal", review_seal);
    registry.local(STORIES, "Kept", kept);
}

fn review_seal(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let sample = props.get::<ReviewSealSample>("sample").expect("a sample");
    let look = props.get::<SealStyle>("style").unwrap_or(SealStyle::Ring);
    let mut seal = ReviewSeal::new(props.id(), props.bool("on"), look, sample);
    if let Some(heard) = props.handler("onStyle") {
        seal = seal.on_style(move |style, _, _| heard.call(style.as_str()));
    }
    seal.into_any_element()
}

/// `Kept`: its switch beside it, and what is turned and picked kept, and told to the stories' `onChange` and
/// `onStyle`.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let first = (
        props.bool("on"),
        props.get::<SealStyle>("style").unwrap_or(SealStyle::Ring),
    );
    let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| first);
    let (on, look) = *kept.read(cx);
    // The story's meta args: its sample and its `onStyle: fn()`; `onChange` is the stories file's own `fn()`.
    let story = Props::new(&props.scope().drawing().args, props.scope().clone());
    let sample = story
        .get::<ReviewSealSample>("sample")
        .expect("the story's sample");
    let style_heard = story.handler("onStyle");
    let own = Value::Object(Rc::from(vec![(
        Rc::from("onChange"),
        Value::Fn(Rc::new(FnRef {
            name: "onChange".into(),
            mock: false,
            module: None,
        })),
    )]));
    let change_heard = Props::new(&own, props.scope().clone()).handler("onChange");
    let (turned, picked) = (kept.clone(), kept);
    div()
        .grid()
        .gap(gpui_kit::px(12.))
        .child(
            Switch::new((id.clone(), "switch"), on)
                .label("Review seal on pull requests")
                .on_change(move |next, _, cx| {
                    turned.update(cx, |kept, cx| {
                        kept.0 = next;
                        cx.notify();
                    });
                    if let Some(heard) = &change_heard {
                        heard.call(next);
                    }
                }),
        )
        .child(
            ReviewSeal::new((id, "seal"), on, look, sample).on_style(move |style, _, cx| {
                picked.update(cx, |kept, cx| {
                    kept.1 = style;
                    cx.notify();
                });
                if let Some(heard) = &style_heard {
                    heard.call(style.as_str());
                }
            }),
        )
        .into_any_element()
}
