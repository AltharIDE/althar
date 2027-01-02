//! `thread/Gallery`: `<Gallery shots retaken? />`.

use althar_kit::css::El;
use althar_kit_thread::{
    gallery::{Gallery, GalleryProps},
    part::IntoEl as _,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::{
    storybook::pictures::address,
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Gallery/Gallery.tsx",
        "Gallery",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
    registry.local("src/thread/Gallery/Gallery.stories.tsx", "Room", room);
}

/// The stories' `Room`: `<div style={{ containerType: 'inline-size' }}>`, the room a gallery measures itself by in
/// a cell of states, as the thread's column is.
fn room(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    props
        .children()
        .into_iter()
        .fold(
            El::new()
                .id(props.id())
                .style("container-type", "inline-size"),
            El::element,
        )
        .into_any_element()
}

/// The gallery, with the `data-testid` a story gives it.
pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut shown = props.de::<GalleryProps>();
    for shot in &mut shown.shots {
        let image = &mut shot.image;
        image.src = image.src.take().map(address);
        image.thumb = image.thumb.take().map(address);
    }
    let gallery = Gallery::new(props.id(), shown).into_el(window, cx);
    match props.str("data-testid") {
        Some(id) => gallery.attr("data-testid", id.to_owned()),
        None => gallery,
    }
}
