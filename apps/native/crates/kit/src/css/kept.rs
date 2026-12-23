//! A part of a component drawn again only when what it is drawn from isn't the same: a row of a long list, a card, a
//! block of a thread. The rest of the frames it comes from the last one (GPUI's `kept`, vendor/README.md, patch
//! 82), so the pointer over one row, or a switch turned in it, costs that row.
//!
//! [`kept`] takes a key: everything the part reads that isn't a GPUI entity, compared by `PartialEq`. What reaches the part
//! from around it is compared for it ([`Around`]): the elements it stands in and beside, whose classes, attributes, states
//! and custom properties its selectors read, the text style it inherits, the theme, what is [`provided`] to it, and the
//! layer and the selection it is in. Drawn again with nothing around it drawn, it is put back in all of that.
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
    /// Each held, so that none is another at the same address.
    provided: Vec<Rc<dyn Any>>,
    /// The theme, which a part can set anew for what it holds.
    theme: &'static althar_tokens::Theme,
    layers: overlay::Within,
    selected_in: Vec<Entity<Selection>>,
}

impl PartialEq for Around {
    fn eq(&self, other: &Around) -> bool {
        self.seat == other.seat
            && std::ptr::eq(self.theme, other.theme)
            && self.layers == other.layers
            && self.selected_in == other.selected_in
            && self.provided.len() == other.provided.len()
            && (self.provided.iter().zip(&other.provided))
                .all(|(one, other)| Rc::ptr_eq(one, other))
    }
}

impl Surroundings for Kit {
    fn now(&self, cx: &App) -> Rc<dyn Any> {
        Rc::new(Around {
            seat: Seat::now(),
            provided: provide::all(),
            theme: cx.global::<Theme>().tokens,
            layers: overlay::Within::now(),
            selected_in: selection::around(),
        })
    }

    fn same(&self, one: &dyn Any, other: &dyn Any) -> bool {
        let one = one.downcast_ref::<Around>();
        one.is_some() && one == other.downcast_ref::<Around>()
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
            provide::providing_all(around.provided.clone(), || {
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
