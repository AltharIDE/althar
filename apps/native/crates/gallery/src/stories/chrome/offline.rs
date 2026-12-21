//! `chrome/Offline`: `<Offline text? />`.

use althar_kit_chrome::offline::{Offline, OfflineProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/chrome/Offline/Offline.tsx", "Offline");
    registry.component("src/chrome/Offline/Offline.tsx", "Offline", offline);
}

fn offline(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Offline::new(props.id())
        .props(props.de::<OfflineProps>())
        .into_any_element()
}
