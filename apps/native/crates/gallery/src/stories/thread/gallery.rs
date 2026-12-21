//! `thread/Gallery`: `<Gallery shots retaken? />`.

use althar_kit_thread::gallery::{Gallery, GalleryProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Gallery/Gallery.tsx", "Gallery", gallery);
}

fn gallery(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Gallery::new(props.id(), props.de::<GalleryProps>()).into_any_element()
}
