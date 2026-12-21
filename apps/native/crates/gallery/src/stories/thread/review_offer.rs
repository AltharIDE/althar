//! `thread/ReviewOffer`: `<ReviewOffer who ask? onAdd? onDecline? busy? error? answered? />`.

use althar_kit_thread::review_offer::{ReviewOffer, ReviewOfferProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ReviewOffer/ReviewOffer.tsx",
        "ReviewOffer",
        review_offer,
    );
}

fn review_offer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut offer = ReviewOffer::new(props.id(), props.de::<ReviewOfferProps>());
    if let Some(add) = props.handler("onAdd") {
        offer = offer.on_add(move |_, _| add.call(()));
    }
    if let Some(decline) = props.handler("onDecline") {
        offer = offer.on_decline(move |_, _| decline.call(()));
    }
    offer.into_any_element()
}
