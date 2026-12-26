//! `chrome/QuitWork`: `<QuitWork work background? update? onQuit onBackground onCancel>`.

use althar_kit_chrome::quit_work::{QuitWork, QuitWorkProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/chrome/QuitWork/QuitWork.tsx", "QuitWork", quit_work);
}

fn quit_work(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut sheet = QuitWork::new(props.id(), props.de::<QuitWorkProps>());
    if let Some(on) = props.handler("onQuit") {
        sheet = sheet.on_quit(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onBackground") {
        sheet = sheet.on_background(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onCancel") {
        sheet = sheet.on_cancel(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
