//! Parts of a view drawn again only as what they are drawn from changes, so a frame costs what changed in it: the
//! pointer over a row, a letter typed or a switch turning draws the part it is in, and the rest of the window comes
//! from the last frame (GPUI's `kept`, vendor/README.md, patch 92).
//!
//! What a part is drawn from, and how a change of it is known:
//!
//! - **Its view**, and any other entity it reads: by `notify`, seen by itself.
//! - **The view models** ([`crate::model`]), which are shared by `Rc`: by [`moved`], which every one of them moves as it
//!   says it changed. So a part is drawn again as any model says it did, whichever it reads.
//! - **The kit's theme, the words' language, the text's size, motion**: by the whole window, which is drawn again whole.
//! - **Anything else** has to be in its key, or to notify the view.
//!
//! What moves by itself in a part (a transition, a caret, a spinner drawn by its view) notifies the part it is in and no
//! other. What asks for the next frame straight from a view's `render`, outside any part, draws every part of it again.

use gpui_kit::{Context, ElementId, Entity, IntoElement, Kept, Render, Window, kept};

use crate::model::moved;

/// A part of the view `cx` is of, drawn by `draw`: again only as the view is notified, or a model says it changed.
///
/// `draw` runs once the view's `render` is over, and again whenever something in the part changes, with no `render` before it.
/// What `render` works out and `draw` uses is then as it was when the view was last drawn: what isn't the view's, a model's
/// or an entity's goes in [`part_by`]'s key.
pub fn part<V: 'static, E: IntoElement>(
    id: impl Into<ElementId>,
    cx: &Context<V>,
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> E + 'static,
) -> Kept<(u64, ())> {
    part_by(id, (), cx, draw)
}

/// [`part`], and drawn again as `key` isn't what it was.
pub fn part_by<V: 'static, K: PartialEq + 'static, E: IntoElement>(
    id: impl Into<ElementId>,
    key: K,
    cx: &Context<V>,
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> E + 'static,
) -> Kept<(u64, K)> {
    let view = cx.entity();
    kept(id, (moved(), key), move |window, cx| {
        view.update(cx, |view, cx| draw(view, window, cx).into_any_element())
    })
}

/// A view in another, drawn again only as it is notified, or a model says it changed.
pub fn view<V: Render>(view: &Entity<V>) -> Kept<u64> {
    view.clone().kept_by(moved())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::{
        AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, Modifiers,
        ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
        TestAppContext, VisualTestContext, Window, div, point, px, rgb,
    };

    use super::{part, view};
    use crate::model::Scope;

    type Drawn = Rc<RefCell<Vec<&'static str>>>;

    /// A screen in small, as the window and Settings lay theirs out: a bar, a page with something on it that takes the
    /// pointer and a composer, and over them a dialog with a switch.
    struct Screen {
        composer: Entity<Composer>,
        page: SharedString,
        on: bool,
        open: bool,
        drawn: Drawn,
    }

    struct Composer {
        words: SharedString,
        drawn: Drawn,
    }

    impl Render for Composer {
        fn render(&mut self, _: &mut Window, _: &mut Context<Composer>) -> impl IntoElement {
            self.drawn.borrow_mut().push("composer");
            div().h(px(20.)).child(self.words.clone())
        }
    }

    impl Render for Screen {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Screen>) -> impl IntoElement {
            let bar = part("bar", cx, |this, _, _| {
                this.drawn.borrow_mut().push("bar");
                div().h(px(20.)).child("bar")
            });
            let page = part("page", cx, |this, _, _| {
                this.drawn.borrow_mut().push("page");
                div()
                    .child(
                        div()
                            .id("row")
                            .h(px(20.))
                            .hover(|style| style.bg(rgb(0xff0000)))
                            .child(this.page.clone()),
                    )
                    .child(view(&this.composer))
            })
            .stays(self.open);
            let dialog = part("dialog", cx, |this, _, cx| {
                this.drawn.borrow_mut().push("dialog");
                let on = this.on;
                div()
                    .id("switch")
                    .size(px(40.))
                    .occlude()
                    .child(if on { "on" } else { "off" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.on = !this.on;
                        cx.notify();
                    }))
            });
            div().size_full().child(bar).child(page).children(
                self.open
                    .then(|| div().absolute().top(px(100.)).left(px(0.)).child(dialog)),
            )
        }
    }

    fn screen(
        open: bool,
        cx: &mut TestAppContext,
    ) -> (Entity<Screen>, Drawn, &mut VisualTestContext) {
        let drawn = Drawn::default();
        let told = drawn.clone();
        let (screen, cx) = cx.add_window_view(|_, cx| Screen {
            composer: cx.new(|_| Composer {
                words: "a".into(),
                drawn: told.clone(),
            }),
            page: "page".into(),
            on: false,
            open,
            drawn: told,
        });
        cx.run_until_parked();
        drawn.borrow_mut().clear();
        (screen, drawn, cx)
    }

    /// What was drawn since, which leaves nothing stale.
    fn since(drawn: &Drawn, cx: &mut VisualTestContext) -> Vec<&'static str> {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        std::mem::take(&mut *drawn.borrow_mut())
    }

    fn stale(cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|window, cx| window.stale_in_frame(cx))
    }

    #[gpui_kit::test]
    fn a_press_in_a_dialog_draws_none_of_the_page_under_it(cx: &mut TestAppContext) {
        let (screen, drawn, cx) = screen(true, cx);
        cx.simulate_click(point(px(10.), px(110.)), Modifiers::none());
        let after = since(&drawn, cx);
        assert!(after.contains(&"dialog"), "{after:?}");
        assert!(
            !after.contains(&"page") && !after.contains(&"composer"),
            "{after:?}"
        );
        assert!(screen.read_with(cx, |screen, _| screen.on));
        // Closed, what changed in the page meanwhile is drawn.
        screen.update(cx, |screen, cx| {
            screen.page = "another".into();
            cx.notify();
        });
        assert!(!since(&drawn, cx).contains(&"page"));
        screen.update(cx, |screen, cx| {
            screen.open = false;
            cx.notify();
        });
        assert!(since(&drawn, cx).contains(&"page"));
        assert_eq!(stale(cx), None);
    }

    #[gpui_kit::test]
    fn a_letter_draws_the_composer_alone(cx: &mut TestAppContext) {
        let (screen, drawn, cx) = screen(false, cx);
        let composer = screen.read_with(cx, |screen, _| screen.composer.clone());
        composer.update(cx, |composer, cx| {
            composer.words = "b".into();
            cx.notify();
        });
        assert_eq!(since(&drawn, cx), ["composer"]);
        assert_eq!(stale(cx), None);
    }

    #[gpui_kit::test]
    fn the_pointer_over_the_page_draws_the_page_alone(cx: &mut TestAppContext) {
        let (_screen, drawn, cx) = screen(false, cx);
        cx.simulate_mouse_move(point(px(10.), px(30.)), None, Modifiers::none());
        assert_eq!(since(&drawn, cx), ["page"]);
        assert_eq!(stale(cx), None);
    }

    #[gpui_kit::test]
    fn a_model_that_changed_draws_every_part_and_what_is_written_none(cx: &mut TestAppContext) {
        let (screen, drawn, cx) = screen(false, cx);
        let runtime = althar_store::testing::TestRuntime::new();
        let (scope, _) = Scope::counted(runtime.runtime());
        scope.clone().apart().changed();
        screen.update(cx, |_, cx| cx.notify());
        // The parts are the screen's, which said it changed; the composer in one of them isn't.
        assert_eq!(since(&drawn, cx), ["bar", "page"]);
        scope.changed();
        screen.update(cx, |_, cx| cx.notify());
        assert_eq!(since(&drawn, cx), ["bar", "page", "composer"]);
    }
}
