//! `outputs/ShipButton`: `<ShipButton route onRoute about reviewable? readyAlready? defaultRoute? onMakeDefault? note?
//! onShip? underWay? onSkipReview? waiting? disabled? />`, `<ShipGuide route about readyAlready? reviewable? onRoute?
//! onShip? onClose />` and `<ShipRouteLine route readyAlready? at? />`, and the stories' `Held`: a card's hold on its
//! route, kept here as the window keeps the one chosen for a Ship.

use althar_kit::foundations::vocabulary::ShipStop;
use althar_kit_outputs::{
    ShipAbout, ShipButton, ShipButtonProps, ShipGuide, ShipRoute, ShipRouteLine,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const STORIES: &str = "src/outputs/ShipButton/ShipButton.stories.tsx";
const MODULE: &str = "src/outputs/ShipButton/ShipButton.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ShipButton", ship_button);
    registry.component(MODULE, "ShipGuide", ship_guide);
    registry.component(MODULE, "ShipRouteLine", ship_route_line);
    registry.local(STORIES, "Held", held);
}

/// A Ship with the handlers the story's props give it, over `route`.
fn made(props: &Props, route: ShipRoute) -> ShipButton {
    let mut button = ShipButton::new(
        props.id(),
        ShipButtonProps {
            route,
            ..props.de::<ShipButtonProps>()
        },
    );
    if let Some(on) = props.handler("onShip") {
        button = button.on_ship(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onMakeDefault") {
        button = button.on_make_default(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onSkipReview") {
        button = button.on_skip_review(move |_, _| on.call(()));
    }
    button
}

fn ship_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let route = props.de::<ShipButtonProps>().route;
    let mut button = made(props, route);
    if let Some(on) = props.handler("onRoute") {
        button = button.on_route(move |route, _, _| on.call(route));
    }
    props.placed(button).into_any_element()
}

/// `Held`: the route kept here, set by the chevron and the guide, and told to `onRoute` as well.
fn held(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let first = props.de::<ShipButtonProps>().route;
    let kept = window.use_keyed_state((props.id(), "route"), cx, move |_, _| first);
    let route = *kept.read(cx);
    let on_route = props.handler("onRoute");
    let button = made(props, route).on_route(move |next, window, cx| {
        kept.update(cx, |route, _| *route = next);
        window.refresh();
        if let Some(on) = &on_route {
            on.call(next);
        }
    });
    // `<div style={{ width: 300 }}>`, which the story's `Held` puts round it.
    div().w(px(300.)).child(button).into_any_element()
}

fn ship_guide(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let on_close = props.handler("onClose");
    let mut guide = ShipGuide::new(
        props.id(),
        props.get::<ShipRoute>("route").unwrap_or_default(),
        props.get::<ShipAbout>("about").unwrap_or_default(),
        move |_, _| {
            if let Some(on) = &on_close {
                on.call(());
            }
        },
    )
    .ready_already(props.bool("readyAlready"))
    .reviewable(props.get::<bool>("reviewable").unwrap_or(true));
    if let Some(on) = props.handler("onRoute") {
        guide = guide.on_route(move |route, _, _| on.call(route));
    }
    if let Some(on) = props.handler("onShip") {
        guide = guide.on_ship(move |_, _| on.call(()));
    }
    guide.into_any_element()
}

fn ship_route_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ShipRouteLine::new(
        props.id(),
        props.get::<ShipRoute>("route").unwrap_or_default(),
    )
    .ready_already(props.bool("readyAlready"))
    .at(props.get::<ShipStop>("at"))
    .into_any_element()
}
