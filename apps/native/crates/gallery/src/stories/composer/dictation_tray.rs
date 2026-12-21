//! `composer/DictationTray`: `<DictationTray state onDownload? onCancel? onRetry? onOpenSettings? onDiscard? onDismiss? />`.

use althar_kit_composer::dictation_tray::{DictationTray, DictationTrayProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/DictationTray/DictationTray.tsx",
        "DictationTray",
        dictation_tray,
    );
}

pub fn dictation_tray(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let de = props.de::<DictationTrayProps>();
    let mut tray = DictationTray::new(props.id(), de.state.clone()).props(de);
    if let Some(on) = props.handler("onDownload") {
        tray = tray.on_download(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onCancel") {
        tray = tray.on_cancel(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRetry") {
        tray = tray.on_retry(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenSettings") {
        tray = tray.on_open_settings(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDiscard") {
        tray = tray.on_discard(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDismiss") {
        tray = tray.on_dismiss(move |_, _| on.call(()));
    }
    tray.into_any_element()
}
