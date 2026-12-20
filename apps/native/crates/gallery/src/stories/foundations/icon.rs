//! `foundations/Icon`: `<Icon name size? />`, and its stories' grid of every icon.

use althar_kit::foundations::{Icon, IconProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/foundations/Icon/Icon.tsx", "Icon", icon);
    registry.class(
        "src/foundations/Icon/Icon.stories.module.css#grid",
        // `repeat(auto-fill, minmax(120px, 1fr))`, which the gallery's grid doesn't read: six tracks, as it makes in
        // the 868px the frame gives the grid in every capture.
        "display: grid; grid-template-columns: repeat(6, minmax(0, 1fr)); gap: 8px; margin: 0; padding: 0; \
         list-style: none",
    );
    registry.class(
        "src/foundations/Icon/Icon.stories.module.css#cell",
        "display: flex; flex-direction: column; gap: 8px; padding: 12px; border-radius: var(--r-lg); \
         background: var(--n-1); box-shadow: inset 0 0 0 1px var(--line); color: var(--t-1)",
    );
    registry.class(
        "src/foundations/Icon/Icon.stories.module.css#sizes",
        "display: flex; align-items: center; gap: 12px",
    );
    registry.class(
        "src/foundations/Icon/Icon.stories.module.css#name",
        "font: 11px var(--mono); color: var(--t-3)",
    );
}

fn icon(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Icon::from_props(props.de::<IconProps>()).into_any_element()
}
