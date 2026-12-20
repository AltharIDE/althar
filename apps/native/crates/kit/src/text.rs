//! Type: what every part inherits from the kit's root (`.ch-root` in base.css), a part's own `font` shorthand and
//! `letter-spacing`, and [`Text`], the element a part draws its words with.
//!
//! GPUI's own text has no letter-spacing, and the kit sets it on everything: the root's `-0.005em` takes a fifteenth
//! of a pixel off every 13px letter (six pixels over a long line), and a label's `0.06em` adds more than half a pixel
//! to each. So [`Text`] lays its words out itself, on GPUI's shaping, wrapping and glyphs: each letter moved along by
//! the spacing of those before it, as a browser draws it. Nor does GPUI have `text-transform`, which a part does to its
//! words itself.

use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    AbsoluteLength, AnyElement, App, AvailableSpace, Bounds, DefiniteLength, Element, ElementId,
    FontWeight, Global, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId,
    LineLayout, Pixels, SharedString, Size, StrikethroughStyle, Style, Styled, TextAlign, TextRun,
    UnderlineStyle, WhiteSpace, Window, point, px, relative, size, underline_y_offset,
};
use icu_segmenter::{LineSegmenter, options::LineBreakOptions};

use crate::{
    fonts::{self, Family},
    observe,
    theme::{Theme, colour},
};

/// A `line-height`: in px, or times the font's size, which is what a bare number means in CSS and what an element
/// inherits as such, so each size below works it out against its own font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    Px(f32),
    Times(f32),
}

impl From<Line> for DefiniteLength {
    fn from(line: Line) -> DefiniteLength {
        match line {
            Line::Px(height) => px(height).into(),
            Line::Times(times) => relative(times),
        }
    }
}

/// The `font` shorthand: `font: 500 10px/15px var(--font)` is `Type::new(500., 10., Line::Px(15.), Family::Sans)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub weight: f32,
    pub size: f32,
    pub line: Line,
    pub family: Family,
}

impl Type {
    pub const fn new(weight: f32, size: f32, line: Line, family: Family) -> Type {
        Type {
            weight,
            size,
            line,
            family,
        }
    }
}

/// Type on anything styled.
pub trait Typed: Styled + Sized {
    /// The kit's root type (`.ch-root`): Inter at 13px on 1.45, in the first ink, with its alternates. Whatever is
    /// drawn inside inherits it, as a part inherits `.ch-root` in the web kit. Its letter-spacing is [`ROOT_TRACKING`],
    /// which the root sets with [`Tracks::tracking`], last.
    fn root_type(mut self, theme: &Theme) -> Self {
        use althar_tokens::root;
        self = self.family(Family::Sans);
        let style = self.text_style();
        style.font_features = Some(fonts::root_features());
        style.font_size = Some(AbsoluteLength::Pixels(px(root::FONT_SIZE)));
        style.line_height = Some(Line::Times(root::LINE_HEIGHT).into());
        style.font_weight = Some(FontWeight::NORMAL);
        style.color = Some(colour(root::ink(theme.tokens)));
        self
    }

    /// A part's `font` shorthand. As in CSS, it sets the weight, size, line height and family, and nothing else.
    fn type_style(mut self, font: Type) -> Self {
        self = self.family(font.family);
        let style = self.text_style();
        style.font_weight = Some(FontWeight(font.weight));
        style.font_size = Some(AbsoluteLength::Pixels(px(font.size)));
        style.line_height = Some(font.line.into());
        self
    }

    /// `font-family`: the stack's first, and the rest to fall back on.
    fn family(mut self, family: Family) -> Self {
        let style = self.text_style();
        style.font_family = Some(family.name());
        style.font_fallbacks = Some(family.fallbacks());
        self
    }
}

impl<E: Styled> Typed for E {}

/// A `letter-spacing`: in px, or in ems of the font of the part that sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tracking {
    Px(f32),
    Em(f32),
}

/// The root's `letter-spacing: -0.005em`, which at its 13px every word inherits as -0.065px.
pub const ROOT_TRACKING: Tracking = Tracking::Em(althar_tokens::root::LETTER_SPACING);

/// `letter-spacing` on a part.
pub trait Tracks: IntoElement + Styled + Sized {
    /// Sets the spacing every word the part holds is drawn with, as CSS passes a part's `letter-spacing` down to
    /// what it holds: worked out in px where it is set, so an em is the part's own font size, and kept whatever size
    /// its words are. Call it last, as it wraps the part.
    fn tracking(mut self, tracking: Tracking) -> Tracked {
        // The part's own size, where it sets one in px; otherwise the size it inherits, known as it's laid out.
        let tracking = match (tracking, self.style().text.font_size) {
            (Tracking::Em(em), Some(AbsoluteLength::Pixels(font_size))) => {
                Tracking::Px(f32::from(font_size) * em)
            }
            _ => tracking,
        };
        Tracked {
            inner: self.into_any_element(),
            tracking,
            spacing: None,
        }
    }
}

impl<E: IntoElement + Styled> Tracks for E {}

/// The spacing set by each [`Tracked`] part being drawn, innermost last.
#[derive(Default)]
struct Spacings(Vec<Pixels>);

impl Global for Spacings {}

/// The letter-spacing words drawn here inherit.
fn inherited_spacing(cx: &App) -> Pixels {
    cx.try_global::<Spacings>()
        .and_then(|spacings| spacings.0.last().copied())
        .unwrap_or_default()
}

/// A part with a `letter-spacing`: what it holds inherits it while it's laid out, prepainted and painted, which is
/// when a list lays out its rows too. What GPUI defers to draw over everything else (a popover) is drawn after, and
/// sets its own.
pub struct Tracked {
    inner: AnyElement,
    tracking: Tracking,
    /// The spacing in px, once it's known.
    spacing: Option<Pixels>,
}

impl Tracked {
    fn within<R>(
        &mut self,
        window: &mut Window,
        cx: &mut App,
        draw: impl FnOnce(&mut AnyElement, &mut Window, &mut App) -> R,
    ) -> R {
        let spacing = *self.spacing.get_or_insert_with(|| match self.tracking {
            Tracking::Px(spacing) => px(spacing),
            Tracking::Em(em) => window.text_style().font_size.to_pixels(window.rem_size()) * em,
        });
        cx.default_global::<Spacings>().0.push(spacing);
        let result = draw(&mut self.inner, window, cx);
        cx.default_global::<Spacings>().0.pop();
        result
    }
}

impl Element for Tracked {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (
            self.within(window, cx, |inner, window, cx| {
                inner.request_layout(window, cx)
            }),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(window, cx, |inner, window, cx| inner.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(window, cx, |inner, window, cx| inner.paint(window, cx));
    }
}

/// Words, in the type around them, wrapped at the width they are given. Every word the kit draws goes through it,
/// rather than a bare string, so its letter-spacing is drawn and the conformance gallery reads each line as it was
/// painted (`observe`).
pub struct Text {
    text: SharedString,
}

/// Words to draw: `text("esc")`.
pub fn text(text: impl Into<SharedString>) -> Text {
    Text { text: text.into() }
}

/// What a [`Text`] is drawn with, read from the type around it as it's laid out.
#[derive(Clone)]
pub struct Look {
    font_size: Pixels,
    /// Not snapped to the device's pixels, as GPUI's own text's is, so a paragraph is as tall as a browser makes it.
    line_height: Pixels,
    /// The one run all the words are in.
    run: TextRun,
    spacing: Pixels,
    wraps: bool,
    /// `text-overflow: ellipsis`; GPUI also cuts from the start or the middle, which CSS doesn't and the kit never
    /// asks for.
    ellipsis: bool,
    /// `-webkit-line-clamp`: how many lines are shown, the last cut with an ellipsis.
    clamp: Option<usize>,
    align: TextAlign,
    color: Hsla,
    underline: Option<UnderlineStyle>,
    strikethrough: Option<StrikethroughStyle>,
}

/// One line of words as it's drawn: a stretch of a shaped line.
pub struct Row {
    line: Arc<LineLayout>,
    /// The shaped line's words, and how many letters come before each of their bytes, to space them by.
    words: SharedString,
    letters: Rc<[u32]>,
    /// Its glyphs, counted across the line's runs, and its words, without the spaces a wrap leaves at its end.
    glyphs: Range<usize>,
    bytes: Range<usize>,
    /// Where its first glyph sits in the shaped line.
    start: Pixels,
    /// How wide it's drawn, letter-spacing included: a browser spaces every letter, the last too.
    width: Pixels,
}

impl Row {
    /// Where a glyph is drawn in the row: where it was shaped, moved along by the spacing of the letters before it.
    fn x(&self, x: Pixels, index: usize, spacing: Pixels) -> Pixels {
        x - self.start
            + spacing * (self.letters[index] as f32 - self.letters[self.bytes.start] as f32)
    }
}

/// The words laid out at a width: their rows, and the size they take.
pub struct Laid {
    rows: Vec<Row>,
    size: Size<Pixels>,
}

/// How many letters come before each byte of `words`, and before its end.
fn letters(words: &str) -> Rc<[u32]> {
    let mut letters = vec![0; words.len() + 1];
    let mut count = 0;
    let mut starts = words.char_indices().map(|(start, _)| start).peekable();
    for (byte, slot) in letters.iter_mut().enumerate() {
        while starts.next_if(|&start| start < byte).is_some() {
            count += 1;
        }
        *slot = count;
    }
    letters.into()
}

/// Each glyph's x and the byte its letter starts at, in the order they're drawn.
fn glyphs(line: &LineLayout) -> Vec<(Pixels, usize)> {
    line.runs
        .iter()
        .flat_map(|run| {
            run.glyphs
                .iter()
                .map(|glyph| (glyph.position.x, glyph.index))
        })
        .collect()
}

/// A shaped line, with what spacing it needs.
struct Shaped {
    line: Arc<LineLayout>,
    words: SharedString,
    letters: Rc<[u32]>,
    glyphs: Vec<(Pixels, usize)>,
}

impl Shaped {
    fn new(line: Arc<LineLayout>, words: SharedString) -> Shaped {
        Shaped {
            letters: letters(&words),
            glyphs: glyphs(&line),
            line,
            words,
        }
    }

    /// The row from glyph `from` to glyph `to`: its words without the spaces at their end, which a browser hangs past
    /// the line's edge, and how wide those are drawn.
    fn row(&self, from: usize, to: usize, spacing: Pixels) -> Row {
        let Shaped {
            line,
            words,
            letters,
            glyphs,
        } = self;
        let byte = |glyph: usize| glyphs.get(glyph).map_or(line.len, |glyph| glyph.1);
        let x = |glyph: usize| glyphs.get(glyph).map_or(line.width, |glyph| glyph.0);
        let (start_byte, end_byte) = (byte(from), byte(to));
        let trimmed = start_byte + words[start_byte..end_byte].trim_end().len();
        // Where the first glyph past the words starts, or where the next row does.
        let end = (from..to)
            .find(|&glyph| glyphs[glyph].1 >= trimmed)
            .map_or(x(to), x);
        let start = x(from);
        Row {
            line: line.clone(),
            words: words.clone(),
            letters: letters.clone(),
            glyphs: from..to,
            bytes: start_byte..trimmed,
            start,
            width: end - start + spacing * (letters[trimmed] as f32 - letters[start_byte] as f32),
        }
    }

    fn whole(&self, spacing: Pixels) -> Row {
        self.row(0, self.glyphs.len(), spacing)
    }

    /// The row of the words from byte `from` to byte `to`. Glyphs run in the order of their words, left to right.
    fn bytes(&self, from: usize, to: usize, spacing: Pixels) -> Row {
        let glyph = |byte: usize| self.glyphs.partition_point(|glyph| glyph.1 < byte);
        self.row(glyph(from), glyph(to), spacing)
    }
}

impl Look {
    fn read(window: &Window, cx: &App) -> Look {
        let style = window.text_style();
        let rem = window.rem_size();
        let font_size = style.font_size.to_pixels(rem);
        Look {
            font_size,
            line_height: style.line_height.to_pixels(font_size.into(), rem),
            run: style.to_run(0),
            spacing: inherited_spacing(cx),
            wraps: style.white_space == WhiteSpace::Normal,
            ellipsis: style.text_overflow.is_some(),
            clamp: style.line_clamp,
            align: style.text_align,
            color: style.color,
            underline: style.underline,
            strikethrough: style.strikethrough,
        }
    }

    fn runs(&self, len: usize) -> [TextRun; 1] {
        [TextRun {
            len,
            ..self.run.clone()
        }]
    }

    fn shape(&self, words: SharedString, window: &Window) -> Shaped {
        let line = window.text_system().layout_line(
            words.clone(),
            self.font_size,
            &self.runs(words.len()),
            None,
        );
        Shaped::new(line, words)
    }

    /// Lays `words` out at `width`: wrapped there, or cut with an ellipsis, where the type says to.
    fn lay_out(&self, words: &SharedString, width: Option<Pixels>, window: &Window) -> Laid {
        let mut rows = Vec::new();
        // Empty words make no line, as in a browser.
        let lines = if words.is_empty() {
            0
        } else {
            words.split('\n').count()
        };
        if lines > 0 {
            for line in words.split('\n') {
                self.lay_out_line(
                    SharedString::from(line.to_owned()),
                    width,
                    window,
                    &mut rows,
                );
            }
        }
        let mut cut = false;
        if let (Some(clamp), Some(width)) = (self.clamp, width)
            && rows.len() > clamp
        {
            rows.truncate(clamp);
            if let Some(last) = rows.pop() {
                // The last line shown keeps what fits of the rest of its words, then an ellipsis.
                let rest = SharedString::from(last.words[last.bytes.start..].to_owned());
                rows.push(self.cut(rest, width, window, true));
            }
            cut = true;
        } else if self.ellipsis
            && let Some(width) = width
            && rows.iter().any(|row| row.width > width)
        {
            rows = rows
                .into_iter()
                .map(|row| match row.width > width {
                    true => self.cut(
                        SharedString::from(row.words[row.bytes.clone()].to_owned()),
                        width,
                        window,
                        false,
                    ),
                    false => row,
                })
                .collect();
            cut = true;
        }
        let widest = rows
            .iter()
            .map(|row| row.width)
            .fold(px(0.), |widest, width| widest.max(width));
        // A browser gives words that wrap or are cut the whole width they have, as GPUI does its own.
        let width = match width {
            Some(width) if cut || rows.len() > lines => width,
            _ => widest,
        };
        Laid {
            size: size(width, self.line_height * rows.len() as f32),
            rows,
        }
    }

    /// Lays out one line of words, wrapped at `width` if the type wraps: where a browser may break it (Unicode's line
    /// breaking, which GPUI's own wrapping follows too), each row taking as many words as fit with their spacing, the
    /// spaces at its end hanging past the edge. A word wider than the width overflows it, as CSS's
    /// `overflow-wrap: normal` lets it, where GPUI's own wrapping would break it between letters.
    fn lay_out_line(
        &self,
        words: SharedString,
        width: Option<Pixels>,
        window: &Window,
        rows: &mut Vec<Row>,
    ) {
        let shaped = self.shape(words.clone(), window);
        let whole = shaped.whole(self.spacing);
        let Some(width) = width.filter(|&width| self.wraps && whole.width > width) else {
            rows.push(whole);
            return;
        };
        let fits = |from: usize, to: usize| shaped.bytes(from, to, self.spacing).width <= width;
        let mut start = 0;
        // The last break after `start` that the row still fits up to.
        let mut fitted = None;
        for at in LineSegmenter::new_for_non_complex_scripts(LineBreakOptions::default())
            .segment_str(&words)
        {
            if at <= start {
                continue;
            }
            if fits(start, at) {
                fitted = Some(at);
                continue;
            }
            if let Some(end) = fitted.take() {
                rows.push(shaped.bytes(start, end, self.spacing));
                start = end;
                if fits(start, at) {
                    fitted = Some(at);
                    continue;
                }
            }
            // A word too wide for any row overflows one of its own.
            rows.push(shaped.bytes(start, at, self.spacing));
            start = at;
        }
        if start < words.len() {
            rows.push(shaped.bytes(start, words.len(), self.spacing));
        }
    }

    /// What fits of `words` in `width`, then "…": cut between letters, as a browser cuts, the ellipsis spaced too.
    /// With `always`, the ellipsis goes on even where all of it fits, since lines after it were cut.
    fn cut(&self, words: SharedString, width: Pixels, window: &Window, always: bool) -> Row {
        const ELLIPSIS: &str = "…";
        let shaped = self.shape(words.clone(), window);
        let whole = shaped.whole(self.spacing);
        if !always && whole.width <= width {
            return whole;
        }
        let ellipsis = self
            .shape(SharedString::new_static(ELLIPSIS), window)
            .whole(self.spacing);
        let room = width - ellipsis.width;
        // The most whole letters that fit before the ellipsis.
        let keep = if whole.width <= room {
            words.len()
        } else {
            shaped
                .glyphs
                .iter()
                .filter(|&&(x, index)| x + self.spacing * shaped.letters[index] as f32 <= room)
                .map(|&(_, index)| index)
                .max()
                .unwrap_or(0)
        };
        self.shape(
            SharedString::from(format!("{}{ELLIPSIS}", &words[..keep])),
            window,
        )
        .whole(self.spacing)
    }
}

impl Element for Text {
    type RequestLayoutState = Look;
    type PrepaintState = Option<Laid>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Look) {
        let look = Look::read(window, cx);
        let measure = {
            let look = look.clone();
            let words = self.text.clone();
            // Measured for each width it's asked about; GPUI keeps the lines it shaped, so that's cheap.
            let last: RefCell<Option<(Option<Pixels>, Size<Pixels>)>> = RefCell::new(None);
            move |known: Size<Option<Pixels>>,
                  available: Size<AvailableSpace>,
                  window: &mut Window,
                  _: &mut App| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                if let Some((at, size)) = *last.borrow()
                    && at == width
                {
                    return size;
                }
                let mut size = look.lay_out(&words, width, window).size;
                // GPUI rounds what's measured up to the device's next pixel, so a line of 22.05px would take 23:
                // rounded to the nearest here, it takes 22, as near as it can to a browser's 22.03, and a half (a
                // 10.5px line) goes up, as GPUI would round it. Its width is still rounded up, so its words never
                // wrap again at the width they were given.
                let scale = window.scale_factor();
                size.height = px((f32::from(size.height) * scale + 0.5).floor() / scale);
                *last.borrow_mut() = Some((width, size));
                size
            }
        };
        (
            window.request_measured_layout(Style::default(), measure),
            look,
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        look: &mut Look,
        window: &mut Window,
        _: &mut App,
    ) -> Option<Laid> {
        // Laid out again at the width it was given, which the last width it was measured at may not be.
        Some(look.lay_out(&self.text, Some(bounds.size.width), window))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        look: &mut Look,
        laid: &mut Option<Laid>,
        window: &mut Window,
        _: &mut App,
    ) {
        let Some(laid) = laid.take() else { return };
        let line_height = look.line_height;
        window.paint_layer(|window| {
            for (index, row) in laid.rows.iter().enumerate() {
                let top = bounds.top() + line_height * index as f32;
                let left = match look.align {
                    TextAlign::Left => bounds.left(),
                    TextAlign::Center => bounds.left() + (bounds.size.width - row.width) / 2.,
                    TextAlign::Right => bounds.right() - row.width,
                };
                let (ascent, descent) = (row.line.ascent, row.line.descent);
                // As GPUI places a line's glyphs: the font's ascent and descent centred in the line.
                let baseline = (line_height - ascent - descent) / 2. + ascent;
                let mut glyph_ix = 0;
                for run in &row.line.runs {
                    let reach = window
                        .text_system()
                        .bounding_box(run.font_id, look.font_size)
                        .size;
                    for glyph in &run.glyphs {
                        let this = glyph_ix;
                        glyph_ix += 1;
                        let x = left + row.x(glyph.position.x, glyph.index, look.spacing);
                        if !row.glyphs.contains(&this)
                            || !Bounds::new(point(x, top), reach)
                                .intersects(&window.content_mask().bounds)
                        {
                            continue;
                        }
                        let origin = point(x, top + baseline + glyph.position.y);
                        // A glyph that can't be rasterized is left out, as GPUI leaves it.
                        let _ = match glyph.is_emoji {
                            true => {
                                window.paint_emoji(origin, run.font_id, glyph.id, look.font_size)
                            }
                            false => window.paint_glyph(
                                origin,
                                run.font_id,
                                glyph.id,
                                look.font_size,
                                look.color,
                            ),
                        };
                    }
                }
                if let Some(underline) = &look.underline {
                    let style = UnderlineStyle {
                        color: Some(underline.color.unwrap_or(look.color)),
                        ..underline.clone()
                    };
                    let y = top + underline_y_offset(line_height, ascent, descent);
                    window.paint_underline(point(left, y), row.width, &style);
                }
                if let Some(strikethrough) = &look.strikethrough {
                    let style = StrikethroughStyle {
                        color: Some(strikethrough.color.unwrap_or(look.color)),
                        ..strikethrough.clone()
                    };
                    let y = top + (ascent * 0.5 + baseline) * 0.5;
                    window.paint_strikethrough(point(left, y), row.width, &style);
                }
                observe::record_line(
                    &row.words[row.bytes.clone()],
                    Bounds::new(point(left, top), size(row.width, line_height)),
                    ascent,
                    descent,
                    look.color,
                    window,
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::letters;

    #[test]
    fn counts_letters_not_bytes() {
        // Only the bytes a letter starts at are asked about.
        assert_eq!(&*letters("a⌘b"), &[0, 1, 2, 2, 2, 3]);
        assert_eq!(&*letters(""), &[0]);
    }
}
