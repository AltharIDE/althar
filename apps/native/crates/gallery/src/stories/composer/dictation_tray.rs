//! `composer/DictationTray`: `<DictationTray state onDownload? onCancel? onRetry? onOpenSettings? onDiscard? onDismiss? />`.

use std::rc::Rc;

use althar_kit::primitives::Field;
use althar_kit_composer::dictation_tray::{DictationState, DictationTray, DictationTrayProps};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, transparent_black,
};

use crate::{
    data::{Element, ElementKind, FnRef, Value},
    tree::{Node, Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/DictationTray/DictationTray.tsx",
        "DictationTray",
        dictation_tray,
    );
    registry.story("composer-dictationtray--focus-and-escape", focus_and_escape);
    registry.story("composer-dictationtray--keeps-typing", keeps_typing);
}

/// `KeepsTyping`: a download that stops as soon as something is typed in the field under the tray, as its render's
/// `useState` keeps the tray's state and its `<textarea onChange>` sets it.
fn keeps_typing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let stopped = window.use_keyed_state((id.clone(), "stopped"), cx, |_, _| false);
    // The story's `DOWNLOADING` and `STOPPED`.
    let state = match *stopped.read(cx) {
        false => DictationState::Downloading {
            got: "198 MB".into(),
            size: "480 MB".into(),
            left: Some("about 20 s".into()),
            progress: 198. / 480.,
        },
        true => DictationState::Stopped {
            got: "291 MB".into(),
            size: "480 MB".into(),
            progress: 291. / 480.,
        },
    };
    // `<textarea aria-label="Tell the lead">` as base.css leaves the page's own: no edge, no padding, no ground, in
    // the page's type, two rows of it tall and twenty of Chromium's columns wide (170 px).
    let line = 13. * 1.45;
    let field = Field::area((id.clone(), "field"))
        .rows(2)
        .aria_label("Tell the lead")
        .on_change(move |_, window, cx| {
            stopped.update(cx, |stopped, _| *stopped = true);
            window.refresh();
        })
        .w(px(170.))
        .h(px(2. * line))
        .p(px(0.))
        .rounded(px(0.))
        .bg(transparent_black())
        .shadow(Vec::new())
        .text_size(px(13.))
        .line_height(px(line));
    div()
        .child(tray(props).state(state))
        // The field is inline-level: it sits on its line's baseline, with the line's descent under it.
        .child(div().flex().pb(px(4.84)).child(field))
        .into_any_element()
}

/// `FocusAndEscape`: a button of the page's own opens the tray, as its render's `useState` keeps whether it is open;
/// the tray's dismissal (Escape, Not now) closes it.
fn focus_and_escape(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    // `<button type="button" onClick={() => setOpen(true)}>Dictate</button>`, as the page draws a button: each
    // press is in the story's log, and the tray is open where one came after it was last closed.
    let dictate = Value::Element(Rc::new(Element {
        name: "button".into(),
        kind: ElementKind::Html,
        props: Value::object(vec![
            ("children".into(), Value::String("Dictate".into())),
            (
                "onClick".into(),
                Value::Fn(Rc::new(FnRef {
                    name: "onClick".into(),
                    mock: false,
                    module: None,
                })),
            ),
            ("type".into(), Value::String("button".into())),
        ]),
        display: None,
        placing: None,
    }));
    let presses = props.called("onClick");
    let closed = window.use_keyed_state((id.clone(), "closed"), cx, |_, _| 0usize);
    let open = presses > *closed.read(cx);
    div()
        .children(Node::flatten(&dictate, &props.scope().child("dictate")))
        .when(open, |page| {
            page.child(tray(props).on_dismiss(move |window, cx| {
                closed.update(cx, |closed, _| *closed = presses);
                window.refresh();
            }))
        })
        .into_any_element()
}

pub fn dictation_tray(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    tray(props).into_any_element()
}

/// The tray a story's props make.
fn tray(props: &Props) -> DictationTray {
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
    tray
}
