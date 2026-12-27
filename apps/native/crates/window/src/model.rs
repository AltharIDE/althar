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

use althar_store::sync::Runtime;
use futures_lite::future::{BoxedLocal, FutureExt};

thread_local! {
    /// How many times a model on this thread, the window's, said it changed.
    static MOVED: Cell<u64> = const { Cell::new(0) };
    /// How many of those were the clock's alone ([`Scope::ticked`]).
    static TICKED: Cell<u64> = const { Cell::new(0) };
}

/// How many times any model said it changed ([`Scope::changed`]), but for what its own view alone draws: a part of a view drawn at one count is as its models
/// have it for as long as the count stands (`views::parts`).
pub fn moved() -> u64 {
    MOVED.get()
}

/// The same but for the clock's: a part drawn at one count is as its models have it, and tells for itself what it says of
/// the time.
pub fn moved_but_the_clock() -> u64 {
    MOVED.get() - TICKED.get()
}

/// What a view model runs on: the app's executor and clock (a test's in a test), and how it tells its view it changed.
/// Clones are the same; the models a view holds share its scope.
#[derive(Clone)]
pub struct Scope {
    runtime: Runtime,
    changed: Rc<dyn Fn()>,
    /// Whether what changes on it concerns its own view alone ([`Scope::apart`]).
    apart: bool,
    /// How what streams on a thread is told, where its view hears it apart ([`Scope::streaming_to`]).
    streamed: Option<Rc<dyn Fn()>>,
}

impl Scope {
    /// A scope on `runtime`, telling `changed` each time a model on it changes. `changed` is told from inside the
    /// change, so it reads nothing of the model: it marks the view to draw again (GPUI's `notify`).
    pub fn new(runtime: Runtime, changed: impl Fn() + 'static) -> Scope {
        Scope {
            runtime,
            changed: Rc::new(changed),
            apart: false,
            streamed: None,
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

    /// Tells the view a model on it changed.
    pub fn changed(&self) {
        if !self.apart {
            MOVED.set(MOVED.get() + 1);
        }
        (self.changed)();
    }

    /// Tells every view that only the time moved: what says how long ago something was says it again.
    pub fn ticked(&self) {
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
    pub fn update_if(&self, change: impl FnOnce(&mut T) -> bool) -> bool {
        let changed = change(&mut self.inner.value.borrow_mut());
        if changed {
            self.inner.scope.changed();
        }
        changed
    }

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
}
