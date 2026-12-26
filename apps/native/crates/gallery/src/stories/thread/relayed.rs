//! `thread/Relayed`: `<Relayed title? body />`.

use althar_kit::css::El;
use althar_kit_thread::{part::IntoEl as _, relayed::Relayed};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Relayed/Relayed.tsx",
        "Relayed",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    Relayed::new(props.id(), props.text("body"))
        .title(props.str("title").map(str::to_owned))
        .into_el(window, cx)
}
