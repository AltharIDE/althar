//! What a drag and a typed script come to, with nothing drawn, and what a dragged row does.

use super::*;

fn ids(names: &[&str]) -> Vec<SharedString> {
    names
        .iter()
        .map(|name| SharedString::from(name.to_string()))
        .collect()
}

/// The rows 50 px high, one under the other, as a browser lays them out.
fn dragged(from: usize, count: usize, y: f32) -> Dragged {
    Dragged {
        ids: Vec::new(),
        pointer: 1,
        from,
        y,
        rows: (0..count).map(|at| (at as f32 * 50., 50.)).collect(),
        dy: 0.,
        to: from,
        lifted: false,
    }
}

#[test]
fn lands_a_row_where_it_is_dropped_the_rest_making_way_and_the_first_the_default() {
    let drag = dragged(0, 3, 25.);
    // Dragged past both, and further: it stays within the list, last.
    let (dy, to) = follow(&drag, 400.);
    assert_eq!((dy, to), (100., 2));
    let moves: Vec<isize> = (0..3)
        .map(|at| {
            let place = place_of(at, 0, to);
            if at == 0 {
                dy as isize
            } else {
                (place as isize - at as isize) * 50
            }
        })
        .collect();
    assert_eq!(moves, [100, -50, -50]);
    assert_eq!(place_of(1, 0, to), 0);
    assert_eq!(
        moved(&ids(&["dev", "storybook", "desktop"]), 0, to),
        ids(&["storybook", "desktop", "dev"])
    );
}

#[test]
fn has_the_next_row_make_way_once_it_is_dragged_half_across_it() {
    let drag = dragged(0, 3, 25.);
    assert_eq!(follow(&drag, 45.).1, 0);
    assert_eq!(follow(&drag, 55.).1, 1);
    assert_eq!(place_of(1, 0, 1), 0);
}

#[test]
fn picks_a_row_up_by_its_words_too_and_up_the_list_makes_it_the_default() {
    let drag = dragged(2, 3, 125.);
    let (_, to) = follow(&drag, 20.);
    assert_eq!(to, 0);
    assert_eq!(
        moved(&ids(&["dev", "storybook", "desktop"]), 2, to),
        ids(&["desktop", "dev", "storybook"])
    );
}

#[test]
fn takes_a_press_for_no_move() {
    let drag = dragged(1, 3, 75.);
    let (dy, to) = follow(&drag, 77.);
    assert_eq!(to, 1);
    assert!(dy.abs() <= 3.);
}

#[test]
fn moves_a_row_down_with_the_arrow_on_its_grip() {
    assert_eq!(
        moved(&ids(&["dev", "storybook"]), 0, 1),
        ids(&["storybook", "dev"])
    );
}

#[test]
fn names_it_by_its_command_when_no_name_is_typed() {
    assert_eq!(named("   "), None);
    assert_eq!(named("  Storybook "), Some("Storybook".to_string()));
}

#[test]
fn adds_nothing_before_a_command_is_typed() {
    assert!(!add_ready(AddWay::Type, "   ", 0));
    assert!(add_ready(AddWay::Type, " bun run dev ", 0));
    assert!(!add_ready(AddWay::Scripts, "", 0));
    assert!(add_ready(AddWay::Scripts, "", 2));
    assert!(add_ready(AddWay::Ask, "", 0));
}

#[test]
fn keeps_its_own_way_its_own_unless_its_command_changes() {
    assert_eq!(kept_command(true, " bun run dev ", "bun run dev"), None);
    assert_eq!(
        kept_command(true, "bun run site", "bun run dev"),
        Some("bun run site".to_string())
    );
    assert_eq!(
        kept_command(false, "bun run dev", "bun run dev"),
        Some("bun run dev".to_string())
    );
}

#[test]
fn sorts_by_who_added_each() {
    assert_eq!(kind_of(None), None);
    assert_eq!(kind_of(Some(RunFrom::Coordinator)), Some(RunKind::Agents));
    assert_eq!(kind_of(Some(RunFrom::Agent)), Some(RunKind::Agents));
    assert_eq!(kind_of(Some(RunFrom::Person)), Some(RunKind::Person));
}

#[test]
fn finds_a_script_by_its_command_body_or_repository() {
    let one = PickableScript {
        id: "a".into(),
        command: "bun run storybook".into(),
        body: "storybook dev --port 6006".into(),
        repository: Some("althar-site".into()),
    };
    assert!(script_matches(&one, "6006"));
    assert!(script_matches(&one, " SITE "));
    assert!(!script_matches(&one, "nothing"));
}

#[test]
fn a_row_dragged_by_its_words_past_the_next_is_put_after_it_and_escape_puts_it_back() {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement as _, Modifiers, MouseButton, Role, point, px};

    use crate::harness::{app, frame, keys, nodes, open};

    let props: RunnableListProps = serde_json::from_value(serde_json::json!({
        "runnables": [
            { "id": "dev", "command": "bun run dev", "about": "" },
            { "id": "storybook", "command": "bun run storybook", "about": "" },
        ],
    }))
    .expect("the props");
    let ordered = Rc::new(RefCell::new(Vec::<Vec<SharedString>>::new()));
    let mut app = app();
    let cx = open(&mut app, {
        let ordered = ordered.clone();
        move |_, _| {
            let ordered = ordered.clone();
            RunnableList::new("list", props.clone())
                .on_order(move |ids, _, _| ordered.borrow_mut().push(ids.to_vec()))
                .into_any_element()
        }
    });
    let row = |cx: &mut gpui_kit::VisualTestContext| {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::ListItem)
            .expect("a row")
            .bounds
    };
    let first = row(cx);
    let from = point(first.left() + px(60.), first.center().y);
    let to = point(from.x, from.y + first.size.height);
    let plain = Modifiers::default();
    let drag = |cx: &mut gpui_kit::VisualTestContext| {
        cx.simulate_mouse_down(from, MouseButton::Left, plain);
        frame(cx);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), plain);
        frame(cx);
    };

    drag(cx);
    keys("escape", cx);
    cx.simulate_mouse_up(to, MouseButton::Left, plain);
    frame(cx);
    assert!(ordered.borrow().is_empty());

    drag(cx);
    cx.simulate_mouse_up(to, MouseButton::Left, plain);
    frame(cx);
    assert_eq!(*ordered.borrow(), [ids(&["storybook", "dev"])]);
}
