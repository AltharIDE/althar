//! `packages/ui/tests/chrome/TaskMenu/TaskMenuCourse.test.tsx`, and the plays' assertions.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::Role;

use super::*;
use crate::run_button::harness::{self, Calls};

fn act(calls: &Calls, name: &'static str) -> Option<Act> {
    let calls = calls.clone();
    Some(Rc::new(move |_, _| calls.push(name)))
}

fn rows(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
    harness::texts(cx)
}

#[test]
fn keeps_review_choices_in_the_team_dialog() {
    let calls = Calls::default();
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        ..TaskMenuProps::default()
    };
    let handlers = TaskMenuHandlers {
        on_change_team: act(&calls, "team"),
        ..TaskMenuHandlers::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone())
            .handlers(handlers.clone())
            .into_any_element()
    });
    assert!(!rows(cx).iter().any(|line| line.contains("Skip the review")));
    harness::press(cx, Role::MenuItem, "Change the team…");
    assert_eq!(calls.get(), vec!["team"]);
}

#[test]
fn groups_what_moves_it_on_then_its_settings_then_what_stops_or_ends_it() {
    let calls = Calls::default();
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        conflicts: Some(ConflictsProps {
            choice: TaskConflicts::Project,
            project: true,
        }),
        allow_everything: Some(AllowEverythingProps {
            on: false,
            project: false,
        }),
        ..TaskMenuProps::default()
    };
    let handlers = TaskMenuHandlers {
        on_start_now: act(&calls, "start"),
        on_rename: act(&calls, "rename"),
        on_stop: act(&calls, "stop"),
        on_abandon: act(&calls, "abandon"),
        ..TaskMenuHandlers::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone())
            .handlers(handlers.clone())
            .into_any_element()
    });
    let lines = rows(cx);
    let at = |text: &str| {
        lines
            .iter()
            .position(|line| text.starts_with(line.trim_end_matches('…')))
            .unwrap_or_else(|| panic!("no {text:?} among {lines:?}"))
    };
    let order = [
        "Start now",
        "Rename",
        "Project (on)",
        "On",
        "Off",
        "Allow everything on this task",
        "Stop the task",
        "Abandon",
    ];
    let places: Vec<usize> = order.iter().map(|text| at(text)).collect();
    assert!(places.windows(2).all(|pair| pair[0] < pair[1]), "{lines:?}");
}

#[test]
fn sets_no_rule_before_the_first_group_it_shows() {
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        conflicts: Some(ConflictsProps {
            choice: TaskConflicts::Project,
            project: true,
        }),
        ..TaskMenuProps::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone()).into_any_element()
    });
    // Nothing but its conflicts: no menu item before the choices, and no Abandon after.
    let lines = rows(cx);
    assert!(lines.iter().any(|line| line == "Project (on)"));
    assert!(!lines.iter().any(|line| line == "Abandon"));
}

#[test]
fn says_on_its_button_where_the_task_resolves_conflicts_otherwise_than_its_project() {
    let button_has_mark = |choice, project| {
        let mut app = harness::app();
        let props = TaskMenuProps {
            conflicts: Some(ConflictsProps { choice, project }),
            ..TaskMenuProps::default()
        };
        let cx = harness::open(&mut app, move |_, _| {
            TaskMenu::new("menu", props.clone()).into_any_element()
        });
        harness::nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button)
            .and_then(|node| node.node.description().map(str::to_owned))
    };
    assert_eq!(
        button_has_mark(TaskConflicts::On, false).as_deref(),
        Some("Resolve conflicts automatically: on")
    );
    assert_eq!(
        button_has_mark(TaskConflicts::Off, true).as_deref(),
        Some("Resolve conflicts automatically: off")
    );
    assert_eq!(button_has_mark(TaskConflicts::On, true), None);
}

#[test]
fn holds_allowing_everything_on_where_its_project_allows_everything() {
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        allow_everything: Some(AllowEverythingProps {
            on: false,
            project: true,
        }),
        ..TaskMenuProps::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone()).into_any_element()
    });
    assert!(
        rows(cx)
            .iter()
            .any(|line| line.starts_with("On for the project"))
    );
}

#[test]
fn says_what_the_highlighted_item_does_at_its_foot() {
    let calls = Calls::default();
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        merged: true,
        ..TaskMenuProps::default()
    };
    let handlers = TaskMenuHandlers {
        on_abandon: act(&calls, "abandon"),
        ..TaskMenuHandlers::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone())
            .handlers(handlers.clone())
            .into_any_element()
    });
    assert!(
        !rows(cx)
            .iter()
            .any(|line| line == "Its pull request stays merged.")
    );
    harness::keys("down", cx);
    assert!(
        rows(cx)
            .iter()
            .any(|line| line == "Its pull request stays merged.")
    );
}

#[test]
fn lists_the_workspace_and_its_workers_and_moves_it_where_another_is_picked() {
    let moved = Rc::new(RefCell::new(Vec::<String>::new()));
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        runs_on: Some(RunsOnProps {
            value: "workspace".into(),
            places: vec![
                TaskPlaceOption {
                    value: "workspace".into(),
                    label: "This Mac".into(),
                    ..TaskPlaceOption::default()
                },
                TaskPlaceOption {
                    value: "wrk_a".into(),
                    label: "runner-1".into(),
                    hint: Some("12 GB free".into()),
                    disabled: false,
                },
                TaskPlaceOption {
                    value: "wrk_b".into(),
                    label: "runner-2".into(),
                    hint: Some("Sandbox can’t start".into()),
                    disabled: true,
                },
            ],
        }),
        ..TaskMenuProps::default()
    };
    let log = moved.clone();
    let handlers = TaskMenuHandlers {
        on_runs_on_move: Some(Rc::new(move |place, _, _| {
            log.borrow_mut().push(place.to_string())
        })),
        ..TaskMenuHandlers::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone())
            .handlers(handlers.clone())
            .into_any_element()
    });
    assert!(rows(cx).iter().any(|line| line == "Sandbox can’t start"));
    let here = harness::node(cx, Role::MenuItemRadio, "This Mac");
    assert_eq!(here.node.toggled(), Some(gpui_kit::Toggled::True));
    harness::press(cx, Role::MenuItemRadio, "runner-1");
    assert_eq!(*moved.borrow(), vec!["wrk_a".to_owned()]);
}

#[test]
fn has_no_button_with_nothing_to_do() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", TaskMenuProps::default()).into_any_element()
    });
    assert!(!harness::has(cx, Role::Button, "More for this task"));
}

/// Rename puts the cursor in the title's field, and the menu going doesn't take it back: Escape there puts the title back.
#[test]
fn renaming_leaves_the_cursor_in_the_titles_field_once_the_menu_has_gone() {
    use crate::back_crumb::BackCrumb;
    let editing = Rc::new(Cell::new(false));
    let mut app = harness::app();
    let edits = editing.clone();
    let cx = harness::open(&mut app, move |_, _| {
        let (renames, ends) = (edits.clone(), edits.clone());
        let handlers = TaskMenuHandlers {
            on_rename: Some(Rc::new(move |window, _| {
                renames.set(true);
                window.refresh();
            })),
            ..TaskMenuHandlers::default()
        };
        let crumb = BackCrumb::new("crumb", "Kestrel", |_, _| {})
            .title("Add a retry")
            .editing(edits.get())
            .on_rename(|_, _, _| {})
            .on_editing_change(move |on, window, _| {
                ends.set(on);
                window.refresh();
            });
        gpui_kit::div()
            .child(crumb)
            .child(TaskMenu::new("menu", TaskMenuProps::default()).handlers(handlers))
            .into_any_element()
    });
    harness::press(cx, Role::Button, "More for this task");
    harness::press(cx, Role::MenuItem, "Rename");
    harness::settle(cx);
    assert!(editing.get());
    harness::keys("escape", cx);
    harness::settle(cx);
    assert!(!editing.get());
}

#[test]
fn says_what_opens_its_folder_as_it_is_given() {
    let mut app = harness::app();
    let props = TaskMenuProps {
        default_open: true,
        editor: Some("Files".into()),
        text: TaskMenuTextOverride {
            open: Some("Show in Files".into()),
            ..TaskMenuTextOverride::default()
        },
        ..TaskMenuProps::default()
    };
    let calls = Calls::default();
    let handlers = TaskMenuHandlers {
        on_open: act(&calls, "open"),
        ..TaskMenuHandlers::default()
    };
    let cx = harness::open(&mut app, move |_, _| {
        TaskMenu::new("menu", props.clone())
            .handlers(handlers.clone())
            .into_any_element()
    });
    harness::press(cx, Role::MenuItem, "Show in Files");
    assert_eq!(calls.get(), vec!["open"]);
}
