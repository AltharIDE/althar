//! `chrome/PaneLayout`: `<PaneLayoutGroup shown onToggle swapped onSwap keys? foot? />`, which has no stories of its own
//! and is drawn inside ProjectHeader's ⋯ menu; registered for a story that puts it in a menu of its own.

use althar_kit_chrome::pane_layout::{PaneLayoutGroup, PaneLayoutProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/PaneLayout/PaneLayout.tsx",
        "PaneLayoutGroup",
        pane_layout_group,
    );
}

/// The Layout group from a story's (or a header's `panes`) props, with their handlers.
pub fn pane_layout_group(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    group_of(props).into_any_element()
}

/// The group a header's `panes` make.
pub fn group_of(props: &Props) -> PaneLayoutGroup {
    let mut group = PaneLayoutGroup::new(props.de::<PaneLayoutProps>());
    if let Some(on) = props.handler("onToggle") {
        group = group.on_toggle(move |pane, _, _| on.call([pane]));
    }
    if let Some(on) = props.handler("onSwap") {
        group = group.on_swap(move |_, _| on.call(()));
    }
    if let Some(on) = props.at("foot").and_then(|foot| foot.handler("onToggle")) {
        group = group.on_foot_toggle(move |_, _| on.call(()));
    }
    group
}
