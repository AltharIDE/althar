//! `primitives/Fold`: `<Disclosure open? defaultOpen? busy?>`, `<DisclosureTrigger>{button}</DisclosureTrigger>`,
//! `<Fold bleed? eager?>`, `<Unfold open>` and `<Caret>`.

use althar_kit::{
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, Unfold},
    text::inline::Inline,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use super::popover::opener;
use crate::tree::{Props, Registry, html};

const FOLD: &str = "src/primitives/Fold/Fold.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(FOLD, "Disclosure", disclosure);
    registry.component(FOLD, "DisclosureTrigger", trigger);
    registry.component(FOLD, "Fold", fold);
    registry.component(FOLD, "Unfold", unfold);
    registry.component(FOLD, "Caret", caret);
}

fn disclosure(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut disclosure = Disclosure::new(props.id())
        .default_open(props.bool("defaultOpen"))
        .busy(props.bool("busy"));
    if let Some(open) = props.get::<bool>("open") {
        disclosure = disclosure.open(open);
    }
    if let Some(on) = props.handler("onOpenChange") {
        disclosure = disclosure.on_open_change(move |open, _, _| on.call([open]));
    }
    // Its root is a block `<div>`: an inline-level child (a story's inline-flex button) stands in a line of it, on
    // its baseline beside the block's strut, as CSS lays one.
    let children = props.nodes("children").into_iter().map(|node| {
        let inline =
            (node.element()).is_some_and(|element| html::inline_level(element, node.scope()));
        match inline {
            true => Inline::new().atom(node).into_any_element(),
            false => node.into_any_element(),
        }
    });
    disclosure.children(children).into_any_element()
}

fn trigger(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    DisclosureTrigger::new(opener(props, "children")).into_any_element()
}

fn fold(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Fold::new()
        .bleed(props.get::<bool>("bleed").unwrap_or(true))
        .eager(props.bool("eager"))
        .children(props.children())
        .into_any_element()
}

fn unfold(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Unfold::new(props.id(), props.bool("open"))
        .children(props.children())
        .into_any_element()
}

fn caret(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    // Its disclosure's state, unless told.
    match props.get::<bool>("open") {
        Some(open) => Caret::new().open(open).into_any_element(),
        None => Caret::new().into_any_element(),
    }
}
