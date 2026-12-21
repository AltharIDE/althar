//! `setup/OwnSetup`: what of the person's own setup an agent doesn't load, under its accounts in its tab.

use althar_kit_setup::{OwnSetup, OwnSetupPart};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/setup/OwnSetup/OwnSetup.tsx", "OwnSetup", own_setup);
}

fn own_setup(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let parts = props.get::<Vec<OwnSetupPart>>("parts").unwrap_or_default();
    OwnSetup::new(props.id(), parts).into_any_element()
}
