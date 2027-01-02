use std::{
    cell::{Cell, RefCell},
    time::Duration,
};

use althar_kit::foundations::ProjectInk;
use gpui_kit::{ParentElement as _, Role, TestAppContext, VisualTestContext};

use super::*;
use crate::harness;

fn tab(id: &str, name: &str, running: bool, yours: u32) -> ProjectTab {
    ProjectTab {
        id: id.to_owned().into(),
        name: name.to_owned().into(),
        seed: id.to_owned().into(),
        ink: ProjectInk::Teal,
        running,
        yours,
        fixed: false,
    }
}

fn open() -> Vec<ProjectTab> {
    vec![
        tab("kestrel", "Kestrel", true, 0),
        tab("halyard", "Halyard", true, 0),
    ]
}

fn props(current: Option<&str>) -> ProjectTabsProps {
    ProjectTabsProps {
        tabs: open(),
        current: current.map(|id| id.to_owned().into()),
        lights: Lights::Drawn,
        ..ProjectTabsProps::default()
    }
}

fn four() -> Vec<ProjectTab> {
    vec![
        tab("kestrel", "Kestrel", false, 0),
        tab("halyard", "Halyard", false, 0),
        tab("tessera", "Tessera", false, 0),
        tab("ferrous", "Ferrous", false, 0),
    ]
}

type Moves = Rc<RefCell<Vec<(String, Option<String>)>>>;

/// The bar over `tabs`, a tab's place changing as `on_reorder` says, as a consumer keeps it; what it was told.
fn bar(tabs: Vec<ProjectTab>, app: &mut TestAppContext) -> (Moves, &mut VisualTestContext) {
    let moves: Moves = Rc::new(RefCell::new(Vec::new()));
    let order = Rc::new(RefCell::new(tabs));
    let told = moves.clone();
    let cx = harness::open(app, move |_, _| {
        let (told, kept) = (told.clone(), order.clone());
        ProjectTabs::new(
            "tabs",
            ProjectTabsProps {
                tabs: order.borrow().clone(),
                current: Some("kestrel".into()),
                ..ProjectTabsProps::default()
            },
        )
        .on_select(|_, _, _| {})
        .on_reorder(move |id, before, window, _| {
            told.borrow_mut()
                .push((id.to_string(), before.as_ref().map(|id| id.to_string())));
            let mut tabs = kept.borrow_mut();
            let Some(from) = tabs.iter().position(|tab| tab.id == id) else {
                return;
            };
            let moved = tabs.remove(from);
            let to = before
                .and_then(|before| tabs.iter().position(|tab| tab.id == before))
                .unwrap_or(tabs.len());
            tabs.insert(to, moved);
            window.refresh();
        })
        .into_any_element()
    });
    (moves, cx)
}

/// The projects' tabs by name, in the order they stand.
fn order(cx: &mut VisualTestContext) -> Vec<String> {
    harness::nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == Role::Button)
        .filter_map(|node| node.node.label().map(str::to_owned))
        .filter(|name| {
            ["Kestrel", "Halyard", "Tessera", "Ferrous", "Draft"].contains(&name.as_str())
        })
        .collect()
}

/// Puts focus on a tab, as the keyboard reaches it, and presses `keys` there.
fn key(name: &str, keys: &str, cx: &mut VisualTestContext) {
    let tab = harness::node(cx, Role::Button, name);
    harness::click(harness::middle(&tab), cx);
    harness::keys(keys, cx);
}

/// Moves the focused tab one place either way with ⌥⇧← and ⌥⇧→.
#[test]
fn moves_the_focused_tab_one_place_either_way_by_key() {
    let mut app = harness::app();
    let (moves, cx) = bar(four(), &mut app);
    let last = |moves: &Moves| moves.borrow().last().cloned();
    key("Halyard", "alt-shift-right", cx);
    assert_eq!(
        last(&moves),
        Some(("halyard".into(), Some("ferrous".into())))
    );
    assert_eq!(order(cx), ["Kestrel", "Tessera", "Halyard", "Ferrous"]);
    key("Halyard", "alt-shift-right", cx);
    assert_eq!(last(&moves), Some(("halyard".into(), None)));
    assert_eq!(order(cx), ["Kestrel", "Tessera", "Ferrous", "Halyard"]);
    key("Halyard", "alt-shift-left", cx);
    assert_eq!(
        last(&moves),
        Some(("halyard".into(), Some("ferrous".into())))
    );
    assert_eq!(order(cx), ["Kestrel", "Tessera", "Halyard", "Ferrous"]);
}

/// A see-through tab that passes others has the bar's ground while it slides, and none once it is there.
#[test]
fn a_see_through_tab_has_the_bars_ground_as_it_slides() {
    let mut app = harness::app();
    let (_, cx) = bar(four(), &mut app);
    let grounds = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let chrome = Some(althar_kit::theme::colour(
                althar_kit::theme::ActiveTheme::theme(cx).tokens.chrome,
            ));
            let scale = window.scale_factor();
            (window.painted_quads().iter())
                .filter(|quad| quad.background.as_solid() == chrome)
                .filter(|quad| quad.bounds.size.height.as_f32() / scale == 28.)
                .count()
        })
    };
    assert_eq!(grounds(cx), 0);
    key("Halyard", "alt-shift-right", cx);
    for _ in 0..10 {
        harness::after(Duration::from_millis(16), cx);
    }
    assert!(grounds(cx) > 0);
    for _ in 0..60 {
        harness::after(Duration::from_millis(16), cx);
    }
    assert_eq!(grounds(cx), 0);
}

/// Goes no further than the first place and the last, nor past a project still being made.
#[test]
fn a_key_moves_no_further_than_the_ends_nor_past_one_being_made() {
    let mut app = harness::app();
    let mut tabs = four();
    tabs.push(ProjectTab {
        fixed: true,
        ..tab("draft", "Draft", false, 0)
    });
    let (moves, cx) = bar(tabs, &mut app);
    key("Kestrel", "alt-shift-left", cx);
    key("Ferrous", "alt-shift-right", cx);
    key("Draft", "alt-shift-left", cx);
    assert!(moves.borrow().is_empty());
    assert_eq!(
        order(cx),
        ["Kestrel", "Halyard", "Tessera", "Ferrous", "Draft"]
    );
}

/// Leaves the arrows alone without ⇧, without ⌥, with ⌘ too and with ⌃ too; and other keys alone.
#[test]
fn other_keys_move_nothing() {
    let mut app = harness::app();
    let (moves, cx) = bar(four(), &mut app);
    for keys in [
        "alt-right",
        "shift-right",
        "cmd-alt-shift-right",
        "ctrl-alt-shift-right",
        "alt-shift-down",
    ] {
        key("Halyard", keys, cx);
    }
    assert!(moves.borrow().is_empty());
}

/// Keeps every tab where it is without a way to reorder them.
#[test]
fn no_way_to_reorder_keeps_every_tab_where_it_is() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, move |_, _| {
        ProjectTabs::new(
            "tabs",
            ProjectTabsProps {
                tabs: four(),
                current: Some("kestrel".into()),
                ..ProjectTabsProps::default()
            },
        )
        .on_select(|_, _, _| {})
        .into_any_element()
    });
    key("Halyard", "alt-shift-right", cx);
    assert_eq!(order(cx), ["Kestrel", "Halyard", "Tessera", "Ferrous"]);
}

type Selects = Rc<RefCell<Vec<Option<String>>>>;

/// The bar over four tabs and `more`, the order kept as `on_reorder` says where `sorts`; what it was told to move
/// and to switch to.
fn sorting(
    more: Vec<ProjectTab>,
    sorts: bool,
    app: &mut TestAppContext,
) -> (Moves, Selects, &mut VisualTestContext) {
    let moves: Moves = Rc::new(RefCell::new(Vec::new()));
    let selects: Selects = Rc::new(RefCell::new(Vec::new()));
    let mut tabs = four();
    tabs.extend(more);
    let order = Rc::new(RefCell::new(tabs));
    let (told, picked) = (moves.clone(), selects.clone());
    let cx = harness::open(app, move |_, _| {
        let (told, picked, kept) = (told.clone(), picked.clone(), order.clone());
        let bar = ProjectTabs::new(
            "tabs",
            ProjectTabsProps {
                tabs: order.borrow().clone(),
                current: Some("kestrel".into()),
                lights: Lights::None,
                ..ProjectTabsProps::default()
            },
        )
        .on_select(move |tab, _, _| picked.borrow_mut().push(tab.map(|id| id.to_string())));
        if !sorts {
            return bar.into_any_element();
        }
        bar.on_reorder(move |id, before, window, _| {
            told.borrow_mut()
                .push((id.to_string(), before.as_ref().map(|id| id.to_string())));
            let mut tabs = kept.borrow_mut();
            let Some(from) = tabs.iter().position(|tab| tab.id == id) else {
                return;
            };
            let moved = tabs.remove(from);
            let to = before
                .and_then(|before| tabs.iter().position(|tab| tab.id == before))
                .unwrap_or(tabs.len());
            tabs.insert(to, moved);
            window.refresh();
        })
        .into_any_element()
    });
    (moves, selects, cx)
}

/// Where a tab's button is drawn.
fn at(name: &str, cx: &mut VisualTestContext) -> gpui_kit::Bounds<Pixels> {
    harness::node(cx, Role::Button, name).bounds
}

fn down(x: Pixels, y: Pixels, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(point(x, y), gpui_kit::MouseButton::Left, Default::default());
    harness::frame(cx);
}

/// The pointer moved to `x`, its button `held` or not.
fn moved(x: Pixels, y: Pixels, held: bool, cx: &mut VisualTestContext) {
    let button = held.then_some(gpui_kit::MouseButton::Left);
    cx.simulate_mouse_move(point(x, y), button, Default::default());
    harness::frame(cx);
}

fn up(x: Pixels, y: Pixels, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(point(x, y), gpui_kit::MouseButton::Left, Default::default());
    harness::frame(cx);
}

const FOUR: [&str; 4] = ["Kestrel", "Halyard", "Tessera", "Ferrous"];

/// Lifts the tab with the pointer, the others giving way, and lands it where it is let go.
#[test]
fn a_dragged_tab_follows_the_pointer_and_lands_where_it_is_let_go() {
    let mut app = harness::app();
    let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
    let (kestrel, halyard, tessera, ferrous) = (
        at("Kestrel", cx),
        at("Halyard", cx),
        at("Tessera", cx),
        at("Ferrous", cx),
    );
    let (x, y) = (kestrel.center().x, kestrel.center().y);
    // Its leading edge passes the middles of Halyard and Tessera: they give way by a tab, Ferrous stays.
    let by = tessera.center().x - kestrel.right() + px(4.);
    let step = halyard.left() - kestrel.left();
    down(x, y, cx);
    moved(x + by, y, true, cx);
    // It follows at once, and they give way smoothly (`.sorting .project:not(.lifted)`).
    assert_eq!(at("Kestrel", cx).left(), kestrel.left() + by);
    assert!(at("Halyard", cx).left() > halyard.left() - step);
    harness::after(althar_tokens::FAST * 2, cx);
    assert_eq!(at("Kestrel", cx).left(), kestrel.left() + by);
    harness::after(std::time::Duration::from_millis(500), cx);
    assert_eq!(at("Halyard", cx).left(), halyard.left() - step);
    assert_eq!(at("Tessera", cx).left(), tessera.left() - step);
    assert_eq!(at("Ferrous", cx).left(), ferrous.left());
    up(x + by, y, cx);
    assert_eq!(
        *moves.borrow(),
        [("kestrel".to_owned(), Some("ferrous".to_owned()))]
    );
    assert_eq!(order(cx), ["Halyard", "Tessera", "Kestrel", "Ferrous"]);
    // Nothing is left moved.
    assert_eq!(at("Halyard", cx).left(), kestrel.left());
}

/// Says no ×'s name while a tab is dragged, though the pointer rests on one.
#[test]
fn a_dragged_tab_opens_no_tooltip_of_the_close_buttons_it_is_over() {
    let mut app = harness::app();
    let (_, _, cx) = sorting(Vec::new(), true, &mut app);
    let tips = |cx: &mut VisualTestContext| {
        (harness::nodes(cx).iter())
            .filter(|node| node.node.role() == Role::Tooltip)
            .count()
    };
    let long = std::time::Duration::from_millis(1500);
    let (kestrel, close) = (at("Kestrel", cx), at("Close Halyard", cx).center());
    // Pointed at with nothing held, it says it.
    moved(close.x, close.y, false, cx);
    harness::after(long, cx);
    assert_eq!(tips(cx), 1);
    // Left, it waits for the pointer's next move, which says it isn't on its way to the tip.
    moved(px(5.), px(300.), false, cx);
    moved(px(6.), px(300.), false, cx);
    harness::after(long, cx);
    harness::after(long, cx);
    assert_eq!(tips(cx), 0);
    // Kestrel dragged a little: the pointer over its own ×, which goes with it.
    let y = kestrel.center().y;
    down(kestrel.center().x, y, cx);
    moved(kestrel.center().x + px(20.), y, true, cx);
    let close = at("Close Kestrel", cx).center();
    moved(close.x, close.y, true, cx);
    harness::after(long, cx);
    moved(close.x + px(1.), close.y, true, cx);
    assert_eq!(tips(cx), 0);
    // Let go before a tip's delay has passed: none opens for where the pointer was, until it moves.
    harness::after(std::time::Duration::from_millis(100), cx);
    up(close.x + px(1.), close.y, cx);
    harness::after(long, cx);
    harness::after(long, cx);
    assert_eq!(tips(cx), 0);
    let close = at("Close Kestrel", cx).center();
    moved(close.x, close.y, false, cx);
    harness::after(long, cx);
    assert_eq!(tips(cx), 1);
}

/// Moves a tab back towards the start, the ones it passes giving way the other way.
#[test]
fn a_tab_dragged_back_lands_before_what_it_passed() {
    let mut app = harness::app();
    let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
    let (halyard, ferrous) = (at("Halyard", cx), at("Ferrous", cx));
    let (x, y) = (ferrous.center().x, ferrous.center().y);
    let by = halyard.center().x - ferrous.left() - px(4.);
    down(x, y, cx);
    moved(x + by, y, true, cx);
    up(x + by, y, cx);
    assert_eq!(
        *moves.borrow(),
        [("ferrous".to_owned(), Some("halyard".to_owned()))]
    );
    assert_eq!(order(cx), ["Kestrel", "Ferrous", "Halyard", "Tessera"]);
}

/// Goes no further than the first place and the last, however far the pointer goes.
#[test]
fn a_dragged_tab_goes_no_further_than_the_ends() {
    let mut app = harness::app();
    let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
    let (kestrel, tessera, ferrous) = (at("Kestrel", cx), at("Tessera", cx), at("Ferrous", cx));
    let (x, y) = (tessera.center().x, tessera.center().y);
    down(x, y, cx);
    moved(px(-500.), y, true, cx);
    assert_eq!(at("Tessera", cx).left(), kestrel.left());
    moved(px(2000.), y, true, cx);
    // In the last place, and no further.
    let landed = at("Tessera", cx);
    assert!(landed.left() > tessera.left() && landed.right() <= ferrous.right());
    up(px(2000.), y, cx);
    // To the end: before nothing.
    assert_eq!(*moves.borrow(), [("tessera".to_owned(), None)]);
    assert_eq!(order(cx), ["Kestrel", "Halyard", "Ferrous", "Tessera"]);
}

/// Lets go where it was taken from without moving anything.
#[test]
fn a_tab_let_go_where_it_was_moves_nothing() {
    let mut app = harness::app();
    let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
    let halyard = at("Halyard", cx);
    let (x, y) = (halyard.center().x, halyard.center().y);
    down(x, y, cx);
    moved(x + px(20.), y, true, cx);
    assert_eq!(at("Halyard", cx).left(), halyard.left() + px(20.));
    up(x + px(20.), y, cx);
    assert!(moves.borrow().is_empty());
    assert_eq!(order(cx), FOUR);
}

/// Takes a press that doesn't move as a click, which switches to the tab.
#[test]
fn a_press_that_does_not_move_is_a_click() {
    let mut app = harness::app();
    let (moves, selects, cx) = sorting(Vec::new(), true, &mut app);
    let tessera = at("Tessera", cx);
    let (x, y) = (tessera.center().x, tessera.center().y);
    down(x, y, cx);
    // Less than a few pixels: still a press.
    moved(x + px(2.), y, true, cx);
    assert_eq!(at("Tessera", cx).left(), tessera.left());
    up(x + px(2.), y, cx);
    assert_eq!(*selects.borrow(), [Some("tessera".to_owned())]);
    assert!(moves.borrow().is_empty());
}

/// Doesn't take the click that ends a drag as a switch, though the next one is.
#[test]
fn the_click_that_ends_a_drag_is_not_a_switch() {
    let mut app = harness::app();
    let (_, selects, cx) = sorting(Vec::new(), true, &mut app);
    let kestrel = at("Kestrel", cx);
    let (x, y) = (kestrel.center().x, kestrel.center().y);
    down(x, y, cx);
    moved(x + px(20.), y, true, cx);
    up(x + px(20.), y, cx);
    assert!(selects.borrow().is_empty());
    harness::frame(cx);
    harness::click(point(x, y), cx);
    assert_eq!(*selects.borrow(), [Some("kestrel".to_owned())]);
}

/// Puts the tab back on Escape, and the release after it moves nothing; another key does nothing to the drag.
#[test]
fn escape_puts_a_dragged_tab_back() {
    let mut app = harness::app();
    let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
    let (kestrel, tessera) = (at("Kestrel", cx), at("Tessera", cx));
    let (x, y) = (kestrel.center().x, kestrel.center().y);
    let by = tessera.center().x - kestrel.right() + px(4.);
    down(x, y, cx);
    moved(x + by, y, true, cx);
    harness::keys("enter", cx);
    assert_eq!(at("Kestrel", cx).left(), kestrel.left() + by);
    harness::keys("escape", cx);
    assert_eq!(at("Kestrel", cx).left(), kestrel.left());
    up(x + by, y, cx);
    assert!(moves.borrow().is_empty());
    assert_eq!(order(cx), FOUR);
}

/// Takes a move with no button down as hover after a missed release, moving nothing.
#[test]
fn a_move_with_no_button_down_ends_a_missed_press() {
    let mut app = harness::app();
    let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
    let kestrel = at("Kestrel", cx);
    let (x, y) = (kestrel.center().x, kestrel.center().y);
    down(x, y, cx);
    moved(x + px(250.), y, false, cx);
    moved(x + px(280.), y, false, cx);
    assert_eq!(at("Kestrel", cx).left(), kestrel.left());
    up(x + px(280.), y, cx);
    assert!(moves.borrow().is_empty());
}

/// Keeps every tab where it is without a way to reorder them.
#[test]
fn nothing_drags_without_a_way_to_reorder() {
    let mut app = harness::app();
    let (_, _, cx) = sorting(Vec::new(), false, &mut app);
    let kestrel = at("Kestrel", cx);
    let (x, y) = (kestrel.center().x, kestrel.center().y);
    down(x, y, cx);
    moved(x + px(250.), y, true, cx);
    assert_eq!(at("Kestrel", cx).left(), kestrel.left());
    up(x + px(250.), y, cx);
    assert_eq!(order(cx), FOUR);
}

/// Keeps a project still being made at the end: it doesn't move, and nothing lands after it.
#[test]
fn a_project_still_being_made_stays_at_the_end() {
    let mut app = harness::app();
    let draft = ProjectTab {
        fixed: true,
        ..tab("draft", "Draft", false, 0)
    };
    let (moves, _, cx) = sorting(vec![draft], true, &mut app);
    let (kestrel, tessera, ferrous, draft) = (
        at("Kestrel", cx),
        at("Tessera", cx),
        at("Ferrous", cx),
        at("Draft", cx),
    );
    let y = kestrel.center().y;
    down(draft.center().x, y, cx);
    moved(kestrel.center().x, y, true, cx);
    assert_eq!(at("Draft", cx).left(), draft.left());
    up(kestrel.center().x, y, cx);
    // Ferrous, dragged onto the new one, stops at the last place before it: where it is.
    down(ferrous.center().x, y, cx);
    moved(draft.center().x, y, true, cx);
    assert_eq!(at("Ferrous", cx).left(), ferrous.left());
    assert_eq!(at("Draft", cx).left(), draft.left());
    up(draft.center().x, y, cx);
    // Tessera, dragged as far, lands in that last place, before the new one.
    down(tessera.center().x, y, cx);
    moved(draft.center().x, y, true, cx);
    let landed = at("Tessera", cx);
    assert!(landed.left() > tessera.left() && landed.right() <= ferrous.right());
    up(draft.center().x, y, cx);
    assert_eq!(
        *moves.borrow(),
        [("tessera".to_owned(), Some("draft".to_owned()))]
    );
    assert_eq!(
        order(cx),
        ["Kestrel", "Halyard", "Ferrous", "Tessera", "Draft"]
    );
}

/// The bar in a window `width` wide, with nothing to reorder.
fn narrow(
    tabs: Vec<ProjectTab>,
    width: f32,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    narrow_on(tabs, width, Rc::new(RefCell::new("kestrel".to_owned())))
}

/// The same, the tab with the window being whichever `current` names as it is drawn.
fn narrow_on(
    tabs: Vec<ProjectTab>,
    width: f32,
    current: Rc<RefCell<String>>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    move |_, _| {
        div()
            .w(px(width))
            .child(
                ProjectTabs::new(
                    "tabs",
                    ProjectTabsProps {
                        tabs: tabs.clone(),
                        current: Some(current.borrow().clone().into()),
                        lights: Lights::None,
                        ..ProjectTabsProps::default()
                    },
                )
                .on_select(|_, _, _| {}),
            )
            .into_any_element()
    }
}

/// Keeps the tab with the window in sight where more are open than fit, and offers every open project in a menu
/// once they scroll.
#[test]
fn keeps_the_tab_with_the_window_in_sight() {
    let mut app = harness::app();
    let mut many = four();
    many.push(tab("ledger", "Ledger", false, 0));
    many.push(tab("infra", "Infra", false, 0));
    let current = Rc::new(RefCell::new("kestrel".to_owned()));
    let cx = harness::open(&mut app, narrow_on(many, 300., current.clone()));
    harness::frame(cx);
    let list = |cx: &mut VisualTestContext| {
        harness::nodes(cx)
            .into_iter()
            .rfind(|node| node.node.role() == Role::List)
            .expect("the projects' tabs are a list")
            .bounds
    };
    let shown = list(cx);
    assert!(at("Kestrel", cx).left() >= shown.left());
    assert!(at("Infra", cx).left() >= shown.right());
    // More than fit: every open project is in a menu.
    harness::node(cx, Role::Button, "All open projects");
    *current.borrow_mut() = "infra".to_owned();
    cx.update(|window, _| window.refresh());
    harness::frame(cx);
    harness::frame(cx);
    harness::frame(cx);
    let shown = list(cx);
    let infra = at("Infra", cx);
    assert!(infra.left() >= shown.left() && infra.right() <= shown.right());
    *current.borrow_mut() = "kestrel".to_owned();
    cx.update(|window, _| window.refresh());
    harness::frame(cx);
    harness::frame(cx);
    harness::frame(cx);
    let shown = list(cx);
    let kestrel = at("Kestrel", cx);
    assert!(kestrel.left() >= shown.left() && kestrel.right() <= shown.right());
}

/// Every tab closed where more were open than fit: no menu of them is offered.
#[test]
fn offers_no_menu_of_the_tabs_once_all_are_closed() {
    let mut app = harness::app();
    let open = Rc::new(RefCell::new(four()));
    let tabs = open.clone();
    let cx = harness::open(&mut app, move |_, _| {
        let props = ProjectTabsProps {
            tabs: tabs.borrow().clone(),
            lights: Lights::None,
            ..ProjectTabsProps::default()
        };
        div()
            .w(px(200.))
            .child(ProjectTabs::new("tabs", props).on_select(|_, _, _| {}))
            .into_any_element()
    });
    harness::frame(cx);
    let offered = |cx: &mut VisualTestContext| {
        (harness::nodes(cx).iter()).any(|node| node.node.label() == Some("All open projects"))
    };
    assert!(offered(cx));
    open.borrow_mut().clear();
    harness::after(std::time::Duration::from_secs(1), cx);
    harness::frame(cx);
    assert!(!offered(cx));
}

/// Tabs give way by how wide their names are, not by how wide they may be: one whose name is cut at the most a tab
/// takes keeps that while the others shrink, as CSS shrinks a flex item from its unclamped base size.
#[test]
fn a_tab_with_a_long_name_keeps_the_most_it_may_take_as_the_others_give_way() {
    let mut app = harness::app();
    let mut many = four();
    let long = "A project with a name far longer than any tab would ever show of it";
    many.push(tab("long", long, false, 0));
    let cx = harness::open(&mut app, narrow(many, 560.));
    harness::frame(cx);
    let width = |name: &str, cx: &mut VisualTestContext| f32::from(at(name, cx).size.width);
    let halyard = width("Halyard", cx);
    assert_eq!(width(long, cx), 200., "Halyard is {halyard} wide");
}

/// Tabs that all fit offer no menu of them.
#[test]
fn tabs_that_all_fit_offer_no_menu() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, narrow(four(), 900.));
    harness::frame(cx);
    assert!(
        harness::nodes(cx)
            .iter()
            .all(|node| node.node.label() != Some("All open projects"))
    );
}

/// Where a tab starts, across the window.
fn left(name: &str, cx: &mut VisualTestContext) -> f32 {
    harness::node(cx, Role::Button, name).bounds.left().into()
}

/// A wheel turned by `(x, y)` over the tabs.
fn wheel(x: f32, y: f32, cx: &mut VisualTestContext) {
    let list = harness::nodes(cx)
        .into_iter()
        .rfind(|node| node.node.role() == Role::List)
        .expect("the projects' tabs are a list");
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: list.bounds.center(),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(x), px(y))),
        ..Default::default()
    });
    harness::frame(cx);
}

/// Moves them across with a wheel that turns up and down, where more are open than fit.
#[test]
fn a_wheel_that_turns_up_and_down_moves_the_tabs_across() {
    let mut app = harness::app();
    let mut many = four();
    many.push(tab("ledger", "Ledger", false, 0));
    many.push(tab("infra", "Infra", false, 0));
    let cx = harness::open(&mut app, narrow(many, 300.));
    let before = left("Halyard", cx);
    // Down: the tabs go 40 px towards the start, as `scrollLeft += deltaY`.
    wheel(0., -40., cx);
    assert_eq!(left("Halyard", cx), before - 40.);
}

/// Leaves the wheel alone while every tab fits.
#[test]
fn leaves_the_wheel_alone_while_every_tab_fits() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, narrow(four(), 900.));
    harness::frame(cx);
    let before = left("Halyard", cx);
    wheel(0., -40., cx);
    assert_eq!(left("Halyard", cx), before);
}

/// Offers every open project in a menu once they scroll, and hands on the one chosen there.
#[test]
fn offers_every_open_project_in_a_menu_once_they_scroll() {
    let mut app = harness::app();
    let mut many = four();
    many.push(tab("ledger", "Ledger", false, 0));
    many.push(tab("infra", "Infra", false, 0));
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let cx = harness::open(&mut app, {
        let chosen = chosen.clone();
        move |_, _| {
            let chosen = chosen.clone();
            div()
                .w(px(300.))
                .child(
                    ProjectTabs::new(
                        "tabs",
                        ProjectTabsProps {
                            tabs: many.clone(),
                            current: Some("kestrel".into()),
                            lights: Lights::None,
                            ..ProjectTabsProps::default()
                        },
                    )
                    .on_select(move |tab, _, _| {
                        chosen.borrow_mut().push(tab.map(|tab| tab.to_string()))
                    }),
                )
                .into_any_element()
        }
    });
    harness::frame(cx);
    let all = harness::node(cx, Role::Button, "All open projects");
    harness::click(all.bounds.center(), cx);
    harness::frame(cx);
    let items: Vec<String> = harness::nodes(cx)
        .iter()
        .filter(|node| node.node.role() == Role::MenuItem)
        .filter_map(|node| node.node.label().map(str::to_owned))
        .collect();
    assert_eq!(
        items,
        [
            "Kestrel", "Halyard", "Tessera", "Ferrous", "Ledger", "Infra"
        ]
    );
    let ledger = harness::node(cx, Role::MenuItem, "Ledger");
    harness::click(ledger.bounds.center(), cx);
    assert_eq!(*chosen.borrow(), vec![Some("ledger".to_owned())]);
}

/// Splits the window's buttons between its ends where the desktop does: one first, the other after what the bar
/// holds at its end.
#[test]
fn splits_the_windows_buttons_between_its_ends_where_the_desktop_does() {
    use crate::window_buttons::{WindowButtonName, WindowButtonsLook, WindowControls};
    let mut app = harness::app();
    let cx = harness::open(&mut app, move |_, _| {
        ProjectTabs::new(
            "tabs",
            ProjectTabsProps {
                tabs: Vec::new(),
                current: None,
                lights: Lights::Drawn,
                controls: Some(WindowControls {
                    look: WindowButtonsLook::Kde,
                    tone: None,
                    start: vec![WindowButtonName::Close],
                    end: vec![WindowButtonName::Maximize],
                }),
                ..ProjectTabsProps::default()
            },
        )
        .on_select(|_, _, _| {})
        .on_close(|_, _, _| {})
        .end(althar_kit::primitives::Button::new("gear", "Gear"))
        .into_any_element()
    });
    let names: Vec<String> = harness::nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == Role::Button)
        .filter_map(|node| node.node.label().map(str::to_owned))
        .collect();
    assert_eq!(names.first().map(String::as_str), Some("Close the window"));
    assert_eq!(names[names.len() - 2..], ["Gear", "Maximize the window"]);
}

/// Draws the window's own buttons where the system draws none, and hands each press on.
#[test]
fn draws_the_windows_own_buttons_and_hands_each_press_on() {
    let pressed = Rc::new(Cell::new((0, 0, 0)));
    let mut app = harness::app();
    let seen = pressed.clone();
    let cx = harness::open(&mut app, move |_, _| {
        let (close, minimize, maximize) = (seen.clone(), seen.clone(), seen.clone());
        ProjectTabs::new("tabs", props(Some("kestrel")))
            .on_select(|_, _, _| {})
            .on_close(|_, _, _| {})
            .on_close_window(move |_, _, _| {
                let at = close.get();
                close.set((at.0 + 1, at.1, at.2));
            })
            .on_minimize(move |_, _, _| {
                let at = minimize.get();
                minimize.set((at.0, at.1 + 1, at.2));
            })
            .on_toggle_maximize(move |_, _, _| {
                let at = maximize.get();
                maximize.set((at.0, at.1, at.2 + 1));
            })
            .into_any_element()
    });
    for name in [
        "Close the window",
        "Minimize the window",
        "Maximize the window",
    ] {
        let button = harness::node(cx, Role::Button, name);
        harness::click(harness::middle(&button), cx);
    }
    assert_eq!(pressed.get(), (1, 1, 1));
}

/// Keeps only the system's place where macOS draws the lights: no button before the tabs.
#[test]
fn keeps_only_the_systems_place_where_macos_draws_the_lights() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, |_, _| {
        let mut shown = props(Some("kestrel"));
        shown.lights = Lights::Space;
        ProjectTabs::new("tabs", shown).into_any_element()
    });
    let names: Vec<String> = harness::nodes(cx)
        .iter()
        .filter(|node| node.node.role() == Role::Button)
        .filter_map(|node| node.node.label().map(str::to_owned))
        .collect();
    assert!(
        names.iter().all(|name| !name.ends_with("the window")),
        "{names:?}"
    );
}

/// What the tabs belong to is before them, after the window's buttons.
#[test]
fn puts_what_the_tabs_belong_to_before_them() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, |_, _| {
        ProjectTabs::new("tabs", props(Some("kestrel")))
            .start(
                div()
                    .id("studio")
                    .role(Role::Button)
                    .aria_label("studio")
                    .child("studio")
                    .observe(),
            )
            .into_any_element()
    });
    let studio = harness::node(cx, Role::Button, "studio");
    let home = harness::node(cx, Role::Button, "Home");
    let lights = harness::node(cx, Role::Button, "Close the window");
    assert!(lights.bounds.origin.x < studio.bounds.origin.x);
    assert!(studio.bounds.origin.x < home.bounds.origin.x);
}

/// Its place before the tabs, given but empty, stands with the bar's gap after it, less its own margin.
#[test]
fn keeps_the_place_before_the_tabs_while_it_is_empty() {
    let home_at = |empty: bool| {
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            let bar = ProjectTabs::new("tabs", props(Some("kestrel")));
            match empty {
                true => bar.start(gpui_kit::Empty).into_any_element(),
                false => bar.into_any_element(),
            }
        });
        f32::from(harness::node(cx, Role::Button, "Home").bounds.origin.x)
    };
    assert_eq!(home_at(true) - home_at(false), 12.);
}

/// A tab is named by its words, and then what is said after them; the one with the window says so.
#[test]
fn names_a_tab_by_its_words_and_what_waits_there() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, |_, _| {
        let mut shown = props(Some("kestrel"));
        shown.tabs[1].yours = 2;
        shown.yours = 2;
        ProjectTabs::new("tabs", shown).into_any_element()
    });
    let names: Vec<String> = harness::nodes(cx)
        .iter()
        .filter(|node| node.node.role() == Role::Button)
        .filter_map(|node| node.node.label().map(str::to_owned))
        .collect();
    assert!(
        names.contains(&"Home , 2 calls wait on you".to_owned()),
        "{names:?}"
    );
    assert!(names.contains(&"Kestrel , work running".to_owned()));
    assert!(names.contains(&"Halyard , work running , 2 calls wait on you".to_owned()));
    assert!(names.contains(&"Close Kestrel".to_owned()));
}

/// The settings' tab is beside the home's and has the window alone while it does; pressing it and its × are handed on.
#[test]
fn settings_tab_has_the_window_alone_and_hands_on_its_press_and_close() {
    let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    let mut app = harness::app();
    let seen = log.clone();
    let cx = harness::open(&mut app, move |_, _| {
        let (select, close) = (seen.clone(), seen.clone());
        let mut shown = props(Some("kestrel"));
        shown.settings = Some(SettingsTab { current: false });
        ProjectTabs::new("tabs", shown)
            .on_select_settings(move |_, _| select.borrow_mut().push("select"))
            .on_close_settings(move |_, _| close.borrow_mut().push("close"))
            .into_any_element()
    });
    let settings = harness::node(cx, Role::Button, "Settings");
    harness::click(harness::middle(&settings), cx);
    let close = harness::node(cx, Role::Button, "Close Settings");
    harness::click(harness::middle(&close), cx);
    assert_eq!(*log.borrow(), vec!["select", "close"]);
}

/// A tab pointed at is told before it is pressed, so what it shows can be read ahead; the home's with no id.
#[test]
fn says_a_tab_is_pointed_at_before_it_is_pressed() {
    let log = Rc::new(RefCell::new(Vec::<Option<String>>::new()));
    let pressed = Rc::new(Cell::new(0));
    let mut app = harness::app();
    let (seen, presses) = (log.clone(), pressed.clone());
    let cx = harness::open(&mut app, move |_, _| {
        let (seen, presses) = (seen.clone(), presses.clone());
        ProjectTabs::new("tabs", props(None))
            .on_preview(move |tab, _, _| seen.borrow_mut().push(tab.map(|id| id.to_string())))
            .on_select(move |_, _, _| presses.set(presses.get() + 1))
            .into_any_element()
    });
    let kestrel = harness::node(cx, Role::Button, "Kestrel , work running");
    cx.simulate_mouse_move(
        harness::middle(&kestrel),
        None,
        gpui_kit::Modifiers::default(),
    );
    let home = harness::node(cx, Role::Button, "Home");
    cx.simulate_mouse_move(harness::middle(&home), None, gpui_kit::Modifiers::default());
    assert_eq!(
        *log.borrow(),
        vec![Some("kestrel".to_owned()), None],
        "pointed at, in order"
    );
    assert_eq!(pressed.get(), 0);
}

/// The tab with the window says so; pressing a tab hands its id on.
#[test]
fn marks_the_tab_with_the_window_and_hands_a_press_on() {
    let log = Rc::new(RefCell::new(Vec::<Option<String>>::new()));
    let mut app = harness::app();
    let seen = log.clone();
    let cx = harness::open(&mut app, move |_, _| {
        let seen = seen.clone();
        ProjectTabs::new("tabs", props(Some("kestrel")))
            .on_select(move |tab, _, _| seen.borrow_mut().push(tab.map(|id| id.to_string())))
            .into_any_element()
    });
    let current = harness::nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == Role::Button)
        .filter(|node| node.node.aria_current().is_some())
        .filter_map(|node| node.node.label().map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(current, vec!["Kestrel , work running".to_owned()]);
    let halyard = harness::node(cx, Role::Button, "Halyard , work running");
    harness::click(harness::middle(&halyard), cx);
    assert_eq!(*log.borrow(), vec![Some("halyard".to_owned())]);
}

/// The first project's strip comes to a window that had none: its tab grows into it, as one added to the strip does.
#[test]
fn the_tab_of_a_strip_that_arrives_grows_in() {
    for (arrives, grows) in [(true, true), (false, false)] {
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            ProjectTabs::new("tabs", props(Some("kestrel")))
                .arrives(arrives)
                .into_any_element()
        });
        let came = harness::node(cx, Role::Button, "Kestrel , work running").bounds;
        cx.executor().advance_clock(Duration::from_millis(400));
        cx.update(|window, _| window.refresh());
        let stands = harness::node(cx, Role::Button, "Kestrel , work running").bounds;
        assert_eq!(came != stands, grows, "{came:?} {stands:?}");
    }
}
