//! `chrome/ReachLine`: `<ReachLine phrases defaultOpen? />`.

use althar_kit_chrome::reach_line::{ReachLine, ReachLineProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/ReachLine/ReachLine.tsx",
        "ReachLine",
        reach_line,
    );
}

fn reach_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    ReachLine::new(props.id(), Vec::new())
        .props(props.de::<ReachLineProps>())
        .into_any_element()
}
