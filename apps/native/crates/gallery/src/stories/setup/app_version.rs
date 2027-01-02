//! `setup/AppVersion`: which Althar this is, and the way to what changed in it.

use althar_kit_setup::{AppVersion, AppVersionProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/AppVersion/AppVersion.tsx",
        "AppVersion",
        app_version,
    );
}

fn app_version(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut version = AppVersion::new(props.id(), props.de::<AppVersionProps>());
    if let Some(on) = props.handler("onNotes") {
        version = version.on_notes(move |_, _| on.call(()));
    }
    version.into_any_element()
}
