use crate::dispatcher::{MainQueue, main_queue};
use gpui::DisplayTime;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Sel},
    sel,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes};
pub use objc2_quartz_core::CADisplayLink;
use objc2_quartz_core::{CACurrentMediaTime, CAFrameRateRange};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

/// An instant of Core Animation's clock on Rust's own: both count the machine's uptime, from another start.
pub fn instant_of(media_time: f64) -> Option<Instant> {
    let (now, media_now) = (Instant::now(), CACurrentMediaTime());
    let ahead = media_time - media_now;
    let far = Duration::try_from_secs_f64(ahead.abs()).ok()?;
    match ahead >= 0. {
        true => now.checked_add(far),
        false => now.checked_sub(far),
    }
}

/// What a window asks of a display that shows up to `most` frames a second, and may show fewer: all of them, while it asks
/// for any, and no fewer than two in three. Left to itself such a display goes by what it takes the content to need, which
/// falls while something moves that no hand does. One of 60 or fewer has no other rate to go by.
fn rates_of(most: f32) -> Option<(f32, f32, f32)> {
    (most.is_finite() && most > 60.).then(|| ((most * 2. / 3.).floor(), most, most))
}

/// When what is drawn at this tick shows, as the link says it.
fn display_time_of(link: &CADisplayLink) -> Option<DisplayTime> {
    let (last, target) = (link.timestamp(), link.targetTimestamp());
    // A display whose rate varies says how long it shows this frame by the two; one that says nothing of it, its own.
    let every = if target > last {
        target - last
    } else {
        link.duration()
    };
    Some(DisplayTime {
        at: instant_of(target)?,
        every: Duration::try_from_secs_f64(every)
            .ok()
            .filter(|every| !every.is_zero())?,
    })
}

struct DisplayLinkTargetIvars {
    callback: Box<dyn Fn(&CADisplayLink)>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DisplayLinkTargetIvars]
    struct DisplayLinkTarget;

    unsafe impl NSObjectProtocol for DisplayLinkTarget {}

    impl DisplayLinkTarget {
        #[unsafe(method(displayLinkFired:))]
        fn display_link_fired(&self, link: &CADisplayLink) {
            // The callback may drop its `DisplayLink`, which calls `invalidate`
            // and releases the link's strong reference to `self`.
            let target = self.retain();
            (target.ivars().callback)(link);
        }
    }
);

impl DisplayLinkTarget {
    fn new(
        main_thread: MainThreadMarker,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(DisplayLinkTargetIvars {
            callback: Box::new(callback),
        });
        // SAFETY: `NSObject`'s `init` is its designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// A main-run-loop `CADisplayLink` shared across Apple platforms (macOS 14+ and
/// iOS/iPadOS).
///
/// Unlike `CAMetalDisplayLink`, `CADisplayLink` only paces frames: the renderer
/// acquires drawables from `CAMetalLayer` and presents them immediately instead
/// of queuing them for a `targetPresentationTimestamp` several refreshes ahead.
pub struct DisplayLink {
    link: Retained<CADisplayLink>,
    target: Retained<DisplayLinkTarget>,
    invalidated: Cell<bool>,
    /// The most frames a second its display shows, as last said; nothing where it wasn't.
    most: Cell<Option<f32>>,
    _main_thread: MainThreadMarker,
}

impl DisplayLink {
    /// Starts delivering vsync ticks on the main run loop in common modes using
    /// the `CADisplayLink` returned by `create(target, selector)`.
    pub fn new(
        main_thread: MainThreadMarker,
        create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Self {
        Self::build(main_thread, false, create, callback)
    }

    /// Creates a `CADisplayLink` registered on the main run loop in common
    /// modes, initially paused until [`Self::set_paused`] resumes it.
    pub fn new_paused(
        main_thread: MainThreadMarker,
        create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Self {
        Self::build(main_thread, true, create, callback)
    }

    fn build(
        main_thread: MainThreadMarker,
        paused: bool,
        create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Self {
        let target = DisplayLinkTarget::new(main_thread, callback);
        let link = Self::attach(&target, paused, create);
        Self {
            link,
            target,
            invalidated: Cell::new(false),
            most: Cell::new(None),
            _main_thread: main_thread,
        }
    }

    fn attach(
        target: &DisplayLinkTarget,
        paused: bool,
        create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>,
    ) -> Retained<CADisplayLink> {
        let link = create(target, sel!(displayLinkFired:));
        link.setPaused(paused);
        // SAFETY: `DisplayLinkTarget` is main-thread-only, so this runs on the
        // main thread, and the main run loop outlives the link.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        link
    }

    /// Replaces the `CADisplayLink` with a new one from `create`, keeping the
    /// callback and paused state. Does nothing once invalidated.
    pub fn recreate(&mut self, create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>) {
        if self.is_invalidated() {
            return;
        }
        let paused = self.is_paused();
        self.link.invalidate();
        self.link = Self::attach(&self.target, paused, create);
        if let Some(most) = self.most.take() {
            self.shows_up_to(most);
        }
    }

    /// Its display shows up to `most` frames a second: it ticks at that rate while it isn't paused.
    pub fn shows_up_to(&self, most: f32) {
        if self.is_invalidated() || self.most.replace(Some(most)) == Some(most) {
            return;
        }
        // Nothing is asked of one that has but its own, as of a link just made.
        let (least, most, wanted) = rates_of(most).unwrap_or_default();
        self.link
            .setPreferredFrameRateRange(CAFrameRateRange::new(least, most, wanted));
    }

    /// Starts delivering vsync ticks for the main display on iOS/iPadOS.
    #[cfg(target_os = "ios")]
    pub fn for_main_display(
        main_thread: MainThreadMarker,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Self {
        Self::new(
            main_thread,
            |target, selector| {
                // SAFETY: `DisplayLink::new` supplies a target implementing `selector`.
                unsafe { CADisplayLink::displayLinkWithTarget_selector(target, selector) }
            },
            callback,
        )
    }

    pub fn set_paused(&self, paused: bool) {
        self.link.setPaused(paused);
    }

    pub fn is_paused(&self) -> bool {
        self.link.isPaused()
    }

    pub fn invalidate(&self) {
        if !self.invalidated.replace(true) {
            self.link.invalidate();
        }
    }

    pub fn is_invalidated(&self) -> bool {
        self.invalidated.get()
    }
}

impl Drop for DisplayLink {
    fn drop(&mut self) {
        self.invalidate();
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DisplayLinkDebugState {
    pub attached: bool,
    pub active: bool,
    pub paused: bool,
    pub woken: bool,
}

#[derive(Default)]
struct FrameDemand {
    /// Whether the owner currently permits display-link ticks (e.g. visible and
    /// not inside a synchronous transaction draw).
    active: Cell<bool>,
    /// Whether GPUI asked for a frame since the current tick began.
    woken: Cell<bool>,
    /// Whether GPUI has presented since the previous tick began.
    presented: Cell<bool>,
}

impl FrameDemand {
    fn stop(&self) {
        self.active.set(false);
        self.presented.set(false);
    }

    fn wake(&self) -> bool {
        self.woken.set(true);
        self.active.get()
    }

    fn can_draw_early(&self) -> bool {
        self.active.get() && !self.presented.get()
    }

    fn begin_frame(&self) {
        self.woken.set(false);
        self.presented.set(false);
    }

    fn should_pause_after_frame(&self) -> bool {
        !self.presented.get() && !self.woken.get()
    }
}

/// Whether the next frame is the display link's to draw, or first the turn of what waits in the main queue.
///
/// AppKit's run loop goes round once for each source it answers, and looks at the display link before the main queue
/// each time. Where a frame takes as long as the display shows it, as one that waits for a drawable does, the link has
/// fired again by then, and nothing given to the main queue runs for as long as frames follow each other: no task, no
/// timer, no word from the runtime. So a frame that finds the queue where the last one left it goes to its end.
#[derive(Default)]
struct FrameTurns {
    /// How much the main queue had run as the last tick came.
    ran: Cell<usize>,
    /// Whether a frame is at the end of the main queue.
    handed: Cell<bool>,
    /// Whether the main queue doesn't run at all, as under a panel run from one of its own: a frame waits for none then.
    stuck: Cell<bool>,
}

impl FrameTurns {
    /// Whether this tick's frame goes to the end of the main queue.
    fn hands_over(&self, queue: MainQueue) -> bool {
        let moved = self.ran.replace(queue.ran) != queue.ran;
        let in_vain = self.handed.replace(false) && !moved;
        self.stuck.set(!moved && (in_vain || self.stuck.get()));
        let hands = queue.waits && !moved && !self.stuck.get();
        self.handed.set(hands);
        hands
    }

    /// Whether the frame that was handed over is still to be drawn.
    fn take_handed(&self) -> bool {
        self.handed.replace(false)
    }
}

/// Demand-driven `CADisplayLink` frame state shared with GPUI's frame waker so
/// that waking a paused link does not need to acquire a platform window lock.
///
/// The link pauses after any tick in which GPUI neither presented nor asked for
/// another frame, so an idle window receives no callbacks.
pub struct DisplayLinkFrames {
    link: RefCell<DisplayLink>,
    demand: FrameDemand,
    turns: FrameTurns,
    /// When the display shows what was asked for by the last tick.
    shows: Rc<Cell<Option<DisplayTime>>>,
}

impl DisplayLinkFrames {
    pub fn new(
        main_thread: MainThreadMarker,
        create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>,
        callback: impl Fn() + 'static,
    ) -> Self {
        let shows = Rc::new(Cell::new(None));
        let ticked = shows.clone();
        let tick = move |link: &CADisplayLink| {
            ticked.set(display_time_of(link));
            callback();
        };
        Self {
            link: RefCell::new(DisplayLink::new_paused(main_thread, create, tick)),
            demand: FrameDemand::default(),
            turns: FrameTurns::default(),
            shows,
        }
    }

    /// When the display shows its frames, by its last tick.
    pub fn shows(&self) -> Option<DisplayTime> {
        self.shows.get()
    }

    /// Whether this tick's frame is to be drawn at the end of the main queue, since what waits there had no turn since
    /// the last one. The caller puts it there, and asks [`Self::take_handed`] once it comes up.
    pub fn hands_over(&self) -> bool {
        self.turns.hands_over(main_queue())
    }

    /// Whether the frame put at the end of the main queue is still to be drawn there.
    pub fn take_handed(&self) -> bool {
        self.turns.take_handed() && self.demand.active.get()
    }

    /// Its display shows up to `most` frames a second ([`DisplayLink::shows_up_to`]).
    pub fn shows_up_to(&self, most: f32) {
        self.link.borrow().shows_up_to(most);
    }

    pub fn resume(&self) {
        self.demand.active.set(true);
        self.link.borrow().set_paused(false);
    }

    pub fn stop(&self) {
        self.demand.stop();
        self.link.borrow().set_paused(true);
    }

    pub fn invalidate(&self) {
        self.demand.stop();
        self.link.borrow().invalidate();
    }

    /// Replaces the `CADisplayLink` with a new one from `create`, keeping the
    /// frame demand and paused state.
    pub fn rebuild(&self, create: impl FnOnce(&AnyObject, Sel) -> Retained<CADisplayLink>) {
        self.link.borrow_mut().recreate(create);
    }

    pub fn wake(&self) {
        if self.demand.wake() {
            self.link.borrow().set_paused(false);
        }
    }

    pub fn has_pending_wake(&self) -> bool {
        self.demand.woken.get()
    }

    pub fn clear_pending_wake(&self) {
        self.demand.woken.set(false);
    }

    pub fn did_present(&self) {
        self.demand.presented.set(true);
    }

    /// Whether an input-triggered draw can present immediately without
    /// presenting more than once in the current refresh interval.
    pub fn can_draw_early(&self) -> bool {
        self.demand.can_draw_early()
    }

    pub fn begin_frame(&self) {
        self.demand.begin_frame();
    }

    /// Ends a tick, pausing the link if GPUI neither presented nor asked for
    /// another frame while it ran. Returns whether it paused.
    pub fn end_frame(&self) -> bool {
        let pause = self.demand.should_pause_after_frame();
        if pause {
            self.link.borrow().set_paused(true);
        }
        pause
    }

    pub fn debug_state(&self) -> DisplayLinkDebugState {
        DisplayLinkDebugState {
            attached: !self.link.borrow().is_invalidated(),
            active: self.demand.active.get(),
            paused: self.link.borrow().is_paused(),
            woken: self.demand.woken.get(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_of_more_than_60_is_asked_for_all_it_can_show() {
        assert_eq!(rates_of(120.), Some((80., 120., 120.)));
        assert_eq!(rates_of(144.), Some((96., 144., 144.)));
        for most in [60., 50., 0., f32::NAN] {
            assert_eq!(rates_of(most), None, "it has but its own");
        }
    }

    #[test]
    fn frames_pause_only_when_gpui_neither_presents_nor_asks_again() {
        let demand = FrameDemand::default();

        demand.begin_frame();
        demand.presented.set(true);
        assert!(
            !demand.should_pause_after_frame(),
            "a frame that presented keeps the link running"
        );

        demand.begin_frame();
        demand.wake();
        assert!(
            !demand.should_pause_after_frame(),
            "a wake during the tick, like a throttled frame's retry, keeps it running"
        );

        demand.wake();
        demand.begin_frame();
        assert!(
            demand.should_pause_after_frame(),
            "a wake before the tick was served by it"
        );

        demand.presented.set(true);
        demand.begin_frame();
        assert!(
            demand.should_pause_after_frame(),
            "a present before the tick, like an input-driven frame, was not this tick's"
        );

        demand.begin_frame();
        assert!(
            demand.should_pause_after_frame(),
            "an idle tick pauses the link"
        );
    }

    #[test]
    fn a_frame_goes_after_what_waits_in_the_main_queue_every_other_time_at_most() {
        let turns = FrameTurns::default();
        let queue = |waits, ran| MainQueue { waits, ran };
        assert!(
            !turns.hands_over(queue(true, 3)),
            "it ran since the last tick"
        );
        assert!(turns.hands_over(queue(true, 3)), "it had no turn since");
        assert!(turns.take_handed(), "drawn at the queue's end");
        assert!(!turns.take_handed(), "and once");
        assert!(!turns.hands_over(queue(true, 5)), "what waited has run");
        assert!(!turns.hands_over(queue(false, 5)), "nothing waits");
    }

    #[test]
    fn a_main_queue_that_does_not_run_stops_no_frame() {
        let turns = FrameTurns::default();
        let stuck = MainQueue {
            waits: true,
            ran: 0,
        };
        assert!(turns.hands_over(stuck));
        for _ in 0..3 {
            assert!(!turns.hands_over(stuck), "drawn by the tick");
            assert!(!turns.take_handed(), "and by the queue no more");
        }
        let moves = MainQueue {
            waits: true,
            ran: 1,
        };
        assert!(!turns.hands_over(moves));
        assert!(
            turns.hands_over(moves),
            "it runs again, and is waited for again"
        );
    }

    #[test]
    fn early_draws_cap_at_one_present_until_next_tick() {
        let demand = FrameDemand::default();
        assert!(
            !demand.can_draw_early(),
            "an inactive link does not draw early"
        );

        demand.active.set(true);
        assert!(
            demand.can_draw_early(),
            "idle active window draws the first keypress immediately"
        );

        demand.presented.set(true);
        assert!(
            !demand.can_draw_early(),
            "a second keypress before vsync waits for the display-link tick"
        );

        demand.begin_frame();
        assert!(
            demand.can_draw_early(),
            "the next vsync tick re-allows an early draw once idle"
        );

        demand.presented.set(true);
        demand.stop();
        assert!(!demand.can_draw_early());
        demand.active.set(true);
        assert!(
            demand.can_draw_early(),
            "stopping resets the presented flag"
        );
    }
}
