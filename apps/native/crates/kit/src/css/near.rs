//! A long list whose rows are all as tall as each other, drawn only near the view: what is above and below stands in one
//! block as tall as it. Come to, a screen is drawn anew, and a list of hundreds would be most of what that costs. Read whole
//! (a screen reader, Tab, all of it copied), every row is there, as on a page.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, Styled as _, Window, canvas_again, div,
};

use super::El;
use crate::text::selection;

/// How far past what shows rows are drawn, in px: a scroll finds them there.
const BEYOND: f32 = 600.;
/// How near the last of them comes to the view before more are drawn.
const NEARS: f32 = 120.;

/// The rows of a long list that are drawn this time.
pub struct Near {
    count: usize,
    /// How tall a row is with the gap after it, and the gap.
    tall: f32,
    gap: f32,
    drawn: Range<usize>,
    kept: Rc<RefCell<Range<usize>>>,
}

/// The rows that show between `top` and `foot` of the list, of `count`.
fn between(top: f32, foot: f32, tall: f32, count: usize) -> Range<usize> {
    if foot <= top {
        return 0..0;
    }
    let at = |y: f32| (y / tall).max(0.);
    let (from, to) = (at(top).floor() as usize, at(foot).ceil() as usize);
    from.min(count)..to.min(count)
}

impl Near {
    /// Those of the list `id`'s `count` rows, each `row` px tall with `gap` after it.
    pub fn new(
        id: ElementId,
        count: usize,
        (row, gap): (f32, f32),
        window: &mut Window,
        cx: &mut App,
    ) -> Near {
        let tall = row + gap;
        // As it is first drawn, where it is isn't known: a window of them from the first. Then it goes by where it is, whatever
        // the window comes to be.
        let first = || {
            let view = f32::from(window.viewport_size_unasked().height);
            RefCell::new(between(0., view, tall, usize::MAX))
        };
        let first = first();
        let kept = window
            .use_keyed_state(id, cx, |_, _| Rc::new(first))
            .read(cx)
            .clone();
        let drawn = match window.is_read_whole() || selection::copying_all(cx) {
            true => 0..count,
            false => {
                let kept = kept.borrow();
                kept.start.min(count)..kept.end.min(count)
            }
        };
        Near {
            count,
            tall,
            gap,
            drawn,
            kept,
        }
    }

    /// Which rows are to be given to [`fill`](Self::fill).
    pub fn rows(&self) -> Range<usize> {
        self.drawn.clone()
    }

    /// `list` with `rows` in it, each its own child as the web's are, and the room of those that aren't.
    pub fn fill(self, list: El, rows: impl IntoIterator<Item = impl IntoElement>) -> El {
        let Near {
            count,
            tall,
            gap,
            drawn,
            kept,
        } = self;
        let room = |rows: usize| {
            (rows > 0).then(|| {
                El::new()
                    .style("flex", "none")
                    .style("height", format!("{}px", rows as f32 * tall - gap))
            })
        };
        let (above, below) = (room(drawn.start), room(count - drawn.end));
        let watches = canvas_again(
            move |bounds, window, _| {
                let view = window.content_mask().bounds;
                let top = f32::from(view.top() - bounds.top());
                let foot = f32::from(view.bottom() - bounds.top());
                if foot <= 0. || top >= f32::from(bounds.size.height) {
                    return;
                }
                let needs = between(top - NEARS, foot + NEARS, tall, count);
                if needs.start < drawn.start || needs.end > drawn.end {
                    *kept.borrow_mut() = between(top - BEYOND, foot + BEYOND, tall, usize::MAX);
                    window.refresh_before_shown();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
        let list = list.style("position", "relative").children(above);
        (rows.into_iter().fold(list, El::element))
            .children(below)
            .element(div().absolute().inset_0().child(watches).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle,
        StatefulInteractiveElement as _, Styled as _, Window, div, point, px,
    };

    use super::{Near, between};
    use crate::{css::El, harness::app};

    /// A list of 500 rows in a view of six, and those drawn.
    struct Long(ScrollHandle, Rc<RefCell<Vec<usize>>>);

    impl Render for Long {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Long>) -> impl IntoElement {
            let near = Near::new("near".into(), 500, (34., 1.), window, cx);
            self.1.replace(near.rows().collect());
            let rows = near
                .rows()
                .map(|_| El::new().tag("li").style("height", "34px"));
            let rows: Vec<El> = rows.collect();
            let list = near.fill(
                El::new()
                    .tag("ul")
                    .id("list")
                    .style("margin", "0")
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("gap", "1px"),
                rows,
            );
            div()
                .id("view")
                .h(px(210.))
                .overflow_y_scroll()
                .track_scroll(&self.0)
                .child(list)
        }
    }

    #[test]
    fn a_long_list_draws_the_rows_that_show_wherever_it_is_scrolled_to() {
        let mut app = app();
        let (scroll, drawn) = (ScrollHandle::new(), Rc::new(RefCell::new(Vec::new())));
        let (view, cx) = app.add_window_view(|_, _| Long(scroll.clone(), drawn.clone()));
        cx.run_until_parked();
        assert!(drawn.borrow().contains(&0) && drawn.borrow().len() < 80);
        // As long as all its rows.
        assert_eq!(f32::from(scroll.max_offset().y), 500. * 35. - 1. - 210.);
        for top in [7000., 17_200., 0.] {
            scroll.set_offset(point(px(0.), px(-top)));
            view.update(cx, |_, cx| cx.notify());
            // In the one frame that shows it there.
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let first = (top / 35.) as usize;
            let drawn = drawn.borrow();
            assert!(
                (first..first + 6).all(|row| drawn.contains(&row)),
                "{top}: {drawn:?}"
            );
            assert!(drawn.len() < 80);
        }
    }

    #[test]
    fn the_rows_between_two_places_are_those_any_of_which_shows() {
        assert_eq!(between(0., 100., 35., 500), 0..3);
        assert_eq!(between(-80., 100., 35., 500), 0..3);
        assert_eq!(between(36., 70., 35., 500), 1..2);
        assert_eq!(between(17_400., 17_600., 35., 500), 497..500);
        assert_eq!(between(100., 0., 35., 500), 0..0);
    }
}
