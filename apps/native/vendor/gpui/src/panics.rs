//! An app that goes on after code of its own panicked ([`App::carry_on_after_panics`]), as a page does after an error in a
//! handler of it: the panic ends what it was in, and nothing else.
//!
//! Without it a panic on the app's thread unwinds through the platform's loop and the process ends. GPUI can't just be
//! entered again, as an update hands out what it works on: the window, the entity, an emitter's listeners. Each is put
//! back as the panic passes it, and it is caught where all is in its place: at a window's update
//! ([`crate::AppContext::update_window`]), which then has no answer; at each effect; at a listener; at a task; and where the
//! platform calls the app.
//!
//! A window that was being drawn is half drawn, and can't be drawn again: it is given up ([`Panicked::drawing`]). Nothing
//! updates it from then on, and it closes once the app was told, which opens another in its place.

use std::{
    any::Any,
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::Rc,
};

use crate::{AnyWindowHandle, App, Effect, WindowBounds, WindowId};

thread_local! {
    /// Whether the app on this thread goes on.
    static GOES_ON: Cell<bool> = const { Cell::new(false) };
}

/// What was thrown.
pub(crate) type Thrown = Box<dyn Any + Send>;

/// What a panic that was caught ended.
#[derive(Clone, Copy, Debug)]
pub struct Panicked {
    /// The window it was in.
    pub window: AnyWindowHandle,
    /// Where that stands.
    pub bounds: WindowBounds,
    /// Whether it was being drawn: it is given up, and closes after this.
    pub drawing: bool,
}

pub(crate) type OnPanicked = Rc<dyn Fn(Panicked, &mut App)>;

/// Runs `f`, a task or what the platform calls the app by, on the app's thread: nothing where it panicked and the app goes
/// on. The panic hook has said it.
pub fn carrying_on<R>(f: impl FnOnce() -> R) -> Option<R> {
    if !GOES_ON.get() {
        return Some(f());
    }
    catching(f).map_err(let_go).ok()
}

/// Runs `f`, whose panic is for the caller to go on with ([`on_with`]) once what it handed out is back.
pub(crate) fn catching<R>(f: impl FnOnce() -> R) -> Result<R, Thrown> {
    catch_unwind(AssertUnwindSafe(f))
}

pub(crate) fn on_with<R>(made: Result<R, Thrown>) -> R {
    made.unwrap_or_else(|thrown| resume_unwind(thrown))
}

/// What was thrown is let go of; one that panics as it goes ends no more than it did.
pub(crate) fn let_go(thrown: Thrown) {
    if let Err(again) = catching(|| drop(thrown)) {
        std::mem::forget(again);
    }
}

/// An update under way, which a panic that passes it ends.
pub(crate) struct UnderWay(pub(crate) Option<Rc<Cell<usize>>>);

impl Drop for UnderWay {
    fn drop(&mut self) {
        if let Some(updates) = self.0.take() {
            updates.update(|count| count.saturating_sub(1));
        }
    }
}

impl App {
    /// Has the app go on after a panic in what it runs on its own thread, and tells `told` of each that was in a window, once
    /// the update it was in is over. The panic hook hears of every one as it happens. A build whose panics abort ends all
    /// the same, and so does an app that panics as it unwinds.
    pub fn carry_on_after_panics(&mut self, told: impl Fn(Panicked, &mut App) + 'static) {
        GOES_ON.set(true);
        self.on_panicked = Some(Rc::new(told));
    }

    /// Runs `f` in the app: nothing where it panicked and the app goes on.
    pub(crate) fn caught<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        carrying_on(|| f(self))
    }

    /// Whether the app goes on after a panic in a window: it hears of it then, once the update it was in is over, and the
    /// window closes after where it was being drawn.
    pub(crate) fn goes_on_past(&mut self, panicked: Panicked) -> bool {
        let Some(told) = self.on_panicked.clone().filter(|_| GOES_ON.get()) else {
            return false;
        };
        let id = panicked.window.window_id();
        if let Some(window) = self.windows.get_mut(id).and_then(Option::as_mut) {
            window.given_up = panicked.drawing;
            window.refresh_whole();
        }
        let callback = Box::new(move |cx: &mut App| {
            cx.caught(|cx| told(panicked, cx));
            if panicked.drawing {
                cx.close_given_up(id);
            }
        });
        self.push_effect(Effect::Defer { callback });
        true
    }

    fn close_given_up(&mut self, id: WindowId) {
        let there = self.windows.get_mut(id).and_then(Option::as_mut);
        if let Some(window) = there.filter(|window| window.given_up) {
            window.given_up = false;
            window.removed = true;
            let handle = window.handle;
            let _ = self.update_window_id(handle.window_id(), |_, _, _| {});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GOES_ON, Panicked};
    use crate::{
        AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
        ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div,
        point, px, size,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    /// The app goes on for as long as the test runs, and says nothing of its panics.
    struct GoesOn;
    impl Drop for GoesOn {
        fn drop(&mut self) {
            GOES_ON.set(false);
        }
    }

    fn goes_on(cx: &mut TestAppContext) -> (GoesOn, Rc<RefCell<Vec<Panicked>>>) {
        let told = Rc::new(RefCell::new(Vec::new()));
        let heard = told.clone();
        cx.update(|cx| {
            cx.carry_on_after_panics(move |panicked, _| heard.borrow_mut().push(panicked))
        });
        (GoesOn, told)
    }

    #[derive(Default)]
    struct Model {
        count: usize,
        breaks: bool,
    }
    impl EventEmitter<()> for Model {}

    /// A window that breaks as its model says, as it is drawn or pressed.
    struct View {
        model: Entity<Model>,
        breaks_pressed: bool,
        drawn: Rc<Cell<usize>>,
    }
    impl Render for View {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn.set(self.drawn.get() + 1);
            let model = self.model.read(cx);
            if model.breaks {
                panic!("it can't be drawn");
            }
            let breaks = self.breaks_pressed;
            div()
                .size_full()
                .on_mouse_down(
                    crate::MouseButton::Left,
                    cx.listener(move |view, _, _, cx| {
                        view.model.update(cx, |model, cx| {
                            model.count += 1;
                            cx.notify();
                            if breaks {
                                panic!("the press can't be answered");
                            }
                        });
                    }),
                )
                .child("words")
        }
    }

    fn window(
        cx: &mut TestAppContext,
        model: &Entity<Model>,
        breaks_pressed: bool,
    ) -> (Rc<Cell<usize>>, VisualTestContext) {
        let (drawn, model) = (Rc::new(Cell::new(0)), model.clone());
        let count = drawn.clone();
        let handle = cx.add_window(|_, cx| {
            cx.observe(&model, |_, _, cx| cx.notify()).detach();
            View {
                model,
                breaks_pressed,
                drawn: count,
            }
        });
        let mut cx = VisualTestContext::from_window(handle.into(), cx);
        cx.simulate_resize(size(px(100.), px(100.)));
        cx.run_until_parked();
        (drawn, cx)
    }

    #[gpui::test]
    fn a_press_that_panics_leaves_its_window_as_it_was_to_the_next(cx: &mut TestAppContext) {
        let (_on, told) = goes_on(cx);
        let model = cx.new(|_| Model::default());
        let (drawn, mut cx) = window(cx, &model, true);
        for press in 1..4 {
            let before = drawn.get();
            cx.simulate_mouse_down(
                point(px(5.), px(5.)),
                crate::MouseButton::Left,
                Default::default(),
            );
            // What it did before it broke is done, and shows.
            assert_eq!(cx.update(|_, cx| model.read(cx).count), press);
            assert!(drawn.get() > before);
        }
        let told = told.borrow();
        assert_eq!(told.len(), 3);
        assert!(told.iter().all(|one| !one.drawing));
        assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    }

    #[gpui::test]
    fn a_window_that_panics_as_it_is_drawn_closes_and_the_others_go_on(cx: &mut TestAppContext) {
        let (_on, told) = goes_on(cx);
        let (broken, whole) = (cx.new(|_| Model::default()), cx.new(|_| Model::default()));
        let (_, mut other) = window(cx, &whole, false);
        let (_, first) = window(cx, &broken, false);
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
        cx.update(|cx| {
            broken.update(cx, |model, cx| {
                model.breaks = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        drop(first);
        assert_eq!(told.borrow().len(), 1);
        assert!(told.borrow()[0].drawing);
        assert_eq!(cx.update(|cx| cx.windows().len()), 1);
        // What it was drawn from is there still, and the other window hears a press.
        assert!(cx.update(|cx| broken.read(cx).breaks));
        other.simulate_mouse_down(
            point(px(5.), px(5.)),
            crate::MouseButton::Left,
            Default::default(),
        );
        assert_eq!(cx.update(|cx| whole.read(cx).count), 1);
    }

    #[gpui::test]
    fn a_window_that_panics_as_it_is_first_drawn_is_told_of_and_closes(cx: &mut TestAppContext) {
        let (_on, told) = goes_on(cx);
        let model = cx.new(|_| Model {
            count: 0,
            breaks: true,
        });
        let opened = Rc::new(Cell::new(false));
        let heard = opened.clone();
        cx.update(|cx| {
            let opening = cx.open_window(Default::default(), move |_, cx| {
                cx.new(|_| View {
                    model,
                    breaks_pressed: false,
                    drawn: Rc::default(),
                })
            });
            cx.spawn(async move |_| heard.set(opening.await.is_ok()))
                .detach();
        });
        cx.run_until_parked();
        assert_eq!(told.borrow().len(), 1);
        assert!(told.borrow()[0].drawing);
        // Who opened it goes on, with a window that is closed.
        assert!(opened.get());
        assert!(cx.update(|cx| cx.windows().is_empty()));
    }

    #[gpui::test]
    fn a_listener_that_panics_is_called_again_and_those_after_it_hear_too(cx: &mut TestAppContext) {
        let (_on, _) = goes_on(cx);
        let model = cx.new(|_| Model::default());
        let heard: Rc<RefCell<Vec<&str>>> = Rc::default();
        let (breaks, after, deferred) = (heard.clone(), heard.clone(), heard.clone());
        let _subscriptions = cx.update(|cx| {
            [
                cx.subscribe(&model, move |model, _: &(), cx| {
                    breaks.borrow_mut().push("breaks");
                    model.update(cx, |model, cx| {
                        cx.notify();
                        let none: Option<usize> = (model.count > 100).then_some(1);
                        model.count = none.unwrap();
                    });
                }),
                cx.subscribe(&model, move |_, _: &(), _| after.borrow_mut().push("after")),
            ]
        });
        for _ in 0..2 {
            let deferred = deferred.clone();
            cx.update(|cx| {
                model.update(cx, |_, cx| cx.emit(()));
                cx.defer(|_| panic!("it can't be done later either"));
                cx.defer(move |_| deferred.borrow_mut().push("deferred"));
            });
        }
        let once = ["breaks", "after", "deferred"];
        assert_eq!(*heard.borrow(), [once, once].concat());
    }

    #[gpui::test]
    #[should_panic(expected = "the press can't be answered")]
    fn an_app_that_doesnt_say_so_ends_with_its_panic(cx: &mut TestAppContext) {
        let model = cx.new(|_| Model::default());
        let (_, mut cx) = window(cx, &model, true);
        cx.simulate_mouse_down(
            point(px(5.), px(5.)),
            crate::MouseButton::Left,
            Default::default(),
        );
    }
}
