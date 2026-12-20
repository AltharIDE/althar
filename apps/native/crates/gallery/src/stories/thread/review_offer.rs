//! `thread/ReviewOffer`: `<ReviewOffer who ask? answered? busy? error? onAdd onDecline />`.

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
    let data = props.de::<ReviewOfferProps>();
    let mut offer = ReviewOffer::new(props.id(), data.who.clone()).props(data);
    if let Some(on_add) = props.handler("onAdd") {
        offer = offer.on_add(on_add.listener());
    }
    if let Some(on_decline) = props.handler("onDecline") {
        offer = offer.on_decline(on_decline.listener());
    }
    offer.into_any_element()
}
