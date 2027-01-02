//! What goes as it is no longer painted: a still copy of it, fading, then nothing, as a page's modal leaves one behind as it
//! is taken away.
//!
//! What a [`leaving`] element paints is marked in the scene. The frame that no longer has the mark keeps what the last one
//! painted there, and paints that from then on, going as it said it would ([`Leaves`]), whoever stopped drawing it and
//! however. The copy is a drawing: it has no hitbox, no focus and no accessibility node, and no element is drawn for it, so
//! a frame it fades in draws nothing else anew.
//!
//! Several parts go as one thing (`of`), as a modal's scrim and its box do. One that comes takes the place of all that is
//! fading; one that goes while one that came after it stays goes at once; one that goes from over another that stays fades
//! under it.

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, LoopMotion, LoopPose, PaintedLoop, Pixels, Point, RenderImageParams, ScaledPixels,
    TransformationMatrix, Window, scene::Scene, size,
};
use gpui_util::collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::{
    any::Any,
    hash::{Hash, Hasher},
    rc::Rc,
    time::{Duration, Instant},
};

/// How a part goes once it isn't painted.
#[derive(Clone)]
pub struct Leaves {
    /// How long it takes.
    pub lasts: Duration,
    /// How far it has gone, from how much of that has passed, both from 0 to 1.
    pub eases: fn(f32) -> f32,
    /// Which part of the thing it is.
    pub part: &'static str,
    /// How opaque and how large it is painted now: it goes from there.
    pub shows: (f32, f32),
    /// What moves it, as it is painted, to that ([`Window::paint_moving`]), where something does: it goes from where the
    /// window last showed it.
    pub moved_by: Option<LoopMotion>,
    /// Whether the scene fades it as it goes, where it can, and nothing is drawn for that ([`Window::left_behind`] then
    /// says how it showed as the window was last drawn).
    pub by_scene: bool,
    /// How large it is by its end, about its middle.
    pub shrinks_to: f32,
    /// The priority it is drawn over the window at ([`crate::Deferred::with_priority`]): what is over that stays over it.
    pub priority: usize,
    /// What its maker knows it by, given back by [`Window::left_behind`].
    pub about: Rc<dyn Any>,
}

/// A part that has gone, as the last frame drew what is left of it ([`Window::left_behind`]).
#[derive(Clone)]
pub struct LeftBehind {
    /// [`Leaves::about`].
    pub about: Rc<dyn Any>,
    /// Its box as it was last painted itself.
    pub bounds: Bounds<Pixels>,
    /// How opaque it is.
    pub opacity: f32,
    /// How large it is, of its box.
    pub scale: f32,
}

/// What a frame painted that leaves a copy of itself: noted in the scene, so that what is copied from frame to frame is too.
pub(crate) struct LeavingMark {
    of: u64,
    how: Leaves,
    bounds: Bounds<Pixels>,
    images: Vec<RenderImageParams>,
}

/// A frame's time, and a little: one painted longer ago isn't the one just before.
const FRAME: Duration = Duration::from_millis(20);

#[derive(Clone, Copy)]
struct Shown {
    at: Instant,
    now: (f32, f32),
    /// None where it came at that instant.
    before: Option<(Instant, (f32, f32))>,
}

struct Going {
    /// How it showed as it went.
    from: (f32, f32),
    mark: Rc<LeavingMark>,
    still: Scene,
    since: Instant,
    /// Whether the frame being painted has it.
    painted: bool,
    /// What the scene fades it by: none where it is drawn anew for each frame.
    motion: Option<LoopMotion>,
}

impl Going {
    /// How opaque and how large it is, of how it was painted, once so much of its time has passed.
    fn at(how: &Leaves, from: (f32, f32), passed: f32) -> (f32, f32) {
        let gone = (how.eases)(passed).clamp(0., 1.);
        let (opacity, scale) = from;
        (
            opacity * (1. - gone),
            scale + (how.shrinks_to - scale) * gone,
        )
    }

    /// That, of what is painted already as it showed then.
    fn of_painted(how: &Leaves, (opacity, scale): (f32, f32)) -> (f32, f32) {
        let of = |now: f32, painted: f32| if painted > 0. { now / painted } else { 1. };
        (of(opacity, how.shows.0).min(1.), of(scale, how.shows.1))
    }
}

/// The window's parts that leave copies, by when they came, and the copies still fading.
#[derive(Default)]
pub(crate) struct Departures {
    came: u64,
    here: FxHashMap<u64, u64>,
    /// How each part showed in the last frame, and in the last of an instant before that one's.
    shown: FxHashMap<(u64, &'static str), Shown>,
    going: Vec<Going>,
    drawn: Vec<LeftBehind>,
    /// When the last that went without having shown would have been gone.
    #[cfg(any(test, feature = "test-support"))]
    unseen_until: Option<Instant>,
}

impl Departures {
    /// None of what is fading can be painted again: what it was drawn with has gone.
    pub(crate) fn forget(&mut self) {
        self.going.clear();
        self.drawn.clear();
    }
}

/// `child`, which goes as `how` says once it is no longer painted. The parts of one thing are `of` it: they go together.
pub fn leaving(of: impl Into<ElementId>, how: Leaves, child: impl IntoElement) -> Leaving {
    Leaving {
        of: of.into(),
        how,
        child: child.into_any_element(),
    }
}

/// See [`leaving`].
pub struct Leaving {
    of: ElementId,
    how: Leaves,
    child: AnyElement,
}

impl Element for Leaving {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut of = std::hash::DefaultHasher::new();
        self.of.hash(&mut of);
        let images = window.next_frame.painted_images.len();
        window.next_frame.scene.start_leaving();
        self.child.paint(window, cx);
        let images = window.next_frame.painted_images[images..].to_vec();
        window.next_frame.scene.end_leaving(Rc::new(LeavingMark {
            of: of.finish(),
            how: self.how.clone(),
            bounds,
            images,
        }));
    }
}

impl Window {
    /// The copies the last frame drew of parts that have gone ([`leaving`]).
    pub fn left_behind(&self) -> &[LeftBehind] {
        &self.departures.drawn
    }

    /// Whether a part that went before any frame showed it is still on its way, as far as a page knows, which fades a copy of it
    /// that nobody sees: for a test that waits for what a page waits for.
    #[cfg(any(test, feature = "test-support"))]
    pub fn leaves_unseen(&self, now: Instant) -> bool {
        (self.departures.unseen_until).is_some_and(|until| now < until)
    }

    /// Whether what is drawn over the window at `priority` has to be told apart from a copy that fades under it: where one
    /// that leaves a copy may go from over another that stays.
    pub(crate) fn may_leave_under(&self) -> bool {
        let marks = self.rendered_frame.scene.leaving();
        let mut others = marks.iter().map(|(mark, _)| mark.of);
        let first = others.next();
        !self.departures.going.is_empty() || others.any(|other| Some(other) != first)
    }

    /// A frame's parts are about to be painted.
    pub(crate) fn begin_leaving(&mut self) {
        self.departures.drawn.clear();
        for one in &mut self.departures.going {
            one.painted = false;
        }
    }

    /// The least priority of what leaves a copy, there or going.
    pub(crate) fn least_leaving(&self) -> usize {
        let was = self.rendered_frame.scene.leaving().iter();
        let marks = was
            .map(|(mark, _)| mark)
            .chain(self.departures.going.iter().map(|one| &one.mark));
        marks
            .map(|mark| mark.how.priority)
            .min()
            .unwrap_or(usize::MAX)
    }

    /// Paints what is left of what the last frame had at a priority below `below`, all of that being painted.
    pub(crate) fn paint_left_behind(&mut self, below: Option<usize>, cx: &mut App) {
        let gone_from = |mark: &LeavingMark| below.is_none_or(|below| mark.how.priority < below);
        let now = cx.background_executor().now();
        let Departures {
            came,
            here,
            shown,
            going,
            #[cfg(any(test, feature = "test-support"))]
            unseen_until,
            ..
        } = &mut self.departures;
        let live: FxHashSet<u64> = (self.next_frame.scene.leaving().iter())
            .map(|(mark, _)| mark.of)
            .collect();
        for (mark, _) in self.next_frame.scene.leaving() {
            here.entry(mark.of).or_insert_with(|| {
                // It takes the place of what is fading.
                going.clear();
                *came += 1;
                *came
            });
        }
        for (mark, _) in self.next_frame.scene.leaving() {
            let shows = mark.how.shows;
            let shown = shown.entry((mark.of, mark.how.part)).or_insert(Shown {
                at: now,
                now: shows,
                before: None,
            });
            if shown.at != now {
                shown.before = Some((shown.at, shown.now));
                shown.at = now;
            }
            shown.now = shows;
        }
        let was = &self.rendered_frame.scene;
        let mut left: SmallVec<[u64; 2]> = SmallVec::new();
        for (mark, range) in was.leaving() {
            if live.contains(&mark.of) || !gone_from(mark) {
                continue;
            }
            let Some(since) = here.get(&mark.of) else {
                continue;
            };
            let replaced = here
                .iter()
                .any(|(other, came)| came > since && live.contains(other));
            // One painted at this very instant never showed so: it goes from what the frame just before it showed, and where
            // it came at this instant it never showed at all.
            let (from, seen) = match shown.remove(&(mark.of, mark.how.part)) {
                Some(shown) if shown.at == now => match shown.before {
                    Some((at, showed)) if now.saturating_duration_since(at) <= FRAME => {
                        (showed, true)
                    }
                    before => (mark.how.shows, before.is_some()),
                },
                _ => (mark.how.shows, true),
            };
            #[cfg(any(test, feature = "test-support"))]
            if !replaced && !seen {
                *unseen_until = Some(now + mark.how.lasts);
            }
            let from = match &mark.how.moved_by {
                Some(motion) => {
                    let (pose, (opacity, scale)) = (motion.shown(), mark.how.shows);
                    (opacity * pose.opacity, scale * pose.scale.x)
                }
                None => from,
            };
            if !replaced && seen {
                let motion = mark.how.by_scene.then(|| {
                    let how = mark.how.clone();
                    LoopMotion::once(how.lasts, now, move |passed| {
                        let at = Going::at(&how, from, passed);
                        let (opacity, scale) = Going::of_painted(&how, at);
                        LoopPose {
                            opacity,
                            scale: Point::new(scale, scale),
                            ..LoopPose::default()
                        }
                    })
                });
                going.push(Going {
                    from,
                    mark: mark.clone(),
                    still: was.still(range.clone()),
                    since: now,
                    painted: false,
                    motion,
                });
            }
            left.push(mark.of);
        }
        for of in left {
            here.remove(&of);
            shown.retain(|(shown, _), _| *shown != of);
        }
        if going.is_empty() {
            return;
        }

        let scale_factor = self.scale_factor();
        let mut going = std::mem::take(&mut self.departures.going);
        going.retain(|one| now.saturating_duration_since(one.since) < one.mark.how.lasts);
        for one in (going.iter_mut()).filter(|one| !one.painted && gone_from(&one.mark)) {
            one.painted = true;
            let how = &one.mark.how;
            let passed = now.saturating_duration_since(one.since);
            let passed = passed.as_secs_f32() / how.lasts.as_secs_f32();
            let (opacity, scale) = Going::at(how, one.from, passed);
            let bounds = one.mark.bounds.scale(scale_factor);
            let middle = bounds.center();
            if let Some(motion) = &one.motion {
                let window = self.viewport_size.scale(scale_factor);
                let painted = PaintedLoop {
                    motion: motion.clone(),
                    bounds,
                    origin: middle,
                    scale: scale_factor,
                    mask: Bounds::new(Point::default(), window),
                    loose: Bounds::new(Point::default(), window),
                    corners: None,
                };
                // What the scene can't move is drawn anew from the next frame on.
                if !self.next_frame.scene.move_still(&one.still, painted) {
                    one.motion = None;
                }
            } else {
                let (opacity, scale) = Going::of_painted(how, (opacity, scale));
                self.next_frame
                    .scene
                    .paint_still(&one.still, opacity, about(middle, scale));
            }
            self.next_frame
                .painted_images
                .extend_from_slice(&one.mark.images);
            self.departures.drawn.push(LeftBehind {
                about: how.about.clone(),
                bounds: one.mark.bounds,
                opacity,
                scale,
            });
        }
        self.departures.going = going;
    }

    /// Has another frame drawn while a copy is left, of what the last one drew.
    pub(crate) fn go_on_leaving(&mut self) {
        if self.departures.going.iter().any(|one| one.motion.is_none()) {
            self.on_next_frame(|window, _| window.draw_what_changed());
        }
    }
}

/// `scale` about `middle`.
fn about(middle: Point<ScaledPixels>, scale: f32) -> Option<TransformationMatrix> {
    (scale != 1.).then(|| {
        let back = Point::new(ScaledPixels(-middle.x.0), ScaledPixels(-middle.y.0));
        TransformationMatrix::unit()
            .translate(middle)
            .scale(size(scale, scale))
            .translate(back)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        self as gpui, Context, Hsla, ParentElement, Render, Styled, TestAppContext,
        VisualTestContext, deferred, div, kept, px, rgb,
    };
    use std::cell::{Cell, RefCell};

    const LASTS: Duration = Duration::from_millis(100);
    const MODAL: usize = 40;

    /// A page, a modal for each colour asked for, and what is over them all.
    struct Page {
        modals: Rc<RefCell<Vec<u32>>>,
        drawn: Rc<Cell<usize>>,
        modals_drawn: Rc<Cell<usize>>,
    }

    thread_local! {
        static BY_SCENE: Cell<bool> = const { Cell::new(false) };
    }

    fn how() -> Leaves {
        Leaves {
            lasts: LASTS,
            eases: |passed| passed,
            part: "box",
            shows: (1., 1.),
            moved_by: None,
            by_scene: BY_SCENE.get(),
            shrinks_to: 0.5,
            priority: MODAL,
            about: Rc::new(()),
        }
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (drawn, modals_drawn) = (self.drawn.clone(), self.modals_drawn.clone());
            let page = kept("page", (), move |_, _: &mut App| {
                drawn.set(drawn.get() + 1);
                div().size(px(50.)).bg(rgb(0x111111))
            });
            let modals = self.modals.borrow().clone();
            let over = kept("modals", modals.clone(), move |_, _: &mut App| {
                modals_drawn.set(modals_drawn.get() + 1);
                div().children(modals.iter().map(|colour| {
                    let modal = div().absolute().top_0().left_0().size(px(100.));
                    let modal = leaving(*colour as usize, how(), modal.bg(rgb(*colour)));
                    deferred(modal).with_priority(MODAL)
                }))
            });
            let above = div().absolute().top_0().left_0().size(px(10.));
            div()
                .size_full()
                .child(page)
                .child(over)
                .child(deferred(above.bg(rgb(0x00ff00))).with_priority(MODAL + 1))
        }
    }

    struct Asked {
        modals: Rc<RefCell<Vec<u32>>>,
        drawn: Rc<Cell<usize>>,
        modals_drawn: Rc<Cell<usize>>,
    }

    fn page<'a>(modals: &[u32], cx: &'a mut TestAppContext) -> (Asked, &'a mut VisualTestContext) {
        let asked = Asked {
            modals: Rc::new(RefCell::new(modals.to_vec())),
            drawn: Rc::default(),
            modals_drawn: Rc::default(),
        };
        let (modals, drawn, modals_drawn) = (
            asked.modals.clone(),
            asked.drawn.clone(),
            asked.modals_drawn.clone(),
        );
        let (_, cx) = cx.add_window_view(|_, _| Page {
            modals,
            drawn,
            modals_drawn,
        });
        cx.run_until_parked();
        // What it opened with is seen, a frame long.
        after(Duration::from_millis(16), cx);
        (asked, cx)
    }

    /// The page asks for these from now on.
    fn ask(asked: &Asked, modals: &[u32], cx: &mut VisualTestContext) {
        *asked.modals.borrow_mut() = modals.to_vec();
        cx.update(|window, cx| {
            window.draw_what_changed();
            window.draw(cx).clear(cx);
        });
    }

    fn after(by: Duration, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(by);
        cx.update(|window, cx| {
            window.draw_what_changed();
            window.draw(cx).clear(cx);
        });
    }

    /// Each box of these colours the frame drew, from the lowest: its colour, how opaque it is and how wide.
    fn boxes(cx: &mut VisualTestContext) -> Vec<(u32, f32, f32)> {
        let colours = [0x111111, 0xff0000, 0x0000ff, 0x00ff00];
        cx.update(|window, _| {
            let quads = window.rendered_frame.scene.quads.iter();
            let drawn = quads.filter_map(|quad| {
                let solid = quad.background.as_solid()?;
                let of = colours.into_iter().find(|colour| {
                    let whole = Hsla::from(rgb(*colour));
                    (Hsla { a: 1., ..solid }) == whole
                })?;
                Some((
                    of,
                    solid.a,
                    quad.bounds.size.width.0 / window.scale_factor(),
                ))
            });
            drawn.collect()
        })
    }

    /// One asked for and taken away before any frame of it was seen was never there, as on a page: nothing of it fades.
    #[gpui::test]
    fn what_was_never_shown_leaves_nothing(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[], cx);
        ask(&asked, &[0xff0000], cx);
        ask(&asked, &[], cx);
        let red = |cx: &mut VisualTestContext| boxes(cx).iter().any(|(of, ..)| *of == 0xff0000);
        assert!(!red(cx));
        // A frame later it was.
        ask(&asked, &[0xff0000], cx);
        after(Duration::from_millis(16), cx);
        ask(&asked, &[], cx);
        assert!(red(cx));
    }

    #[gpui::test]
    fn what_goes_fades_under_what_is_over_it_and_then_is_gone(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[0xff0000], cx);
        assert_eq!(cx.update(|window, _| window.left_behind().len()), 0);
        ask(&asked, &[], cx);
        after(LASTS / 2, cx);
        let drawn = boxes(cx);
        assert_eq!(drawn.len(), 3, "{drawn:?}");
        assert_eq!(
            (drawn[0].0, drawn[1].0, drawn[2].0),
            (0x111111, 0xff0000, 0x00ff00)
        );
        assert!((drawn[1].1 - 0.5).abs() < 0.01, "half as opaque: {drawn:?}");
        assert!(
            (drawn[1].2 - 75.).abs() < 0.5,
            "half as far to its size: {drawn:?}"
        );
        after(LASTS / 2, cx);
        assert_eq!(boxes(cx).len(), 2);
        assert_eq!(cx.update(|window, _| window.left_behind().len()), 0);
    }

    /// Faded by the scene, it goes as it does drawn anew for each frame, and the window is drawn for its end alone.
    #[gpui::test]
    fn the_scene_fades_what_goes(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[0xff0000], cx);
        ask(&asked, &[0x0000ff], cx);
        BY_SCENE.set(true);
        ask(&asked, &[], cx);
        ask(&asked, &[0xff0000], cx);
        after(Duration::from_millis(16), cx);
        ask(&asked, &[], cx);
        let shows = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                let drew = window.invalidator.is_dirty();
                if drew {
                    window.draw(cx).clear(cx);
                }
                window.advance_scene(cx);
                drew
            })
        };
        assert!(!shows(cx));
        for eighths in 1..8 {
            cx.executor().advance_clock(LASTS / 8);
            assert!(!shows(cx), "drawn {eighths} eighths on");
            let drawn = boxes(cx);
            let left = 1. - eighths as f32 / 8.;
            let (of, opacity, wide) = drawn[1];
            assert_eq!((of, drawn.len()), (0xff0000, 3), "{drawn:?}");
            assert!((opacity - left).abs() < 0.01, "{drawn:?}");
            assert!((wide - 50. - 50. * left).abs() < 0.5, "{drawn:?}");
        }
        cx.executor().advance_clock(LASTS / 8);
        // Shown gone, and then let go of.
        assert!(!shows(cx) && shows(cx) && !shows(cx));
        assert!(cx.update(|window, _| window.departures.going.is_empty()));
        assert_eq!(boxes(cx).len(), 2);
        BY_SCENE.set(false);
    }

    /// Neither what is under it nor its place is drawn for it, and it isn't drawn for ever.
    #[gpui::test]
    fn a_frame_it_fades_in_draws_nothing_else_anew(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[0xff0000], cx);
        ask(&asked, &[], cx);
        let before = (asked.drawn.get(), asked.modals_drawn.get());
        for _ in 0..4 {
            after(LASTS / 8, cx);
            assert_eq!(cx.update(|window, _| window.left_behind().len()), 1);
        }
        assert_eq!((asked.drawn.get(), asked.modals_drawn.get()), before);
        after(LASTS, cx);
        assert!(cx.update(|window, _| window.departures.going.is_empty()));
    }

    /// A frame it is copied into, and not drawn in, still has it.
    #[gpui::test]
    fn one_copied_from_the_last_frame_has_not_gone(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[0xff0000], cx);
        let before = asked.modals_drawn.get();
        for _ in 0..3 {
            after(LASTS / 8, cx);
            assert_eq!(cx.update(|window, _| window.left_behind().len()), 0);
        }
        assert_eq!(asked.modals_drawn.get(), before, "it was copied");
        ask(&asked, &[], cx);
        assert_eq!(cx.update(|window, _| window.left_behind().len()), 1);
    }

    #[gpui::test]
    fn one_that_goes_from_over_another_fades_under_it(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[0xff0000, 0x0000ff], cx);
        ask(&asked, &[0xff0000], cx);
        after(LASTS / 2, cx);
        let order: Vec<u32> = boxes(cx).into_iter().map(|(colour, ..)| colour).collect();
        assert_eq!(order, [0x111111, 0x0000ff, 0xff0000, 0x00ff00]);
    }

    #[gpui::test]
    fn one_that_comes_takes_the_place_of_what_is_going(cx: &mut TestAppContext) {
        let (asked, cx) = page(&[0xff0000], cx);
        ask(&asked, &[], cx);
        after(LASTS / 4, cx);
        ask(&asked, &[0x0000ff], cx);
        let order: Vec<u32> = boxes(cx).into_iter().map(|(colour, ..)| colour).collect();
        assert_eq!(order, [0x111111, 0x0000ff, 0x00ff00]);
        // And one that goes under one that came after it, which stays, goes at once.
        ask(&asked, &[0x0000ff, 0xff0000], cx);
        ask(&asked, &[0xff0000], cx);
        assert_eq!(cx.update(|window, _| window.left_behind().len()), 0);
    }
}
