//! What a view model stands on, with no GPUI (ARCHITECTURE.md, "A screen"), so each is tested without a window: the
//! runtime its work runs on and the time it reads, and how it says it changed ([`Scope`]); its state, shared by its
//! intents and the work they leave running ([`State`]); and that work, stopped as its model goes ([`Task`]).
//!
//! A renderer hook becomes a struct made with a `Scope`, and what it returns becomes its methods:
//!
//! | The renderer | Here |
//! |---|---|
//! | `useState`, `useRef` | a field of the model's [`State`], changed through [`State::update`], which says it changed |
//! | `useEffect` that subscribes | a handle the model owns, let go as it is dropped ([`Task`], a `Watch` of the reads) |
//! | `useCallback` intent | a method taking `&self` |
//! | `void promise` after a change | [`Scope::detach`] of what a press gives, after what it shows |
//!
//! A view (`crate::views`) makes the scope with `views::scope`, whose `changed` notifies its entity; a test makes it with
//! [`Scope::counted`] on the store's `TestRuntime`, and steps the clock.

use std::cell::{Cell, Ref, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use althar_store::sync::Runtime;
use futures_lite::future::{BoxedLocal, FutureExt};

thread_local! {
    /// How many times a model on this thread, the window's, said it changed.
    static MOVED: Cell<u64> = const { Cell::new(0) };
    /// How many of those were the clock's alone ([`Scope::ticked`]).
    static TICKED: Cell<u64> = const { Cell::new(0) };
    /// What the count stood at as what changed since was held back, and when ([`hold`]).
    static HELD: Cell<Option<Counts>> = const { Cell::new(None) };
}

/// Something changed, or is about to, that the views are told of later ([`crate::views`]'s `undisturbed`): the count stands as it
/// is until it is [`let_go`], or each part would be drawn again for it in the next frame of what moves.
pub(crate) fn hold() {
    if HELD.get().is_none() {
        HELD.set(Some(Counts {
            moved: MOVED.get(),
            ticked: TICKED.get(),
            since: Instant::now(),
        }));
    }
}

/// What changed is told: the count is what it is.
pub(crate) fn let_go() {
    HELD.set(None);
}

/// What lands on the window's thread, a line each in the log where how long frames took is asked for (`GPUI_MEASUREMENTS`): what a
/// late frame was late for (conformance/budget/feel.ts, `busy`). All at one clock, which starts as it is first read.
#[cfg(feature = "test-hooks")]
pub mod landed {
    use std::panic::Location;
    use std::sync::OnceLock;
    use std::time::Instant;

    /// Whether it is asked for.
    pub fn said() -> bool {
        static SAID: OnceLock<bool> = OnceLock::new();
        *SAID.get_or_init(|| std::env::var("GPUI_MEASUREMENTS").is_ok_and(|said| said == "1"))
    }

    /// Now by that clock, in ms.
    pub fn now() -> f64 {
        static SINCE: OnceLock<Instant> = OnceLock::new();
        SINCE.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.
    }

    pub fn say(what: &str) {
        if said() {
            eprintln!("landed at {:.1} ms: {what}", now());
        }
    }

    pub(super) fn changed(by: &Location) {
        if said() {
            say(&format!("changed by {}:{}", by.file(), by.line()));
        }
    }
}

/// What said it changed while a window was being drawn. Every view is drawn again for that, and says it again: a terminal's drawer
/// asked its store for the terminal so, and had the window drawn without end for as long as it was open. A test that does it
/// fails; of the specs' build the driver is told (`idle`), which the budget of an idle window fails by.
#[cfg(all(feature = "views", any(test, feature = "test-hooks")))]
pub mod as_drawn {
    use std::panic::Location;
    use std::sync::Mutex;

    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

    #[track_caller]
    pub(super) fn heard(by: &Location) {
        if !gpui_kit::is_drawing() {
            return;
        }
        let by = format!("{}:{}", by.file(), by.line());
        #[cfg(test)]
        panic!("said to have changed as it was drawn, by {by}");
        #[cfg(not(test))]
        if let Ok(mut said) = SAID.lock()
            && !said.contains(&by)
        {
            said.push(by);
        }
    }

    /// Where, since it was last asked.
    pub fn take() -> Vec<String> {
        SAID.lock()
            .map_or_else(|_| Vec::new(), |mut said| std::mem::take(&mut *said))
    }
}

/// How long the count is held at the most, should nothing let it go: what was to, went.
const AT_MOST: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
struct Counts {
    moved: u64,
    ticked: u64,
    since: Instant,
}

/// The counts as they are, or as they are held.
fn counts() -> (u64, u64) {
    match HELD.get() {
        Some(held) if held.since.elapsed() < AT_MOST => (held.moved, held.ticked),
        _ => (MOVED.get(), TICKED.get()),
    }
}

/// How many times any model said it changed ([`Scope::changed`]), but for what its own view alone draws: a part of a view drawn at one count is as its models
/// have it for as long as the count stands (`views::parts`).
pub fn moved() -> u64 {
    counts().0
}

/// The same but for the clock's: a part drawn at one count is as its models have it, and tells for itself what it says of
/// the time.
pub fn moved_but_the_clock() -> u64 {
    let (moved, ticked) = counts();
    moved - ticked
}

/// What a view model runs on: the app's executor and clock (a test's in a test), and how it tells its view it changed.
/// Clones are the same; the models a view holds share its scope.
#[derive(Clone)]
pub struct Scope {
    runtime: Runtime,
    changed: Rc<dyn Fn()>,
    /// Whether what changes on it concerns its own view alone ([`Scope::apart`]).
    apart: bool,
    /// Whether what its models read does ([`Scope::reads_alone`]).
    alone: bool,
    /// How what streams on a thread is told, where its view hears it apart ([`Scope::streaming_to`]).
    streamed: Option<Rc<dyn Fn()>>,
    /// Asked as it changes, whether what it tells is held back.
    holds: Option<fn() -> bool>,
}

impl Scope {
    /// A scope on `runtime`, telling `changed` each time a model on it changes. `changed` is told from inside the
    /// change, so it reads nothing of the model: it marks the view to draw again (GPUI's `notify`).
    pub fn new(runtime: Runtime, changed: impl Fn() + 'static) -> Scope {
        Scope {
            runtime,
            changed: Rc::new(changed),
            apart: false,
            alone: false,
            streamed: None,
            holds: None,
        }
    }

    /// The same, whose views are told later where `holds` says so as it changes.
    #[cfg(feature = "views")]
    pub(crate) fn held_where(self, holds: fn() -> bool) -> Scope {
        Scope {
            holds: Some(holds),
            ..self
        }
    }

    /// The same, for what its own view alone draws, as what is written in a composer: other views aren't drawn again as it
    /// changes ([`moved`]). A view that shows it too has to hear it for itself. Never for what a press changes: its view is
    /// told a turn later, and a frame drawn before then would go without it.
    pub fn apart(self) -> Scope {
        Scope {
            apart: true,
            ..self
        }
    }

    /// The same, for a view that alone draws what the models on it read of the workspace: as a read of theirs lands
    /// ([`Scope::landed`]) no other view is drawn again. What is pressed is told to all still. A view that shows one of them
    /// too has to be told by this one.
    pub fn reads_alone(self) -> Scope {
        Scope {
            alone: true,
            ..self
        }
    }

    /// Apart, and telling `changed` instead of its view: for what one part of the view alone draws.
    pub fn told_to(&self, changed: impl Fn() + 'static) -> Scope {
        Scope {
            changed: Rc::new(changed),
            streamed: None,
            ..self.clone().apart()
        }
    }

    /// The same, with what streams on a thread, an agent's words and a command's output, told to `streamed` instead: twenty
    /// times a second, for the thread alone to draw ([`Scope::streamed`]).
    pub fn streaming_to(self, streamed: impl Fn() + 'static) -> Scope {
        Scope {
            streamed: Some(Rc::new(streamed)),
            ..self
        }
    }

    /// A scope that counts how many times it was told a model changed, for a test.
    pub fn counted(runtime: Runtime) -> (Scope, Rc<Cell<u64>>) {
        let count = Rc::new(Cell::new(0));
        let counting = count.clone();
        let scope = Scope::new(runtime, move || counting.set(counting.get() + 1));
        (scope, count)
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// Now, in milliseconds, on the runtime's clock.
    pub fn now(&self) -> u64 {
        self.runtime.clock.now()
    }

    /// Done once so many milliseconds have passed.
    pub fn sleep(&self, ms: u64) -> BoxedLocal<()> {
        self.runtime.clock.sleep(ms)
    }

    /// How its view is told, for what outlives it to tell it while it is there: what several screens share.
    pub fn hearing(&self) -> Weak<dyn Fn()> {
        Rc::downgrade(&self.changed)
    }

    /// Tells the view that what a model on it reads of the workspace came, or is another: no press, so it may be told a turn later,
    /// and to it alone where no other draws it.
    #[cfg_attr(any(test, feature = "test-hooks"), track_caller)]
    pub fn landed(&self) {
        match self.alone {
            true => self.clone().apart().changed(),
            false => self.changed(),
        }
    }

    /// Tells the view a model on it changed.
    #[cfg_attr(any(test, feature = "test-hooks"), track_caller)]
    pub fn changed(&self) {
        #[cfg(feature = "test-hooks")]
        landed::changed(std::panic::Location::caller());
        #[cfg(all(feature = "views", any(test, feature = "test-hooks")))]
        as_drawn::heard(std::panic::Location::caller());
        if !self.apart {
            self.may_hold();
            MOVED.set(MOVED.get() + 1);
        }
        (self.changed)();
    }

    fn may_hold(&self) {
        match self.holds.map(|holds| holds()) {
            Some(true) => hold(),
            // A press's, which shows with all there is.
            Some(false) => let_go(),
            None => {}
        }
    }

    /// Tells every view that only the time moved: what says how long ago something was says it again.
    pub fn ticked(&self) {
        self.may_hold();
        MOVED.set(MOVED.get() + 1);
        TICKED.set(TICKED.get() + 1);
        (self.changed)();
    }

    /// Tells what streams on a thread moved: to what hears it apart, where its view does, and else as any change.
    pub fn streamed(&self) {
        match &self.streamed {
            Some(streamed) => streamed(),
            None => self.changed(),
        }
    }

    /// Runs `work` on the window's thread, until it ends or what it gives is dropped. It isn't run before this
    /// returns.
    pub fn spawn(&self, work: impl Future<Output = ()> + 'static) -> Task {
        let stop = Rc::new(Stop::default());
        self.runtime.spawn.spawn(
            Stoppable {
                work: work.boxed_local(),
                stop: stop.clone(),
            }
            .boxed_local(),
        );
        Task { stop: Some(stop) }
    }

    /// Runs `work` to its end, nothing holding it: a press's send, which goes whether or not the screen stays.
    pub fn detach(&self, work: impl Future<Output = ()> + 'static) {
        self.runtime.spawn.spawn(work.boxed_local());
    }
}

/// Work a model started: stopped as it is dropped, at its next wait.
#[must_use = "dropping a task stops it"]
pub struct Task {
    stop: Option<Rc<Stop>>,
}

impl Task {
    /// Lets it run to its end however long it is held: what it does is no longer the model's to stop.
    pub fn detach(mut self) {
        self.stop = None;
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        let Some(stop) = self.stop.take() else { return };
        stop.stopped.set(true);
        if let Some(waker) = stop.waker.borrow_mut().take() {
            waker.wake();
        }
    }
}

#[derive(Default)]
struct Stop {
    stopped: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

struct Stoppable {
    work: BoxedLocal<()>,
    stop: Rc<Stop>,
}

impl Future for Stoppable {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if self.stop.stopped.get() {
            return Poll::Ready(());
        }
        *self.stop.waker.borrow_mut() = Some(context.waker().clone());
        self.work.as_mut().poll(context)
    }
}

/// A view model's state: shared by its intents and the work they leave running, each change said to its view. Clones
/// are the same state.
pub struct State<T> {
    inner: Rc<Inner<T>>,
}

struct Inner<T> {
    value: RefCell<T>,
    scope: Scope,
}

impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        State {
            inner: self.inner.clone(),
        }
    }
}

impl<T: 'static> State<T> {
    pub fn new(value: T, scope: &Scope) -> State<T> {
        State {
            inner: Rc::new(Inner {
                value: RefCell::new(value),
                scope: scope.clone(),
            }),
        }
    }

    pub fn scope(&self) -> &Scope {
        &self.inner.scope
    }

    /// The state, to read: let go of before it is changed.
    pub fn get(&self) -> Ref<'_, T> {
        self.inner.value.borrow()
    }

    pub fn read<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.inner.value.borrow())
    }

    /// Changes it, and tells the view.
    #[cfg_attr(any(test, feature = "test-hooks"), track_caller)]
    pub fn update<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        let made = change(&mut self.inner.value.borrow_mut());
        self.inner.scope.changed();
        made
    }

    /// Changes what the view doesn't show, and tells it nothing.
    pub fn quietly<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        change(&mut self.inner.value.borrow_mut())
    }

    /// Changes it where `change` says it did, telling the view only then.
    #[cfg_attr(any(test, feature = "test-hooks"), track_caller)]
    pub fn update_if(&self, change: impl FnOnce(&mut T) -> bool) -> bool {
        let changed = change(&mut self.inner.value.borrow_mut());
        if changed {
            self.inner.scope.changed();
        }
        changed
    }

    #[cfg_attr(any(test, feature = "test-hooks"), track_caller)]
    pub fn set(&self, value: T) {
        self.update(|was| *was = value);
    }

    /// A hold on it that doesn't keep it: what work it started reads it by, so the work ends with the model.
    pub fn downgrade(&self) -> WeakState<T> {
        WeakState {
            inner: Rc::downgrade(&self.inner),
        }
    }
}

impl<T: 'static> State<Option<T>> {
    /// What it holds, taken from it, telling the view only where it held something: one that takes as it draws would
    /// otherwise be drawn again for ever.
    #[cfg_attr(any(test, feature = "test-hooks"), track_caller)]
    pub fn take(&self) -> Option<T> {
        let taken = self.inner.value.borrow_mut().take();
        if taken.is_some() {
            self.inner.scope.changed();
        }
        taken
    }
}

impl<T: Clone + 'static> State<T> {
    /// A copy of it.
    pub fn cloned(&self) -> T {
        self.inner.value.borrow().clone()
    }
}

/// A view model's state, held by its work without keeping it.
pub struct WeakState<T> {
    inner: Weak<Inner<T>>,
}

impl<T> Clone for WeakState<T> {
    fn clone(&self) -> Self {
        WeakState {
            inner: self.inner.clone(),
        }
    }
}

impl<T> WeakState<T> {
    pub fn upgrade(&self) -> Option<State<T>> {
        self.inner.upgrade().map(|inner| State { inner })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_store::testing::TestRuntime;

    #[test]
    fn a_change_tells_the_view_and_work_stops_with_its_task() {
        let runtime = TestRuntime::new();
        let (scope, changes) = Scope::counted(runtime.runtime());
        let state = State::new(0, &scope);
        state.update(|n| *n += 1);
        assert_eq!(changes.get(), 1);
        assert!(!state.update_if(|_| false));
        assert_eq!(changes.get(), 1, "nothing changed, nothing told");
        let held = State::new(Some(1), &scope);
        assert_eq!((held.take(), changes.get()), (Some(1), 2));
        assert_eq!((held.take(), changes.get()), (None, 2));

        let ticking = state.downgrade();
        let sleeps = scope.clone();
        let task = scope.spawn(async move {
            loop {
                sleeps.sleep(100).await;
                let Some(state) = ticking.upgrade() else {
                    return;
                };
                state.update(|n| *n += 1);
            }
        });
        runtime.run();
        runtime.adjust(250);
        assert_eq!(*state.get(), 3);
        drop(task);
        runtime.adjust(1_000);
        assert_eq!(*state.get(), 3, "stopped with its task");
    }

    /// A view that alone draws what its models read is told as it lands, and nothing else in the window is drawn again for it; a
    /// press is told to all.
    #[test]
    fn what_lands_is_told_to_the_view_that_alone_draws_it() {
        let (scope, told) = Scope::counted(TestRuntime::new().runtime());
        let was = moved();
        scope.landed();
        assert_eq!((told.get(), moved()), (1, was + 1), "others may draw it");
        let alone = scope.clone().reads_alone();
        alone.landed();
        assert_eq!((told.get(), moved()), (2, was + 1));
        alone.changed();
        assert_eq!((told.get(), moved()), (3, was + 2));
    }
}
