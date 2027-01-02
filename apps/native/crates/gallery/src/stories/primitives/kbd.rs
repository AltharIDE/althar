//! `primitives/Kbd`: `<Kbd onFill?>{key}</Kbd>`.

use althar_kit::primitives::Kbd;
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Kbd/Kbd.tsx", "Kbd", kbd);
}

fn kbd(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Kbd::new(props.text("children"))
        .on_fill(props.bool("onFill"))
        .into_any_element()
}
