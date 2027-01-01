use crate::{ActivityGuard, App, PlatformDispatcher, PlatformScheduler};
#[cfg(not(target_family = "wasm"))]
use futures::channel::mpsc;
use futures::prelude::*;
use gpui_scheduler::Instant;
use gpui_scheduler::Scheduler;
use gpui_util::{TryFutureExt, TryFutureExtBacktrace};
use std::{cell::Cell, future::Future, marker::PhantomData, rc::Rc, sync::Arc, time::Duration};
#[cfg(not(target_family = "wasm"))]
use std::{mem, pin::Pin};

pub use gpui_scheduler::{
    DedicatedExecutor, FallibleTask, LocalExecutor as SchedulerLocalExecutor, Priority, Task,
};

/// When what is drawn at a time shows, for a test that steps a display's frames.
#[cfg(any(test, feature = "test-support"))]
pub type DrawnAt = Rc<dyn Fn(Instant) -> Instant>;

thread_local! {
    /// When the display shows the frame that is made on this thread now, and the last that was ([`FrameTime`]).
    static FRAME_TIME: Cell<(Option<Instant>, Option<Instant>)> = const { Cell::new((None, None)) };
    /// How many times the person pressed something ([`presses`]).
    static PRESSES: Cell<u64> = const { Cell::new(0) };
    /// How many windows are being drawn, one in another where that is as it is drawn.
    static DRAWING: Cell<usize> = const { Cell::new(0) };
    /// How many of them there were as a window was last drawn.
    static SHOWN: Cell<u64> = const { Cell::new(0) };
    /// How far what moves is behind the display, for a press whose frame took long ([`Held`]).
    static HELD: Cell<Held> = const { Cell::new(Held::NONE) };
    /// Whether what moves reads the clock all the same ([`BackgroundExecutor::draw_by_the_clock`]).
    static BY_THE_CLOCK: Cell<bool> = const { Cell::new(false) };
}

/// While it is held, [`BackgroundExecutor::now`] is, on this thread, when the display shows the frame being made: all that
/// moves in it is drawn for one moment, the one it is seen at, however late the frame was begun and however long it takes.
pub(crate) struct FrameTime(Option<Instant>);

/// No frame is drawn for a moment further off than this: a display that rested says its next is as far as its last was long.
const FURTHEST: Duration = Duration::from_millis(34);

/// What a press starts begins as its first frame shows, as a browser has it: that frame can be a page's first, which takes as
/// long as several, and what moves would otherwise be that much further on in the next, its first steps never seen. So the time
/// it reads starts as that frame shows, and goes on as time does from there: a motion that waited longer would creep, and then
/// run. It comes back to the display's once nothing moves, or little by little where something
/// always does. What stalls on its way isn't waited for: it ends when it would have.
#[derive(Clone, Copy)]
struct Held {
    by: Duration,
    /// When the last frame showed, by the display, and when it was done with.
    shown: Option<Instant>,
    ended: Option<Instant>,
    /// Whether something was pressed since the last frame.
    pressed: bool,
    /// Whether the last frame was the first after a press.
    follows: bool,
    /// Whether the time was read since the last frame, so what is to move goes by it.
    read: bool,
    /// When it last waited.
    since: Option<Instant>,
}

/// Nothing moves where no frame came for so long; and how long after a wait it is made up for, where something does.
const RESTED: Duration = Duration::from_millis(100);
const MADE_UP: Duration = Duration::from_secs(1);

impl Held {
    const NONE: Held = Held {
        by: Duration::ZERO,
        shown: None,
        ended: None,
        pressed: false,
        follows: false,
        read: false,
        since: None,
    };

    /// A frame the display shows at `at`, each of its own for `every`, is begun at `now`.
    fn frame(&mut self, at: Instant, every: Duration, now: Instant) {
        if let Some(shown) = self.shown {
            let gap = at.saturating_duration_since(shown);
            // The last was asked for this one, which came as soon as it was done with.
            let next = (self.ended)
                .filter(|ended| self.follows && now.saturating_duration_since(*ended) <= FURTHEST);
            // How long after it was drawn for it showed: at the display's first beat once it was handed over.
            let late = next.map_or(Duration::ZERO, |ended| {
                ended.saturating_duration_since(shown)
            });
            let every_ns = every.as_nanos().max(1);
            let beats = late.as_nanos().div_ceil(every_ns);
            if beats > 0 {
                self.by += every * u32::try_from(beats).unwrap_or(0);
                self.since = Some(at);
            } else if gap > RESTED && !self.read {
                self.by = Duration::ZERO;
            } else if (self.since)
                .is_some_and(|since| at.saturating_duration_since(since) > MADE_UP)
            {
                self.by = self.by.saturating_sub(gap / 20);
            }
        }
        self.shown = Some(at);
        self.ended = None;
        self.follows = std::mem::take(&mut self.pressed);
        self.read = false;
    }

    /// The time between two frames, `now` by the clock.
    fn between(&mut self, now: Instant) -> Instant {
        if (self.shown).is_none_or(|shown| now.saturating_duration_since(shown) > RESTED) {
            self.by = Duration::ZERO;
        }
        self.read |= !self.by.is_zero();
        now.checked_sub(self.by).unwrap_or(now)
    }
}

/// Something was pressed: what that starts begins as the next frame shows ([`Held`]).
pub(crate) fn pressed() {
    HELD.set(Held {
        pressed: true,
        ..HELD.get()
    });
}

/// The person pressed something: a button of the pointer, as it goes down and up, or a key.
pub(crate) fn counts_a_press() {
    PRESSES.set(PRESSES.get() + 1);
}

/// How many times the person pressed something in the windows of this thread, for what waits to tell whether they have since.
pub fn presses() -> u64 {
    PRESSES.get()
}

/// Whether what was pressed last is yet to show: no window was drawn since.
pub fn press_is_to_show() -> bool {
    SHOWN.get() != PRESSES.get()
}

/// Whether a window of this thread is being drawn: what its views are built of, laid out and painted. What says then that
/// something they show changed has them drawn again for it, and where it does each time, without end.
pub fn is_drawing() -> bool {
    DRAWING.get() > 0
}

/// A window is being drawn, for as long as this is held.
pub(crate) struct Drawing(());

impl Drawing {
    pub(crate) fn begin() -> Drawing {
        DRAWING.set(DRAWING.get() + 1);
        Drawing(())
    }
}

impl Drop for Drawing {
    fn drop(&mut self) {
        DRAWING.set(DRAWING.get() - 1);
    }
}

/// A window is drawn: what was pressed until now shows in it.
pub(crate) fn shows_what_was_pressed() {
    SHOWN.set(PRESSES.get());
}

/// Whether what comes next begins so.
#[cfg(test)]
pub(crate) fn waits_to_show() -> bool {
    HELD.get().pressed
}

impl FrameTime {
    /// A frame shown at `at`, as each is for `every`, begun at `now`.
    pub(crate) fn begin(at: Instant, every: Duration, now: Instant) -> Self {
        let (around, last) = FRAME_TIME.get();
        let at = at.min(now + FURTHEST);
        let mut held = HELD.get();
        held.frame(at, every, now);
        HELD.set(held);
        let at = at.checked_sub(held.by).unwrap_or(at);
        // Nothing that moves goes back.
        let at = last.map_or(at, |last| at.max(last.min(now + FURTHEST)));
        match BY_THE_CLOCK.get() {
            true => FRAME_TIME.set((None, None)),
            false => FRAME_TIME.set((Some(at), Some(at))),
        }
        Self(around)
    }

    /// The frame was handed over at `now`.
    pub(crate) fn ended(now: Instant) {
        HELD.set(Held {
            ended: Some(now),
            ..HELD.get()
        });
    }
}

impl Drop for FrameTime {
    fn drop(&mut self) {
        FRAME_TIME.set((self.0, FRAME_TIME.get().1));
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// When a motion that reads the clock is drawn ([`BackgroundExecutor::draw_at`]).
    static DRAWN_AT: std::cell::RefCell<Option<DrawnAt>> = const { std::cell::RefCell::new(None) };
}

/// A pointer to the executor that is currently running,
/// for spawning background tasks.
#[derive(Clone)]
pub struct BackgroundExecutor {
    inner: gpui_scheduler::BackgroundExecutor,
    dispatcher: Arc<dyn PlatformDispatcher>,
}

/// A pointer to the executor that is currently running,
/// for spawning tasks on the main thread.
#[derive(Clone)]
pub struct ForegroundExecutor {
    inner: gpui_scheduler::LocalExecutor,
    dispatcher: Arc<dyn PlatformDispatcher>,
    #[cfg(feature = "profiler")]
    foreground_runnables: Option<crate::profiler::journal::ForegroundRunnableCounter>,
    not_send: PhantomData<Rc<()>>,
}

/// A thread-safe handle for spawning `Send` futures on the main thread.
#[derive(Clone)]
pub struct SendForegroundExecutor {
    inner: gpui_scheduler::SendLocalExecutor,
}

impl SendForegroundExecutor {
    /// Enqueues a future to run on the main thread, even when submitted from another thread.
    #[track_caller]
    pub fn spawn<R>(&self, future: impl Future<Output = R> + Send + 'static) -> Task<R>
    where
        R: Send + 'static,
    {
        self.inner.spawn(future)
    }
}

/// Extension trait for `Task<Result<T, E>>` that adds `detach_and_log_err` with an `&App` context.
///
/// This trait is automatically implemented for all `Task<Result<T, E>>` types.
pub trait TaskExt<T, E> {
    /// Run the task to completion in the background and log any errors that occur.
    fn detach_and_log_err(self, cx: &App);
    /// Like [`Self::detach_and_log_err`], but uses `{:?}` formatting on failure so `anyhow::Error`
    /// values emit their full backtrace. Prefer `detach_and_log_err` unless a backtrace is wanted.
    fn detach_and_log_err_with_backtrace(self, cx: &App);
}

impl<T, E> TaskExt<T, E> for Task<Result<T, E>>
where
    T: 'static,
    E: 'static + std::fmt::Display + std::fmt::Debug,
{
    #[track_caller]
    fn detach_and_log_err(self, cx: &App) {
        let location = core::panic::Location::caller();
        cx.foreground_executor()
            .spawn(self.log_tracked_err(*location))
            .detach();
    }

    #[track_caller]
    fn detach_and_log_err_with_backtrace(self, cx: &App) {
        let location = *core::panic::Location::caller();
        cx.foreground_executor()
            .spawn(self.log_tracked_err_with_backtrace(location))
            .detach();
    }
}

impl BackgroundExecutor {
    /// Creates a new BackgroundExecutor from the given PlatformDispatcher.
    pub fn new(dispatcher: Arc<dyn PlatformDispatcher>) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        let scheduler: Arc<dyn Scheduler> = if let Some(test_dispatcher) = dispatcher.as_test() {
            test_dispatcher.scheduler().clone()
        } else {
            Arc::new(PlatformScheduler::new(dispatcher.clone()))
        };

        #[cfg(not(any(test, feature = "test-support")))]
        let scheduler: Arc<dyn Scheduler> = Arc::new(PlatformScheduler::new(dispatcher.clone()));

        Self {
            inner: gpui_scheduler::BackgroundExecutor::new(scheduler),
            dispatcher,
        }
    }

    /// Returns the underlying gpui_scheduler::BackgroundExecutor.
    ///
    /// This is used by Ex to pass the executor to thread/worktree code.
    pub fn scheduler_executor(&self) -> gpui_scheduler::BackgroundExecutor {
        self.inner.clone()
    }

    /// Prevents App Nap-style throttling while the returned guard is held.
    ///
    /// This does not prevent the system from entering idle sleep.
    pub fn prevent_app_nap(&self, reason: &str) -> ActivityGuard {
        self.dispatcher.prevent_app_nap(reason)
    }

    /// Enqueues the given future to be run to completion on a background thread.
    #[track_caller]
    pub fn spawn<R>(&self, future: impl Future<Output = R> + Send + 'static) -> Task<R>
    where
        R: Send + 'static,
    {
        self.spawn_with_priority(Priority::default(), future.boxed())
    }

    /// Enqueues the given future to be run to completion on a background thread with the given priority.
    ///
    /// When `Priority::RealtimeAudio` is used, the task runs on a dedicated thread with
    /// realtime scheduling priority, suitable for audio processing.
    #[track_caller]
    pub fn spawn_with_priority<R>(
        &self,
        priority: Priority,
        future: impl Future<Output = R> + Send + 'static,
    ) -> Task<R>
    where
        R: Send + 'static,
    {
        if priority == Priority::RealtimeAudio {
            self.inner.spawn_realtime(future)
        } else {
            self.inner.spawn_with_priority(priority, future)
        }
    }

    /// Runs background tasks that may borrow from their environment and waits for all of them to complete.
    ///
    /// Dropping the returned future cancels its tasks and synchronously waits for their futures to
    /// be destroyed before returning.
    #[cfg(not(target_family = "wasm"))]
    pub async fn scoped<'scope, F>(&self, scheduler: F)
    where
        F: FnOnce(&mut Scope<'scope>),
    {
        let mut scope = Scope::new(self.clone(), Priority::default());
        (scheduler)(&mut scope);
        let spawned = mem::take(&mut scope.futures)
            .into_iter()
            .map(|f| self.spawn_with_priority(scope.priority, f))
            .collect::<Vec<_>>();
        for task in spawned {
            task.await;
        }
    }

    /// Runs prioritized background tasks that may borrow from their environment and waits for all
    /// of them to complete.
    ///
    /// Dropping the returned future cancels its tasks and synchronously waits for their futures to
    /// be destroyed before returning.
    #[cfg(not(target_family = "wasm"))]
    pub async fn scoped_priority<'scope, F>(&self, priority: Priority, scheduler: F)
    where
        F: FnOnce(&mut Scope<'scope>),
    {
        let mut scope = Scope::new(self.clone(), priority);
        (scheduler)(&mut scope);
        let spawned = mem::take(&mut scope.futures)
            .into_iter()
            .map(|f| self.spawn_with_priority(scope.priority, f))
            .collect::<Vec<_>>();
        for task in spawned {
            task.await;
        }
    }

    /// Get the current time. On a window's thread it is, while a frame is made, when the display shows that frame, and
    /// between two it is never before the last one's: what moves is drawn where it is as it is seen, and what an event
    /// has it do goes on from where it was seen. [`Self::clock_now`] is the time itself.
    ///
    /// Calling this instead of `std::time::Instant::now` allows the use
    /// of fake timers in tests.
    pub fn now(&self) -> Instant {
        let now = self.inner.scheduler().clock().now();
        #[cfg(any(test, feature = "test-support"))]
        if let Some(drawn_at) = DRAWN_AT.with_borrow(Clone::clone) {
            return drawn_at(now);
        }
        if let (Some(frame), _) = FRAME_TIME.get() {
            return frame;
        }
        let mut held = HELD.get();
        let now = held.between(now);
        HELD.set(held);
        match FRAME_TIME.get().1 {
            // Of a frame long gone, or of another clock's, it says nothing.
            Some(last) if last > now && last - now <= FURTHEST => last,
            _ => now,
        }
    }

    /// The time on the clock timers run on, whatever [`Self::now`] says of what is drawn: when an event was heard,
    /// for what goes on a while after it.
    pub fn clock_now(&self) -> Instant {
        self.inner.scheduler().clock().now()
    }

    /// Has what moves on this thread read the clock as it is drawn, as it did before [`Self::now`] was when its frame shows,
    /// or no longer: for a measure to hold the two side by side in one program.
    pub fn draw_by_the_clock(by_the_clock: bool) {
        BY_THE_CLOCK.set(by_the_clock);
    }

    /// In tests, has [`Self::now`] read, on this thread, when what is drawn at a time shows, where the clock timers run
    /// on is left as it is: a test draws what an event or a timer changes at once, and a person's window at the
    /// display's next frame, which is where a motion it starts begins. `None` reads the clock itself again.
    #[cfg(any(test, feature = "test-support"))]
    pub fn draw_at(shows: Option<DrawnAt>) {
        DRAWN_AT.set(shows);
    }

    /// Returns a task that will complete after the given duration.
    /// Depending on other concurrent tasks the elapsed duration may be longer
    /// than requested.
    #[track_caller]
    pub fn timer(&self, duration: Duration) -> Task<()> {
        if duration.is_zero() {
            return Task::ready(());
        }
        self.spawn(self.inner.scheduler().timer(duration))
    }

    /// In tests, run an arbitrary number of tasks (determined by the SEED environment variable)
    #[cfg(any(test, feature = "test-support"))]
    pub fn simulate_random_delay(&self) -> impl Future<Output = ()> + use<> {
        self.dispatcher.as_test().unwrap().simulate_random_delay()
    }

    /// In tests, move time forward. This does not run any tasks, but does make `timer`s ready.
    #[cfg(any(test, feature = "test-support"))]
    pub fn advance_clock(&self, duration: Duration) {
        self.dispatcher.as_test().unwrap().advance_clock(duration)
    }

    /// In tests, run one task.
    #[cfg(any(test, feature = "test-support"))]
    pub fn tick(&self) -> bool {
        self.dispatcher.as_test().unwrap().scheduler().tick()
    }

    /// In tests, run tasks until the scheduler would park.
    ///
    /// Under the scheduler-backed test dispatcher, `tick()` will not advance the clock, so a pending
    /// timer can keep `has_pending_tasks()` true even after all currently-runnable tasks have been
    /// drained. To preserve the historical semantics that tests relied on (drain all work that can
    /// make progress), we advance the clock to the next timer when no runnable tasks remain.
    #[cfg(any(test, feature = "test-support"))]
    pub fn run_until_parked(&self) {
        let scheduler = self.dispatcher.as_test().unwrap().scheduler();
        scheduler.run();
    }

    /// In tests, prevents `run_until_parked` from panicking if there are outstanding tasks.
    #[cfg(any(test, feature = "test-support"))]
    pub fn allow_parking(&self) {
        self.dispatcher
            .as_test()
            .unwrap()
            .scheduler()
            .allow_parking();

        if std::env::var("GPUI_RUN_UNTIL_PARKED_LOG").ok().as_deref() == Some("1") {
            log::warn!("[gpui::executor] allow_parking: enabled");
        }
    }

    /// Sets the range of ticks to run before timing out in block_on.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_block_on_ticks(&self, range: std::ops::RangeInclusive<usize>) {
        self.dispatcher
            .as_test()
            .unwrap()
            .scheduler()
            .set_timeout_ticks(range);
    }

    /// Undoes the effect of [`Self::allow_parking`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn forbid_parking(&self) {
        self.dispatcher
            .as_test()
            .unwrap()
            .scheduler()
            .forbid_parking();
    }

    /// In tests, returns the rng used by the dispatcher.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rng(&self) -> gpui_scheduler::SharedRng {
        self.dispatcher.as_test().unwrap().scheduler().rng()
    }

    /// How many CPUs are available to the dispatcher.
    pub fn num_cpus(&self) -> usize {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(test) = self.dispatcher.as_test() {
            return test.num_cpus_override().unwrap_or(4);
        }
        num_cpus::get()
    }

    /// Override the number of CPUs reported by this executor in tests.
    /// Panics if not called on a test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_num_cpus(&self, count: usize) {
        self.dispatcher
            .as_test()
            .expect("set_num_cpus can only be called on a test executor")
            .set_num_cpus(count);
    }

    /// Whether we're on the main thread.
    pub fn is_main_thread(&self) -> bool {
        self.dispatcher.is_main_thread()
    }

    /// Whether this executor runs on the deterministic test scheduler.
    ///
    /// Available in every build. Use it, rather than `cfg(feature =
    /// "test-support")`, for behavior that must differ under tests, so that
    /// compiling `test-support` into an application doesn't change it.
    pub fn is_test(&self) -> bool {
        self.inner.is_test()
    }

    #[doc(hidden)]
    pub fn dispatcher(&self) -> &Arc<dyn PlatformDispatcher> {
        &self.dispatcher
    }
}

impl ForegroundExecutor {
    /// Creates a thread-safe handle that submits `Send` futures to this foreground executor.
    pub fn to_send(&self) -> SendForegroundExecutor {
        SendForegroundExecutor {
            inner: self.inner.to_send(),
        }
    }

    /// Creates a new ForegroundExecutor from the given PlatformDispatcher.
    pub fn new(dispatcher: Arc<dyn PlatformDispatcher>) -> Self {
        #[cfg(any(test, feature = "test-support"))]
        let (scheduler, session_id): (Arc<dyn Scheduler>, _) =
            if let Some(test_dispatcher) = dispatcher.as_test() {
                (
                    test_dispatcher.scheduler().clone(),
                    test_dispatcher.session_id(),
                )
            } else {
                let platform_scheduler = Arc::new(PlatformScheduler::new(dispatcher.clone()));
                let inner = platform_scheduler.foreground_executor();
                return Self {
                    inner,
                    dispatcher,
                    #[cfg(feature = "profiler")]
                    foreground_runnables: Some(platform_scheduler.foreground_runnable_counter()),
                    not_send: PhantomData,
                };
            };

        #[cfg(not(any(test, feature = "test-support")))]
        let platform_scheduler = Arc::new(PlatformScheduler::new(dispatcher.clone()));
        #[cfg(not(any(test, feature = "test-support")))]
        let inner = platform_scheduler.foreground_executor();
        #[cfg(all(not(any(test, feature = "test-support")), feature = "profiler"))]
        let foreground_runnables = Some(platform_scheduler.foreground_runnable_counter());

        #[cfg(any(test, feature = "test-support"))]
        let inner = {
            let scheduler_for_dispatch = Arc::downgrade(&scheduler);
            gpui_scheduler::LocalExecutor::new(session_id, scheduler, move |runnable| {
                if let Some(scheduler) = scheduler_for_dispatch.upgrade() {
                    scheduler.schedule_local(session_id, runnable);
                }
            })
        };

        #[cfg(all(any(test, feature = "test-support"), feature = "profiler"))]
        // The deterministic test scheduler does not invoke GPUI's task profiler
        // hooks, so an increment here would have no matching decrement.
        let foreground_runnables = None;

        Self {
            inner,
            dispatcher,
            #[cfg(feature = "profiler")]
            foreground_runnables,
            not_send: PhantomData,
        }
    }

    /// Enqueues the given Task to run on the main thread.
    #[track_caller]
    pub fn spawn<R>(&self, future: impl Future<Output = R> + 'static) -> Task<R>
    where
        R: 'static,
    {
        self.inner.spawn(future.boxed_local())
    }

    /// Enqueues the given Task to run on the main thread with the given priority.
    #[track_caller]
    pub fn spawn_with_priority<R>(
        &self,
        _priority: Priority,
        future: impl Future<Output = R> + 'static,
    ) -> Task<R>
    where
        R: 'static,
    {
        // Priority is ignored for foreground tasks - they run in order on the main thread
        self.inner.spawn(future)
    }

    /// On platforms with dedicated support, enqueues the given future to run
    /// on the main thread during platform idle time. Without a `timeout`,
    /// polls may be deferred indefinitely while the platform stays busy;
    /// with one, a poll still waiting after that long runs as ordinary main-thread work.
    /// Each poll occupies part of one idle slice, so long synchronous stretches
    /// should bound themselves against [`Self::idle_time_remaining`] and yield.
    ///
    /// On platforms without dedicated support, schedules the given future to run
    /// with a low priority, ignoring `timeout`.
    #[track_caller]
    pub fn spawn_when_idle<R>(
        &self,
        timeout: Option<Duration>,
        future: impl Future<Output = R> + 'static,
    ) -> Task<R>
    where
        R: 'static,
    {
        let dispatcher = self.dispatcher.clone();
        #[cfg(feature = "profiler")]
        let foreground_runnables = self.foreground_runnables.clone();
        self.inner
            .spawn_with_dispatch(future.boxed_local(), move |runnable| {
                #[cfg(feature = "profiler")]
                if let Some(foreground_runnables) = &foreground_runnables {
                    foreground_runnables.queued();
                }
                dispatcher.dispatch_on_main_thread_when_idle(runnable, timeout);
            })
    }

    /// The time remaining in the current idle slice, when called from a task
    /// spawned via [`Self::spawn_when_idle`] on a platform that meters idle
    /// time. `None` when idle time is unmetered (or the caller is not inside
    /// an idle slice); work that must bound itself should then fall back to a
    /// budget of its own.
    pub fn idle_time_remaining(&self) -> Option<Duration> {
        self.dispatcher.idle_time_remaining()
    }

    /// Used by the test harness to run an async test in a synchronous fashion.
    #[cfg(all(not(target_family = "wasm"), any(test, feature = "test-support")))]
    #[track_caller]
    pub fn block_test<R>(&self, future: impl Future<Output = R>) -> R {
        use std::cell::Cell;

        let scheduler = self.inner.scheduler();

        let output = Cell::new(None);
        let future = async {
            output.set(Some(future.await));
        };
        let mut future = std::pin::pin!(future);

        // In async GPUI tests, we must allow foreground tasks scheduled by the test itself
        // (which are associated with the test session) to make progress while we block.
        // Otherwise, awaiting futures that depend on same-session foreground work can deadlock.
        scheduler.block(None, future.as_mut(), None);

        output.take().expect("block_test future did not complete")
    }

    /// Block the current thread until the given future resolves.
    /// Consider using `block_with_timeout` instead.
    #[cfg(not(target_family = "wasm"))]
    pub fn block_on<R>(&self, future: impl Future<Output = R>) -> R {
        self.inner.block_on(future)
    }

    /// Block the current thread until the given future resolves or the timeout elapses.
    #[cfg(not(target_family = "wasm"))]
    pub fn block_with_timeout<R, Fut: Future<Output = R>>(
        &self,
        duration: Duration,
        future: Fut,
    ) -> Result<R, impl Future<Output = R> + use<R, Fut>> {
        self.inner.block_with_timeout(duration, future)
    }

    #[doc(hidden)]
    pub fn dispatcher(&self) -> &Arc<dyn PlatformDispatcher> {
        &self.dispatcher
    }

    #[doc(hidden)]
    pub fn scheduler_executor(&self) -> SchedulerLocalExecutor {
        self.inner.clone()
    }
}

/// Scope manages a set of tasks that are enqueued and waited on together. See [`BackgroundExecutor::scoped`].
#[cfg(not(target_family = "wasm"))]
pub struct Scope<'a> {
    executor: BackgroundExecutor,
    priority: Priority,
    futures: Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>>,
    tx: Option<mpsc::Sender<()>>,
    rx: mpsc::Receiver<()>,
    lifetime: PhantomData<&'a ()>,
}

#[cfg(not(target_family = "wasm"))]
impl<'a> Scope<'a> {
    fn new(executor: BackgroundExecutor, priority: Priority) -> Self {
        let (tx, rx) = mpsc::channel(1);
        Self {
            executor,
            priority,
            tx: Some(tx),
            rx,
            futures: Default::default(),
            lifetime: PhantomData,
        }
    }

    /// How many CPUs are available to the dispatcher.
    pub fn num_cpus(&self) -> usize {
        self.executor.num_cpus()
    }

    /// Spawn a future into this scope.
    #[track_caller]
    pub fn spawn<F>(&mut self, f: F)
    where
        F: Future<Output = ()> + Send + 'a,
    {
        let tx = self.tx.clone().unwrap();

        // SAFETY: The 'a lifetime is guaranteed to outlive any of these futures because
        // dropping this `Scope` blocks until all of the futures have resolved.
        let f = unsafe {
            mem::transmute::<
                Pin<Box<dyn Future<Output = ()> + Send + 'a>>,
                Pin<Box<dyn Future<Output = ()> + Send + 'static>>,
            >(Box::pin(async move {
                f.await;
                drop(tx);
            }))
        };
        self.futures.push(f);
    }
}

#[cfg(not(target_family = "wasm"))]
impl Drop for Scope<'_> {
    fn drop(&mut self) {
        self.tx.take().unwrap();

        // Wait until the channel is closed, which means that all of the spawned
        // futures have resolved.
        let future = async {
            self.rx.next().await;
        };
        let mut future = std::pin::pin!(future);
        self.executor
            .inner
            .scheduler()
            .block(None, future.as_mut(), None);
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{App, TestDispatcher, TestPlatform};
    use std::cell::RefCell;

    /// Helper to create test infrastructure.
    /// Returns (dispatcher, background_executor, app).
    fn create_test_app() -> (TestDispatcher, BackgroundExecutor, Rc<crate::AppCell>) {
        let dispatcher = TestDispatcher::new(0);
        let arc_dispatcher = Arc::new(dispatcher.clone());
        let background_executor = BackgroundExecutor::new(arc_dispatcher.clone());
        let foreground_executor = ForegroundExecutor::new(arc_dispatcher);

        let platform = TestPlatform::new(background_executor.clone(), foreground_executor);
        let asset_source = Arc::new(());
        let http_client = http_client::FakeHttpClient::with_404_response();

        let app = App::new_app(platform, asset_source, http_client);
        (dispatcher, background_executor, app)
    }

    /// A motion reads when what is drawn shows, as a test says; a timer runs on the clock.
    #[test]
    fn a_motion_reads_when_it_shows_and_a_timer_does_not() {
        let app = crate::TestAppContext::single();
        let executor = app.executor();
        let start = executor.now();
        let ahead = Duration::from_millis(16);
        BackgroundExecutor::draw_at(Some(Rc::new(move |now| now + ahead)));
        assert_eq!(executor.now() - start, ahead);
        assert_eq!(executor.clock_now(), start);
        let rung = Rc::new(std::cell::Cell::new(false));
        let (timer, heard) = (executor.timer(Duration::from_millis(10)), rung.clone());
        app.foreground_executor()
            .spawn(async move {
                timer.await;
                heard.set(true);
            })
            .detach();
        app.run_until_parked();
        assert!(!rung.get());
        executor.advance_clock(Duration::from_millis(10));
        app.run_until_parked();
        assert!(rung.get());
        BackgroundExecutor::draw_at(None);
        assert_eq!(executor.now() - start, Duration::from_millis(10));
    }

    /// While a frame is made what moves reads when that is seen, on the thread that makes it alone, and never goes back.
    #[test]
    fn a_frame_is_drawn_for_the_moment_it_is_seen_at() {
        let app = crate::TestAppContext::single();
        let executor = app.executor();
        let start = executor.now();
        let ms = Duration::from_millis;
        {
            let _frame = FrameTime::begin(start + ms(16), ms(8), start);
            executor.advance_clock(ms(9));
            assert_eq!(executor.now(), start + ms(16), "however long it takes");
            assert_eq!(executor.clock_now(), start + ms(9));
            let elsewhere = executor.clone();
            let there = std::thread::spawn(move || elsewhere.now()).join().unwrap();
            assert_eq!(there, start + ms(9));
        }
        assert_eq!(
            executor.now(),
            start + ms(16),
            "what is seen was drawn for then"
        );
        executor.advance_clock(ms(11));
        assert_eq!(executor.now(), start + ms(20));
        drop(FrameTime::begin(start + ms(24), ms(8), start + ms(20)));
        {
            let _early = FrameTime::begin(start + ms(20), ms(8), start + ms(20));
            assert_eq!(executor.now(), start + ms(24), "it never goes back");
        }
        let _far = FrameTime::begin(start + ms(900), ms(8), start + ms(20));
        assert_eq!(executor.now(), start + ms(20) + FURTHEST);
    }

    /// A press that has a page's first frame drawn, which takes 60 ms: what moves goes on from it as it showed, a frame at a
    /// time, and its time is the display's again once it rests. One that takes long later is not waited for.
    #[test]
    fn what_a_press_starts_begins_as_its_first_frame_shows() {
        let app = crate::TestAppContext::single();
        let executor = app.executor();
        let ms = Duration::from_millis;
        let start = executor.now();
        // Each frame's time as it is drawn, for one the display shows at `at`, that takes `takes`.
        let draw = |at: u64, takes: u64| {
            let now = executor.clock_now() - start;
            executor.advance_clock(ms(at).saturating_sub(now + ms(8)));
            let _frame = FrameTime::begin(start + ms(at), ms(8), executor.clock_now());
            let drawn = executor.now() - start;
            executor.advance_clock(ms(takes));
            FrameTime::ended(executor.clock_now());
            drawn.as_millis() as u64
        };
        assert_eq!(draw(1000, 2), 1000);
        pressed();
        assert_eq!(draw(1008, 60), 1008);
        // The display shows the next 64 ms after: it is the next of what moves.
        assert_eq!(draw(1072, 2), 1016);
        assert_eq!(draw(1080, 2), 1024);
        assert!(executor.now() - start <= ms(1024), "between two too");
        // 40 ms on its way: it goes on where it would have been.
        assert_eq!(draw(1088, 40), 1032);
        assert_eq!(draw(1136, 2), 1080);
        // At rest, it is the time itself, for a frame and for what comes before one.
        executor.advance_clock(ms(400));
        assert_eq!(executor.now(), executor.clock_now());
        assert_eq!(draw(1600, 2), 1600);
        // Where something always moves, it is made up for little by little, never at once.
        pressed();
        assert_eq!(draw(1608, 60), 1608);
        let mut last = draw(1672, 2);
        assert_eq!(last, 1616);
        for frame in 1..600 {
            let at = 1672 + frame * 8;
            let drawn = draw(at, 2);
            assert!((8..=9).contains(&(drawn - last)), "{drawn} after {last}");
            last = drawn;
        }
        assert_eq!(last, 1672 + 599 * 8);
        // Those after it that take long too go on as time does: 48 ms seen are 48 ms of the motion.
        pressed();
        let at = last + 8;
        // Seen 32 ms late, at the display's first beat once it is done with.
        let first = draw(at, 40);
        assert_eq!(draw(at + 48, 40), first + 48 - 32);
        assert_eq!(draw(at + 96, 40), first + 96 - 32);
        executor.advance_clock(ms(400));
        last = at + 800;
        assert_eq!(draw(last, 2), last);
        // A press with nothing to wait for has none, nor has one whose next frame comes a while after.
        pressed();
        let at = last + 8;
        assert_eq!(draw(at, 2), at);
        assert_eq!(draw(at + 90, 2), at + 90);
    }

    #[test]
    fn send_foreground_executor_submits_from_worker() {
        let dispatcher = TestDispatcher::new(0);
        let foreground_executor = ForegroundExecutor::new(Arc::new(dispatcher.clone()));
        let main_thread = std::thread::current().id();
        let foreground_executor = foreground_executor.to_send();
        let task = std::thread::spawn(move || {
            foreground_executor.spawn(async move {
                assert_eq!(std::thread::current().id(), main_thread);
                42
            })
        })
        .join()
        .expect("worker must submit the foreground task");

        dispatcher.run_until_parked();
        assert_eq!(task.now_or_never(), Some(42));
    }

    #[test]
    fn sanity_test_tasks_run() {
        let (dispatcher, _background_executor, app) = create_test_app();
        let foreground_executor = app.borrow().foreground_executor.clone();

        let task_ran = Rc::new(RefCell::new(false));

        foreground_executor
            .spawn({
                let task_ran = Rc::clone(&task_ran);
                async move {
                    *task_ran.borrow_mut() = true;
                }
            })
            .detach();

        // Run dispatcher while app is still alive
        dispatcher.run_until_parked();

        // Task should have run
        assert!(
            *task_ran.borrow(),
            "Task should run normally when app is alive"
        );
    }
}
