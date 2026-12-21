//! `setup/UpstreamOffer`: `<UpstreamOffer upstream onAccept onNotNow error? />`.

use althar_kit_setup::upstream_offer::{UpstreamOffer, UpstreamOfferProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/UpstreamOffer/UpstreamOffer.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "UpstreamOffer", upstream_offer);
}

fn upstream_offer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut offer = UpstreamOffer::new(props.id(), "").props(props.de::<UpstreamOfferProps>());
    if let Some(on) = props.handler("onAccept") {
        offer = offer.on_accept(on.listener());
    }
    if let Some(on) = props.handler("onNotNow") {
        offer = offer.on_not_now(on.listener());
    }
    offer.into_any_element()
}
