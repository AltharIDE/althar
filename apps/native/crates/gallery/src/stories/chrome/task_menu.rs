//! `chrome/TaskMenu`: `<TaskMenu … />`, an item for each handler its props give.

use std::rc::Rc;

use althar_kit_chrome::task_menu::{TaskMenu, TaskMenuHandlers, TaskMenuProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/chrome/TaskMenu/TaskMenu.tsx", "TaskMenu", task_menu);
    // `display: inline-flex` on the web.
    registry.inline("src/chrome/TaskMenu/TaskMenu.tsx", "TaskMenu");
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

fn act(props: &Props, name: &str) -> Option<Act> {
    props
        .handler(name)
        .map(|on| Rc::new(move |_: &mut Window, _: &mut App| on.call(())) as Act)
}

fn task_menu(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let on = TaskMenuHandlers {
        on_rename: act(props, "onRename"),
        on_open: act(props, "onOpen"),
        on_start_now: act(props, "onStartNow"),
        on_hold: act(props, "onHold"),
        on_change_team: act(props, "onChangeTeam"),
        on_make_change: act(props, "onMakeChange"),
        on_mark_ready: act(props, "onMarkReady"),
        on_attach: act(props, "onAttach"),
        on_save_preset: act(props, "onSavePreset"),
        on_stop: act(props, "onStop"),
        on_resume: act(props, "onResume"),
        on_abandon: act(props, "onAbandon"),
        on_reopen: act(props, "onReopen"),
        on_rules: act(props, "onRules"),
        on_shelf_move: props.at("shelf").and_then(|shelf| act(&shelf, "onMove")),
        on_conflicts_change: props.at("conflicts").and_then(|conflicts| {
            conflicts.handler("onChange").map(|on| {
                Rc::new(move |choice, _: &mut Window, _: &mut App| {
                    on.call([match choice {
                        althar_kit_chrome::task_menu::TaskConflicts::Project => "project",
                        althar_kit_chrome::task_menu::TaskConflicts::On => "on",
                        althar_kit_chrome::task_menu::TaskConflicts::Off => "off",
                    }])
                }) as Rc<dyn Fn(_, &mut Window, &mut App)>
            })
        }),
        on_allow_everything_change: props.at("allowEverything").and_then(|allow| {
            allow.handler("onChange").map(|on| {
                Rc::new(move |checked: bool, _: &mut Window, _: &mut App| on.call([checked]))
                    as Rc<dyn Fn(bool, &mut Window, &mut App)>
            })
        }),
        on_runs_on_move: props.at("runsOn").and_then(|runs| {
            runs.handler("onMove").map(|on| {
                Rc::new(
                    move |place: gpui_kit::SharedString, _: &mut Window, _: &mut App| {
                        on.call([place.to_string()])
                    },
                ) as Rc<dyn Fn(gpui_kit::SharedString, &mut Window, &mut App)>
            })
        }),
        on_open_change: props.handler("onOpenChange").map(|on| {
            Rc::new(move |open: bool, _: &mut Window, _: &mut App| on.call([open]))
                as Rc<dyn Fn(bool, &mut Window, &mut App)>
        }),
    };
    TaskMenu::new(props.id(), props.de::<TaskMenuProps>())
        .handlers(on)
        .into_any_element()
}
