//! A part of a component drawn again only when what it is drawn from isn't the same: a row of a long list, a card, a
//! block of a thread. The rest of the frames it comes from the last one (GPUI's `kept`, vendor/README.md, patch
//! 104), so the pointer over one row, or a switch turned in it, costs that row.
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

use super::el::Seat;
use crate::{
    primitives::{overlay, provide},
    text::selection::{self, Selection},
    theme::Theme,
};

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
    layers: overlay::Within,
    selected_in: Vec<Entity<Selection>>,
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
        Rc::new(Around {
            seat: Seat::now(),
            provided: RefCell::new(provide::all()),
            read: provide::Read::default(),
            theme: cx.global::<Theme>().tokens,
            layers: overlay::Within::now(),
            selected_in: selection::around(),
        })
    }

    fn same(&self, was: &dyn Any, now: &dyn Any) -> bool {
        let (Some(was), Some(now)) = (was.downcast_ref::<Around>(), now.downcast_ref::<Around>())
        else {
            return false;
        };
        let same = was.seat == now.seat
            && std::ptr::eq(was.theme, now.theme)
            && was.layers == now.layers
            && was.selected_in == now.selected_in
            && was.gives_the_same(&was.provided.borrow(), &now.provided.borrow());
        if same {
            now.read.replace(was.read.borrow().clone());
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
                (around.layers).run(|| selection::within_all(&around.selected_in, || draw(cx)))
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
        AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, Render, Role,
        StatefulInteractiveElement as _, TestAppContext, VisualTestContext, div, px,
    };

    use super::*;
    use crate::{
        css::El,
        primitives::{
            harness::app,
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

    #[test]
    fn a_part_is_drawn_by_the_theme_the_zoom_and_less_motion() {
        let mut app = app();
        let (component, cx) = component(&mut app);
        let parts = component.read_with(cx, |component, _| component.parts.clone());
        let changes: [fn(&mut Window, &mut App); 3] = [
            |_, cx| Theme::set(Appearance::Dark, cx),
            |window, _| window.set_rem_size(px(20.)),
            |_, cx| cx.set_reduce_motion(true),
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
                    let words = (*asks.read(cx)).then(|| provided::<&'static str>());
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
        let mut since = |cx: &mut VisualTestContext| {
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
        (drawn.set(0), parts.set(0));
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
}
