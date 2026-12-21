//! `setup/ConnectCard`: the card of a walk in to a service, and its ways in. The stories' own steps (`Ways`, `Code`,
//! `Install`, …) render the card with its parts, which the export follows.

use althar_kit::{
    foundations::Brand,
    primitives::{Button, HeadingLevel},
};
use althar_kit_setup::{
    ConnectActions, ConnectCard, ConnectCardAlign, ConnectPager, ConnectWayOption, ConnectWays,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::connect_parts::rich;
use crate::tree::{Props, Registry};

const CARD: &str = "src/setup/ConnectCard/ConnectCard.tsx";
const STORIES: &str = "src/setup/ConnectCard/ConnectCard.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(CARD, "ConnectCard", connect_card);
    registry.component(CARD, "ConnectWays", connect_ways);
    registry.local(STORIES, "Moving", moving);
}

/// The stories' own `Moving`: a step whose one press replaces it with the next, as a walk does.
fn moving(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let step = window.use_keyed_state((id.clone(), "step"), cx, |_, _| 0usize);
    let card = |title: &'static str, at: usize| {
        ConnectCard::new((id.clone(), "card"), title)
            .brand(Brand::GitHub)
            .pager(ConnectPager { steps: 3, at })
    };
    if *step.read(cx) > 0 {
        return card("Paste the token", 1).into_any_element();
    }
    card("Make a token on GitHub", 0)
        .children([ConnectActions::new((id.clone(), "actions"))
            .primary(true)
            .child(
                Button::new((id.clone(), "open"), "Open GitHub’s token page").on_click(
                    move |_, _, cx| {
                        step.update(cx, |step, cx| {
                            *step = 1;
                            cx.notify();
                        })
                    },
                ),
            )
            .into_any_element()])
        .into_any_element()
}

fn connect_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = ConnectCard::new(props.id(), props.text("title")).done(props.bool("done"));
    if let Some(brand) = props.get("brand") {
        card = card.brand(brand);
    }
    if let Some(icon) = props.get("icon") {
        card = card.icon(icon);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        card = card.heading_level(level_of(level));
    }
    if let Some(line) = rich(props, "line") {
        card = card.line(line);
    }
    if let Some(pager) = props.get::<ConnectPager>("pager") {
        card = card.pager(pager);
    }
    if let Some(foot) = rich(props, "foot") {
        card = card.foot(foot);
    }
    card = card.align(props.get("align").unwrap_or(ConnectCardAlign::Centre));
    if !props.nodes("children").is_empty() {
        card = card.children(props.children());
    }
    card.into_any_element()
}

fn level_of(level: u8) -> HeadingLevel {
    match level {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

fn connect_ways(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut ways = ConnectWays::new(
        props.id(),
        props.text("label"),
        props
            .get::<Vec<ConnectWayOption>>("ways")
            .unwrap_or_default(),
    );
    if let Some(heard) = props.handler("onChoose") {
        ways = ways.on_choose(move |way, _, _| heard.call(way.to_string()));
    }
    ways.into_any_element()
}
