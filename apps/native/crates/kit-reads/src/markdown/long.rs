//! A long text, laid out only about what shows of it.
//!
//! A browser skips what is off its screen; here everything drawn is laid out again each frame, so a message of
//! thousands of blocks would cost all of them for each word it gains. In a long one ([`is_long`]), those away from what shows
//! are held as empty room, as tall as they were when last drawn. One not drawn yet is guessed at, and drawn a few at a
//! time until the text's height is right.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
};

use althar_kit::css::El;
use gpui_kit::{
    AnyElement, App, Bounds, Div, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, ScrollHandle, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div,
};

/// How many blocks a text has before it is laid out in part: one still being written, which is laid out again for each
/// word, and one that is still, which keeps all it holds in a screen reader's reach for longer. What isn't drawn has no
/// place in its tree.
const GROWING: usize = 60;
const STILL: usize = 240;

/// Whether a text of `count` blocks, still being written or not, is laid out in part.
pub fn is_long(count: usize, streaming: bool) -> bool {
    #[cfg(test)]
    if WHOLE.get() {
        return false;
    }
    count > if streaming { GROWING } else { STILL }
}

#[cfg(test)]
thread_local! {
    /// Lays out every text whole, for a test to hold one laid out in part against.
    pub(super) static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How many items a list has before it is laid out in part, and how many lines of code a block, or bytes.
const ITEMS: usize = 400;
const LINES: usize = 1_200;
const BYTES: usize = 100_000;
/// How many lines of code are laid out together in one that is, and how many bytes at most.
const TOGETHER: usize = 40;
const BYTES_TOGETHER: usize = 8_000;

/// How many rows a table has before it is laid out in part: each is as many cells as it has columns.
const ROWS: usize = 120;

/// Whether a table of `count` rows is laid out in part.
pub fn is_long_table(count: usize) -> bool {
    #[cfg(test)]
    if WHOLE.get() {
        return false;
    }
    count > ROWS
}

/// Whether a list of `count` items is laid out in part.
pub fn is_long_list(count: usize) -> bool {
    #[cfg(test)]
    if WHOLE.get() {
        return false;
    }
    count > ITEMS
}

/// The parts a long block of code is laid out in, each some of its lines; or of one line longer than anyone reads, some of
/// its letters, which then start a row of their own. None for one that isn't long.
pub fn parts_of(text: &str) -> Vec<Range<usize>> {
    #[cfg(test)]
    if WHOLE.get() {
        return Vec::new();
    }
    let lines = text.bytes().filter(|byte| *byte == b'\n').count() + 1;
    if lines <= LINES && text.len() <= BYTES {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let mut from = 0;
    while from <= text.len() {
        let ends = (text[from..].match_indices('\n')).map(|(at, _)| from + at);
        // After as many whole lines as fit, or the first, or the text's last.
        let mut to = None;
        for end in ends.chain([text.len()]).take(TOGETHER) {
            if to.is_some() && end - from > BYTES_TOGETHER {
                break;
            }
            to = Some(end);
        }
        let mut to = to.unwrap_or(text.len());
        let cut = to - from > BYTES_TOGETHER * 2;
        if cut {
            to = text.floor_char_boundary(from + BYTES_TOGETHER);
        }
        parts.push(from..to);
        from = if cut { to } else { to + 1 };
    }
    parts
}

/// The lists and the code of a text that are long themselves, each by its id.
#[derive(Clone, Default)]
pub struct Longs {
    kept: Rc<RefCell<HashMap<ElementId, Rc<RefCell<Long>>>>>,
    /// Whether some of what a frame drew is still to be measured.
    pub unmeasured: Rc<Cell<bool>>,
    /// Whether all of them are drawn whatever shows, for their words to be copied.
    pub all: Rc<Cell<bool>>,
}

impl Longs {
    /// Draws into `out`, whose host is `host`, those of `count` parts that show, and room for the rest; `guess` says how tall
    /// one may be, and `draw` adds one; `margin` is the first's own above it, which moves what holds them down.
    pub fn draw(
        &self,
        id: ElementId,
        mut out: El,
        host: Stateful<Div>,
        (count, margin): (usize, f32),
        guess: impl Fn(usize) -> f32,
        mut draw: impl FnMut(El, usize) -> El,
    ) -> El {
        if self.all.get() {
            return (0..count).fold(out, draw).on(host);
        }
        let long = (self.kept.borrow_mut().entry(id).or_default()).clone();
        let (parts, unmeasured) = long.borrow_mut().parts(count, guess);
        if unmeasured {
            self.unmeasured.set(true);
        }
        for part in parts {
            out = match part {
                Part::Block(at) => draw(out, at),
                Part::Held {
                    blocks,
                    gap,
                    height,
                } => out.child(room(if blocks.start == 0 { margin } else { gap }, height)),
            };
        }
        let handle = long.borrow().handle.clone();
        (out.on(host.track_scroll(&handle))).finish(move |host| watched(host, long))
    }
}

/// How many of a column's are all drawn, before only those about what shows are.
const COLUMN: usize = 20;

/// A column of `count`, a gap of its own style's between them, each as tall as it is: `el`, a box with no scroll of its own,
/// holding those about what shows of it, and the room of the rest, as a long text's blocks are. One that grows at its end, as
/// what an agent says on the way while it works, then costs what shows of it, however long it has worked. All are drawn where
/// the window is read whole, or what is selected in it copied. `guess` says how tall one not drawn yet may be; `draw` makes
/// one, a kept part that no selector sees beside the others, as which are beside it changes with what shows.
pub fn column(
    id: ElementId,
    el: El,
    count: usize,
    guess: impl Fn(usize) -> f32,
    draw: impl Fn(usize) -> AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let long = window.use_keyed_state(id.clone(), cx, |_, _| {
        Rc::new(RefCell::new(Long::default()))
    });
    let long = long.read(cx).clone();
    let host = div().id(id);
    #[cfg(test)]
    let whole = WHOLE.get();
    #[cfg(not(test))]
    let whole = false;
    let whole = whole || window.is_read_whole() || althar_kit::text::selection::copying_all(cx);
    if whole || count <= COLUMN {
        return (0..count)
            .fold(el, |el, at| el.element_quiet(draw(at), true))
            .on(host);
    }
    let (parts, unmeasured) = long.borrow_mut().parts(count, guess);
    if unmeasured {
        window.request_animation_frame();
    }
    let mut el = el;
    for part in parts {
        el = match part {
            Part::Block(at) => el.element_quiet(draw(at), true),
            // The column's own gap is before it too.
            Part::Held { height, .. } => el.child(room(0., height)),
        };
    }
    let handle = long.borrow().handle.clone();
    el.on(host.track_scroll(&handle))
        .finish(move |host| watched(host, long))
}

/// The margin of a list's first item, which moves all it is the first of down.
pub const ITEM_MARGIN: f32 = 3.;

/// The room of what isn't drawn.
pub fn room(gap: f32, height: f32) -> El {
    El::new()
        .style("margin-top", format!("{gap}px"))
        .style("height", format!("{height}px"))
}

/// `host`, which holds a long text's parts, seeing what shows of it.
pub fn watched(host: Stateful<Div>, long: Rc<RefCell<Long>>) -> AnyElement {
    // Beside its blocks, out of the tree selectors read (`.md > :last-child`).
    host.relative()
        .child(
            canvas(
                move |bounds, window, _| {
                    // What shows of it, and how far past that it is drawn, to go along as it is scrolled.
                    let (view, drawn) = (window.shown_mask().bounds, window.content_mask().bounds);
                    let from = |edge: Pixels| f32::from(edge - bounds.top());
                    let (top, bottom) = (from(view.top()), from(view.bottom()));
                    let past = (view.top() - drawn.top()).max(drawn.bottom() - view.bottom());
                    let mut long = long.borrow_mut();
                    long.past = f32::from(past).clamp(0., PAST);
                    if long.saw(top, bottom) {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// How far past what shows of it a part is drawn to go along as it scrolls, at most ([`gpui_kit::Kept::travels`]).
const PAST: f32 = 600.;
/// How many blocks not measured yet are drawn in a frame beside those that show.
const MEASURED: usize = 16;
/// How many are drawn at either end before what shows of the text is known.
const FIRST: usize = 30;

/// A block's room: from the bottom of the one before to its top, and its own height; `known` once it was drawn at the
/// width the text has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    gap: f32,
    height: f32,
    known: bool,
}

/// What a frame draws of a long text: blocks, or the room some take.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Block(usize),
    Held {
        blocks: Range<usize>,
        /// From the block before to their top, and as tall as they are together.
        gap: f32,
        height: f32,
    },
}

/// A long text's blocks as last laid out.
#[derive(Default)]
pub struct Long {
    pub handle: ScrollHandle,
    rooms: Vec<Room>,
    width: f32,
    drawn: Vec<Part>,
    /// What shows of it, from its top, in the last frame.
    pub shows: Option<(f32, f32)>,
    /// How far past that it was drawn.
    past: f32,
    /// What showed when what it draws was chosen.
    chosen: Option<(f32, f32)>,
}

impl Long {
    /// What to draw of `count` blocks, of which `guess` says how tall one not drawn yet may be; and whether some are
    /// still to be measured.
    pub fn parts(&mut self, count: usize, guess: impl Fn(usize) -> f32) -> (Vec<Part>, bool) {
        self.measure();
        self.rooms.truncate(count);
        while self.rooms.len() < count {
            self.rooms.push(Room {
                gap: 10.,
                height: guess(self.rooms.len()),
                known: false,
            });
        }
        let mut wanted = vec![false; count];
        match self.shows {
            None => {
                for (at, wanted) in wanted.iter_mut().enumerate() {
                    *wanted = at < FIRST || at + FIRST >= count;
                }
            }
            Some((top, bottom)) => {
                let reach = self.reach(top, bottom);
                let mut at = 0.;
                for (room, wanted) in self.rooms.iter().zip(&mut wanted) {
                    let start = at + room.gap;
                    at = start + room.height;
                    *wanted = at >= top - reach && start <= bottom + reach;
                }
            }
        }
        // The last is the one that grows.
        if let Some(last) = wanted.last_mut() {
            *last = true;
        }
        // Those not measured, from the end, where a text being written is read.
        let mut unmeasured = false;
        let mut more = MEASURED;
        for at in (0..count).rev() {
            if !self.rooms[at].known && !wanted[at] {
                unmeasured = true;
                if more == 0 {
                    break;
                }
                more -= 1;
                wanted[at] = true;
            }
        }
        let mut parts: Vec<Part> = Vec::new();
        for (at, wanted) in wanted.into_iter().enumerate() {
            let room = self.rooms[at];
            match (wanted, parts.last_mut()) {
                (true, _) => parts.push(Part::Block(at)),
                (false, Some(Part::Held { blocks, height, .. })) => {
                    blocks.end = at + 1;
                    *height += room.gap + room.height;
                }
                (false, _) => parts.push(Part::Held {
                    blocks: at..at + 1,
                    gap: if at == 0 { 0. } else { room.gap },
                    height: room.height,
                }),
            }
        }
        self.drawn.clone_from(&parts);
        self.chosen = self.shows;
        (parts, unmeasured)
    }

    /// Reads how tall each block of the last frame was, from the boxes its parts were laid out in.
    fn measure(&mut self) {
        let boxes: Option<Vec<Bounds<Pixels>>> = (0..self.drawn.len())
            .map(|at| self.handle.bounds_for_item(at))
            .collect();
        let Some(boxes) = boxes else { return };
        let width = f32::from(self.handle.bounds().size.width);
        if (width - self.width).abs() > 0.5 {
            // Laid out at another width, each is as tall as it was, near enough, until it is drawn again.
            self.rooms.iter_mut().for_each(|room| room.known = false);
            self.width = width;
        }
        let mut before: Option<f32> = None;
        for (part, at) in self.drawn.iter().zip(&boxes) {
            if let Part::Block(block) = part
                && let Some(room) = self.rooms.get_mut(*block)
            {
                *room = Room {
                    gap: before.map_or(0., |before| f32::from(at.top()) - before),
                    height: at.size.height.into(),
                    known: true,
                };
            }
            before = Some(at.bottom().into());
        }
    }

    /// How far past what shows its blocks are laid out: as much again either way, and, drawn past that itself, twice as far, as it
    /// says where it is only once it was scrolled past what was drawn.
    fn reach(&self, top: f32, bottom: f32) -> f32 {
        (bottom - top).max(self.past * 2.)
    }

    /// Hears what shows of the text, once a frame is laid out: whether another is to be drawn for it, as it was
    /// scrolled further than what was laid out reaches.
    pub fn saw(&mut self, top: f32, bottom: f32) -> bool {
        self.shows = Some((top, bottom));
        let reach = self.reach(top, bottom).max(1.);
        self.chosen.is_none_or(|(was, to)| {
            (was - top).abs() > reach / 2. || (to - bottom).abs() > reach / 2.
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(count: usize) -> Long {
        Long {
            rooms: vec![
                Room {
                    gap: 10.,
                    height: 20.,
                    known: true
                };
                count
            ],
            ..Long::default()
        }
    }

    #[test]
    fn draws_what_shows_and_a_screen_either_side_and_holds_the_rest_as_tall_as_it_was() {
        let mut long = known(100);
        long.shows = Some((900., 1200.));
        let (parts, unmeasured) = long.parts(100, |_| 0.);
        assert!(!unmeasured);
        // 30 px a block: from 600 to 1500 is blocks 19 to 49.
        let blocks: Vec<usize> = (parts.iter())
            .filter_map(|part| match part {
                Part::Block(at) => Some(*at),
                Part::Held { .. } => None,
            })
            .collect();
        assert_eq!(blocks, (19..=49).chain([99]).collect::<Vec<_>>());
        assert_eq!(
            parts[0],
            Part::Held {
                blocks: 0..19,
                gap: 0.,
                height: 19. * 20. + 18. * 10.
            }
        );
        // The room held and what is drawn come to the whole's height.
        let tall: f32 = (parts.iter())
            .map(|part| match part {
                Part::Block(_) => 30.,
                Part::Held { gap, height, .. } => gap + height,
            })
            .sum();
        assert_eq!(tall, 100. * 30. - 10.);
    }

    #[test]
    fn long_code_is_laid_out_in_parts_that_hold_all_of_it() {
        let whole = |text: &str| {
            let parts = parts_of(text);
            let mut said = String::new();
            for (at, part) in parts.iter().enumerate() {
                // A part that isn't on from within a line starts the next.
                if at > 0 && parts[at - 1].end < part.start {
                    said.push('\n');
                }
                said.push_str(&text[part.clone()]);
                assert!(part.len() <= BYTES_TOGETHER * 2, "{part:?}");
            }
            assert_eq!(said, text);
            parts.len()
        };
        assert!(parts_of(&"a line\n".repeat(LINES - 1)).is_empty());
        assert_eq!(whole(&"a line\n".repeat(4_000)), 101);
        whole(&"a line".repeat(50_000));
        whole(&format!(
            "{}\n{}\nb\n\n",
            "中".repeat(60_000),
            "a".repeat(9_000)
        ));
        whole(&"\n".repeat(5_000));
    }

    #[test]
    fn measures_a_few_more_each_frame_until_all_are() {
        let mut long = known(0);
        long.shows = Some((0., 10.));
        let (parts, unmeasured) = long.parts(200, |_| 20.);
        let drawn = parts.iter().filter(|part| matches!(part, Part::Block(_)));
        assert!(unmeasured && drawn.count() <= MEASURED + 3);
    }

    #[test]
    fn draws_again_only_once_what_shows_moved_far() {
        let mut long = known(100);
        long.shows = Some((0., 300.));
        long.parts(100, |_| 0.);
        assert!(!long.saw(100., 400.));
        assert!(long.saw(200., 500.));
    }
}
