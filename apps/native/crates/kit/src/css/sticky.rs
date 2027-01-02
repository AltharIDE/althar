//! `position: sticky`: a box laid out where it is, and drawn as far from there as keeps it in the box that scrolls it, by
//! its insets, and no further than what holds it goes.
//!
//! What scrolls ([`Holder::scrolls`]), and what holds a stuck box ([`Holder::contains`]), are kept in reach of what is laid
//! out in them, and each says where it is as it is placed; a stuck box ([`Sticky`]) keeps which it is in as it is laid
//! out, and moves as it is placed itself, before what it holds is. So a part kept from the last frame
//! ([`crate::css::kept`]) needs nothing of its own: it is drawn anew where what scrolls it has moved it, and finds what it
//! is in again.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, Keeps,
    LayoutId, Pixels, Point, Stuck, Window, point, px,
};

use super::value::{Css, Len};

/// A box that scrolls what it holds, or that a stuck box stays within: where it is, once it is placed.
#[derive(Debug, Default)]
struct Holding {
    /// Whether it scrolls what it holds.
    scrolls: bool,
    /// Whether it holds a stuck box, as its containing block.
    contains: bool,
    /// Whether it is a table, which holds the cells in it however deep.
    table: bool,
    /// Its content box, unscrolled: what a stuck box is kept in sight in, and what it stays within. Chromium keeps it clear
    /// of the padding of what scrolls it.
    content: Cell<Bounds<Pixels>>,
    /// How far what is around it has moved it; what is in it is moved by that and by its own scroll.
    offset: Cell<Point<Pixels>>,
}

/// What a stuck box is in: the box that scrolls it, and the one it stays within.
type In = Vec<Rc<Holding>>;

thread_local! {
    static HOLDING: RefCell<In> = const { RefCell::new(Vec::new()) };
}

/// What is around now, for a part of a component drawn again with nothing around it drawn.
#[derive(Clone, Debug, Default)]
pub(super) struct Around(In);

impl Around {
    pub(super) fn now() -> Around {
        Around(HOLDING.with_borrow(Clone::clone))
    }

    pub(super) fn within<R>(&self, draw: impl FnOnce() -> R) -> R {
        let before = HOLDING.replace(self.0.clone());
        let drawn = draw();
        HOLDING.set(before);
        drawn
    }
}

/// A box that scrolls what it holds, or that a stuck box stays within.
pub(super) struct Holder {
    child: AnyElement,
    holding: Rc<Holding>,
    /// Its padding and its borders, by side.
    padding: [Len; 4],
    border: [f32; 4],
    em: f32,
}

impl Holder {
    pub(super) fn new(child: AnyElement, css: &Css, em: f32) -> Holder {
        Holder {
            child,
            holding: Rc::default(),
            padding: css.padding.map(|len| len.unwrap_or(Len::Px(0.))),
            border: css.border.map(|width| width.unwrap_or(0.)),
            em,
        }
    }

    fn holding(&mut self) -> &mut Holding {
        Rc::get_mut(&mut self.holding).expect("it is laid out once made")
    }

    pub(super) fn scrolls(mut self, scrolls: bool) -> Holder {
        self.holding().scrolls = scrolls;
        self
    }

    pub(super) fn contains(mut self, contains: bool, table: bool) -> Holder {
        self.holding().contains = contains;
        self.holding().table = table;
        self
    }

    fn around<R>(&mut self, draw: impl FnOnce(&mut AnyElement) -> R) -> R {
        HOLDING.with_borrow_mut(|all| all.push(self.holding.clone()));
        let drawn = draw(&mut self.child);
        HOLDING.with_borrow_mut(|all| all.pop());
        drawn
    }
}

/// `bounds` less so much at each side.
fn inside(bounds: Bounds<Pixels>, less: [f32; 4]) -> Bounds<Pixels> {
    let [top, right, bottom, left] = less.map(px);
    Bounds::from_corners(
        bounds.origin + point(left, top),
        bounds.bottom_right() - point(right, bottom),
    )
}

/// `len`, a share being one of `whole`; none for `auto`.
fn px_of(len: Len, whole: f32, em: f32) -> Option<f32> {
    match len {
        Len::Percent(share) => Some(share * whole),
        Len::Calc { px, share } => Some(share * whole + px),
        Len::AtMost(most, share) => Some((share * whole).min(most)),
        Len::AtLeast(least, share) => Some((share * whole).max(least)),
        Len::Clamped { least, share, most } => Some((share * whole).min(most).max(least)),
        len => len.px(em),
    }
}

impl Element for Holder {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.around(|child| child.request_layout(window, cx)), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let whole = f32::from(bounds.size.width);
        let padding = (self.padding).map(|len| px_of(len, whole, self.em).unwrap_or(0.));
        let content = inside(inside(bounds, self.border), padding);
        self.holding.content.set(content);
        self.holding.offset.set(window.element_offset());
        self.around(|child| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// How far one side of the screen moves a box along one way: `at` where its two edges are, `within` those of what
/// scrolls it, `insets` how far in from each it is kept, `margins` its own, and `holds` where what holds it ends.
pub(super) fn moved(
    at: (f32, f32),
    within: (f32, f32),
    insets: (Option<f32>, Option<f32>),
    margins: (f32, f32),
    holds: (f32, f32),
) -> f32 {
    let mut by = 0.;
    if let Some(end) = insets.1 {
        // Longer than there is room for: kept in by its start, where that has an inset too.
        let room = within.1 - within.0 - insets.0.unwrap_or(0.) - end;
        let end = match insets.0 {
            Some(_) if at.1 - at.0 > room => end + room - (at.1 - at.0),
            _ => end,
        };
        let past = (within.1 - end - at.1).min(0.);
        by += past.max((holds.0 - (at.0 - margins.0)).min(0.));
    }
    if let Some(start) = insets.0 {
        let past = (within.0 + start - at.0).max(0.);
        by += past.min((holds.1 - (at.1 + margins.1)).max(0.));
    }
    by
}

/// A box that sticks: `position: sticky`.
pub(super) struct Sticky {
    child: AnyElement,
    /// Its insets and its margins, by side.
    insets: [Option<Len>; 4],
    margins: [Option<Len>; 4],
    em: f32,
    /// Whether it is a cell of a table, or a part of one that holds cells: the table holds it.
    cell: bool,
    scroller: Option<Rc<Holding>>,
    holder: Option<Rc<Holding>>,
}

impl Sticky {
    pub(super) fn new(child: AnyElement, css: &Css, em: f32, cell: bool) -> Sticky {
        Sticky {
            child,
            insets: css.inset,
            margins: css.margin,
            em,
            cell,
            scroller: None,
            holder: None,
        }
    }

    /// How far it is drawn from where it is laid out, once what scrolls it has taken it so far from there.
    fn keeps(&self, bounds: Bounds<Pixels>, window: &Window) -> Keeps {
        let Some(scroller) = &self.scroller else {
            return Rc::new(|_| Point::default());
        };
        let holder = self.holder.as_ref().unwrap_or(scroller);
        let mut holds = holder.content.get();
        // What scrolls holds it: what it holds goes with its scroll, and as far as that does.
        let scrolled = Rc::ptr_eq(holder, scroller);
        if scrolled {
            holds.origin += window.element_offset() - holder.offset.get();
        }
        let edges = |bounds: Bounds<Pixels>, along: fn(Point<Pixels>) -> Pixels| {
            (
                f32::from(along(bounds.origin)),
                f32::from(along(bounds.bottom_right())),
            )
        };
        let whole = f32::from(holds.size.width);
        let one = |start: usize, end: usize, along: fn(Point<Pixels>) -> Pixels| {
            let within = edges(scroller.content.get(), along);
            let inset = |side: usize| {
                self.insets[side].and_then(|len| px_of(len, within.1 - within.0, self.em))
            };
            let margin = |side: usize| {
                (self.margins[side].and_then(|len| px_of(len, whole, self.em))).unwrap_or(0.)
            };
            let insets = (inset(start), inset(end));
            let margins = (margin(start), margin(end));
            let (at, holds) = (edges(bounds, along), edges(holds, along));
            move |by: Pixels| {
                let by = f32::from(by);
                let holds = match scrolled {
                    true => (holds.0 + by, f32::INFINITY),
                    false => (holds.0 + by, holds.1 + by),
                };
                px(moved(
                    (at.0 + by, at.1 + by),
                    within,
                    insets,
                    margins,
                    holds,
                ))
            }
        };
        let (across, down) = (one(3, 1, |at| at.x), one(0, 2, |at| at.y));
        Rc::new(move |by| point(across(by.x), down(by.y)))
    }
}

impl Element for Sticky {
    type RequestLayoutState = ();
    type PrepaintState = Option<Stuck>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        HOLDING.with_borrow(|all| {
            let scrolls = all.iter().rposition(|one| one.scrolls);
            self.scroller = scrolls.map(|at| all[at].clone());
            // What holds it is in what scrolls it, or is that.
            let inside = &all[scrolls.unwrap_or(all.len())..];
            let holds = |one: &&Rc<Holding>| one.contains && (one.table || !self.cell);
            self.holder = inside.iter().rev().find(holds).cloned();
        });
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        // What sticks is a part of its own, of the box it sticks in.
        self.scroller.is_none() && self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Stuck> {
        if self.scroller.is_none() {
            self.child.prepaint(window, cx);
            return None;
        }
        window.stands_here();
        let keeps = self.keeps(bounds, window);
        let child = &mut self.child;
        // Where its insets say, whatever share of a pixel it was laid out at.
        Some(window.prepaint_stuck(bounds, keeps, cx, |window, cx| {
            child.prepaint(window, cx);
        }))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        stuck: &mut Option<Stuck>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        match stuck {
            Some(stuck) => window.paint_stuck(stuck, cx, |window, cx| child.paint(window, cx)),
            None => child.paint(window, cx),
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{
        InteractiveElement as _, IntoElement as _, Modifiers, MouseButton, Role, ScrollHandle,
        StatefulInteractiveElement as _, div,
    };

    use super::*;
    use crate::{
        css::{El, kept},
        harness::{app, frame, inside as at, nodes, open},
    };

    fn sized(width: &'static str, height: &'static str) -> El {
        El::new().style("width", width).style("height", height)
    }

    /// A box that sticks, found by its role.
    fn stuck(role: Role, height: &'static str) -> El {
        let id = format!("{role:?}");
        El::new()
            .id(id.clone())
            .on(div().id(id).role(role))
            .observed()
            .style("position", "sticky")
            .style("height", height)
    }

    /// Where each of `roles` starts, down or `across`, with `scroller` scrolled so far: 200 by 100 px.
    fn starts(
        scroller: impl Fn() -> El + 'static,
        across: bool,
        roles: &[Role],
        ats: &[f32],
    ) -> Vec<Vec<f32>> {
        let mut app = app();
        let handle = ScrollHandle::new();
        let held = handle.clone();
        let cx = open(&mut app, move |_, _| {
            scroller()
                .id("box")
                .on(div().id("box").track_scroll(&held))
                .style("box-sizing", "border-box")
                .style("width", "200px")
                .style("height", "100px")
                .style("overflow", "auto")
                .into_any_element()
        });
        let mut all = Vec::new();
        for at in ats {
            handle.set_offset(match across {
                true => point(px(-at), px(0.)),
                false => point(px(0.), px(-at)),
            });
            cx.update(|window, _| window.refresh());
            frame(cx);
            let nodes = nodes(cx);
            let start = |role: &Role| {
                let node = nodes.iter().find(|node| node.node.role() == *role);
                let at = node.expect("it is drawn").bounds.origin - handle.bounds().origin;
                f32::from(if across { at.x } else { at.y })
            };
            all.push(roles.iter().map(start).collect());
        }
        all
    }

    fn near(ours: Vec<Vec<f32>>, chromiums: &[&[f32]]) {
        for (ours, theirs) in ours.iter().zip(chromiums) {
            let off = |(one, other): (&f32, &f32)| (one - other).abs() > 0.02;
            assert!(!ours.iter().zip(*theirs).any(off), "{ours:?}, {theirs:?}");
        }
        assert_eq!(ours.len(), chromiums.len());
    }

    /// Two sections, each with a head stuck to the top while it lasts, and a foot stuck to the end, let into the padding.
    #[test]
    fn keeps_a_head_in_sight_while_its_section_lasts_and_a_foot_to_the_end() {
        let scroller = || {
            let section = |role, top, under| {
                let head = stuck(role, "20px").style("margin-bottom", under);
                (El::new().style("padding", "4px"))
                    .child(head.style("top", top))
                    .child(El::new().style("height", "90px"))
            };
            (El::new()
                .style("padding", "10px")
                .style("border", "2px solid"))
            .child(section(Role::Banner, "5px", "6px"))
            .child(section(Role::Heading, "10%", "0"))
            .child(
                stuck(Role::Footer, "24px")
                    .style("bottom", "-8px")
                    .style("margin-bottom", "-8px"),
            )
        };
        let roles = [Role::Banner, Role::Heading, Role::Footer];
        let ats = [0., 20., 60., 130., 182.];
        near(
            starts(scroller, false, &roles, &ats),
            &[
                &[17., 140., 72.],
                &[17., 120., 72.],
                &[17., 80., 72.],
                &[-24., 19.594, 72.],
                &[-76., 19.594, 72.],
            ],
        );
    }

    /// In a box that slides what it holds, what sticks stays where it sticks, with nothing drawn for a frame of a scroll: as
    /// it would be drawn there, and pressed there.
    #[test]
    fn sticks_in_a_box_whose_content_goes_as_it_was_drawn() {
        use gpui_kit::Styled as _;
        use std::{cell::Cell, time::Duration};
        let mut app = app();
        let (drawn, pressed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (counts, presses) = (drawn.clone(), pressed.clone());
        let cx = open(&mut app, move |_, _| {
            let (counts, presses) = (counts.clone(), presses.clone());
            kept("page", (), move |_, _| {
                counts.set(counts.get() + 1);
                let presses = presses.clone();
                let within = kept("within", (), move |_, _| {
                    let presses = presses.clone();
                    div()
                        .id("press")
                        .size_full()
                        .bg(gpui_kit::blue())
                        .on_click(move |_, _, _| presses.set(presses.get() + 1))
                });
                let section = |role, height| {
                    El::new()
                        .child(
                            stuck(role, "20px")
                                .style("top", "5px")
                                .style("background", "#ff0000"),
                        )
                        .child(sized("100px", height).style("background", "#00ff00"))
                };
                El::new()
                    .id("box")
                    .on(div().id("box").overflow_y_scroll().slides())
                    .style("width", "200px")
                    .style("height", "100px")
                    .style("overflow", "auto")
                    .child(section(Role::Banner, "90px"))
                    .child(
                        El::new()
                            .child(
                                stuck(Role::Heading, "20px")
                                    .style("top", "5px")
                                    .element(within),
                            )
                            .child(sized("100px", "900px")),
                    )
                    .child(stuck(Role::Footer, "10px").style("bottom", "0"))
            })
            .into_any_element()
        });
        // Rested, it is drawn ahead of a scroll.
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.simulate_mouse_move(at(50., 50.), None, Modifiers::none());
        frame(cx);
        drawn.set(0);
        let mut anew = 0;
        for step in 0..30 {
            // 200 px a second: slow enough for what comes under the pointer to be lit.
            cx.executor().advance_clock(Duration::from_millis(70));
            cx.simulate_event(gpui_kit::ScrollEvent {
                position: at(50., 50.),
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-14.))),
                ..Default::default()
            });
            // What comes under the pointer by it is the next frame's to light.
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
            anew += drawn.take();
            if step % 4 == 1 {
                let stale = cx.update(|window, cx| window.stale_in_frame(cx));
                assert_eq!(stale, None, "step {step}");
                drawn.set(0);
            }
        }
        // But as a head comes under the pointer, and goes from under it.
        assert_eq!(anew, 2);
        // The head of the second section is at its top by now.
        cx.simulate_click(at(50., 15.), Modifiers::none());
        assert_eq!(pressed.get(), 1);
    }

    /// Across, as a line's number stays by its start, and what stands at its end by the end.
    #[test]
    fn keeps_a_number_by_the_start_as_a_line_scrolls_sideways() {
        let scroller = || {
            let line = sized("600px", "30px").style("display", "flex");
            let flat = |el: El| el.style("flex", "none");
            let number = flat(stuck(Role::Banner, "30px").style("width", "40px"));
            let end = flat(stuck(Role::Footer, "30px").style("width", "50px"));
            El::new().child(
                line.child(number.style("left", "0"))
                    .child(sized("400px", "10px"))
                    .child(end.style("left", "10px").style("right", "20px")),
            )
        };
        let ats = [0., 30., 250., 300., 400.];
        near(
            starts(scroller, true, &[Role::Banner, Role::Footer], &ats),
            &[
                &[0., 130.],
                &[0., 130.],
                &[0., 130.],
                &[0., 130.],
                &[0., 40.],
            ],
        );
    }

    /// A table's head stays while its table does, however deep in it the cell is.
    #[test]
    fn keeps_a_table_s_head_while_the_table_lasts() {
        let scroller = || {
            let cell = |cell: El| El::new().tag("tr").child(cell);
            let head = stuck(Role::ColumnHeader, "20px")
                .tag("th")
                .style("top", "0");
            let table = (El::new().tag("table"))
                .child(El::new().tag("thead").child(cell(head)))
                .child((El::new().tag("tbody")).child(cell(sized("200px", "200px").tag("td"))));
            El::new().child(table).child(sized("200px", "200px"))
        };
        let ats = [0., 50., 190., 210., 300.];
        near(
            starts(scroller, false, &[Role::ColumnHeader], &ats),
            &[&[0.], &[0.], &[0.], &[-10.], &[-100.]],
        );
    }

    /// Kept in from both ends, it stands where it is between them.
    #[test]
    fn stands_where_it_is_between_the_two_edges_it_is_kept_from() {
        let scroller = || {
            let kept = stuck(Role::Banner, "30px").style("top", "20px");
            (El::new())
                .child(sized("10px", "150px"))
                .child(kept.style("bottom", "10px"))
                .child(sized("10px", "150px"))
        };
        near(
            starts(
                scroller,
                false,
                &[Role::Banner],
                &[0., 60., 100., 140., 230.],
            ),
            &[&[60.], &[60.], &[50.], &[20.], &[20.]],
        );
    }

    /// With no `z-index`, over what scrolls under it, which comes after it: for the eye, and for the pointer. In a part
    /// kept from frame to frame, it stands still as the part goes by.
    #[test]
    fn stands_over_what_goes_under_it_in_a_kept_part_too() {
        for in_kept in [false, true] {
            let mut app = app();
            let handle = ScrollHandle::new();
            let held = handle.clone();
            let pressed = Rc::new(RefCell::new(Vec::new()));
            let heard = pressed.clone();
            let cx = open(&mut app, move |_, _| {
                let heard = heard.clone();
                let draw = move || {
                    let part = |name: &'static str, colour: &'static str| {
                        let heard = heard.clone();
                        let hears = move |_: &_, _: &mut _, _: &mut _| {
                            heard.borrow_mut().push(name);
                        };
                        El::new()
                            .id(name)
                            .on((div().id(name)).on_mouse_down(MouseButton::Left, hears))
                            .style("height", "40px")
                            .style("background", colour)
                    };
                    let head = part("head", "rgb(255 0 0)");
                    (El::new().id("held"))
                        .child(head.style("position", "sticky").style("top", "0"))
                        .child(part("row", "rgb(0 0 255)").style("height", "400px"))
                };
                let scroller = (El::new().id("box"))
                    .on(div().id("box").track_scroll(&held))
                    .style("width", "200px")
                    .style("height", "100px")
                    .style("overflow", "auto");
                match in_kept {
                    true => scroller.element(kept("part", (), move |_, _| draw())),
                    false => scroller.child(draw()),
                }
                .into_any_element()
            });
            for scrolled in [0., 30., 200.] {
                handle.set_offset(point(px(0.), px(-scrolled)));
                cx.update(|window, _| window.refresh());
                frame(cx);
                cx.simulate_mouse_down(at(10., 10.), MouseButton::Left, Modifiers::none());
                cx.simulate_mouse_up(at(10., 10.), MouseButton::Left, Modifiers::none());
                assert_eq!(pressed.take(), ["head"], "{scrolled}, kept {in_kept}");
                cx.simulate_mouse_down(at(10., 60.), MouseButton::Left, Modifiers::none());
                cx.simulate_mouse_up(at(10., 60.), MouseButton::Left, Modifiers::none());
                assert_eq!(pressed.take(), ["row"], "{scrolled}, kept {in_kept}");
                let last = cx.update(|window, _| {
                    let solid = |quad: &gpui_kit::Quad| quad.background.as_solid();
                    (window.painted_quads().iter().rev().find_map(solid)).map(|it| it.to_rgb().r)
                });
                assert_eq!(last, Some(1.), "{scrolled}, kept {in_kept}");
            }
        }
    }
}
/// Out of every part being drawn, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget() {
    HOLDING.take();
}
