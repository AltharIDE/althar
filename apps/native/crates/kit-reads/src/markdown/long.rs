//! A long text, laid out only about what shows of it.
//!
//! A browser skips what is off its screen; here everything drawn is laid out again each frame, so a message of
//! thousands of blocks would cost all of them for each word it gains. In a long one ([`is_long`]), those away from what shows
//! are held as empty room, as tall as they were when last drawn. One not drawn yet is guessed at, and drawn a few at a
//! time until the text's height is right.

use std::ops::Range;

use gpui_kit::{Bounds, Pixels, ScrollHandle};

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
                let reach = bottom - top;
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

    /// Hears what shows of the text, once a frame is laid out: whether another is to be drawn for it, as it was
    /// scrolled further than what was laid out reaches.
    pub fn saw(&mut self, top: f32, bottom: f32) -> bool {
        self.shows = Some((top, bottom));
        let reach = (bottom - top).max(1.);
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
