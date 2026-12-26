//! `thread/ClearChat`: `<ClearedLine earlierOpen onShowEarlier onBackToNow onUndo />` and
//! `<ClearChatDialog startOn? clearable onClear onClose />`.

use althar_kit::css::El;
use althar_kit_thread::{
    clear_chat::{ClearChatDialog, ClearKind, ClearedLine},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ClearChat/ClearedLine.tsx",
        "ClearedLine",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
    registry.component(
        "src/thread/ClearChat/ClearChatDialog.tsx",
        "ClearChatDialog",
        |props, _, _| dialog(props).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let (show, back, undo) = (
        props.handler("onShowEarlier"),
        props.handler("onBackToNow"),
        props.handler("onUndo"),
    );
    let call = |handler: Option<crate::tree::Handler>| {
        move |_: &mut Window, _: &mut App| {
            if let Some(handler) = &handler {
                handler.call(());
            }
        }
    };
    ClearedLine::new(
        props.id(),
        props.bool("earlierOpen"),
        call(show),
        call(back),
        call(undo),
    )
    .into_el(window, cx)
}

fn dialog(props: &Props) -> ClearChatDialog {
    let (clear, close) = (props.handler("onClear"), props.handler("onClose"));
    ClearChatDialog::new(
        props.id(),
        props.bool("clearable"),
        move |kind, _, _| {
            if let Some(clear) = &clear {
                clear.call(kind.as_str());
            }
        },
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .start_on(match props.str("startOn") {
        Some("forget") => ClearKind::Forget,
        _ => ClearKind::View,
    })
}
