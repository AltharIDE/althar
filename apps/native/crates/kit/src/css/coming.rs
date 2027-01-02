//! A long list whose rows come in some at a time: those that show at once, and the rest once nothing moves, so a list of
//! many doesn't hold back the page or the dialog it opens with, nor a frame of how that comes in. Its rows are as tall as
//! they are; where all are as tall as each other, and only those near the view need be there, [`Near`](super::Near) is less.

use gpui_kit::{App, ElementId, Pixels, Window};

use crate::text::selection;

/// How a list's rows come in.
#[derive(Clone, Copy, Debug)]
pub struct Comes {
    /// How low a row is at the least, in px: for how many show at first.
    pub low: f32,
    /// How many more come each time.
    pub each: usize,
}

/// What a list keeps of it. Gone with the list, so one come back to starts with its first rows again.
struct Coming {
    /// How many are drawn.
    came: usize,
    /// All there were.
    all: bool,
    /// How large they were drawn.
    large: (f32, Pixels),
    /// More are due in the next frame.
    more: bool,
    /// They wait for what moves to be still.
    waits: bool,
}

impl Comes {
    /// How many of the list `id`'s `count` rows are drawn this time. All of them where it is read whole, or `whole` says so,
    /// as of one that is scrolled; the rest are to have their room under them.
    pub fn of(
        self,
        id: ElementId,
        count: usize,
        whole: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> usize {
        let whole = whole || window.is_read_whole() || selection::copying_all(cx);
        let view = f32::from(window.viewport_size_unasked().height);
        // Drawn larger or smaller, it is all drawn anew, and has its first rows first too.
        let large = (window.scale_factor(), window.rem_size());
        let coming = window.use_passing_state(id, cx, |_, _| Coming {
            came: 0,
            all: false,
            large,
            more: false,
            waits: false,
        });
        let came = coming.update(cx, |kept, _| {
            if kept.large != large {
                (kept.came, kept.all, kept.large) = (0, false, large);
            }
            let more = std::mem::take(&mut kept.more);
            // One that joins a list all there is in with it.
            kept.came = self.next(count, kept.came, more, whole || kept.all, view);
            kept.all = kept.came == count;
            kept.came
        });
        if came < count {
            // As many come first as show, by how high the window is: once all have, they are there however high it is.
            window.viewport_size();
        }
        if came < count && !coming.read(cx).waits {
            coming.update(cx, |kept, _| kept.waits = true);
            // Under what shows, so nothing misses them: what the list is in is still coming in, which they would hold up.
            window.once_still(cx, move |_, cx| {
                coming.update(cx, |kept, cx| {
                    (kept.more, kept.waits) = (true, false);
                    cx.notify();
                })
            });
        }
        came
    }

    /// How many of `count` are drawn this time, `came` the last, where `more` are due.
    fn next(self, count: usize, came: usize, more: bool, whole: bool, view: f32) -> usize {
        let first = (view / self.low).ceil() as usize;
        // A few more than show are in with them.
        match whole || count <= first + self.each / 2 {
            true => count,
            false => (came + if more { self.each } else { 0 })
                .max(first)
                .min(count),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Comes;

    #[test]
    fn a_long_list_shows_its_first_rows_and_has_the_rest_some_at_a_time() {
        let comes = Comes { low: 60., each: 10 };
        let first = comes.next(60, 0, false, false, 900.);
        assert_eq!(first, 15);
        let none_due = comes.next(60, first, false, false, 900.);
        assert_eq!(none_due, 15);
        let mut came = first;
        let times: Vec<usize> = std::iter::from_fn(|| {
            (came < 60).then(|| {
                came = comes.next(60, came, true, false, 900.);
                came
            })
        })
        .collect();
        assert_eq!(times, [25, 35, 45, 55, 60]);
        assert_eq!(comes.next(20, 0, false, false, 900.), 20);
        assert_eq!(comes.next(60, 0, false, true, 900.), 60);
    }
}
