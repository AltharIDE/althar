//! The dialogs and the list as they are drawn, pressed and typed in.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui_kit::{
    Modifiers, MouseButton, Pixels, Point, Role, Styled as _, TestAppContext, VisualTestContext,
    point, px,
};
use serde_json::json;

use super::*;
use crate::harness::{Count, app, click, frame, keys, named, nodes, open, painted, press};

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        frame(cx);
    }
}

fn field(cx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    nodes(cx)
        .into_iter()
        .find(|node| {
            matches!(node.node.role(), Role::TextInput)
                && node
                    .node
                    .label()
                    .is_some_and(|label| label.starts_with(name))
        })
        .unwrap_or_else(|| panic!("no field named {name:?}"))
        .bounds
        .center()
}

fn fill(cx: &mut VisualTestContext, name: &str, value: &str) {
    let at = field(cx, name);
    click(at, cx);
    keys("ctrl-a backspace", cx);
    cx.simulate_input(value);
    settle(cx);
}

type Added = Rc<RefCell<Vec<Typed>>>;

fn adding<'a>(
    app: &'a mut TestAppContext,
    way: AddWay,
    busy: bool,
    repositories: &'static [&'static str],
    added: &Added,
) -> &'a mut VisualTestContext {
    let added = added.clone();
    let cx = open(app, move |_, _| {
        let added = added.clone();
        AddRunnable::new(
            "add",
            AddRunnableProps {
                way,
                repositories: repositories.iter().map(|one| (*one).into()).collect(),
                scripts: Some(vec![PickableScript {
                    id: "storybook".into(),
                    command: "bun --filter @althar/ui storybook".into(),
                    body: "storybook dev --port 6006".into(),
                    repository: None,
                }]),
                busy,
                error: None,
            },
        )
        .on_add(move |typed, _, _| added.borrow_mut().push(typed.clone()))
        .into_any_element()
    });
    settle(cx);
    cx
}

#[test]
fn names_it_by_its_command_and_runs_it_nowhere_in_a_project_with_no_repository_yet() {
    let added = Added::default();
    let mut app = app();
    let cx = adding(&mut app, AddWay::Type, false, &[], &added);
    fill(cx, "Command", "  bun run dev  ");
    fill(cx, "Name", "   ");
    press("Add", cx);
    let added = added.borrow();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].name, None);
    assert_eq!(added[0].command, "bun run dev");
    assert_eq!(added[0].repository, None);
}

#[test]
fn adds_nothing_before_a_command_is_typed_nor_while_the_last_add_is_going() {
    let added = Added::default();
    let mut app = app();
    let cx = adding(&mut app, AddWay::Type, false, &["althar"], &added);
    click(field(cx, "Command"), cx);
    keys("enter", cx);
    assert!(added.borrow().is_empty());

    let mut app = crate::harness::app();
    let cx = adding(&mut app, AddWay::Type, true, &["althar"], &added);
    fill(cx, "Command", "bun run dev");
    keys("enter", cx);
    assert!(added.borrow().is_empty());
}

#[test]
fn offers_to_find_the_one_script_there_is() {
    let mut app = app();
    let cx = adding(
        &mut app,
        AddWay::Scripts,
        false,
        &["althar"],
        &Added::default(),
    );
    assert!(named(cx, Role::TextInput, "Find the script").is_some());
}

type Saves = Rc<RefCell<Vec<(Option<String>, Option<String>, String)>>>;

fn editing<'a>(
    app: &'a mut TestAppContext,
    busy: bool,
    saves: &Saves,
) -> &'a mut VisualTestContext {
    let saves = saves.clone();
    let cx = open(app, move |_, _| {
        let saves = saves.clone();
        EditRunnable::new(
            "edit",
            EditRunnableProps {
                name: Some("Storybook".into()),
                command: "bun --filter @althar/ui storybook".into(),
                own: false,
                from: RunFrom::Person,
                repository: "althar".into(),
                repositories: vec!["althar".into()],
                busy,
                error: None,
            },
        )
        .on_save(move |changed, _, _| {
            saves.borrow_mut().push((
                changed.name.clone(),
                changed.command.clone(),
                changed.repository.clone(),
            ))
        })
        .into_any_element()
    });
    settle(cx);
    cx
}

#[test]
fn saves_nothing_more_while_the_last_save_is_going() {
    let saves = Saves::default();
    let mut app = app();
    let cx = editing(&mut app, true, &saves);
    click(field(cx, "Name"), cx);
    keys("enter", cx);
    assert!(saves.borrow().is_empty());
}

#[test]
fn takes_its_name_away_when_the_name_is_emptied() {
    let saves = Saves::default();
    let mut app = app();
    let cx = editing(&mut app, false, &saves);
    fill(cx, "Name", " ");
    press("Save", cx);
    assert_eq!(
        *saves.borrow(),
        [(
            None,
            Some("bun --filter @althar/ui storybook".to_string()),
            "althar".to_string()
        )]
    );
}

/// The web tests' list, and what was done to it.
#[derive(Clone, Default)]
struct Heard {
    ordered: Rc<RefCell<Vec<Vec<String>>>>,
    edited: Rc<RefCell<Vec<String>>>,
    closed: Count,
    error: Rc<RefCell<Option<SharedString>>>,
    /// The first is dropped, as another window or the coordinator drops one.
    first_gone: Rc<Cell<bool>>,
}

fn props(count: usize, error: Option<SharedString>) -> RunnableListProps {
    let all = [
        json!({ "id": "dev", "command": "bun run dev", "about": "althar · Worked out from the repository" }),
        json!({ "id": "storybook", "name": "Storybook", "command": "bun --filter @althar/ui storybook",
            "about": "althar · Added by you" }),
        json!({ "id": "desktop", "name": "Desktop app", "command": "bun --filter @althar/desktop dev",
            "about": "althar · Added by the coordinator" }),
    ];
    let mut props: RunnableListProps =
        serde_json::from_value(json!({ "runnables": all[..count] })).expect("the props");
    props.error = error;
    props
}

/// The whole list in its dialog (`dialog`), or the list alone with `count` rows.
fn listed<'a>(
    app: &'a mut TestAppContext,
    dialog: bool,
    count: usize,
    heard: &Heard,
) -> &'a mut VisualTestContext {
    let heard = heard.clone();
    let cx = open(app, move |_, _| {
        let (ordered, edited, closed) = (
            heard.ordered.clone(),
            heard.edited.clone(),
            heard.closed.clone(),
        );
        let mut props = props(count, heard.error.borrow().clone());
        if heard.first_gone.get() {
            props.runnables.remove(0);
        }
        let list = RunnableList::new("list", props)
            .on_order(move |ids, _, _| {
                ordered
                    .borrow_mut()
                    .push(ids.iter().map(ToString::to_string).collect())
            })
            .on_edit(move |id, _, _| edited.borrow_mut().push(id.to_string()));
        if dialog {
            Runnables::new("runnables", "althar", list)
                .on_close(move |_, _| closed.bump())
                .into_any_element()
        } else {
            gpui_kit::div().w(px(600.)).child(list).into_any_element()
        }
    });
    settle(cx);
    cx
}

/// Each row's grip, top to bottom: what names it, and its middle.
fn grips(cx: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
    let mut grips: Vec<(String, Point<Pixels>)> = nodes(cx)
        .into_iter()
        .filter_map(|node| {
            let name = node
                .node
                .label()?
                .strip_prefix("Drag to move ")?
                .to_string();
            Some((name, node.bounds.center()))
        })
        .collect();
    grips.sort_by(|a, b| a.1.y.partial_cmp(&b.1.y).expect("a height"));
    grips
}

fn names(cx: &mut VisualTestContext) -> Vec<String> {
    grips(cx).into_iter().map(|(name, _)| name).collect()
}

/// Where each row's grip stands, by name.
fn height(cx: &mut VisualTestContext, name: &str) -> f32 {
    grips(cx)
        .into_iter()
        .find(|(one, _)| one == name)
        .expect("a row")
        .1
        .y
        .into()
}

fn down(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    frame(cx);
}

fn moving(to: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    frame(cx);
}

fn up(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    settle(cx);
}

fn below(at: Point<Pixels>, by: f32) -> Point<Pixels> {
    point(at.x, at.y + px(by))
}

#[test]
fn lands_a_row_where_it_is_dropped_the_rest_making_way() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    let from = grips(cx)[0].1;
    let (storybook, desktop) = (height(cx, "Storybook"), height(cx, "Desktop app"));
    down(from, cx);
    // Dragged past both, and further: it stays within the list, last.
    moving(below(from, 900.), cx);
    settle(cx);
    // The others slide out of its way.
    crate::harness::after(std::time::Duration::from_secs(1), cx);
    assert!(height(cx, "Storybook") < storybook);
    assert!(height(cx, "Desktop app") < desktop);
    assert_eq!(names(cx), ["Storybook", "Desktop app", "bun run dev"]);
    up(below(from, 900.), cx);
    assert_eq!(*heard.ordered.borrow(), [["storybook", "desktop", "dev"]]);
    // It shows where it was put while the order is kept.
    assert_eq!(names(cx), ["Storybook", "Desktop app", "bun run dev"]);
}

/// Dropped by its place, a row held as another came or went would be a different one.
#[test]
fn a_list_that_changes_while_a_row_is_held_puts_it_back_and_moves_no_other() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    let (from, next) = (grips(cx)[0].1, grips(cx)[1].1);
    let to = point(from.x, next.y);
    down(from, cx);
    moving(to, cx);
    heard.first_gone.set(true);
    cx.update(|window, _| window.refresh());
    settle(cx);
    moving(to, cx);
    up(to, cx);
    assert!(heard.ordered.borrow().is_empty());
    assert_eq!(names(cx), ["Storybook", "Desktop app"]);
    // And the next drag goes as any does.
    down(from, cx);
    moving(to, cx);
    up(to, cx);
    assert_eq!(*heard.ordered.borrow(), [["desktop", "storybook"]]);
}

#[test]
fn has_the_next_row_make_way_once_it_is_dragged_half_across_it() {
    let mut app = app();
    let cx = listed(&mut app, true, 3, &Heard::default());
    let grips_ = grips(cx);
    let (from, next) = (grips_[0].1, grips_[1].1);
    let step: f32 = (next.y - from.y).into();
    down(from, cx);
    moving(below(from, step * 0.3), cx);
    settle(cx);
    assert_eq!(height(cx, "Storybook"), f32::from(next.y));
    moving(below(from, step * 0.7), cx);
    settle(cx);
    crate::harness::after(std::time::Duration::from_secs(1), cx);
    assert!(height(cx, "Storybook") < f32::from(next.y));
}

#[test]
fn picks_a_row_up_by_its_words_too_and_up_the_list_makes_it_the_default() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    let grips_ = grips(cx);
    // The words of the third row, a little right of its grip.
    let from = point(grips_[2].1.x + px(60.), grips_[2].1.y);
    let to = below(from, -900.);
    down(from, cx);
    moving(to, cx);
    up(to, cx);
    assert_eq!(*heard.ordered.borrow(), [["desktop", "dev", "storybook"]]);
}

#[test]
fn takes_a_press_for_no_move_and_a_press_on_its_buttons_for_theirs() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    let from = grips(cx)[1].1;
    down(from, cx);
    moving(below(from, 2.), cx);
    up(below(from, 2.), cx);
    press("Edit Storybook", cx);
    assert!(heard.ordered.borrow().is_empty());
    assert_eq!(*heard.edited.borrow(), ["storybook"]);
}

#[test]
fn opens_with_done_focused_not_a_grip() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    // Enter presses what has the focus.
    keys("enter", cx);
    assert_eq!(heard.closed.get(), 1);
}

#[test]
fn puts_it_back_on_escape_and_leaves_the_dialog_open() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    let from = grips(cx)[0].1;
    down(from, cx);
    moving(below(from, 65.), cx);
    keys("escape", cx);
    up(below(from, 65.), cx);
    assert!(heard.ordered.borrow().is_empty());
    assert_eq!(heard.closed.get(), 0);
    assert_eq!(names(cx), ["bun run dev", "Storybook", "Desktop app"]);
}

#[test]
fn shows_the_order_it_was_given_again_once_ordering_went_wrong() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, true, 3, &heard);
    let grips_ = grips(cx);
    let (from, next) = (grips_[0].1, grips_[1].1);
    down(from, cx);
    moving(next, cx);
    up(next, cx);
    assert_eq!(names(cx), ["Storybook", "bun run dev", "Desktop app"]);
    *heard.error.borrow_mut() = Some("Could not keep the order.".into());
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(names(cx), ["bun run dev", "Storybook", "Desktop app"]);
    assert!(painted(cx).contains("Could not keep the order."));
}

#[test]
fn keeps_the_drag_through_other_keys() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, false, 2, &heard);
    let grips_ = grips(cx);
    let (from, next) = (grips_[0].1, grips_[1].1);
    down(from, cx);
    keys("shift", cx);
    assert!(heard.ordered.borrow().is_empty());
    moving(next, cx);
    up(next, cx);
    assert_eq!(*heard.ordered.borrow(), [["storybook", "dev"]]);
}

#[test]
fn moves_a_row_down_with_the_arrow_on_its_grip_and_leaves_it_for_other_keys() {
    let heard = Heard::default();
    let mut app = app();
    let cx = listed(&mut app, false, 2, &heard);
    // The first stop, as Tab goes to it: the first row's grip.
    cx.update(|window, cx| window.focus_next(cx));
    frame(cx);
    keys("enter", cx);
    assert!(heard.ordered.borrow().is_empty());
    keys("down", cx);
    assert_eq!(*heard.ordered.borrow(), [["storybook", "dev"]]);
}
