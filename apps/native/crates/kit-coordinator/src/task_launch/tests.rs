//! The presses on the end row, as a person makes them in a window.

use althar_kit::theme::ActiveTheme as _;
use std::time::Duration;

use althar_kit::{Appearance, Theme, observe::Node, text::Typed as _};
use gpui_kit::{
    AppContext as _, Context, IntoElement, Modifiers, Render, Role, TestAppContext, TestDispatcher,
    VisualTestContext, Window, div, px,
};

use super::*;

/// The card, `down` the window.
struct Harness {
    down: f32,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let props = serde_json::from_value(serde_json::json!({
            "title": "Backfill idempotency keys",
            "project": "Kestrel",
            "steps": [],
            "branches": ["main", "release/0.8.0"],
            "toward": "main",
        }))
        .expect("props that read");
        div().size_full().p(px(16.)).root_type(&theme).child(
            div().mt(px(self.down)).w(px(660.)).child(
                TaskLaunch::new("launch", props, |_, _, _| div().into_any_element())
                    .on_toward_change(|_, _, _| {}),
            ),
        )
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        althar_kit::observe::begin_frame(window);
        window.simulate_next_frame(cx);
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn settle(cx: &mut VisualTestContext) {
    frame(cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    frame(cx);
    frame(cx);
}

fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
    cx.update(|window, _| althar_kit::observe::nodes(window))
}

fn has(role: Role, name: &str, cx: &mut VisualTestContext) -> bool {
    nodes(cx)
        .iter()
        .any(|node| node.node.role() == role && node.node.label() == Some(name))
}

fn press(name: &str, cx: &mut VisualTestContext) {
    let at = nodes(cx)
        .into_iter()
        .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
        .unwrap_or_else(|| {
            let all: Vec<_> = nodes(cx)
                .iter()
                .map(|node| (node.node.role(), node.node.label().map(str::to_owned)))
                .collect();
            panic!("no button {name:?} in {all:?}")
        })
        .bounds
        .center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

/// The branch picker lies over the row whose press says how the work ends.
#[test]
fn a_press_on_the_branch_opens_its_list_alone() {
    let mut app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        gpui_kit::base::init(cx);
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    let (_, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|_| Harness { down: 0. });
        gpui_kit::base::Root::new(view, window, cx)
    });
    settle(cx);

    press("Works toward: main", cx);
    assert!(!has(Role::Menu, "When the work is done", cx));
    assert!(
        nodes(cx)
            .iter()
            .any(|node| node.node.role() == Role::EditableComboBox
                || node.node.role() == Role::ComboBox),
        "the branch list opens"
    );
}

/// The rest of the row still opens it.
#[test]
fn a_press_on_the_end_row_opens_how_the_work_ends() {
    let mut app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        gpui_kit::base::init(cx);
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    let (_, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|_| Harness { down: 0. });
        gpui_kit::base::Root::new(view, window, cx)
    });
    settle(cx);

    // The cover's box is its whole row: pressed near its start, clear of the branch.
    let at = nodes(cx)
        .into_iter()
        .find(|node| {
            node.node.role() == Role::Button
                && node
                    .node
                    .label()
                    .is_some_and(|label| label.starts_with("When the work is done"))
        })
        .expect("the row's button")
        .bounds;
    cx.simulate_click(
        gpui_kit::point(at.origin.x + px(120.), at.center().y),
        Modifiers::none(),
    );
    settle(cx);
    assert!(has(Role::Menu, "When the work is done", cx));
}

/// That it starts on its own is said once the card is seen, nine tenths of it, not from below the window's edge.
#[test]
fn that_it_starts_on_its_own_is_said_once_it_is_seen() {
    let mut app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        gpui_kit::base::init(cx);
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    let mut held = None;
    let (_, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|_| Harness { down: 2000. });
        held = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    cx.simulate_accessibility_activation();
    let view = held.expect("the card's view");
    let said = |cx: &mut VisualTestContext| {
        settle(cx);
        cx.update(|window, _| window.debug_a11y_tree_json())
            .unwrap_or_default()
            .contains(" seconds")
    };
    assert!(!said(cx), "it is under the window's edge");
    view.update(cx, |view, cx| {
        view.down = 0.;
        cx.notify();
    });
    assert!(said(cx), "it is seen");
}

/// `Card.tsx`' `useHome`: the way back to a workspace the window has no name for yet.
#[test]
fn the_way_back_to_an_unnamed_workspace_is_said_whole() {
    let shown = |unnamed: bool| {
        let props: TaskLaunchProps = serde_json::from_value(serde_json::json!({
            "title": "Backfill idempotency keys",
            "project": "Kestrel",
            "held": true,
            "runsOn": {
                "value": "w1",
                "problem": "runner-1 is offline",
                "places": [
                    { "value": "home", "label": "This workspace", "kind": "workspace" },
                    { "value": "w1", "label": "runner-1", "kind": "worker" },
                ],
            },
        }))
        .expect("props that read");
        let mut app = althar_kit::harness::app();
        let cx = althar_kit::harness::open(&mut app, move |_, _| {
            TaskLaunch::new("launch", props.clone(), |_, _, _| div().into_any_element())
                .use_home(unnamed.then(|| "Use this workspace".into()))
                .on_runs_on_change(|_, _, _| {})
                .into_any_element()
        });
        let nodes = althar_kit::harness::nodes(cx).into_iter();
        let named = nodes.filter_map(|one| one.node.label().map(str::to_owned));
        named
            .filter(|name| name.starts_with("Use "))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(true), ["Use this workspace"]);
    assert_eq!(shown(false), ["Use This workspace"]);
}

/// The wait running down draws its ring and its bar, and none of the rest again: in a part itself, as a conversation's
/// rows are.
#[test]
fn the_wait_running_down_draws_nothing_round_it() {
    let props: TaskLaunchProps = serde_json::from_value(serde_json::json!({
        "title": "Backfill idempotency keys",
        "project": "Kestrel",
        "wait": 10,
    }))
    .expect("props that read");
    let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
    let counts = drawn.clone();
    let mut app = althar_kit::harness::app();
    let cx = althar_kit::harness::open(&mut app, move |_, _| {
        let (counts, props) = (counts.clone(), props.clone());
        css::kept("row", (), move |_, _| {
            counts.set(counts.get() + 1);
            TaskLaunch::new("launch", props.clone(), |_, _, _| div().into_any_element())
        })
        .into_any_element()
    });
    let frame = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        // The bar along the foot, as wide as what is left.
        cx.update(|window, _| {
            let quads = window.painted_quads();
            let bar = quads.iter().filter(|quad| {
                let height = quad.bounds.size.height.as_f32();
                (1.9..4.1).contains(&height) && !quad.background.is_transparent()
            });
            bar.map(|quad| quad.bounds.size.width.as_f32())
                .fold(0., f32::max)
        })
    };
    // Past what arrives with the card, and the first second gone.
    for _ in 0..100 {
        frame(cx);
    }
    let (mut moved, mut again) = (0, 0);
    for _ in 0..60 {
        let (was, before) = (frame(cx), drawn.get());
        moved += usize::from(frame(cx) < was);
        again += drawn.get() - before;
    }
    assert!(moved > 40, "the bar runs down: {moved} of 60");
    assert!(again <= 2, "once a second: {again}");
}
