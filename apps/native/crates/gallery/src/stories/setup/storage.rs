//! `setup/Storage`: where Althar keeps its data, and how big each place is.

use althar_kit_setup::{Storage, StoragePlaceRow};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::setting_parts::heading_level;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/setup/Storage/Storage.tsx", "Storage", storage);
}

fn storage(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let places = props
        .get::<Vec<StoragePlaceRow>>("places")
        .unwrap_or_default();
    let mut storage = Storage::new(props.id(), places);
    if let Some(level) = props.get::<u8>("headingLevel") {
        storage = storage.heading_level(heading_level(level));
    }
    if let Some(free) = props.at("freeUp") {
        let id = free.text("id");
        if let Some(heard) = free.handler("onFreeUp") {
            storage = storage.free_up(id, move |_, _| heard.call(()));
        }
    }
    if let Some(heard) = props.handler("onShow") {
        storage = storage.on_show(move |id, _, _| heard.call(id.to_string()));
    }
    if let Some(heard) = props.handler("onMeasureAgain") {
        storage = storage.on_measure_again(move |_, _| heard.call(()));
    }
    // The clipboard the story gives: it writes, or, in the story that says it is refused, doesn't.
    if let Some(heard) = props.handler("copy") {
        let refuses = props.story().ends_with("copy-refused");
        storage = storage.copy(move |text, _| {
            heard.call(text.to_string());
            match refuses {
                true => Err(()),
                false => Ok(()),
            }
        });
    }
    storage.into_any_element()
}
