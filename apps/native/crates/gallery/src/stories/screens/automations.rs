//! `screens/Automations`: `<Automations automations onOpen onNew? starters? allPaused? onPauseAll? where? onOpenAtLogin?
//! error? />`, and `<AutomationPage …>` with its card and its limits.

use std::rc::Rc;

use althar_kit::primitives::SelectOption;
use althar_kit_screens::automations::{
    AutomationLimit, AutomationPage, AutomationPageProps, Automations, AutomationsProps, LimitKind,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/screens/Automations/Automations.tsx",
        "Automations",
        automations,
    );
    registry.component(
        "src/screens/Automations/AutomationPage.tsx",
        "AutomationPage",
        automation_page,
    );
}

fn automations(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut tab = Automations::new(
        props.id(),
        AutomationsProps {
            location: props
                .bool("where")
                .then(|| words().kit.screens.automations.r#where.into()),
            ..props.de()
        },
    );
    if let Some(on) = props.handler("onOpen") {
        tab = tab.on_open(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onNew") {
        tab = tab.on_new(move |starter, _, _| match starter {
            Some(starter) => on.call(starter.to_string()),
            None => on.call(()),
        });
    }
    if let Some(on) = props.handler("onPauseAll") {
        tab = tab.on_pause_all(move |paused, _, _| on.call(paused));
    }
    if let Some(on) = props.handler("onOpenAtLogin") {
        tab = tab.on_open_at_login(move |_, _| on.call(()));
    }
    tab.into_any_element()
}

/// One of its limits, from a story's props.
fn limit(props: &Props) -> AutomationLimit {
    let on = props.handler("onChange");
    let kind = match props.str("kind") {
        Some("switch") => LimitKind::Switch {
            on: props.bool("on"),
            on_change: Rc::new(move |to, _, _| {
                if let Some(on) = &on {
                    on.call(to);
                }
            }),
        },
        Some("select") => LimitKind::Select {
            value: props.text("value"),
            options: props
                .get::<Vec<SelectOption>>("options")
                .unwrap_or_default(),
            on_change: Rc::new(move |to: SharedString, _, _| {
                if let Some(on) = &on {
                    on.call(to.to_string());
                }
            }),
        },
        _ => LimitKind::Words(props.text("words")),
    };
    AutomationLimit {
        id: props.text("id"),
        title: props.text("title"),
        note: props
            .str("note")
            .map(|note| SharedString::from(note.to_owned())),
        kind,
    }
}

fn automation_page(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let card = props
        .node("card")
        .unwrap_or_else(|| div().into_any_element());
    let limits = props.list("limits").iter().map(limit).collect();
    let mut page = AutomationPage::new(
        props.id(),
        AutomationPageProps {
            limits,
            ..props.de()
        },
        card,
    );
    macro_rules! then {
        ($($name:literal $on:ident),+ $(,)?) => {
            $(if let Some(on) = props.handler($name) {
                page = page.$on(move |_, _| on.call(()));
            })+
        };
    }
    then!(
        "onRunNow" on_run_now,
        "onOpenCurrentRun" on_open_current_run,
        "onSave" on_save,
        "onTurnOn" on_turn_on,
        "onDelete" on_delete,
        "onBack" on_back,
    );
    // Tried once, a proposed one runs now.
    if props.bool("proposed") {
        then!("onTryOnce" on_run_now);
    }
    macro_rules! said {
        ($($name:literal $on:ident),+ $(,)?) => {
            $(if let Some(on) = props.handler($name) {
                page = page.$on(move |said, _, _| on.call(said.to_string()));
            })+
        };
    }
    said!("onNameChange" on_name_change, "onRename" on_rename, "onOpenRun" on_open_run);
    if let Some(on) = props.handler("onSwitch") {
        page = page.on_switch(move |to, _, _| on.call(to));
    }
    page.into_any_element()
}
