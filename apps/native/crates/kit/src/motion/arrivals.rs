//! What lands in a thread comes in (`lib/motion/arrivals.ts`; DESIGN.md, Motion): a reply, a round, a card, the
//! person's own message. Each item added straight into a place for arrivals (the thread, a turn, a round) rises a
//! little into its place as it fades in. Not what the thread is drawn with: nothing arrives in its first moments on
//! screen, while it is hidden, when many come at once (another thread, earlier messages), where one thing takes
//! another's place (a placeholder, by what it held), or where the item comes in by an animation of its own. With
//! reduced motion it only fades. Words streaming into a message aren't added there, so they stay still.
//!
//! The web watches the page for elements added (a `MutationObserver` on `data-arrivals`); a GPUI part knows what it
//! draws, so it says it: each frame, the places it draws and the keys of what each holds ([`Place`]), before it makes
//! them, and draws each item [`moved`](super::moved) by what [`Arriving::of`] says. A frame's places are the web's
//! one batch of changes.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use gpui_kit::{App, ElementId, SharedString, Window};

use super::{ENTER, FADE, Timing, Transform};

/// What is drawn as it opens is the thread, not an arrival.
const OPENING: Duration = Duration::from_millis(400);
/// More than this many at once is the thread drawn afresh.
pub const FRESH: usize = 6;
/// How far below its place an arrival starts, in px.
const RISE: f32 = 6.;

/// A place for arrivals, as it is drawn this frame: its key, and its items' keys in order, each with whether it comes
/// in quietly (it was there all along, drawn again as it comes into view, or it comes in by an animation of its own).
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub key: SharedString,
    pub items: Vec<(SharedString, bool)>,
}

impl Place {
    pub fn new(key: impl Into<SharedString>) -> Place {
        Place {
            key: key.into(),
            items: Vec::new(),
        }
    }

    /// An item it holds, which may arrive.
    pub fn item(mut self, key: impl Into<SharedString>) -> Place {
        self.items.push((key.into(), false));
        self
    }

    /// An item it holds that comes in quietly.
    pub fn quiet(mut self, key: impl Into<SharedString>) -> Place {
        self.items.push((key.into(), true));
        self
    }
}

/// What a thread keeps between frames: when it first drew, each place's items as it last drew them, and the arrivals
/// under way, from when and how.
struct Watching {
    opened: Instant,
    places: HashMap<SharedString, HashSet<SharedString>>,
    arriving: HashMap<SharedString, (Instant, bool)>,
}

thread_local! {
    /// When the thread whose blocks are being made was opened, for the places within them.
    static OPENED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Makes what is in a thread opened at `opened`: a place in it, made as its turn came, brings in what lands there from then
/// on, and one that was there as it opened from its first moments on, as the web has one clock for all of a thread.
pub fn within<R>(opened: Option<Instant>, make: impl FnOnce() -> R) -> R {
    let was = OPENED.replace(opened);
    let made = make();
    OPENED.set(was);
    made
}

/// Whether a thread opened at `opened` still opens: what it is drawn with then doesn't arrive.
pub fn opening(opened: Instant, now: Instant) -> bool {
    now.saturating_duration_since(opened) < OPENING
}

/// This frame's arrivals in a thread: how each item is drawn.
pub struct Arriving {
    now: Instant,
    arriving: HashMap<SharedString, (Instant, bool)>,
}

impl Arriving {
    /// How the item `key` is drawn now: rising into its place and fading in while it arrives, where it is otherwise.
    pub fn of(&self, key: &str) -> Transform {
        let Some((since, reduced)) = self.arriving.get(key) else {
            return Transform::NONE;
        };
        arrival(*reduced, self.now.saturating_duration_since(*since))
    }

    /// Whether anything is arriving.
    pub fn any(&self) -> bool {
        !self.arriving.is_empty()
    }
}

/// An arrival `elapsed` after it began: from 6 px below and transparent, to its place, over `--enter` on `--ease-out`;
/// with reduced motion a fade alone, over `--exit`'s time on a straight line.
pub fn arrival(reduced: bool, elapsed: Duration) -> Transform {
    let timing: Timing = if reduced { FADE } else { ENTER };
    let progress = timing.progress(elapsed);
    let from = Transform {
        dy: if reduced { 0. } else { RISE },
        opacity: 0.,
        ..Transform::NONE
    };
    from.mix(&Transform::NONE, progress)
}

/// The arrivals in the thread `id`, whose places are drawn this frame as `places` (`useArrivals`); `shown` is whether
/// the thread shows at all. Call it as the thread renders, before it makes its items.
pub fn arrivals(
    id: impl Into<ElementId>,
    places: &[Place],
    shown: bool,
    window: &mut Window,
    cx: &mut App,
) -> Arriving {
    let now = cx.background_executor().now();
    let reduced = cx.reduce_motion();
    let opened = OPENED.get().unwrap_or(now);
    let state = window.use_keyed_state(id.into(), cx, |_, _| Watching {
        opened,
        places: HashMap::new(),
        arriving: HashMap::new(),
    });
    let arriving = state.update(cx, |it, _| {
        // Each place's newcomers, and whether something left it: one taking another's place doesn't arrive.
        let mut added = Vec::new();
        for place in places {
            let Some(before) = it.places.get(&place.key) else {
                continue;
            };
            let now_keys: HashSet<&SharedString> = place.items.iter().map(|(key, _)| key).collect();
            let replaced = before.iter().any(|key| !now_keys.contains(key));
            for (key, quiet) in &place.items {
                if !before.contains(key) {
                    added.push((key.clone(), *quiet || replaced));
                }
            }
        }
        if !opening(it.opened, now) && shown && added.len() <= FRESH {
            for (key, quiet) in added {
                if !quiet {
                    it.arriving.insert(key, (now, reduced));
                }
            }
        }
        it.places = places
            .iter()
            .map(|place| {
                let keys = place.items.iter().map(|(key, _)| key.clone()).collect();
                (place.key.clone(), keys)
            })
            .collect();
        // Those that have arrived, or are no longer drawn, are done.
        let drawn: HashSet<&SharedString> = places
            .iter()
            .flat_map(|place| place.items.iter().map(|(key, _)| key))
            .collect();
        it.arriving.retain(|key, (since, reduced)| {
            let timing = if *reduced { FADE } else { ENTER };
            drawn.contains(key) && !timing.done(now.saturating_duration_since(*since))
        });
        it.arriving.clone()
    });
    if !arriving.is_empty() {
        window.request_animation_frame();
    }
    Arriving { now, arriving }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, IntoElement, Render, TestAppContext, TestDispatcher, VisualTestContext, div,
    };

    use super::*;

    #[test]
    fn rises_and_fades_in_on_enter_or_only_fades() {
        let start = arrival(false, Duration::ZERO);
        assert_eq!((start.dy, start.opacity), (6., 0.));
        let partway = arrival(false, ENTER.duration / 2);
        assert!(partway.dy > 0. && partway.dy < 6.);
        assert_eq!(arrival(false, ENTER.duration), Transform::NONE);
        let fading = arrival(true, FADE.duration / 2);
        assert_eq!(fading.dy, 0.);
        assert!((fading.opacity - 0.5).abs() < 1e-6);
    }

    struct Thread {
        places: Vec<Place>,
        shown: bool,
        seen: Rc<RefCell<HashMap<String, Transform>>>,
    }

    impl Render for Thread {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let arriving = arrivals("thread", &self.places, self.shown, window, cx);
            let mut seen = self.seen.borrow_mut();
            seen.clear();
            for place in &self.places {
                for (key, _) in &place.items {
                    seen.insert(key.to_string(), arriving.of(key));
                }
            }
            div()
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    type Seen = Rc<RefCell<HashMap<String, Transform>>>;

    fn thread(
        places: Vec<Place>,
    ) -> (
        gpui_kit::Entity<Thread>,
        &'static mut VisualTestContext,
        Seen,
    ) {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        let seen: Seen = Rc::default();
        let (view, cx) = app.add_window_view(|_, _| Thread {
            places,
            shown: true,
            seen: seen.clone(),
        });
        frame(cx);
        (view, cx, seen)
    }

    fn draw(view: &gpui_kit::Entity<Thread>, places: Vec<Place>, cx: &mut VisualTestContext) {
        cx.update(|_, cx| view.update(cx, |it, _| it.places = places));
        frame(cx);
    }

    fn after(ms: u64, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        frame(cx);
    }

    #[test]
    fn brings_in_what_lands_after_the_thread_has_opened() {
        let (view, cx, seen) = thread(vec![Place::new("turn").item("a")]);
        // In its first moments, what lands is the thread being drawn.
        draw(&view, vec![Place::new("turn").item("a").item("b")], cx);
        assert_eq!(seen.borrow()["b"], Transform::NONE);
        after(500, cx);
        draw(
            &view,
            vec![Place::new("turn").item("a").item("b").item("c")],
            cx,
        );
        assert_eq!(seen.borrow()["c"].opacity, 0.);
        assert_eq!(seen.borrow()["c"].dy, 6.);
        after(100, cx);
        assert!(seen.borrow()["c"].opacity > 0.5);
        after(200, cx);
        assert_eq!(seen.borrow()["c"], Transform::NONE);
    }

    #[test]
    fn brings_in_nothing_drawn_afresh_replaced_quiet_or_hidden() {
        let (view, cx, seen) = thread(vec![Place::new("turn").item("a")]);
        after(500, cx);
        // Seven at once is another thread.
        let many = (0..7).fold(Place::new("turn").item("a"), |place, n| {
            place.item(format!("n{n}"))
        });
        draw(&view, vec![many], cx);
        assert!(seen.borrow().values().all(|one| *one == Transform::NONE));
        // A placeholder taken by what it held.
        draw(&view, vec![Place::new("turn").item("held")], cx);
        assert_eq!(seen.borrow()["held"], Transform::NONE);
        // Drawn again as it comes into view.
        draw(
            &view,
            vec![Place::new("turn").item("held").quiet("again")],
            cx,
        );
        assert_eq!(seen.borrow()["again"], Transform::NONE);
        // While the thread is hidden.
        cx.update(|_, cx| view.update(cx, |it, _| it.shown = false));
        draw(
            &view,
            vec![
                Place::new("turn")
                    .item("held")
                    .quiet("again")
                    .item("hidden"),
            ],
            cx,
        );
        assert_eq!(seen.borrow()["hidden"], Transform::NONE);
    }

    #[test]
    fn only_fades_with_less_motion() {
        let (view, cx, seen) = thread(vec![Place::new("turn").item("a")]);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        after(500, cx);
        draw(&view, vec![Place::new("turn").item("a").item("b")], cx);
        after(70, cx);
        let b = seen.borrow()["b"];
        assert_eq!(b.dy, 0.);
        assert!((b.opacity - 0.5).abs() < 0.01, "{}", b.opacity);
    }
}
