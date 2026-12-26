//! `primitives/Dialog`: `<Dialog title description? actions? onClose onBack? holding? width? tall? onSubmit?>`.

use althar_kit::primitives::{Button, Dialog, DialogProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Dialog/Dialog.tsx", "Dialog", dialog);
    registry.story("primitives-dialog--handing-on", handing_on);
    registry.story("primitives-dialog--stepping-back", stepping_back);
    registry.story("primitives-dialog--giving-focus-back", giving_focus_back);
    registry.story("primitives-dialog--closing", giving_focus_back);
}

/// `SteppingBack`: two pages of one dialog, its render's `useState` keeping which; on the second, Back and Escape
/// step back to the first, and a press outside leaves it open (`holding`).
fn stepping_back(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let page = window.use_keyed_state((id.clone(), "page"), cx, |_, _| 0usize);
    let at = *page.read(cx);
    let to = |next: usize| {
        let page = page.clone();
        move |window: &mut Window, cx: &mut App| {
            page.update(cx, |page, _| *page = next);
            window.refresh();
        }
    };
    let on_close = props.handler("onClose");
    let mut dialog = Dialog::new(id.clone(), props.text("title"), move |_, _| {
        if let Some(on) = &on_close {
            on.call(());
        }
    })
    .props(DialogProps {
        width: 480.,
        holding: at > 0,
        ..props.de::<DialogProps>()
    });
    if at > 0 {
        let back = to(at - 1);
        dialog = dialog.on_back(move |window, cx| back(window, cx));
    }
    let words = if at == 0 {
        "Make a token on GitHub"
    } else {
        "Paste the token"
    };
    dialog = dialog.child(div().child(words));
    if at == 0 {
        let next = to(1);
        dialog = dialog.child(
            // As wide as its words, as a button in a line is.
            div().flex().child(
                Button::new((id, "continue"), "Continue")
                    .on_click(move |_, window, cx| next(window, cx)),
            ),
        );
    }
    dialog.into_any_element()
}

/// `GivingFocusBack` and `Closing`: a button opens the dialog, which goes once closed, as its render's `useState` keeps.
fn giving_focus_back(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| false);
    let show = |to: bool| {
        let shown = shown.clone();
        move |window: &mut Window, cx: &mut App| {
            shown.update(cx, |shown, _| *shown = to);
            window.refresh();
        }
    };
    let (open, close) = (show(true), show(false));
    let on_close = props.handler("onClose");
    let dialog = shown.read(cx).then(|| {
        Dialog::new(
            (id.clone(), "dialog"),
            props.text("title"),
            move |window, cx| {
                if let Some(on) = &on_close {
                    on.call(());
                }
                close(window, cx);
            },
        )
        .props(props.de::<DialogProps>())
        .actions((props.nodes("actions").into_iter()).map(IntoElement::into_any_element))
    });
    div()
        .flex()
        .items_start()
        .child(
            Button::new((id, "open"), "Hand it over")
                .on_click(move |_, window, cx| open(window, cx)),
        )
        .children(dialog)
        .into_any_element()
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
