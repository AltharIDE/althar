//! `setup/Relay`: `<RelayCard stage here phone? missed? lit? onChange onNewKey />`, `<RelayBand stage here phone?
//! missed? onTurnOn onSignIn onNewKey onAccount? under? />` and `<RelayOffer stage at? onTurnOn onSignIn onNewKey
//! under? />`.

use althar_kit_setup::relay::{
    RelayBand, RelayBandProps, RelayCard, RelayCardProps, RelayOffer, RelayOfferProps,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Relay/Relay.tsx";

const STORIES: &str = "src/setup/Relay/Relay.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RelayCard", relay_card);
    registry.component(MODULE, "RelayBand", relay_band);
    registry.component(MODULE, "RelayOffer", relay_offer);
    registry.local(STORIES, "TurningOn", turning_on);
}

fn relay_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = RelayCard::new(props.id(), props.de::<RelayCardProps>());
    if let Some(on_change) = props.handler("onChange") {
        card = card.on_change(move |on, _, _| on_change.call(on));
    }
    if let Some(on_new_key) = props.handler("onNewKey") {
        card = card.on_new_key(move |_, _| on_new_key.call(()));
    }
    card.into_any_element()
}

fn relay_band(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut band = RelayBand::new(props.id(), props.de::<RelayBandProps>());
    if let Some(on) = props.handler("onTurnOn") {
        band = band.on_turn_on(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onSignIn") {
        band = band.on_sign_in(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onNewKey") {
        band = band.on_new_key(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onAccount") {
        band = band.on_account(move |_, _| on.call(()));
    }
    if let Some(under) = props.node("under") {
        band = band.under(under);
    }
    band.into_any_element()
}

fn relay_offer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut offer = RelayOffer::new(props.id(), props.de::<RelayOfferProps>());
    if let Some(on) = props.handler("onTurnOn") {
        offer = offer.on_turn_on(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onSignIn") {
        offer = offer.on_sign_in(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onNewKey") {
        offer = offer.on_new_key(move |_, _| on.call(()));
    }
    if let Some(under) = props.node("under") {
        offer = offer.under(under);
    }
    offer.into_any_element()
}

/// The story's own `TurningOn`: the line off until its press, and on after it.
fn turning_on(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let on = window.use_keyed_state((props.id(), "on"), cx, |_, _| false);
    let kind = if *on.read(cx) { "on" } else { "off" };
    let offer: RelayOfferProps =
        serde_json::from_value(serde_json::json!({ "stage": { "kind": kind } }))
            .expect("the offer's props");
    div()
        .max_w(px(620.))
        .child(
            RelayOffer::new(props.id(), offer).on_turn_on(move |window, cx| {
                on.update(cx, |on, _| *on = true);
                window.refresh();
            }),
        )
        .into_any_element()
}
