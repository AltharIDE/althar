//! `primitives/HoverCard`: `<HoverCard card placement? align? width? defaultOpen?>{trigger}</HoverCard>`.

use althar_kit::primitives::{HoverCard, HoverCardProps, OpenWith};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Styled, UnderlineStyle, Window, div, px,
    transparent_black,
};

use super::popover::opener;
use crate::{
    data::Value,
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/HoverCard/HoverCard.tsx",
        "HoverCard",
        hover_card,
    );
}

fn hover_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    opened_by(props, opener(props, "children")).into_any_element()
}

/// The card of these props, round what `opener` draws.
pub(crate) fn opened_by(props: &Props, opener: OpenWith) -> HoverCard {
    // The card's words, as the trigger is described by them while it shows: each of its parts', a space between.
    let card = props.nodes("card");
    let words: Vec<String> = card
        .iter()
        .filter_map(|node| node.value())
        .map(|value| {
            let mut words = String::new();
            words_of(value, &mut words);
            words
        })
        .filter(|words| !words.trim().is_empty())
        .collect();
    // It is the page's: a link's own line under its words isn't the card's.
    let mut card = div().flex().flex_col().gap(px(6.)).children(card);
    card.text_style().underline = Some(UnderlineStyle {
        thickness: px(0.),
        color: Some(transparent_black()),
        ..UnderlineStyle::default()
    });
    let mut hover = HoverCard::new(props.id(), opener, card, words.join(" "))
        .props(props.de::<HoverCardProps>());
    if let Some(on) = props.handler("onOpenChange") {
        hover = hover.on_open_change(move |open, _, _| on.call([open]));
    }
    hover
}

/// A node's words, its strings and numbers in order.
pub(super) fn words_of(value: &Value, words: &mut String) {
    match value {
        Value::String(text) => words.push_str(text),
        Value::Number(number) if number.fract() == 0. => {
            words.push_str(&format!("{}", *number as i64))
        }
        Value::Number(number) => words.push_str(&format!("{number}")),
        Value::Array(items) => items.iter().for_each(|item| words_of(item, words)),
        Value::Element(element) => {
            if let Some(children) = element.props.get("children") {
                words_of(children, words);
            }
        }
        _ => {}
    }
}
