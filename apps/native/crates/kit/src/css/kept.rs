//! A part of a component drawn again only when what it is drawn from isn't the same: a row of a long list, a card, a
//! block of a thread. The rest of the frames it comes from the last one (GPUI's `kept`, vendor/README.md, patch
//! 108), so the pointer over one row, or a switch turned in it, costs that row.
//!
//! [`kept`] takes a key: everything the part reads that isn't a GPUI entity, compared by `PartialEq`. What reaches the part
//! from around it is compared for it ([`Around`]): the elements it stands in and beside, whose classes, attributes, states
//! and custom properties its selectors read, the text style it inherits, the theme, what it asks for of what is
//! [`provided`] to it, and the layer and the selection it is in. Drawn again with nothing around it drawn, it is put back in all of that.
//!
//! What the part does when pressed is made once, when it is drawn, and stays as it was while the part is kept. A handler that
//! uses what changes without the part being drawn again (the others' state, a list it adds to) reads it from a [`Latest`],
//! which its component sets anew each time it is drawn.
//!
//! [`provided`]: crate::primitives::provide::provided

use std::{any::Any, cell::RefCell, rc::Rc};

use gpui_kit::{App, BorrowAppContext as _, ElementId, Entity, Surroundings, Window};

pub use gpui_kit::kept;

use super::{el::Seat, sticky};
use crate::control::{fieldset_disabled, within_fieldset};
use crate::{
    primitives::{overlay, provide, retheme},
    text::selection::{self, Selection},
    theme::Theme,
};

/// The key of a part drawn anew with all it is in, and by itself as its own state moves: what slides or is dragged in it
/// draws the part for each frame of that, and nothing around it. Never what it was.
pub struct Anew;

impl PartialEq for Anew {
    fn eq(&self, _: &Anew) -> bool {
        false
    }
}

/// Has GPUI's kept parts, the window's own too, drawn by what the kit's elements read of what is around them.
pub(crate) fn init(cx: &mut App) {
    cx.set_surroundings(Kit);
}

struct Kit;

/// What is around a part.
struct Around {
    seat: Seat,
    /// Each held, so that none is another at the same address; those the part doesn't ask for change under it.
    provided: RefCell<Vec<Rc<dyn Any>>>,
    /// The kinds of those that it asked for.
    read: provide::Read,
    /// The theme, which a part can set anew for what it holds.
    theme: &'static althar_tokens::Theme,
    /// The page's, where that is one a part set anew: what opens over the window is drawn in it.
    page: Option<&'static althar_tokens::Theme>,
    layers: overlay::Within,
    /// The overlay's it is recorded in, for the gallery and the tests: none of what it is drawn from.
    layer: crate::observe::Layer,
    selected_in: Vec<Entity<Selection>>,
    /// Whether it is in a disabled fieldset.
    off: bool,
    /// What scrolls it, for what sticks in it: none of what it is drawn from, as it is drawn anew where it is moved.
    holding: sticky::Around,
}

impl Around {
    /// Whether of each kind the part asked for, `now` gives the one it `was` given.
    fn gives_the_same(&self, was: &[Rc<dyn Any>], now: &[Rc<dyn Any>]) -> bool {
        self.read.borrow().iter().all(|kind| {
            let of = |all| provide::innermost(all, *kind).map(|(_, value)| value);
            match (of(was), of(now)) {
                (Some(was), Some(now)) => Rc::ptr_eq(was, now),
                (was, now) => was.is_none() && now.is_none(),
            }
        })
    }
}

impl Surroundings for Kit {
    fn now(&self, cx: &App) -> Rc<dyn Any> {
        // What these are told as something is laid out isn't told again by a copy, and changes what is beside it.
        #[cfg(any(test, feature = "test-support"))]
        assert!(
            !crate::text::clamp::counts() && !crate::text::inline::asked(),
            "a kept part is no block of a clamp, nor a box of a line: keep what holds it"
        );
        Rc::new(Around {
            seat: Seat::now(),
            provided: RefCell::new(provide::all()),
            read: provide::Read::default(),
            theme: cx.global::<Theme>().tokens,
            page: retheme::around(),
            layers: overlay::Within::now(),
            layer: crate::observe::Layer::now(),
            selected_in: selection::around(),
            off: fieldset_disabled(cx),
            holding: sticky::Around::now(),
        })
    }

    fn same(&self, was: &dyn Any, now: &dyn Any) -> bool {
        let (Some(was), Some(now)) = (was.downcast_ref::<Around>(), now.downcast_ref::<Around>())
        else {
            return false;
        };
        let same = was.seat == now.seat
            && std::ptr::eq(was.theme, now.theme)
            && was.page.map(std::ptr::from_ref) == now.page.map(std::ptr::from_ref)
            && was.layers == now.layers
            && was.off == now.off
            && was.selected_in == now.selected_in
            && was.gives_the_same(&was.provided.borrow(), &now.provided.borrow());
        if same {
            now.read.replace(was.read.borrow().clone());
            now.seat.wears(&was.seat);
        }
        same
    }

    fn same_inside(&self, inside: &dyn Any, was: &dyn Any, now: &dyn Any) -> bool {
        let each = [inside, was, now].map(|one| one.downcast_ref::<Around>());
        let [Some(inside), Some(was), Some(now)] = each else {
            return false;
        };
        let (was, now) = (was.provided.borrow(), now.provided.borrow());
        let one = |(one, other): (&Rc<dyn Any>, &Rc<dyn Any>)| Rc::ptr_eq(one, other);
        if was.len() == now.len() && was.iter().zip(&*now).all(one) {
            return true;
        }
        let had = inside.provided.borrow().clone();
        // What it is in was given comes first of what it was, and then what is given to it there.
        if had.len() < was.len() || !was.iter().zip(&had).all(one) {
            return false;
        }
        let has: Vec<Rc<dyn Any>> = now.iter().chain(&had[was.len()..]).cloned().collect();
        let same = inside.gives_the_same(&had, &has);
        // Otherwise it is as it was, for the part to find so as it is drawn.
        if same {
            inside.provided.replace(has);
        }
        same
    }

    fn within(&self, around: &dyn Any, cx: &mut App, draw: &mut dyn FnMut(&mut App)) {
        let Some(around) = around.downcast_ref::<Around>() else {
            return draw(cx);
        };
        let theme = cx.global::<Theme>().tokens;
        let set =
            |tokens, cx: &mut App| cx.update_global(|theme: &mut Theme, _| theme.tokens = tokens);
        if !std::ptr::eq(theme, around.theme) {
            set(around.theme, cx);
        }
        around.seat.within(|| {
            let given = around.provided.borrow().clone();
            provide::providing_all(given, around.read.clone(), || {
                (around.layers).run(|| {
                    selection::within_all(&around.selected_in, || {
                        retheme::within_page(around.page, || {
                            around.holding.within(|| {
                                within_fieldset(around.off, cx, |cx| {
                                    around.layer.within(|| draw(cx))
                                })
                            })
                        })
                    })
                })
            })
        });
        if !std::ptr::eq(theme, around.theme) {
            set(theme, cx);
        }
    }
}

/// What a component last had of something, for the handlers of its kept parts: they were made when their part was drawn, and
/// read it when they are pressed.
pub struct Latest<T>(Rc<RefCell<T>>);

impl<T> Clone for Latest<T> {
    fn clone(&self) -> Self {
        Latest(self.0.clone())
    }
}

impl<T: Clone + 'static> Latest<T> {
    /// `now`, kept under `id` from one drawing of the component to the next.
    pub fn of(id: impl Into<ElementId>, now: T, window: &mut Window, cx: &mut App) -> Latest<T> {
        let first = now.clone();
        let kept = window.use_keyed_state(id, cx, move |_, _| Latest(Rc::new(RefCell::new(first))));
        let latest = kept.read(cx).clone();
        *latest.0.borrow_mut() = now;
        latest
    }

    pub fn get(&self) -> T {
        self.0.borrow().clone()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui_kit::{
        AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, Modifiers,
        MouseButton, ParentElement as _, Render, Role, StatefulInteractiveElement as _,
        Styled as _, TestAppContext, VisualTestContext, canvas, div, point, px,
    };

    use super::*;
    use crate::harness::app;
    use crate::{
        css::{El, Module, el},
        foundations::IconName,
        primitives::{
            IconButton, Tooltip,
            provide::{Provide, provided},
        },
        theme::Appearance,
    };

    /// What is said around the part, each to be changed.
    #[derive(Clone, Default)]
    struct Said {
        colour: Option<&'static str>,
        size: Option<&'static str>,
        width: Option<&'static str>,
        class: bool,
        given: Rc<u32>,
        /// Drawn again with none of it changed.
        again: usize,
    }

    /// A component with a part kept in it, between two others of its own.
    struct Component {
        said: Said,
        drawn: Rc<Cell<usize>>,
        parts: Rc<Cell<usize>>,
        /// Read by the part alone.
        wide: Entity<bool>,
    }

    impl Render for Component {
        fn render(&mut self, _: &mut Window, _: &mut Context<Component>) -> impl IntoElement {
            self.drawn.set(self.drawn.get() + 1);
            let (said, parts, wide) = (self.said.clone(), self.parts.clone(), self.wide.clone());
            let part = kept("part", (), move |_, cx| {
                parts.set(parts.get() + 1);
                let given = provided::<u32>().map_or(0, |given| *given);
                El::new()
                    .on(div().id("group").role(Role::Group))
                    .child(El::new().text(format!("given {given}")))
                    .child(
                        El::new()
                            .id("knob")
                            .style("height", "10px")
                            .style("width", if *wide.read(cx) { "80px" } else { "16px" })
                            .style("transition", "width 200ms linear"),
                    )
            });
            let beside = || El::new().text("beside");
            let mut around = El::new()
                .id("around")
                .style("container-type", "inline-size")
                .style("width", said.width.unwrap_or("300px"))
                .style("--signal", said.colour.unwrap_or("var(--ink)"))
                .style("font-size", said.size.unwrap_or("13px"));
            if said.class {
                around = around.attr("data-open", "");
            }
            let part = El::new().element(Provide::new(said.given.clone(), part));
            around.child(beside()).child(part).child(beside())
        }
    }

    /// The window's own view, which is drawn in every frame.
    struct Shown(Entity<Component>);

    impl Render for Shown {
        fn render(&mut self, _: &mut Window, _: &mut Context<Shown>) -> impl IntoElement {
            self.0.clone().kept()
        }
    }

    fn component(app: &mut TestAppContext) -> (Entity<Component>, &mut VisualTestContext) {
        let (shown, cx) = app.add_window_view(|_, cx| {
            Shown(cx.new(|cx| Component {
                said: Said::default(),
                drawn: Rc::default(),
                parts: Rc::default(),
                wide: cx.new(|_| false),
            }))
        });
        let component = shown.read_with(cx, |shown, _| shown.0.clone());
        for _ in 0..3 {
            parts_drawn(&component, cx, |said| said.again += 1);
        }
        (component, cx)
    }

    /// How often the part was drawn for `change`, which left nothing stale.
    fn parts_drawn(
        component: &Entity<Component>,
        cx: &mut VisualTestContext,
        change: impl FnOnce(&mut Said),
    ) -> usize {
        let parts = component.read_with(cx, |component, _| component.parts.clone());
        parts.set(0);
        component.update(cx, |component, cx| {
            change(&mut component.said);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        // What is around it can be measured as it is drawn, and hold from the next frame.
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let drawn = parts.get();
        assert_eq!(
            cx.update(|window, cx| window.stale_in_frame(cx)),
            None,
            "nothing is stale"
        );
        drawn
    }

    #[test]
    fn a_part_is_drawn_by_what_is_around_it_and_by_nothing_else() {
        let mut app = app();
        let (component, cx) = component(&mut app);
        assert_eq!(parts_drawn(&component, cx, |said| said.again += 1), 0);
        type Change = fn(&mut Said);
        let changes: [(&str, Change); 5] = [
            ("a custom property", |said| {
                said.colour = Some("var(--live)")
            }),
            ("the text it inherits", |said| said.size = Some("20px")),
            ("its container's width", |said| said.width = Some("200px")),
            ("an attribute above it", |said| said.class = true),
            ("what is provided to it", |said| said.given = Rc::new(7)),
        ];
        for (what, change) in changes {
            assert!(parts_drawn(&component, cx, change) > 0, "{what}");
            assert_eq!(
                parts_drawn(&component, cx, |said| said.again += 1),
                0,
                "drawn for {what}, it stays"
            );
        }
    }

    /// A part in a container as wide as it is given, and how often it was drawn.
    struct Within {
        width: f32,
        part: &'static str,
        /// Whether a style of the part's asks if its container is 180px wide at most.
        asks: bool,
        drawn: Rc<Cell<usize>>,
    }

    impl Render for Within {
        fn render(&mut self, _: &mut Window, _: &mut Context<Within>) -> impl IntoElement {
            static CARD: Module = Module::new("board/BoardCard/BoardCard.module.css");
            let (drawn, width, asks) = (self.drawn.clone(), self.part, self.asks);
            let part = kept("part", (), move |_, _| {
                drawn.set(drawn.get() + 1);
                let part = match asks {
                    true => el(&CARD, "kind"),
                    false => El::new(),
                };
                part.style("height", "10px").style("width", width)
            });
            let container = El::new()
                .id("container")
                .style("container-type", "inline-size");
            div().w(px(self.width)).child(container.element(part))
        }
    }

    /// Text made larger, or a panel dragged, has each container another width, and what is in it draws again only where that
    /// is something to it: past a width its own styles ask of it, and not one another screen's do.
    #[test]
    fn a_part_is_drawn_by_what_its_containers_queries_answer_or_by_a_size_it_reads() {
        let drawn_by = |part: &'static str, asks: bool| {
            let mut app = app();
            let drawn: Rc<Cell<usize>> = Rc::default();
            let count = drawn.clone();
            let (view, cx) = app.add_window_view(|_, _| Within {
                width: 200.,
                part,
                asks,
                drawn: count,
            });
            draw(cx);
            view.update(cx, |_, cx| cx.notify());
            draw(cx);
            [190., 170.].map(|width| {
                drawn.set(0);
                view.update(cx, |view, cx| {
                    view.width = width;
                    cx.notify();
                });
                draw(cx);
                let anew = drawn.get() > 0;
                nothing_is_stale(cx);
                anew
            })
        };
        assert_eq!(drawn_by("20px", false), [false, false]);
        assert_eq!(drawn_by("20px", true), [false, true]);
        assert_eq!(drawn_by("40cqi", false), [true, true]);
    }

    /// A part in a container as wide as it is given, which asks how wide that is once it is told to.
    struct AsksLater {
        width: f32,
        asks: Entity<bool>,
        shows: Rc<Cell<bool>>,
    }

    impl Render for AsksLater {
        fn render(&mut self, _: &mut Window, _: &mut Context<AsksLater>) -> impl IntoElement {
            static CARD: Module = Module::new("board/BoardCard/BoardCard.module.css");
            let (asks, shows) = (self.asks.clone(), self.shows.clone());
            let part = kept("part", (), move |_, cx| {
                let shows = shows.clone();
                let part = match *asks.read(cx) {
                    true => el(&CARD, "kind"),
                    false => El::new(),
                };
                part.element(canvas(|_, _, _| (), move |_, _, _, _| shows.set(true)).size(px(10.)))
            });
            let container = El::new()
                .id("container")
                .style("container-type", "inline-size");
            div().w(px(self.width)).child(container.element(part))
        }
    }

    /// A panel opens beside a container in which nothing asks of its width, so nothing is drawn again; then what is in it does.
    #[test]
    fn what_first_asks_a_container_is_answered_by_how_wide_it_is_now() {
        let mut app = app();
        let asks = app.update(|cx| cx.new(|_| false));
        let shows: Rc<Cell<bool>> = Rc::default();
        let (given, seen) = (asks.clone(), shows.clone());
        let (view, cx) = app.add_window_view(|_, _| AsksLater {
            width: 400.,
            asks: given,
            shows: seen,
        });
        draw(cx);
        view.update(cx, |view, cx| {
            view.width = 170.;
            cx.notify();
        });
        draw(cx);
        shows.set(false);
        asks.update(cx, |asks, cx| {
            *asks = true;
            cx.notify();
        });
        draw(cx);
        assert!(!shows.get(), "a kind shows in a card as narrow as 170px");
        nothing_is_stale(cx);
    }

    #[test]
    fn a_part_is_drawn_by_the_theme_the_zoom_less_motion_and_the_words_language() {
        let mut app = app();
        let (component, cx) = component(&mut app);
        let parts = component.read_with(cx, |component, _| component.parts.clone());
        let changes: [fn(&mut Window, &mut App); 4] = [
            |_, cx| Theme::set(Appearance::Dark, cx),
            |window, _| window.set_rem_size(px(20.)),
            |_, cx| cx.set_reduce_motion(true),
            // What no part is told of, as the words' language put in use: said to the windows whole.
            |_, cx| cx.refresh_windows(),
        ];
        for (at, change) in changes.into_iter().enumerate() {
            parts.set(0);
            cx.update(change);
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
            assert!(parts.get() > 0, "change {at}");
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        }
    }

    /// A part in a part, in what is given: words to all of it, made anew each time, and a number to the inner one.
    struct Given {
        /// In an `Rc`, as what is provided is told apart by which it is.
        #[allow(clippy::redundant_allocation)]
        words: Rc<&'static str>,
        /// Whether the inner part asks for the words.
        asks: Entity<bool>,
        /// What each drawing of the inner one had of them, and how many times the outer one was drawn.
        had: Rc<RefCell<Vec<Option<&'static str>>>>,
        outer: Rc<Cell<usize>>,
    }

    impl Render for Given {
        fn render(&mut self, _: &mut Window, _: &mut Context<Given>) -> impl IntoElement {
            let (asks, had, outer) = (self.asks.clone(), self.had.clone(), self.outer.clone());
            let part = kept("outer", (), move |_, _| {
                outer.set(outer.get() + 1);
                let (asks, had) = (asks.clone(), had.clone());
                let inner = kept("inner", (), move |_, cx| {
                    let words = (*asks.read(cx)).then(provided::<&'static str>);
                    let words = words.flatten().map(|words| *words);
                    had.borrow_mut().push(words);
                    El::new().text(words.unwrap_or("none"))
                });
                El::new().element(Provide::new(Rc::new(7u32), inner))
            });
            El::new().element(Provide::new(self.words.clone(), part))
        }
    }

    #[test]
    fn what_a_part_never_asked_for_changes_under_it_and_is_as_it_is_now_once_it_does() {
        let mut app = app();
        let (had, outer) = (Rc::<RefCell<Vec<_>>>::default(), Rc::new(Cell::new(0)));
        let kept = (had.clone(), outer.clone());
        let (given, cx) = app.add_window_view(|_, cx| Given {
            words: Rc::new("one"),
            asks: cx.new(|_| false),
            had: kept.0,
            outer: kept.1,
        });
        cx.run_until_parked();
        let asks = given.read_with(cx, |given, _| given.asks.clone());
        let since = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
            (std::mem::take(&mut *had.borrow_mut()), outer.replace(0))
        };
        since(cx);
        let say = |words, cx: &mut VisualTestContext| {
            given.update(cx, |given, cx| {
                given.words = Rc::new(words);
                cx.notify();
            });
        };
        say("two", cx);
        assert_eq!(since(cx), (vec![], 0), "neither asks for them");
        asks.update(cx, |asks, cx| {
            *asks = true;
            cx.notify();
        });
        assert_eq!(since(cx), (vec![Some("two")], 0), "as they are now");
        say("three", cx);
        assert_eq!(since(cx).0, [Some("three")]);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Draws what is in a part.
    type DrawPart = Rc<dyn Fn(&mut Window, &mut App) -> El>;

    /// A part with something in it for the pointer, and something beside it that is drawn again on its own.
    struct Beside {
        times: usize,
        part: DrawPart,
    }

    impl Render for Beside {
        fn render(&mut self, _: &mut Window, _: &mut Context<Beside>) -> impl IntoElement {
            let part = self.part.clone();
            El::new()
                .style("width", "400px")
                .child(El::new().element(kept("part", (), move |window, cx| part(window, cx))))
                .child(El::new().text(format!("beside {}", self.times)))
        }
    }

    fn beside(
        app: &mut TestAppContext,
        part: impl Fn(&mut Window, &mut App) -> El + 'static,
    ) -> (Entity<Beside>, &mut VisualTestContext) {
        let (view, cx) = app.add_window_view(|_, _| Beside {
            times: 0,
            part: Rc::new(part),
        });
        draw(cx);
        (view, cx)
    }

    /// Draws what changed, and what that asked for.
    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
    }

    fn nothing_is_stale(cx: &mut VisualTestContext) {
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Dragged over from one paragraph to another of a part: selected while the part is copied, and let go of.
    #[test]
    fn text_selected_across_a_part_stays_so_as_the_part_is_copied() {
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let selected = selection.clone();
        let drawn = Rc::new(Cell::new(0));
        let times = drawn.clone();
        let (view, cx) = beside(&mut app, move |_, _| {
            times.set(times.get() + 1);
            let line = |words: &'static str| El::new().style("height", "20px").text(words);
            let lines = El::new().id("page").child(line("one")).child(line("two"));
            El::new().element(selection::selectable(&selected, lines))
        });
        let text = |cx: &mut VisualTestContext| selection.read_with(cx, |it, _| it.text());
        let (from, to) = (point(px(1.), px(10.)), point(px(300.), px(30.)));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(text(cx), "one\ntwo");
        nothing_is_stale(cx);
        draw(cx);
        drawn.set(0);
        view.update(cx, |view, cx| {
            view.times += 1;
            cx.notify();
        });
        draw(cx);
        assert_eq!((drawn.get(), text(cx).as_str()), (0, "one\ntwo"));
        nothing_is_stale(cx);
        selection.update(cx, |selection, cx| selection.clear(cx));
        draw(cx);
        assert_eq!(text(cx), "");
        nothing_is_stale(cx);
    }

    /// The pointer held down on something else, as a card dragged beside them, draws none of the words; on them, it does.
    #[test]
    fn a_pointer_held_down_on_something_else_draws_no_words() {
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let selected = selection.clone();
        let drawn = Rc::new(Cell::new(0));
        let times = drawn.clone();
        let (_, cx) = beside(&mut app, move |_, _| {
            times.set(times.get() + 1);
            let line = |words: &'static str| El::new().style("height", "20px").text(words);
            let lines = El::new().id("page").child(line("one")).child(line("two"));
            El::new().element(selection::selectable(&selected, lines))
        });
        let mut dragged = |from: f32| {
            let at = |x: f32| point(px(x), px(from));
            cx.simulate_mouse_down(at(1.), MouseButton::Left, Modifiers::none());
            draw(cx);
            let dragging = selection.read_with(cx, |it, _| it.is_dragging());
            drawn.set(0);
            for x in [10., 20., 30.] {
                cx.simulate_mouse_move(at(x), MouseButton::Left, Modifiers::none());
                draw(cx);
            }
            let moved = drawn.get();
            cx.simulate_mouse_up(at(30.), MouseButton::Left, Modifiers::none());
            draw(cx);
            nothing_is_stale(cx);
            (dragging, moved)
        };
        assert_eq!(dragged(200.), (false, 0), "pressed far under them");
        let (dragging, moved) = dragged(10.);
        assert!(dragging && moved > 0, "pressed on them: {dragging} {moved}");
    }

    /// A press elsewhere, as on a button that opens a menu, draws the words only where some were selected and aren't now.
    #[test]
    fn a_press_elsewhere_draws_no_words_where_none_were_selected() {
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let selected = selection.clone();
        let drawn = Rc::new(Cell::new(0));
        let times = drawn.clone();
        let (_, cx) = beside(&mut app, move |_, _| {
            times.set(times.get() + 1);
            let lines = El::new().id("page").style("height", "20px").text("one two");
            El::new().element(selection::selectable(&selected, lines))
        });
        let press =
            |at: gpui_kit::Point<gpui_kit::Pixels>, clicks: usize, cx: &mut VisualTestContext| {
                cx.simulate_event(gpui_kit::MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: Modifiers::none(),
                    click_count: clicks,
                    first_mouse: false,
                });
                cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
                draw(cx);
            };
        let (on, elsewhere) = (point(px(2.), px(10.)), point(px(2.), px(200.)));
        draw(cx);
        drawn.set(0);
        press(elsewhere, 1, cx);
        assert_eq!(drawn.get(), 0, "nothing was selected");
        press(on, 2, cx);
        assert_eq!(selection.read_with(cx, |it, _| it.text()), "one");
        drawn.set(0);
        press(elsewhere, 1, cx);
        assert_eq!(selection.read_with(cx, |it, _| it.text()), "");
        assert!(drawn.get() > 0, "it was");
        nothing_is_stale(cx);
    }

    /// Rows of a conversation, each a part, one of them drawn alone by what it reads.
    struct Rows {
        selection: Entity<Selection>,
        said: [&'static str; 3],
        word: Entity<&'static str>,
        drawn: Rc<RefCell<Vec<usize>>>,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Rows>) -> impl IntoElement {
            let rows = self.said.iter().enumerate().map(|(at, said)| {
                let (word, said, all) = (self.word.clone(), *said, self.drawn.clone());
                let row = kept(("row", at), said, move |_, cx| {
                    all.borrow_mut().push(at);
                    let last = if at == 2 { *word.read(cx) } else { "" };
                    let words = format!("{said}{last}");
                    El::new()
                        .id(("line", at))
                        .style("height", "20px")
                        .text(words)
                });
                El::new().element(row)
            });
            let page = El::new().id("page").style("width", "300px");
            // In a box of the page's own, which those drawn again are in another of than those copied.
            let page = page.child(El::new().id("rows").children(rows));
            selection::selectable(&self.selection, page)
        }
    }

    #[test]
    fn words_stay_selected_across_rows_copied_drawn_again_and_drawn_alone() {
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let (selected, drawn) = (selection.clone(), Rc::<RefCell<Vec<_>>>::default());
        let told = drawn.clone();
        let (rows, cx) = app.add_window_view(|_, cx| Rows {
            selection: selected,
            said: ["one", "two", "three"],
            word: cx.new(|_| ""),
            drawn: told,
        });
        draw(cx);
        let text = |cx: &mut VisualTestContext| selection.read_with(cx, |it, _| it.text());
        let (from, to) = (point(px(1.), px(10.)), point(px(290.), px(50.)));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(text(cx), "one\ntwo\nthree");
        draw(cx);
        drawn.borrow_mut().clear();
        // The middle one says something else; those around it are copied, and still selected.
        rows.update(cx, |rows, cx| {
            rows.said[1] = "deux";
            cx.notify();
        });
        draw(cx);
        assert_eq!(drawn.take(), [1]);
        assert_eq!(text(cx), "one\ndeux\nthree");
        nothing_is_stale(cx);
        drawn.borrow_mut().clear();
        // The last grows with nothing around it drawn: what of it was selected is.
        let word = rows.read_with(cx, |rows, _| rows.word.clone());
        word.update(cx, |word, cx| {
            *word = " more";
            cx.notify();
        });
        draw(cx);
        assert_eq!(drawn.take(), [2]);
        assert_eq!(text(cx), "one\ndeux\nthree");
        nothing_is_stale(cx);
        // Nothing of it changed: every row is copied, and what is pressed is found where it is.
        rows.update(cx, |_, cx| cx.notify());
        draw(cx);
        let at = point(px(2.), px(30.));
        for _ in 0..2 {
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        }
        cx.simulate_event(gpui_kit::MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(text(cx), "deux");
        nothing_is_stale(cx);
    }

    /// The rows in a window that isn't drawn again with them, as a conversation is: what holds them all is the same from one frame
    /// to the next, and what holds each is another.
    struct InAWindow(Entity<Rows>);

    impl Render for InAWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<InAWindow>) -> impl IntoElement {
            let rows = self.0.clone();
            div().child(kept("screen", (), move |_, _| {
                El::new().id("screen").element(rows.clone().kept())
            }))
        }
    }

    #[test]
    fn words_selected_keep_their_order_as_some_of_them_are_drawn_again_in_a_window_that_isnt() {
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let selected = selection.clone();
        let (view, cx) = app.add_window_view(|_, cx| {
            InAWindow(cx.new(|cx| Rows {
                selection: selected,
                said: ["one", "two", "three"],
                word: cx.new(|_| ""),
                drawn: Rc::default(),
            }))
        });
        let rows = view.read_with(cx, |view, _| view.0.clone());
        draw(cx);
        let text = |cx: &mut VisualTestContext| selection.read_with(cx, |it, _| it.text());
        cx.simulate_mouse_down(point(px(1.), px(10.)), MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(
            point(px(290.), px(50.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        draw(cx);
        assert_eq!(text(cx), "one\ntwo\nthree");
        nothing_is_stale(cx);
        for (at, said, all) in [
            // One between two that are copied, and then one before.
            (1, "deux", "one\ndeux\nthree"),
            (0, "un", "un\ndeux\nthree"),
            (1, "two", "un\ntwo\nthree"),
        ] {
            rows.update(cx, |rows, cx| {
                rows.said[at] = said;
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert_eq!(text(cx), all);
            nothing_is_stale(cx);
        }
    }

    /// Paragraphs each a part, in words selected as one: the first press on them selects them though both were copied as what
    /// holds them was drawn.
    #[test]
    fn text_of_copied_parts_is_selected_by_the_first_press() {
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let selected = selection.clone();
        let (view, cx) = beside(&mut app, |_, _| El::new());
        let _ = view;
        struct Page(Entity<Selection>);
        impl Render for Page {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let line = |words: &'static str| {
                    El::new().element(kept(words, (), move |_, _| {
                        El::new().style("height", "20px").text(words)
                    }))
                };
                let lines = El::new().id("page").child(line("one")).child(line("two"));
                El::new().element(selection::selectable(&self.0, lines))
            }
        }
        let page = cx.update(|window, cx| window.replace_root(cx, |_, _| Page(selected)));
        draw(cx);
        page.update(cx, |_, cx| cx.notify());
        draw(cx);
        let (from, to) = (point(px(1.), px(10.)), point(px(300.), px(30.)));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(selection.read_with(cx, |it, _| it.text()), "one\ntwo");
    }

    /// A part in a theme made from the page's, drawn alone, opens what it opens over the window in the page's.
    #[test]
    fn a_part_drawn_alone_knows_the_page_s_theme() {
        let mut app = app();
        let (word, pages) = (app.new(|_| 0), Rc::new(RefCell::new(Vec::new())));
        let (read, told) = (word.clone(), pages.clone());
        let (_, cx) = beside(&mut app, move |_, _| {
            let (read, told) = (read.clone(), told.clone());
            let part = kept("inside", (), move |_, cx| {
                read.read(cx);
                let (page, theme) = (retheme::page(cx), cx.global::<Theme>().tokens);
                told.borrow_mut().push(std::ptr::eq(page, theme));
                El::new()
            });
            El::new().element(retheme::Retheme::new(|theme| *theme, part))
        });
        pages.borrow_mut().clear();
        word.update(cx, |_, cx| cx.notify());
        draw(cx);
        let pages = pages.borrow();
        assert!(
            !pages.is_empty() && pages.iter().all(|same| !same),
            "{pages:?}"
        );
    }

    /// A tip opens in a part pointed at, stays as the part is copied, and goes with the pointer.
    #[test]
    fn a_tip_of_something_in_a_part_opens_and_goes_with_the_pointer() {
        let mut app = app();
        let (view, cx) = beside(&mut app, |_, _| {
            let button = IconButton::new("add", IconName::Plus, "Add").tooltip(None);
            El::new().element(Tooltip::new("tip", button, "Add"))
        });
        let tips = |cx: &mut VisualTestContext| {
            // What is read is drawn whole for it; what was drawn before it isn't stale.
            nothing_is_stale(cx);
            cx.update(|window, cx| {
                crate::observe::begin_frame(window);
                window.refresh_whole();
                window.draw(cx).clear(cx);
                (crate::observe::nodes(window).iter())
                    .filter(|one| one.node.role() == Role::Tooltip)
                    .count()
            })
        };
        let wait = |cx: &mut VisualTestContext| {
            cx.executor().advance_clock(Duration::from_millis(600));
            draw(cx);
        };
        cx.simulate_mouse_move(point(px(8.), px(8.)), None, Modifiers::none());
        wait(cx);
        wait(cx);
        assert_eq!(tips(cx), 1);
        view.update(cx, |view, cx| {
            view.times += 1;
            cx.notify();
        });
        draw(cx);
        assert_eq!(tips(cx), 1, "it stays");
        nothing_is_stale(cx);
        // Its first move away could be on the way to the tip.
        for y in [300., 310.] {
            cx.simulate_mouse_move(point(px(390.), px(y)), None, Modifiers::none());
            draw(cx);
        }
        wait(cx);
        wait(cx);
        assert_eq!(tips(cx), 0);
        nothing_is_stale(cx);
    }

    /// A width in the part eases: in frames of the part's own, to its end.
    #[test]
    fn what_moves_in_a_part_draws_the_part_alone() {
        let mut app = app();
        let (component, cx) = component(&mut app);
        let (drawn, parts, wide) = component.read_with(cx, |component, _| {
            (
                component.drawn.clone(),
                component.parts.clone(),
                component.wide.clone(),
            )
        });
        drawn.set(0);
        parts.set(0);
        wide.update(cx, |wide, cx| {
            *wide = true;
            cx.notify();
        });
        for _ in 0..20 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        // 200 ms of it, at 16 ms a frame, and at rest after.
        assert!(
            (10..=16).contains(&parts.get()),
            "in {} frames",
            parts.get()
        );
        assert_eq!(drawn.get(), 0, "what the part is in isn't drawn for it");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Rows under some room, which `over` elements make up, each row a kept part drawn apart.
    struct Apart {
        over: usize,
        drawn: Rc<Cell<usize>>,
    }

    impl Render for Apart {
        fn render(&mut self, _: &mut Window, _: &mut Context<Apart>) -> impl IntoElement {
            let high = format!("{}px", 40 / self.over.max(1));
            let over = (0..self.over).map(|_| El::new().style("height", high.clone()));
            let mut rows = El::new().id("rows").style("--signal", "red").children(over);
            for at in 0..3usize {
                let drawn = self.drawn.clone();
                rows = rows.element_apart(kept(("row", at), (), move |_, _| {
                    drawn.set(drawn.get() + 1);
                    El::new().style("color", "var(--signal)").text("row")
                }));
            }
            rows
        }
    }

    #[test]
    fn a_part_drawn_apart_stays_as_others_come_and_go_beside_it() {
        let mut app = app();
        let (rows, cx) = app.add_window_view(|_, _| Apart {
            over: 1,
            drawn: Rc::default(),
        });
        let mut over = |over| {
            rows.update(cx, |rows, cx| {
                rows.over = over;
                rows.drawn.set(0);
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
            let drawn = rows.read_with(cx, |rows, _| rows.drawn.get());
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            drawn
        };
        over(1);
        // The room is as high, of however many elements it is made: what is under it is drawn from the last frame.
        for elements in [1, 4, 2, 5, 1] {
            assert_eq!(over(elements), 0, "{elements} over them");
        }
    }

    /// Three parts, one with a share of the window's width, one laid out by a media query of it, and one by neither.
    struct Shares(Rc<Cell<[usize; 3]>>);

    impl Render for Shares {
        fn render(&mut self, _: &mut Window, _: &mut Context<Shares>) -> impl IntoElement {
            let part = |at: usize, el: fn() -> El| {
                let drawn = self.0.clone();
                kept(("part", at), (), move |_, _| {
                    let mut counts = drawn.get();
                    counts[at] += 1;
                    drawn.set(counts);
                    el()
                })
            };
            div()
                .w(px(300.))
                .child(part(0, || El::new().style("width", "10vw").text("a share")))
                .child(part(1, || {
                    El::new()
                        .style("container-type", "inline-size")
                        .child(El::new().style("width", "50cqw").text("of its container"))
                }))
                .child(part(2, || El::new().style("width", "90px").text("neither")))
        }
    }

    #[test]
    fn a_window_resized_draws_only_the_parts_whose_styles_go_by_its_size() {
        let mut app = app();
        let drawn = Rc::<Cell<[usize; 3]>>::default();
        let counts = drawn.clone();
        let (_, cx) = app.add_window_view(|_, _| Shares(counts));
        let mut resized = |width: f32| {
            for width in [width, width + 40.] {
                drawn.set([0; 3]);
                cx.simulate_resize(gpui_kit::size(px(width), px(600.)));
                cx.run_until_parked();
            }
            let anew = drawn.get().map(|times| times > 0);
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            anew
        };
        for width in [900., 700.] {
            let [share, _, neither] = resized(width);
            assert!(share, "a share of {width}");
            assert!(!neither, "at {width}");
        }
    }

    /// Two popovers beside a part that has nothing to do with them: opening the second shuts the first.
    struct Two {
        first: Rc<Cell<bool>>,
        beside: Rc<Cell<usize>>,
    }

    impl Render for Two {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Two>) -> impl IntoElement {
            let beside = self.beside.clone();
            let kept_first = window.use_keyed_state("first", cx, |_, _| overlay::Kept::new(false));
            let first = overlay::Changer::new(&kept_first, None, None);
            self.first.set(first.shown(cx));
            let kept_second =
                window.use_keyed_state("second", cx, |_, _| overlay::Kept::new(false));
            let second = overlay::Changer::new(&kept_second, None, {
                let first = first.clone();
                Some(Rc::new(
                    move |open: bool, window: &mut Window, cx: &mut App| {
                        first.change(!open, window, cx);
                    },
                ))
            });
            let part = kept("beside", (), move |_, _| {
                beside.set(beside.get() + 1);
                div().size(px(20.))
            });
            let press = div()
                .id("press")
                .size(px(20.))
                .on_click(move |_, window, cx| second.change(!second.shown(cx), window, cx));
            div().size_full().child(press).child(part)
        }
    }

    /// One press that moves two overlays asks for the frame twice, with nothing changed between: what the two hold is drawn
    /// again, and nothing else is.
    #[test]
    fn a_press_that_moves_two_overlays_draws_no_part_that_reads_neither() {
        let mut app = app();
        let (first, beside) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let (_, cx) = app.add_window_view(|_, _| Two {
            first: first.clone(),
            beside: beside.clone(),
        });
        cx.run_until_parked();
        for shown in [false, true] {
            beside.set(0);
            cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
            cx.run_until_parked();
            assert_eq!(first.get(), shown);
            assert_eq!(beside.get(), 0);
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        }
    }
}
