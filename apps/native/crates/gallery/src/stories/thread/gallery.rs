//! `thread/Gallery`: `<Gallery shots retaken? />`.

use althar_kit::css::El;
use althar_kit_thread::gallery::{Gallery, GalleryProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Gallery/Gallery.tsx", "Gallery", gallery);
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

fn gallery(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Gallery::new(props.id(), props.de::<GalleryProps>()).into_any_element()
}
