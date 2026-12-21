//! `primitives/Dialog`: `<Dialog title description? actions? onClose onBack? holding? width? tall? onSubmit?>`.

use althar_kit::primitives::{Button, Dialog, DialogProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Dialog/Dialog.tsx", "Dialog", dialog);
    registry.story("primitives-dialog--handing-on", handing_on);
}

/// Which of `HandingOn`'s dialogs shows.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    None,
    Workspaces,
    Connect,
}

/// `HandingOn`: a button opens a dialog whose action hands on to a second one, each its own dialog, as its render's
/// `useState` keeps which.
fn handing_on(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| Shown::None);
    let show = |to: Shown| {
        let shown = shown.clone();
        move |window: &mut Window, cx: &mut App| {
            shown.update(cx, |shown, _| *shown = to);
            window.refresh();
        }
    };
    let given = props.de::<DialogProps>();
    let open = {
        let show = show(Shown::Workspaces);
        Button::new((id.clone(), "open"), "Workspaces")
            .on_click(move |_, window, cx| show(window, cx))
    };
    let dialog = match *shown.read(cx) {
        Shown::None => None,
        Shown::Workspaces => {
            let (close, next) = (show(Shown::None), show(Shown::Connect));
            Some(
                Dialog::new((id.clone(), "workspaces"), given.title.clone(), close)
                    .props(given.clone())
                    .actions([Button::new((id.clone(), "connect"), "Connect a workspace")
                        .on_click(move |_, window, cx| next(window, cx))
                        .into_any_element()]),
            )
        }
        Shown::Connect => {
            let (close, done) = (show(Shown::None), show(Shown::None));
            Some(
                Dialog::new((id.clone(), "connect"), "Connect a workspace", close)
                    .props(DialogProps {
                        title: "Connect a workspace".into(),
                        description: Some("A computer of yours, over SSH.".into()),
                        ..given
                    })
                    .actions([Button::new((id.clone(), "done"), "Done")
                        .on_click(move |_, window, cx| done(window, cx))
                        .into_any_element()]),
            )
        }
    };
    div()
        .flex()
        .items_start()
        .child(open)
        .children(dialog)
        .into_any_element()
}

fn dialog(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let on_close = props.handler("onClose");
    let mut dialog = Dialog::new(props.id(), props.text("title"), move |_, _| {
        if let Some(on) = &on_close {
            on.call(());
        }
    })
    .props(props.de::<DialogProps>())
    .actions(
        props
            .nodes("actions")
            .into_iter()
            .map(IntoElement::into_any_element),
    );
    if let Some(on) = props.handler("onBack") {
        dialog = dialog.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onSubmit") {
        dialog = dialog.on_submit(move |_, _| on.call(()));
    }
    dialog.children(props.children()).into_any_element()
}
