//! `screens/AccountDoor`: the first screen of a first run, and Settings' panel of the same sign-in.

use althar_kit_screens::{AccountDoor, AccountDoorStep, CloudAccountPanel};
use gpui_kit::{AnyElement, App, IntoElement as _, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/screens/AccountDoor/AccountDoor.tsx",
        "AccountDoor",
        door,
    );
    registry.component(
        "src/screens/AccountDoor/CloudAccountPanel.tsx",
        "CloudAccountPanel",
        panel,
    );
}

macro_rules! wired {
    ($props:expr, $part:expr, $($on:ident $name:literal),+) => {{
        let mut part = $part;
        $(if let Some(handler) = $props.handler($name) {
            part = part.$on(move |_, _| handler.call(()));
        })+
        part
    }};
}

fn step(props: &Props) -> AccountDoorStep {
    props.get("step").unwrap_or(AccountDoorStep::Door)
}

fn door(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let door = props.placed(AccountDoor::new(props.id(), step(props)));
    wired!(props, door, on_local "onLocal", on_sign_in "onSignIn", on_open_page "onOpenPage",
        on_cancel "onCancel", on_continue "onContinue")
    .into_any_element()
}

fn panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let panel = CloudAccountPanel::new(props.id(), step(props));
    wired!(props, panel, on_sign_in "onSignIn", on_open_page "onOpenPage", on_cancel "onCancel",
        on_sign_out "onSignOut")
    .into_any_element()
}
