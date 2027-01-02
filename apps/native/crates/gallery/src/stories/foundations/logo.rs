//! `foundations/Logo`: `<Logo size? />`, in the ink around it, its point `--live` as set above it (the favicon's
//! tile sets it again).

use althar_kit::foundations::{Logo, LogoProps};
use althar_tokens as tokens;
use gpui_kit::{AnyElement, App, IntoElement, Styled, Window};

use super::{colour_of, has_class};
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/foundations/Logo/Logo.tsx", "Logo", logo);
    registry.class(
        "src/foundations/Logo/Logo.stories.module.css#sizes",
        "display: flex; align-items: center; gap: 16px; color: var(--t-1)",
    );
    registry.class(
        "src/foundations/Logo/Logo.stories.module.css#onInk",
        "color: var(--on-dark)",
    );
    registry.class(
        "src/foundations/Logo/Logo.stories.module.css#lockup",
        "display: inline-flex; align-items: center; gap: 9px; font: 600 14px/1 var(--font); \
         letter-spacing: -0.01em; color: var(--t-1)",
    );
    registry.class(
        "src/foundations/Logo/Logo.stories.module.css#lockupLarge",
        "gap: 14px; font-size: 32px; letter-spacing: -0.025em",
    );
    // Its `background: var(--live)` reads the `--live` it sets itself, which the gallery reads only from what is set
    // above an element: the same colour, written where it is read.
    registry.class(
        "src/foundations/Logo/Logo.stories.module.css#tile",
        "--live: #2b3bff; display: grid; place-items: center; width: 64px; height: 64px; border-radius: 14px; \
         background: #2b3bff; color: #fcfbf8",
    );
}

fn logo(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut logo = Logo::from_props(props.de::<LogoProps>());
    if let Some(point) = props.var("--live").and_then(|live| colour_of(props, &live)) {
        logo = logo.point(point);
    }
    // `className={s.onInk}`: the island's black, the same in every theme.
    if has_class(props, "src/foundations/Logo/Logo.stories.module.css#onInk") {
        logo = logo.text_color(althar_kit::theme::colour(tokens::ON_DARK));
    }
    logo.into_any_element()
}
