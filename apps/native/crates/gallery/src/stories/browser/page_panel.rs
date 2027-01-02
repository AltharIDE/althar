//! `browser/PagePanel`: `<PagePanel address full loading? canBack canForward onBack onForward onReload onStop?
//! onNavigate addressRef? keep onChangeKeep? onClear viewport viewports onViewport onComment? pointing? commentKey?
//! onOutside? docked? onDock? onClose line?>{page}</PagePanel>`, and `<PageLine icon action? onDismiss?>{words}</PageLine>`.

use althar_kit::foundations::IconName;
use althar_kit_browser::{PageLine, PagePanel, PagePanelProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

const PANEL: &str = "src/browser/PagePanel/PagePanel.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PANEL, "PagePanel", page_panel);
    registry.component(PANEL, "PageLine", page_line);
}

fn page_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut panel = PagePanel::new(props.id(), props.de::<PagePanelProps>());
    if let Some(on) = props.handler("onBack") {
        panel = panel.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onForward") {
        panel = panel.on_forward(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onReload") {
        panel = panel.on_reload(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onStop") {
        panel = panel.on_stop(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onNavigate") {
        panel = panel.on_navigate(move |typed, _, _| on.call(typed.to_string()));
    }
    if let Some(on) = props.handler("onChangeKeep") {
        panel = panel.on_change_keep(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClear") {
        panel = panel.on_clear(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onViewport") {
        panel = panel.on_viewport(move |value, _, _| on.call(value.to_string()));
    }
    if let Some(on) = props.handler("onComment") {
        panel = panel.on_comment(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOutside") {
        panel = panel.on_outside(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDock") {
        panel = panel.on_dock(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        panel = panel.on_close(move |_, _| on.call(()));
    }
    if let Some(line) = props.node("line") {
        panel = panel.line(line);
    }
    props
        .placed(panel.children(props.children()))
        .into_any_element()
}

fn page_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let icon = props.get::<IconName>("icon").unwrap_or(IconName::Stop);
    let mut line = PageLine::new(props.id(), icon, props.text("children"));
    // One action as an object, or a few as an array.
    let actions = match props.at("action") {
        Some(one) => vec![one],
        None => props.list("action"),
    };
    for action in actions {
        let label = action.text("label");
        let on = action.handler("onAction");
        line = line.action(label, move |_, _| {
            if let Some(on) = &on {
                on.call(());
            }
        });
    }
    if let Some(on) = props.handler("onDismiss") {
        line = line.on_dismiss(move |_, _| on.call(()));
    }
    line.into_any_element()
}
