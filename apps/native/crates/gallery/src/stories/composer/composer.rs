//! `composer/Composer`: `<Composer value placeholder onChange onSubmit picker? meter? above? notice? … />`.

use std::rc::Rc;

use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Handler, Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/composer/Composer/Composer.tsx", "Composer", composer);
}

fn with_id(handler: Option<Handler>) -> Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>> {
    handler.map(|on| {
        Rc::new(move |id: SharedString, _: &mut Window, _: &mut App| on.call(id.to_string())) as _
    })
}

fn plain(handler: Option<Handler>) -> Option<Rc<dyn Fn(&mut Window, &mut App)>> {
    handler.map(|on| Rc::new(move |_: &mut Window, _: &mut App| on.call(())) as _)
}

pub fn composer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let dictation = props.at("dictation");
    let on = ComposerHandlers {
        on_change: with_id(props.handler("onChange")),
        on_submit: with_id(props.handler("onSubmit")),
        on_send_now: with_id(props.handler("onSendNow")),
        on_stop_agent: plain(props.handler("onStopAgent")),
        on_edit_queued: with_id(props.handler("onEditQueued")),
        on_send_queued_now: with_id(props.handler("onSendQueuedNow")),
        on_unqueue: with_id(props.handler("onUnqueue")),
        on_add_files: plain(props.handler("onAddFiles")),
        on_remove_image: with_id(props.handler("onRemoveImage")),
        on_remove_file: with_id(props.handler("onRemoveFile")),
        on_start_dictation: plain(dictation.as_ref().and_then(|d| d.handler("onStart"))),
        on_stop_dictation: plain(dictation.as_ref().and_then(|d| d.handler("onStop"))),
        on_choose_input: dictation
            .as_ref()
            .and_then(|d| d.handler("onChooseInput"))
            .map(|on| {
                Rc::new(
                    move |id: Option<SharedString>, _: &mut Window, _: &mut App| {
                        on.call(id.map(|id| id.to_string()))
                    },
                ) as _
            }),
    };
    let mut composer = Composer::new(props.id(), props.de::<ComposerProps>()).handlers(on);
    if let Some(picker) = props.node("picker") {
        composer = composer.picker(picker);
    }
    if let Some(meter) = props.node("meter") {
        composer = composer.meter(meter);
    }
    if let Some(above) = props.node("above") {
        composer = composer.above(above);
    }
    if let Some(notice) = props.node("notice") {
        composer = composer.notice(notice);
    }
    if let Some(carried) = props.node("carried") {
        composer = composer.carried(carried);
    }
    if let Some(tray) = props.node("tray") {
        composer = composer.tray(tray);
    }
    composer.into_any_element()
}
