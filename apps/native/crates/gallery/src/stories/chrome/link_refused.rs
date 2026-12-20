//! `chrome/LinkRefused`: `<LinkRefused refusal onClose onNewProject? onProject onTryAgain>`.

use althar_kit_chrome::link_refused::{LinkRefusal, LinkRefused};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/LinkRefused/LinkRefused.tsx",
        "LinkRefused",
        link_refused,
    );
}

fn link_refused(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let refusal = props
        .get::<LinkRefusal>("refusal")
        .unwrap_or_else(|| panic!("{}: a refusal", props.story()));
    let mut sheet = LinkRefused::new(props.id(), refusal);
    if let Some(on) = props.handler("onClose") {
        sheet = sheet.on_close(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onNewProject") {
        sheet = sheet.on_new_project(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onProject") {
        sheet = sheet.on_project(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onTryAgain") {
        sheet = sheet.on_try_again(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
