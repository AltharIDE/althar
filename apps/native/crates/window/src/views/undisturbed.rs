//! What moves, kept from what lands in its midst: an answer to a read, or the end of a call, has every screen on show drawn
//! again, which takes longer than a frame of a card on its way to another lane, or of the changes as they open. It is told as that
//! ends, where it asks for that ([`althar_kit::motion::undisturbed`]). Never what a press does: what shows before the next frame does at once, and so does the first to come after it,
//! which is its answer as a rule, and may be what has something move at all.

use std::cell::Cell;
use std::time::{Duration, Instant};

use althar_kit::motion::{undisturbed_at, undisturbed_for};
use gpui_kit::AsyncApp;

use crate::model;

/// How long what came waits at the most: what moves one after another holds nothing for longer.
const AT_MOST: Duration = Duration::from_millis(400);

/// How soon what waits sees that the person pressed again.
const LOOKS: Duration = Duration::from_millis(16);

thread_local! {
    /// How many presses there were as something last came ([`gpui_kit::presses`]): the first after another is told at once.
    static ANSWERED: Cell<Option<u64>> = const { Cell::new(None) };
    /// How many wait to be told.
    static WAITING: Cell<usize> = const { Cell::new(0) };
}

/// Whether something that came is yet to be told: until each view has heard of it, what shows is late and not stale.
#[cfg(any(test, feature = "test-hooks"))]
pub fn waits() -> bool {
    WAITING.get() > 0
}

/// One that waits, for as long as it does: what it waits in may be dropped meanwhile.
pub(super) struct Waits;

impl Waits {
    pub(super) fn new() -> Waits {
        WAITING.set(WAITING.get() + 1);
        Waits
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        WAITING.set(WAITING.get() - 1);
    }
}

/// Whether what changes now is told later: asked as it does, before it is ([`until`]).
pub(super) fn holds() -> bool {
    let answered = ANSWERED.get() == Some(gpui_kit::presses());
    answered && !gpui_kit::press_is_to_show() && undisturbed_at(Instant::now())
}

/// Something changed that the views are to be told of: waits until they may be.
pub(super) async fn until(cx: &mut AsyncApp) {
    waits_until(cx).await;
    model::let_go();
}

async fn waits_until(cx: &mut AsyncApp) {
    if gpui_kit::press_is_to_show() {
        return;
    }
    let presses = gpui_kit::presses();
    if ANSWERED.replace(Some(presses)) != Some(presses) {
        return;
    }
    let mut left = AT_MOST;
    let mut waits = None;
    while !left.is_zero() && gpui_kit::presses() == presses {
        let Some(moves) = cx.update(|cx| undisturbed_for(cx)) else {
            return;
        };
        waits.get_or_insert_with(Waits::new);
        let wait = moves.min(LOOKS).min(left);
        cx.background_executor().timer(wait).await;
        left -= wait;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use althar_kit::motion;
    use gpui_kit::{
        AppContext as _, Context, IntoElement, Render, TestAppContext, VisualTestContext, Window,
        div,
    };

    use super::until;
    use crate::model::moved;

    struct Nothing;
    impl Render for Nothing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Nothing>) -> impl IntoElement {
            div()
        }
    }

    /// What a view was told waits until it has heard, or is gone.
    #[test]
    fn what_was_told_waits_until_it_is_heard() {
        use super::{super::live::once_drawn, waits};
        use futures_lite::future::{block_on, poll_once};
        let (telling, told) = once_drawn();
        assert!(!waits());
        telling();
        telling();
        assert!(waits());
        assert_eq!(block_on(poll_once(told.next())), Some(true));
        assert!(!waits());
        telling();
        assert!(waits());
        drop(told);
        telling();
        assert!(!waits());
    }

    /// Something comes, and how often it was told since.
    fn comes(cx: &mut VisualTestContext) -> Rc<Cell<bool>> {
        let told = Rc::new(Cell::new(false));
        let tells = told.clone();
        cx.update(|_, cx| {
            cx.spawn(async move |cx| {
                until(cx).await;
                tells.set(true);
            })
            .detach();
        });
        cx.run_until_parked();
        told
    }

    fn passes(ms: u64, cx: &mut VisualTestContext) {
        // As the wait looks, each time from when it last did.
        for _ in 0..ms {
            cx.executor().advance_clock(Duration::from_millis(1));
            cx.run_until_parked();
        }
    }

    fn moves(ms: u64, cx: &mut VisualTestContext) {
        cx.update(|_, cx| motion::undisturbed(motion::now(cx), Duration::from_millis(ms)));
    }

    #[gpui_kit::test]
    fn what_lands_in_the_midst_of_what_moves_is_told_as_that_ends(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Nothing);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        // The answer to a press, and what has it move at all.
        assert!(comes(cx).get());
        assert!(comes(cx).get(), "nothing moves");
        moves(100, cx);
        let (one, two) = (comes(cx), comes(cx));
        passes(90, cx);
        assert!(!one.get() && !two.get());
        passes(20, cx);
        assert!(one.get() && two.get());
        assert!(comes(cx).get());
    }

    #[gpui_kit::test]
    fn a_press_waits_for_nothing_and_nothing_waits_for_long(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Nothing);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(comes(cx).get());
        moves(5_000, cx);
        let held = comes(cx);
        cx.simulate_keystrokes("a");
        passes(20, cx);
        assert!(held.get(), "what waited goes with what was pressed");
        assert!(comes(cx).get(), "what answers it");
        let late = comes(cx);
        passes(390, cx);
        assert!(!late.get());
        passes(20, cx);
        assert!(late.get());
        // All that comes before the frame a press shows in is what it does.
        let told = Rc::new(Cell::new(0));
        let tells = told.clone();
        cx.update(|window, cx| {
            window.dispatch_keystroke(gpui_kit::Keystroke::parse("b").unwrap(), cx);
            cx.spawn(async move |cx| {
                for _ in 0..3 {
                    until(cx).await;
                    tells.set(tells.get() + 1);
                }
            })
            .detach();
        });
        cx.run_until_parked();
        assert_eq!(told.get(), 3);
    }

    /// A part goes by how many changes there were: drawn meanwhile for what moves, as the window is for each frame a view
    /// asks for, it is as it was until they are told.
    #[gpui_kit::test]
    fn what_waits_has_no_part_drawn_again_meanwhile(cx: &mut TestAppContext) {
        let runtime = althar_store::testing::TestRuntime::new();
        let (_, cx) = cx.add_window_view(|_, _| Nothing);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        struct Screen(Option<(crate::model::Scope, gpui_kit::Task<()>)>);
        let screen = cx.update(|_, cx| {
            cx.new(|cx| Screen(Some(crate::views::live::hears(runtime.runtime(), cx))))
        });
        let scope = screen.read_with(cx, |screen, _| screen.0.as_ref().unwrap().0.clone());
        scope.changed();
        cx.run_until_parked();
        moves(100, cx);
        let was = moved();
        scope.changed();
        cx.run_until_parked();
        scope.changed();
        assert_eq!(moved(), was);
        passes(120, cx);
        assert_eq!(moved(), was + 2);
        // Nor does a press wait for it, which shows with all that waits.
        moves(5_000, cx);
        let was = moved();
        scope.changed();
        cx.run_until_parked();
        assert_eq!(moved(), was);
        cx.update(|window, cx| {
            window.dispatch_keystroke(gpui_kit::Keystroke::parse("b").unwrap(), cx);
            scope.changed();
            assert_eq!(moved(), was + 2);
        });
    }

    /// What a view asks as it is drawn says nothing: told, it would be drawn again, and ask again.
    #[gpui_kit::test]
    #[should_panic(expected = "said to have changed as it was drawn")]
    fn a_change_said_as_it_is_drawn_fails_its_test(cx: &mut TestAppContext) {
        struct Says(crate::model::Scope);
        impl Render for Says {
            fn render(&mut self, _: &mut Window, _: &mut Context<Says>) -> impl IntoElement {
                self.0.changed();
                div()
            }
        }
        let runtime = althar_store::testing::TestRuntime::new();
        let (scope, _) = crate::model::Scope::counted(runtime.runtime());
        let (_, cx) = cx.add_window_view(|_, _| Says(scope));
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}
