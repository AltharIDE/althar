//! `chrome/StatusLine`: `<StatusLine items chosen? onPress onDismiss onNewTerminal newTerminalKbd? />`, and the
//! drawer it raises with a run's mark and words in its head.
//!
//! Not drawn: `DrawerOnARun` (its drawer holds `RunConsole`, of the thread's area, which chrome can't import) and
//! `DrawerOnATerminal` (an `EchoTerminal` over a terminal session, which the native kit has no emulator for).

use althar_kit_chrome::status_line::{RunMark, RunWords, StatusDrawer, StatusItem, StatusLine};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/StatusLine/StatusLine.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "StatusLine", status_line);
    registry.component(MODULE, "StatusDrawer", status_drawer);
    registry.component(MODULE, "RunMark", |props, _, _| {
        RunMark::new(props.id(), props.get("phase").expect("a phase")).into_any_element()
    });
    registry.component(MODULE, "RunWords", |props, _, _| {
        RunWords::new(props.get("item").expect("an item")).into_any_element()
    });
    registry.inline(MODULE, "RunWords");
}

fn status_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let items: Vec<StatusItem> = props.get("items").unwrap_or_default();
    let (press, dismiss, new_terminal) = (
        props.handler("onPress"),
        props.handler("onDismiss"),
        props.handler("onNewTerminal"),
    );
    let mut line = StatusLine::new(props.id(), items)
        .chosen(props.get("chosen"))
        .on_press(move |id, _, _| {
            if let Some(press) = &press {
                press.call(id);
            }
        })
        .on_dismiss(move |id, _, _| {
            if let Some(dismiss) = &dismiss {
                dismiss.call(id);
            }
        })
        .on_new_terminal(move |_, _| {
            if let Some(new_terminal) = &new_terminal {
                new_terminal.call(());
            }
        });
    if let Some(kbd) = props.get::<String>("newTerminalKbd") {
        line = line.new_terminal_kbd(kbd);
    }
    line.into_any_element()
}

fn status_drawer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let title = props
        .node("title")
        .unwrap_or_else(|| gpui_kit::div().into_any_element());
    let mut drawer = StatusDrawer::new(
        props.id(),
        props.get::<String>("label").unwrap_or_default(),
        title,
        props.get("height").unwrap_or(160.),
        props.get("max").unwrap_or(160.),
    );
    if let Some(actions) = props.node("actions") {
        drawer = drawer.actions(actions);
    }
    for child in props.children() {
        drawer = drawer.child(child);
    }
    drawer.into_any_element()
}
