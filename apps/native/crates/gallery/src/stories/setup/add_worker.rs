//! `setup/Computers/AddWorker`' stories: their own `Held`, the dialog as Settings › Computers holds it: the way and the
//! address are its own, kept as its `useState` does, and its other props are the story's.

use althar_kit_setup::computers::{
    AddWorkerDialog, WorkerCodeView, WorkerSetupView, WorkerUnavailable, WorkerWay,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};

use crate::tree::{Props, Registry};

const STORIES: &str = "src/setup/Computers/AddWorker.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Held", held);
}

/// `Held(props)`: `<AddWorkerDialog workspace="This Mac" setup={null} code={null} onAdd={fn()} onTrust={fn()}
/// onAgain={fn()} onStop={fn()} onClose={fn()} {...props} way onWay address onAddress />`.
fn held(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let way = window.use_keyed_state((id.clone(), "way"), cx, |_, _| {
        props.get::<WorkerWay>("way").unwrap_or_default()
    });
    let address = window.use_keyed_state((id.clone(), "address"), cx, |_, _| {
        props.str("address").map(str::to_string).unwrap_or_default()
    });
    let call = |name: &str| props.handler(name);
    let each =
        |name: &str| call(name).map(|handler| move |_: &mut Window, _: &mut App| handler.call(()));

    let (on_way, on_address) = (way.clone(), address.clone());
    let mut dialog = AddWorkerDialog::new(
        id,
        props
            .str("workspace")
            .map(str::to_string)
            .unwrap_or_else(|| "This Mac".into()),
        {
            let close = each("onClose");
            move |window, cx| {
                if let Some(close) = &close {
                    close(window, cx);
                }
            }
        },
    )
    .way(*way.read(cx))
    .on_way(move |to, window, cx| {
        on_way.update(cx, |way, _| *way = to);
        window.refresh();
    })
    .address(address.read(cx).clone())
    .on_address(move |value, window, cx| {
        eprintln!("ADDR {value}");
        on_address.update(cx, |address, _| *address = value.to_string());
        window.refresh();
    })
    .ssh(props.get::<bool>("ssh").unwrap_or(true))
    .address_error(props.str("addressError").map(SharedString::from))
    .setup(props.get::<WorkerSetupView>("setup"))
    .code(props.get::<WorkerCodeView>("code"))
    .unavailable(props.get::<WorkerUnavailable>("unavailable"))
    .checking(props.bool("checking"));
    if let Some(on) = each("onAdd") {
        dialog = dialog.on_add(on);
    }
    if let Some(on) = each("onTrust") {
        dialog = dialog.on_trust(on);
    }
    if let Some(on) = each("onAgain") {
        dialog = dialog.on_again(on);
    }
    if let Some(on) = each("onStop") {
        dialog = dialog.on_stop(on);
    }
    if let Some(on) = each("onCheckWorker") {
        dialog = dialog.on_check_worker(on);
    }
    if let Some(on) = each("onReach") {
        dialog = dialog.on_reach(on);
    }
    if let Some(on) = each("onAllow") {
        dialog = dialog.on_allow(on);
    }
    if let Some(on) = each("onCheck") {
        dialog = dialog.on_check(on);
    }
    if let Some(relay) = props.node("relay") {
        dialog = dialog.relay(relay);
    }
    // The web's dialog is in a portal and draws nothing where the story is: its root is empty.
    div().size(px(0.)).child(dialog).into_any_element()
}
