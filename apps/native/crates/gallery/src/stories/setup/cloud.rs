//! `setup/Computers/Cloud`: `<CloudLine use onClick />` and `<CloudPage use onBack? onAuto onLimit onLeave />`.

use althar_kit_setup::cloud::{CloudLine, CloudPage, CloudUse};
use gpui_kit::{AnyElement, App, IntoElement, Window, div};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Computers/Cloud.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "CloudLine", cloud_line);
    registry.component(MODULE, "CloudPage", cloud_page);
}

fn cloud_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let Some(usage) = props.get::<CloudUse>("use") else {
        return div().into_any_element();
    };
    let mut line = CloudLine::new(props.id(), usage);
    if let Some(on) = props.handler("onClick") {
        line = line.on_click(move |_, _| on.call(()));
    }
    line.into_any_element()
}

fn cloud_page(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let Some(usage) = props.get::<CloudUse>("use") else {
        return div().into_any_element();
    };
    let mut page = CloudPage::new(props.id(), usage);
    if let Some(on) = props.handler("onBack") {
        page = page.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onAuto") {
        page = page.on_auto(move |auto, _, _| on.call([auto]));
    }
    if let Some(on) = props.handler("onLimit") {
        page = page.on_limit(move |limit, _, _| on.call([limit]));
    }
    if let Some(on) = props.handler("onLeave") {
        page = page.on_leave(move |_, _| on.call(()));
    }
    page.into_any_element()
}
