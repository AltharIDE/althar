//! `screens/Automations`: `<Automations automations onOpen onNew? starters? allPaused? onPauseAll? where? onOpenAtLogin?
//! error? />`, and `<AutomationPage …>` with its card and its limits.

use std::rc::Rc;

use althar_kit::primitives::SelectOption;
use althar_kit_screens::automations::{
    AutomationLimit, AutomationPage, AutomationPageProps, AutomationTone, Automations,
    AutomationsProps, LimitKind, StatusTone,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, ElementId, Entity, IntoElement, SharedString, Window, div};

use crate::{
    stories::coordinator::automation_card,
    tree::{Props, Registry},
};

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

fn automations(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let held = props.held_as::<bool>("allPaused", "onPauseAll", window, cx);
    let paused = held.as_ref().and_then(|held| *held.read(cx));
    let mut given: AutomationsProps = props.de();
    if let Some(paused) = paused {
        given.all_paused = paused;
        // `ALL_PAUSED`: each paused, but the one that paused itself.
        for one in given.automations.iter_mut().filter(|_| paused) {
            if one.tone != AutomationTone::Yours && one.standing != "Off until you turn it on" {
                one.tone = AutomationTone::Paused;
                one.paused = true;
                one.standing = "Paused".into();
            }
        }
    }
    let mut tab = Automations::new(
        props.id(),
        AutomationsProps {
            location: props
                .bool("where")
                .then(|| words().kit.screens.automations.r#where.into()),
            ..given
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
        tab = tab.on_pause_all(move |paused, _, cx| {
            on.call(paused);
            keep(&held, paused, cx);
        });
    }
    if let Some(on) = props.handler("onOpenAtLogin") {
        tab = tab.on_open_at_login(move |_, _| on.call(()));
    }
    tab.into_any_element()
}

/// Sets what a story keeps in its state, where it does.
fn keep<T: 'static>(held: &Option<Entity<Option<T>>>, to: T, cx: &mut App) {
    if let Some(held) = held {
        held.update(cx, |held, cx| {
            *held = Some(to);
            cx.notify();
        });
    }
}

/// One of its limits, from a story's props.
fn limit(props: &Props, window: &mut Window, cx: &mut App) -> AutomationLimit {
    let on = props.handler("onChange");
    let kind = match props.str("kind") {
        Some("switch") => {
            let held = props.held_as::<bool>("on", "onChange", window, cx);
            LimitKind::Switch {
                on: (held.as_ref().and_then(|held| *held.read(cx)))
                    .unwrap_or_else(|| props.bool("on")),
                on_change: Rc::new(move |to, _, cx| {
                    if let Some(on) = &on {
                        on.call(to);
                    }
                    keep(&held, to, cx);
                }),
            }
        }
        Some("select") => {
            let held = props.held("value", "onChange", window, cx);
            LimitKind::Select {
                value: (held.as_ref().and_then(|held| held.read(cx).clone()))
                    .unwrap_or_else(|| props.text("value")),
                options: props
                    .get::<Vec<SelectOption>>("options")
                    .unwrap_or_default(),
                on_change: Rc::new(move |to: SharedString, _, cx| {
                    if let Some(on) = &on {
                        on.call(to.to_string());
                    }
                    keep(&held, to, cx);
                }),
            }
        }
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

fn automation_page(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let card = props
        .node("card")
        .unwrap_or_else(|| div().into_any_element());
    let limits = (props.list("limits").iter())
        .map(|one| limit(one, window, cx))
        .collect();
    let mut given: AutomationPageProps = props.de();
    // Its story's own state: whether it is on, and its name.
    let held_on = props.held_as::<bool>("on", "onSwitch", window, cx);
    if let Some(on) = held_on.as_ref().and_then(|held| *held.read(cx))
        && on != given.on
    {
        given.on = on;
        given.paused = !on;
        given.status = "Paused".into();
        given.status_tone = StatusTone::Off;
        given.tone = AutomationTone::Paused;
    }
    let held_name = props.held("name", "onNameChange", window, cx);
    if let Some(name) = held_name.as_ref().and_then(|held| held.read(cx).clone()) {
        given.name = name;
    }
    given.does_note = (props.at("text"))
        .and_then(|text| text.str("doesNote").map(|note| note.to_owned().into()))
        .or(given.does_note);
    // By its own id where the story gives it one, which its play finds it by.
    let id =
        (props.str("id")).map_or_else(|| props.id(), |id| ElementId::Name(id.to_owned().into()));
    let mut page = AutomationPage::new(id, AutomationPageProps { limits, ..given }, card);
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
    said!("onOpenRun" on_open_run);
    if let Some(on) = props.handler("onNameChange") {
        let held = held_name.clone();
        page = page.on_name_change(move |name, _, cx| {
            on.call(name.to_string());
            keep(&held, name, cx);
        });
    }
    if let Some(on) = props.handler("onRename") {
        page = page.on_rename(move |name, _, cx| {
            on.call(name.to_string());
            keep(&held_name, name, cx);
        });
    }
    if let Some(on) = props.handler("onSwitch") {
        page = page.on_switch(move |to, _, cx| {
            on.call(to);
            keep(&held_on, to, cx);
        });
    }
    // A new one's page says what its prompt lacks as it is made (`NewPage`).
    if props.function("check").is_some() {
        let form = automation_card::form(window, cx);
        let checked = form.clone();
        page = page.check(move |cx| {
            checked.update(cx, |form, cx| {
                form.missing = (form.prompt.as_ref()).is_none_or(|prompt| prompt.trim().is_empty());
                cx.notify();
                !form.missing
            })
        });
    }
    page.into_any_element()
}
