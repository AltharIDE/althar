//! `thread/Arrived`: `<Arrived from? verb? where at? count? mark? foot?>{children}</Arrived>`.

use althar_kit::{css::El, foundations::Brand};
use althar_kit_thread::{arrived::Arrived, part::IntoEl as _};
use gpui_kit::{App, IntoElement, Window};

use super::flow::{pieces, put};
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Arrived/Arrived.tsx",
        "Arrived",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut arrived = Arrived::new(props.id(), props.text("where"))
        .from(props.str("from").map(str::to_owned))
        .verb(props.str("verb").map(str::to_owned))
        .at(props.str("at").map(str::to_owned))
        .count(props.f32("count").map(|count| count as u32))
        .mark(props.get::<Brand>("mark"));
    if let Some(item) = props.str("data-item") {
        arrived = arrived.item(item.to_owned());
    }
    let body = props.nodes("children");
    if !body.is_empty() {
        let made = pieces(body, window, cx);
        arrived = arrived.body(move |quote| put(quote, made));
    }
    let foot = props.nodes("foot");
    if !foot.is_empty() {
        let made = pieces(foot, window, cx);
        arrived = arrived.foot(move |foot_el| put(foot_el, made));
    }
    arrived.into_el(window, cx)
}
