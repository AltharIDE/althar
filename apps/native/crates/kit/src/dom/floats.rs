//! `--composer-floats` (`Composer.tsx`, `TaskFace.module.css`): what floats on a composer's top edge takes no room, so
//! it says how tall it is to the face it stands in (the nearest `data-floats-host` on the web), which keeps the end of
//! the thread, and the pill that goes back to it, clear of it. The composer and the face are of two areas that never
//! import each other, so what passes between them is here.

//!
//! The composer is a part of its own, copied from the last frame while nothing in it moves, or drawn with the face around it
//! copied (`css::kept`). So a height said stands until what said it is gone, not until a frame says nothing; and the face
//! is told by what it read.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext as _, ElementId, Entity, IntoElement, RenderOnce, Styled as _,
    Window, canvas,
};

use crate::primitives::{Provide, provided};

/// A face something may float in.
pub struct FloatsHost {
    height: Cell<f32>,
    /// What said its height last: gone, nothing floats, unless another took its place.
    by: Cell<Option<gpui_kit::EntityId>>,
    /// Read by the face, and told as the height moves.
    moved: Entity<()>,
}

impl FloatsHost {
    fn set(&self, height: f32, cx: &mut App) {
        if self.height.replace(height) != height {
            let moved = self.moved.clone();
            cx.defer(move |cx| moved.update(cx, |_, cx| cx.notify()));
        }
    }
}

/// The face `id`'s host, and how tall what floats in it is as it was last placed: 0 with nothing there.
pub fn floats_host(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> (Rc<FloatsHost>, f32) {
    let host = window
        .use_keyed_state(id, cx, |_, cx| {
            Rc::new(FloatsHost {
                height: Cell::default(),
                by: Cell::default(),
                moved: cx.new(|_| ()),
            })
        })
        .read(cx)
        .clone();
    host.moved.read(cx);
    let height = host.height.get();
    (host, height)
}

/// `child`, with what floats in it telling `host`.
pub fn hosting(host: Rc<FloatsHost>, child: impl IntoElement) -> Provide {
    Provide::new(host, child)
}

/// What tells the face around it how tall what holds it is, put in what floats (placed, so that it fills it); none
/// where nothing hosts it.
pub fn telling_floats() -> Option<AnyElement> {
    let host = provided::<FloatsHost>()?;
    Some(Telling { host }.into_any_element())
}

#[derive(IntoElement)]
struct Telling {
    host: Rc<FloatsHost>,
}

impl RenderOnce for Telling {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Held for as long as this is on the page, copied or drawn: released, nothing floats.
        let told = window.use_keyed_state("telling-floats", cx, |_, cx| {
            let own = cx.entity_id();
            cx.on_release(move |told: &mut Option<Rc<FloatsHost>>, cx| {
                if let Some(host) = told.take()
                    && host.by.get() == Some(own)
                {
                    host.set(0., cx);
                }
            })
            .detach();
            None
        });
        let (host, own) = (self.host, told.entity_id());
        told.update(cx, |told, _| *told = Some(host.clone()));
        canvas(
            move |bounds, _, cx| {
                host.by.set(Some(own));
                host.set(f32::from(bounds.size.height).round(), cx);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{
        AppContext as _, Context, ParentElement as _, Render, TestAppContext, VisualTestContext,
        div, px,
    };

    use super::*;
    use crate::css::kept;

    /// A face with a composer that is a part of its own, on which something floats.
    struct Face {
        composer: Entity<Composer>,
        heights: Rc<RefCell<Vec<f32>>>,
    }

    struct Composer {
        floats: Option<f32>,
        drawn: usize,
    }

    impl Render for Composer {
        fn render(&mut self, _: &mut Window, _: &mut Context<Composer>) -> impl IntoElement {
            self.drawn += 1;
            let tray = |height| (div().relative().h(px(height))).children(telling_floats());
            div().w(px(100.)).h(px(50.)).children(self.floats.map(tray))
        }
    }

    impl Render for Face {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Face>) -> impl IntoElement {
            // Made and thrown away first, as where a part in it was drawn alone and then with it.
            floats_host("host", window, cx);
            let (host, height) = floats_host("host", window, cx);
            self.heights.borrow_mut().push(height);
            let composer = self.composer.clone();
            let composer = kept("composer", (), move |_, _| composer.clone());
            div().size_full().child(hosting(host, composer))
        }
    }

    #[test]
    fn what_floats_keeps_its_height_while_its_part_is_copied_and_the_face_hears_it_drawn_alone() {
        let mut app = TestAppContext::single();
        app.update(crate::init);
        let heights = Rc::<RefCell<Vec<f32>>>::default();
        let told = heights.clone();
        let composer = app.new(|_| Composer {
            floats: Some(26.),
            drawn: 0,
        });
        let held = composer.clone();
        let (face, cx) = app.add_window_view(|_, _| Face {
            composer: held,
            heights: told,
        });
        let last = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            // What is gone is let go of in the app's next turn, as its next frame begins.
            cx.update(|_, _| ());
            cx.run_until_parked();
            heights.borrow().last().copied()
        };
        assert_eq!(last(cx), Some(26.));
        // The face is drawn again and again, and the composer copied.
        let drawn = composer.read_with(cx, |composer, _| composer.drawn);
        heights.take();
        for _ in 0..3 {
            face.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
        assert_eq!(heights.take(), [26., 26., 26.]);
        assert_eq!(composer.read_with(cx, |one, _| one.drawn), drawn);
        // Only the composer is told of what floats on it now.
        for floats in [Some(40.), None, Some(12.)] {
            composer.update(cx, |composer, cx| {
                composer.floats = floats;
                cx.notify();
            });
            assert_eq!(last(cx), Some(floats.unwrap_or(0.)));
        }
    }
}
