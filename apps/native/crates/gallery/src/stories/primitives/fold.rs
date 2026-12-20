//! `primitives/Fold`: `<Disclosure open? defaultOpen? busy?>`, `<DisclosureTrigger>{button}</DisclosureTrigger>`,
//! `<Fold bleed? eager?>`, `<Unfold open>` and `<Caret>`.

use althar_kit::primitives::{Caret, Disclosure, DisclosureTrigger, Fold, Unfold};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use super::popover::opener;
use crate::tree::{Props, Registry};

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
    disclosure.children(props.children()).into_any_element()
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
    Caret::new().open(props.bool("open")).into_any_element()
}
