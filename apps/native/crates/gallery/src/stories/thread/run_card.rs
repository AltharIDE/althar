//! `thread/RunCard`: `<RunCard where ownThread? name? command url? ended? onOpen? onStop? onRunAgain? onHelp? output?
//! outputOpen? defaultOutputOpen? onOutputOpenChange? />`, and `<RunConsole command output running exit? fill? />`,
//! which `chrome/StatusLine`'s `DrawerOnARun` holds in its drawer.

use althar_kit_thread::run_card::{RunCard, RunCardProps, RunConsole};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/RunCard/RunCard.tsx", "RunCard", run_card);
    registry.component("src/thread/RunCard/RunCard.tsx", "RunConsole", run_console);
}

fn run_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = RunCard::new(props.id(), props.de::<RunCardProps>());
    if let Some(on) = props.handler("onOpen") {
        card = card.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onStop") {
        card = card.on_stop(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRunAgain") {
        card = card.on_run_again(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onHelp") {
        card = card.on_help(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOutputOpenChange") {
        card = card.on_output_open_change(move |open, _, _| on.call(open));
    }
    card.into_any_element()
}

fn run_console(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut console = RunConsole::new(
        props.id(),
        props.get::<String>("command").unwrap_or_default(),
        props.get("output").expect("an output"),
        props.get("running").unwrap_or_default(),
    )
    .fill(props.get("fill").unwrap_or_default());
    if let Some(code) = props.get("exit") {
        console = console.exit(code);
    }
    console.into_any_element()
}
