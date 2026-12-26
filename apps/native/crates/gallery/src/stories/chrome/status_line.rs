//! `chrome/StatusLine`: `<StatusLine items chosen? onPress onDismiss onNewTerminal newTerminalKbd? />`, and the
//! drawer it raises with a run's mark and words in its head.
//! `DrawerOnARun`'s drawer holds `RunConsole`, of the thread's area (`stories/thread/run_card.rs`), so it is drawn
//! where the gallery is built with both areas.

use althar_kit_chrome::status_line::{RunMark, RunWords, StatusDrawer, StatusItem, StatusLine};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window};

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
    // Each of its parts stands in the head's row, as a fragment's do on the web.
    let title = (gpui_kit::div().flex().items_center().gap(gpui_kit::px(8.)))
        .children(props.nodes("title"));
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
