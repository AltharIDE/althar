//! `primitives/Spinner`: `<Spinner size? tone? label?>`.

use althar_kit::primitives::{Spinner, SpinnerProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/Spinner/Spinner.tsx", "Spinner");
    registry.component("src/primitives/Spinner/Spinner.tsx", "Spinner", spinner);
}

fn spinner(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Spinner::new(props.id())
        .props(props.de::<SpinnerProps>())
        .into_any_element()
}
