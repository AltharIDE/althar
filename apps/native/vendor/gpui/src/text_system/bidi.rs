//! Lines with words that read from the right, as UAX #9 orders them.
//!
//! A platform shapes a line whole and hands its glyphs over left to right, which says where a line that never wraps
//! puts them and nothing else: the first words of a paragraph in Arabic are its last glyphs, so it can't be wrapped by
//! walking them, nor a caret placed by looking for the glyph after a byte. [`Bidi`] keeps a line's letters in the order
//! they are read, with the direction of each. A line is wrapped over them, then each row is put in the order it is
//! seen, and the rows stand one after another along the line as those of any other line do: what paints a row, or
//! measures it, does so as before.
//!
//! A line with nothing from the right has none of it, and is asked nothing more than whether it does.

use super::{
    LineLayout, OverflowWrap, ShapedGlyph, ShapedGlyphs, ShapedLine, ShapedRun, WrapBoundary,
};
use crate::{Pixels, point, px};
use smallvec::{SmallVec, smallvec};
use std::{ops::Range, sync::Arc};
use unicode_bidi::{BidiInfo, Level};

/// Whether a text has a letter, or a mark, that makes any of it read from the right.
pub fn has_right_to_left(text: &str) -> bool {
    // Hebrew, the first of them, starts at U+0590, whose first byte is 0xD6.
    text.bytes().any(|byte| byte >= 0xd6)
        && text.chars().any(|letter| {
            matches!(letter,
                '\u{590}'..='\u{8ff}'
                | '\u{200f}'
                | '\u{202b}'
                | '\u{202e}'
                | '\u{2067}'
                | '\u{fb1d}'..='\u{fdff}'
                | '\u{fe70}'..='\u{feff}'
                | '\u{10800}'..='\u{10fff}'
                | '\u{1e800}'..='\u{1efff}')
        })
}

/// Whether a paragraph starts at its right: its first letter reads from there (P2 and P3).
pub fn starts_at_right(text: &str) -> bool {
    has_right_to_left(text)
        && unicode_bidi::get_base_direction(text) == unicode_bidi::Direction::Rtl
}

/// Which way each byte of a text reads, and each of its paragraphs with where it starts, or `base` for all of them. A
/// character that only says which way others read goes with those it says it of (UAX #9, 5.2), so it parts no words.
pub fn reading_levels(text: &str, base: Option<Level>) -> (Vec<Level>, Vec<(Range<usize>, Level)>) {
    use unicode_bidi::BidiClass::{BN, LRE, LRO, PDF, RLE, RLO};
    let info = BidiInfo::new(text, base);
    let paragraphs = info.paragraphs.iter();
    let paragraphs = paragraphs.map(|paragraph| (paragraph.range.clone(), paragraph.level));
    let paragraphs: Vec<_> = paragraphs.collect();
    let mut levels = info.levels;
    let mut near = None;
    let mut settle = |at: usize, letter: char, says: bool| match near.filter(|_| says) {
        Some(near) => levels[at..at + letter.len_utf8()].fill(near),
        None => near = Some(levels[at]),
    };
    for (at, letter) in text.char_indices() {
        let ends = matches!(unicode_bidi::bidi_class(letter), BN | PDF);
        settle(at, letter, ends);
    }
    for (at, letter) in text.char_indices().rev() {
        let starts = matches!(unicode_bidi::bidi_class(letter), LRE | LRO | RLE | RLO);
        settle(at, letter, starts);
    }
    (levels, paragraphs)
}

/// A cluster of a line's glyphs.
#[derive(Clone, Debug)]
struct Letter {
    /// Its first byte in the text.
    index: usize,
    level: Level,
    space: bool,
    /// Its left edge along the line, and its advance.
    x: Pixels,
    width: Pixels,
    /// The advance of all that is read before it.
    before: Pixels,
    run: usize,
    glyphs: Range<usize>,
}

impl Letter {
    /// The edge a caret before it stands at.
    fn start(&self) -> Pixels {
        match self.level.is_rtl() {
            true => self.x + self.width,
            false => self.x,
        }
    }

    /// The edge a caret after it stands at.
    fn end(&self) -> Pixels {
        match self.level.is_rtl() {
            true => self.x,
            false => self.x + self.width,
        }
    }
}

/// The letters of a line with words that read from the right, in the order they are read.
#[derive(Clone, Debug)]
pub struct Bidi {
    base: Level,
    letters: Vec<Letter>,
    /// The letter each row starts with, and where the row starts along the line.
    rows: SmallVec<[(usize, Pixels); 1]>,
}

/// The clusters of a line's glyphs, in the order they are read.
fn letters_of(layout: &LineLayout, level: impl Fn(usize) -> (Level, bool)) -> Vec<Letter> {
    let mut letters: Vec<Letter> = Vec::new();
    for (run_ix, run) in layout.runs.iter().enumerate() {
        let mut at = 0;
        while let Some(first) = run.glyphs.get(at) {
            let marks = run.glyphs[at..]
                .iter()
                .take_while(|glyph| glyph.index == first.index);
            let end = at + marks.count();
            let (level, space) = level(first.index);
            // A mark is set off from where its letter stands, which the shaper puts after it from the right.
            let own = if level.is_rtl() { end - 1 } else { at };
            letters.push(Letter {
                index: first.index,
                level,
                space,
                x: run.glyphs[own].position.x,
                width: px(0.),
                before: px(0.),
                run: run_ix,
                glyphs: at..end,
            });
            at = end;
        }
    }
    let mut right = layout.width;
    for letter in letters.iter_mut().rev() {
        letter.width = right - letter.x;
        right = letter.x;
    }
    letters.sort_by_key(|letter| letter.index);
    letters
}

/// The letters in the order they are seen on one row: the spaces that end it go with the paragraph (L1).
fn seen(row: &[Letter], base: Level) -> Vec<usize> {
    let mut levels: Vec<Level> = row.iter().map(|letter| letter.level).collect();
    let printed = row.iter().rposition(|letter| !letter.space);
    levels[printed.map_or(0, |last| last + 1)..].fill(base);
    BidiInfo::reorder_visual(&levels)
}

/// A line's glyphs put where its letters are seen, a row after another, each starting with the letter `starts` says.
fn set(
    layout: &LineLayout,
    source: &[ShapedRun],
    mut letters: Vec<Letter>,
    base: Level,
    starts: &[usize],
    len: usize,
) -> (LineLayout, SmallVec<[WrapBoundary; 1]>) {
    let mut runs: Vec<ShapedRun> = Vec::new();
    let mut boundaries = SmallVec::new();
    let mut rows = SmallVec::new();
    // Summed in f64: over thousands of letters f32 drifts.
    let mut pen = 0f64;
    for (row, &start) in starts.iter().enumerate() {
        let end = starts.get(row + 1).copied().unwrap_or(letters.len());
        rows.push((start, px(pen as f32)));
        let mut before = pen;
        for letter in &mut letters[start..end] {
            letter.before = px(before as f32);
            before += f64::from(f32::from(letter.width));
        }
        for (place, ordinal) in seen(&letters[start..end], base).into_iter().enumerate() {
            let letter = &mut letters[start + ordinal];
            let from = &source[letter.run];
            if runs.last().is_none_or(|run| run.font_id != from.font_id) {
                runs.push(ShapedRun {
                    font_id: from.font_id,
                    glyphs: ShapedGlyphs::default(),
                });
            }
            let run_ix = runs.len() - 1;
            let glyphs = &mut runs[run_ix].glyphs;
            let first = glyphs.len();
            if place == 0 && row > 0 {
                boundaries.push(WrapBoundary {
                    run_ix,
                    glyph_ix: first,
                });
            }
            let x = px(pen as f32);
            // The letter before its marks, so that a row starts with a glyph that stands where the row does.
            let held = &from.glyphs[letter.glyphs.clone()];
            let own = held
                .iter()
                .position(|glyph| glyph.position.x == letter.x)
                .unwrap_or(0);
            let marks = held.iter().enumerate().filter(|(ix, _)| *ix != own);
            for glyph in std::iter::once(&held[own]).chain(marks.map(|(_, glyph)| glyph)) {
                glyphs.push(ShapedGlyph {
                    position: point(x + glyph.position.x - letter.x, glyph.position.y),
                    index: letter.index,
                    ..glyph.clone()
                });
            }
            letter.run = run_ix;
            letter.glyphs = first..glyphs.len();
            letter.x = x;
            pen += f64::from(f32::from(letter.width));
        }
    }
    let layout = LineLayout {
        font_size: layout.font_size,
        width: px(pen as f32),
        ascent: layout.ascent,
        descent: layout.descent,
        runs,
        len,
        bidi: Some(Box::new(Bidi {
            base,
            letters,
            rows,
        })),
    };
    (layout, boundaries)
}

impl Bidi {
    /// The letter a byte is in, or the first after it.
    fn letter_at(&self, index: usize) -> usize {
        self.letters.partition_point(|letter| letter.index < index)
    }

    /// The index of a letter's left or right edge.
    fn edge(&self, ordinal: usize, right: bool, len: usize) -> usize {
        let letter = &self.letters[ordinal];
        match letter.level.is_rtl() == right {
            true => letter.index,
            false => self.letters[ordinal..]
                .iter()
                .map(|after| after.index)
                .find(|index| *index > letter.index)
                .unwrap_or(len),
        }
    }

    /// The letter at `x`, or the nearest.
    fn letter_under(&self, x: Pixels) -> Option<usize> {
        let away = |letter: &Letter| (letter.x - x).max(x - (letter.x + letter.width));
        let within = |letter: &&Letter| letter.width > px(0.);
        self.letters
            .iter()
            .enumerate()
            .filter(|(_, letter)| within(letter))
            // An edge is the letter's that starts there.
            .min_by(|(_, one), (_, two)| {
                let key = |letter: &Letter| (f32::from(away(letter).max(px(0.))), x < letter.x);
                let ((one_away, one_after), (two_away, two_after)) = (key(one), key(two));
                one_away
                    .total_cmp(&two_away)
                    .then(one_after.cmp(&two_after))
                    .then(
                        two.x
                            .partial_cmp(&one.x)
                            .unwrap_or(std::cmp::Ordering::Equal),
                    )
            })
            .map(|(ordinal, _)| ordinal)
    }

    pub(super) fn index_for_x(&self, x: Pixels) -> usize {
        self.letter_under(x)
            .map_or(0, |ordinal| self.letters[ordinal].index)
    }

    pub(super) fn closest_index_for_x(&self, x: Pixels, len: usize) -> usize {
        self.letter_under(x).map_or(0, |ordinal| {
            let letter = &self.letters[ordinal];
            self.edge(ordinal, x > letter.x + letter.width / 2., len)
        })
    }

    /// Where a caret before a byte stands: at the end of the line where none is after it.
    pub(super) fn x_for_index(&self, index: usize) -> Pixels {
        match self.letters.get(self.letter_at(index)) {
            Some(letter) => letter.start(),
            None => self.letters.last().map_or(px(0.), Letter::end),
        }
    }

    /// Where a caret after the letter before a byte stands: the end of the row the byte starts after.
    pub(super) fn x_after(&self, index: usize) -> Pixels {
        match self.letters[..self.letter_at(index)].last() {
            Some(letter) => letter.end(),
            None => self.x_for_index(index),
        }
    }

    pub(super) fn font_run_for_index(&self, index: usize) -> Option<usize> {
        self.letters
            .get(self.letter_at(index))
            .map(|letter| letter.run)
    }

    /// The bytes of a row, and where it stands along the line.
    pub(super) fn row(
        &self,
        row: usize,
        len: usize,
        width: Pixels,
    ) -> Option<(Range<usize>, Range<Pixels>)> {
        let &(start, left) = self.rows.get(row)?;
        let (end, right) = match self.rows.get(row + 1) {
            Some(&(next, x)) => (self.letters[next].index, x),
            None => (len, width),
        };
        // The first row holds the line's first byte, whichever its first glyph says.
        let start = match row {
            0 => 0,
            _ => self.letters[start].index,
        };
        Some((start..end, left..right))
    }

    /// The advance of the widest row, without the spaces that end it.
    pub(super) fn widest_row(&self) -> Pixels {
        let mut widest = px(0.);
        for (row, &(start, left)) in self.rows.iter().enumerate() {
            let end = self
                .rows
                .get(row + 1)
                .map_or(self.letters.len(), |(next, _)| *next);
            if let Some(last) = self.letters[start..end]
                .iter()
                .rev()
                .find(|letter| !letter.space)
            {
                widest = widest.max(last.before + last.width - left);
            }
        }
        widest
    }
}

impl ShapedLine {
    /// Reads the line as a row of a paragraph that starts at its right, or its left, whatever its own first letter is.
    pub fn read_from(&mut self, right: bool) {
        if self.layout.starts_at_right() == right || self.layout.runs.is_empty() {
            return;
        }
        let base = match right {
            true => Level::rtl(),
            false => Level::ltr(),
        };
        if let Some(layout) = self.layout.reading_from(&self.text, Some(base)) {
            self.layout = Arc::new(layout);
        }
    }

    /// Some of the line's bytes on their own, all of them read one way ([`LineLayout::stretch`]).
    pub fn stretch(&self, range: Range<usize>, from_right: bool) -> ShapedLine {
        let (kept, _) = self.split_at(range.end);
        let (_, kept) = kept.split_at(range.start);
        ShapedLine {
            layout: Arc::new(self.layout.stretch(range, from_right)),
            ..kept
        }
    }
}

impl LineLayout {
    /// The line with its letters known, where the text it was shaped from has any that read from the right.
    pub(super) fn reading(self, text: &str) -> Self {
        if !has_right_to_left(text) || self.runs.is_empty() {
            return self;
        }
        self.reading_from(text, None).unwrap_or(self)
    }

    /// The line read as a paragraph that starts at `base`, or where its first letter reads from.
    fn reading_from(&self, text: &str, base: Option<Level>) -> Option<Self> {
        let (levels, paragraphs) = reading_levels(text, base);
        let (_, base) = *paragraphs.first()?;
        let letters = letters_of(self, |index| {
            let space = text[index..].chars().next();
            (levels[index], space.is_some_and(char::is_whitespace))
        });
        Some(set(self, &self.runs, letters, base, &[0], self.len).0)
    }

    /// Whether the line starts at its right: its first letter reads from there.
    pub fn starts_at_right(&self) -> bool {
        self.bidi.as_ref().is_some_and(|bidi| bidi.base.is_rtl())
    }

    /// The advance of all that is read before a byte, whichever way it reads: how much of a row the text up to there
    /// takes. In a line that only reads from the left it is where the byte's letter stands.
    pub fn advance_before(&self, index: usize) -> Pixels {
        let Some(bidi) = &self.bidi else {
            return self.x_for_index(index);
        };
        match bidi.letters.get(bidi.letter_at(index)) {
            Some(letter) => letter.before,
            None => self.width,
        }
    }

    /// The stretches of the line a range of its text covers, from the left: more than one where the words around its
    /// ends read the other way.
    pub fn spans_of(&self, range: Range<usize>) -> SmallVec<[Range<Pixels>; 1]> {
        let Some(bidi) = &self.bidi else {
            return smallvec![self.x_for_index(range.start)..self.x_for_index(range.end)];
        };
        let held = &bidi.letters[bidi.letter_at(range.start)..];
        let mut spans: Vec<Range<Pixels>> = held
            .iter()
            .take_while(|letter| letter.index < range.end)
            .map(|letter| letter.x..letter.x + letter.width)
            .collect();
        spans.sort_by(|one, two| one.start.0.total_cmp(&two.start.0));
        let mut joined: SmallVec<[Range<Pixels>; 1]> = SmallVec::new();
        for span in spans {
            match joined.last_mut() {
                Some(last) if span.start - last.end < px(0.01) => last.end = last.end.max(span.end),
                _ => joined.push(span),
            }
        }
        joined
    }

    /// Some of the line's bytes on their own, all of them read one way: what a row of runs of its own making, each in
    /// its style, is put together from.
    pub fn stretch(&self, range: Range<usize>, from_right: bool) -> LineLayout {
        let level = match from_right {
            true => Level::rtl(),
            false => Level::ltr(),
        };
        let mut letters = match &self.bidi {
            Some(bidi) => bidi.letters.clone(),
            None => letters_of(self, |_| (Level::ltr(), false)),
        };
        letters.retain(|letter| range.contains(&letter.index));
        for letter in &mut letters {
            letter.index -= range.start;
            (letter.level, letter.space) = (level, false);
        }
        set(self, &self.runs, letters, level, &[0], range.len()).0
    }

    /// The line's two halves, each with its own letters in the order they are seen without the other's.
    pub(super) fn split_reading(&self, bidi: &Bidi, byte_index: usize) -> (LineLayout, LineLayout) {
        let half = |range: Range<usize>| {
            let mut letters = bidi.letters.clone();
            letters.retain(|letter| range.contains(&letter.index));
            for letter in &mut letters {
                letter.index -= range.start;
            }
            set(self, &self.runs, letters, bidi.base, &[0], range.len()).0
        };
        (half(0..byte_index), half(byte_index..self.len))
    }

    /// The line cut before a byte, with `affix` after what is kept, on the side the paragraph ends.
    pub(super) fn cut_reading(&self, bidi: &Bidi, cut: usize, affix: &LineLayout) -> LineLayout {
        let mut letters = bidi.letters.clone();
        letters.retain(|letter| letter.index < cut);
        let mut after = letters_of(affix, |_| (bidi.base, false));
        for letter in &mut after {
            letter.index += cut;
            letter.run += self.runs.len();
        }
        letters.append(&mut after);
        let source: Vec<ShapedRun> = self.runs.iter().chain(&affix.runs).cloned().collect();
        let len = cut + affix.len;
        set(self, &source, letters, bidi.base, &[0], len).0
    }

    /// Wraps the line in the order it is read, as `compute_wrap_boundaries` wraps one from the left, and puts each row
    /// in the order it is seen. `None` where it all fits.
    pub(super) fn wrap_reading(
        &self,
        bidi: &Bidi,
        breaks: &[usize],
        wrap_width: Pixels,
        max_lines: Option<usize>,
        overflow_wrap: OverflowWrap,
    ) -> Option<(LineLayout, SmallVec<[WrapBoundary; 1]>)> {
        let mut starts: SmallVec<[usize; 8]> = smallvec![0];
        let (mut last, mut last_x) = (0, px(0.));
        let mut candidate = None;
        for (ordinal, letter) in bidi.letters.iter().enumerate() {
            // Spaces hang: the word after them wraps, if it doesn't fit, not the spaces.
            if letter.space {
                continue;
            }
            if ordinal > last && breaks.binary_search(&letter.index).is_ok() {
                candidate = Some(ordinal);
            }
            if letter.before + letter.width - last_x <= wrap_width || ordinal == last {
                continue;
            }
            if max_lines.is_some_and(|most| starts.len() >= most) {
                break;
            }
            last = match candidate.take() {
                Some(candidate) => candidate,
                None if overflow_wrap == OverflowWrap::Anywhere => ordinal,
                None => continue,
            };
            last_x = bidi.letters[last].before;
            starts.push(last);
        }
        (starts.len() > 1).then(|| {
            set(
                self,
                &self.runs,
                bidi.letters.clone(),
                bidi.base,
                &starts,
                self.len,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    //! The platform these stand on gives each character a glyph 10px wide, in the order they are read; what puts them
    //! where they are seen is here.

    use super::*;
    use crate::{
        NoopTextSystem, SharedString, TextRun, TextSystem, WindowTextSystem, WrappedLine, font,
    };

    fn system() -> WindowTextSystem {
        WindowTextSystem::new(Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new()))))
    }

    fn run(text: &str) -> TextRun {
        TextRun {
            len: text.len(),
            font: font(".ZedMono"),
            ..Default::default()
        }
    }

    /// `text` at a size its letters are 10px wide, to the hundredth of a pixel a font's size is cut to.
    fn shaped(text: &'static str) -> ShapedLine {
        let system = system();
        let one = system.shape_line("a".into(), px(10.), &[run("a")], None);
        let size = px(100.) / f32::from(one.width);
        system.shape_line(text.into(), size, &[run(text)], None)
    }

    fn wrapped(text: &'static str, width: f32) -> WrappedLine {
        let system = system();
        let one = system.shape_line("a".into(), px(10.), &[run("a")], None);
        let size = px(100.) / f32::from(one.width);
        system
            .shape_text_with_overflow_wrap(
                text.into(),
                size,
                &[run(text)],
                Some(px(width + 0.01)),
                OverflowWrap::Normal,
                None,
            )
            .unwrap()
            .remove(0)
    }

    /// The letters of a line as they stand from the left.
    fn seen_in(layout: &LineLayout, text: &str) -> String {
        let glyphs = layout.runs.iter().flat_map(|run| run.glyphs.iter());
        glyphs
            .filter_map(|glyph| text[glyph.index..].chars().next())
            .collect()
    }

    fn rows(line: &WrappedLine) -> Vec<String> {
        let all: Vec<char> = seen_in(&line.unwrapped_layout, &line.text)
            .chars()
            .collect();
        (0..=line.wrap_boundaries.len())
            .map(|row| {
                let (_, across) = line.row(row).unwrap();
                let at = |x: Pixels| (f32::from(x) / 10.).round() as usize;
                all[at(across.start)..at(across.end)].iter().collect()
            })
            .collect()
    }

    #[test]
    fn a_line_from_the_left_has_no_letters_of_its_own() {
        for text in ["plain", "日本語", "café — “ok” 🎉", ""] {
            assert!(!has_right_to_left(text), "{text}");
            assert!(shaped(text).bidi.is_none(), "{text}");
        }
        assert!(has_right_to_left("a אב"));
    }

    #[test]
    fn a_paragraph_wraps_in_the_order_it_is_read() {
        let line = wrapped("אבג דהו זחט", 70.);
        // Its first words are on its first row, and each row reads from its right; the space it wrapped at hangs at
        // its left.
        assert_eq!(rows(&line), [" והד גבא", "טחז"]);
        assert_eq!(line.row(1).unwrap().0, 14..20);
        assert_eq!(line.widest_row().round(), px(70.));
    }

    #[test]
    fn words_of_both_directions_stand_as_each_row_orders_them() {
        // The second starts at its left as the paragraph does, though its first word reads from the right.
        let line = wrapped("ab אבג דהו cd", 60.);
        assert_eq!(rows(&line), ["ab גבא ", "והד cd"]);
        let line = shaped("אב cd גד");
        assert_eq!(seen_in(&line, &line.text), "דג cd בא");
        let numbers = shaped("אב 12");
        assert_eq!(seen_in(&numbers, &numbers.text), "12 בא");
    }

    #[test]
    fn a_caret_stands_where_its_letter_starts() {
        let line = shaped("אבג");
        assert_eq!(
            [0, 2, 4, 6].map(|index| f32::from(line.x_for_index(index)).round()),
            [30., 20., 10., 0.]
        );
        // The index nearest a point is the caret that stands nearest it.
        for index in [0, 2, 4, 6] {
            assert_eq!(line.closest_index_for_x(line.x_for_index(index)), index);
        }
        assert_eq!(line.closest_index_for_x(px(-5.)), 6);
        assert_eq!(line.closest_index_for_x(px(500.)), 0);
        assert_eq!(line.index_for_x(px(1.)), Some(4));

        let line = wrapped("אבג דהו", 30.);
        let at = |index| line.position_for_index(index, px(20.)).unwrap();
        // The row it is on, from where that row stands.
        assert_eq!(at(0).map(|side| side.round()), point(px(40.), px(0.)));
        assert_eq!((at(9).y, at(13).x.round()), (px(20.), px(0.)));
        for index in [0, 2, 4, 9, 11, 13] {
            let position = at(index) + point(px(0.), px(5.));
            let hit = line.closest_index_for_position(position, px(20.));
            assert_eq!(hit.unwrap_or_else(|end| end), index);
        }
    }

    #[test]
    fn a_range_is_the_stretches_its_letters_stand_in() {
        // Seen: "ab גבא cd".
        let line = shaped("ab אבג cd");
        let spans = |range| -> Vec<(f32, f32)> {
            let spans = line.spans_of(range);
            let round = |x: Pixels| f32::from(x).round();
            spans
                .iter()
                .map(|span| (round(span.start), round(span.end)))
                .collect()
        };
        assert_eq!(spans(0..5), [(0., 30.), (50., 60.)]);
        assert_eq!(spans(3..9), [(30., 60.)]);
        assert_eq!(spans(0..line.len()), [(0., 90.)]);
    }

    #[test]
    fn a_cut_line_ends_at_its_left() {
        let line = shaped("אבגד");
        let affix = shaped("…");
        let cut = line.cut_with_affix(4, &affix);
        let text: SharedString = "אב…".into();
        assert_eq!(seen_in(&cut, &text), "…בא");
        assert_eq!(cut.width.round(), px(30.));
        assert_eq!(cut.advance_before(4).round(), px(20.));
    }

    #[test]
    fn a_row_reads_as_its_paragraph_does() {
        let mut line = shaped("ab.");
        line.read_from(true);
        assert!(line.starts_at_right());
        assert_eq!(seen_in(&line, "ab."), ".ab");
        let mut line = shaped("ab");
        line.read_from(false);
        assert!(line.bidi.is_none());
    }
}
