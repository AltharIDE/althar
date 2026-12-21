//! `chrome/RoomSwitch`: `<RoomSwitch value onChange news? needsYou? automationsNeedYou? artifacts? text? />`.

use althar_kit::foundations::Room;
use althar_kit_chrome::room_switch::{RoomOptionsOf, RoomSwitch};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/RoomSwitch/RoomSwitch.tsx",
        "RoomSwitch",
        room_switch,
    );
}

fn room_switch(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let value = props.get("value").unwrap_or(Room::Both);
    let of = RoomOptionsOf {
        news: props.bool("news"),
        needs_you: props.bool("needsYou"),
        automations_need_you: props.bool("automationsNeedYou"),
        artifacts: props.get("artifacts"),
        no_shortcuts: false,
    };
    let mut switch = RoomSwitch::new(props.id(), value).of(value, of);
    // `text: { key: () => '' }`: a handler of the story's, which gives no shortcut.
    if props
        .at("text")
        .is_some_and(|text| text.raw("key").is_some())
    {
        switch = switch.no_shortcuts();
    }
    switch.into_any_element()
}
