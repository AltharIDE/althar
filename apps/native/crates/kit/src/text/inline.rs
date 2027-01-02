//! An inline formatting context: runs of styled text and boxes among them, set in lines as CSS sets them.
//!
//! GPUI's own text is one string in one size, and a row of elements wraps element by element, so a sentence with a
//! chip, a word of code and a link in it could only be approximated: ", " began a line, a long word of code moved
//! whole. [`Inline`] is what a block of the web kit is when its children are inline: its words, its inline elements
//! ([`Span`]: a font, a colour, a background, padding, a border) and its atomic boxes (anything measured: a chip, an
//! icon, an `inline-block`), flowed together.
//!
//! As Chromium does it (`third_party/blink/renderer/core/layout/inline`):
//!
//! - **White space** collapses across the whole context (`white-space: normal`, `nowrap`, `pre-line`) or is kept
//!   (`pre`, `pre-wrap`): a space after a space is dropped though a span ends between them, as are those that begin
//!   a line or end one; a kept newline, or [`Inline::line_break`], ends a line; a kept tab runs to the next stop.
//! - **Lines break** where UAX #14 allows over the context's whole text (the segmenter GPUI's text wraps with), a box
//!   standing in it as U+FFFC: so never before the ", " after a chip, and after a hyphen; and after a run of spaces
//!   whatever follows it, a full stop or a slash too, where UAX #14 would keep them on the line. A break is the
//!   business of the character before it: none inside `nowrap`. Spaces that end a line where it wraps hang past its
//!   edge; kept spaces that end a paragraph (`pre`, `pre-wrap`) take their room. A word wider than the line
//!   overflows it, or under `overflow-wrap: anywhere` or `break-word` breaks between letters, once it has a line of its own;
//!   `word-break: break-all` breaks between any two. Lines break first-fit, or, under `text-wrap: balance` and
//!   `pretty`, where Chromium's `ScoreLineBreaker` scores them best ([`TextWrap`]).
//! - **Words are shaped** each line by its runs of one font and size, whatever their colours, so letters kern across
//!   a span that only colours them and not across one that pads them.
//! - **A line's box** is as tall as what stands on it: the block's own strut and every inline box's, each its font's
//!   ascent and descent rounded, with its line height's leading halved around them (`line-height: normal` is the
//!   font's own, [`gpui_kit::line_height_normal`]); a box by its baseline (its first line's, found by layout, or its
//!   bottom edge where it has none), `vertical-align` moving either: a length, `sub`, `super`, `middle`, `top`,
//!   `bottom`.
//! - **A span's own box** (background, border, radius) is drawn on each line it reaches, its left edge on its first
//!   and its right on its last (`box-decoration-break: slice`), or both on every line ([`Span::decoration_cloned`],
//!   `clone`), as tall as its font's ascent and descent and its padding and border, which don't move the line.
//! - `text-align` and `text-indent`.
//!
//! It gives layout its first baseline (`Window::report_first_baseline`), so a row aligns it with the text beside it,
//! and one record of each line to a window that keeps what it paints (`Window::keep_painted_text`), as a browser
//! gives one box for a line of a block. [`InlineLayout`] answers where a point falls and where a range is, which a
//! selection or a link's hover is built on; a span says what a click on it does ([`Span::on_click`]).
//!
//! - `text-overflow: ellipsis` and `-webkit-line-clamp` ([`Inline::ellipsis`], [`Inline::line_clamp`]): a line is cut
//!   short with "…" in the block's style as Chromium's `LineTruncator` cuts it, across its spans and boxes.
//!
//! - **Words that read from the right** (Arabic, Hebrew) are measured and broken into lines in the order they are read,
//!   then each line's words, boxes and spans' edges are put where UAX #9 has them seen ([`Core::seen`]). A paragraph
//!   that starts with one starts at its right, as `dir="auto"` with `unicode-bidi: plaintext` has it.
//!
//! Not done: an `inline-block` of several lines sits on its first line's baseline rather
//! than its last's.

use std::{
    borrow::Cow,
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
};

use gpui_kit::{
    AlignItems, AnyElement, App, AvailableSpace, Bounds, Corners, CursorStyle, DispatchPhase,
    Display, Edges, Element, ElementId, Fill, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, MouseUpEvent, OverflowWrap, Pixels,
    Point, Refineable, ShapedLine, SharedString, Size, Style, StyleRefinement, Styled, TextAlign,
    TextRun, TextStyle, TextStyleRefinement, Window, WindowTextSystem, baseline_in_line, point, px,
    quad, relative, size, unicode_line_breaks,
};
use icu_segmenter::GraphemeClusterSegmenter;
use unicode_bidi::{BidiInfo, Level};

use super::selection::{Pick, Stand};
use crate::theme::{ActiveTheme as _, colour};

mod ascii;

/// What stands for a box in the context's text: U+FFFC, as Chromium's line breaker sees an atomic inline.
const OBJECT: char = '\u{fffc}';
/// The root's place among the spans.
const ROOT: usize = usize::MAX;

/// `white-space`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhiteSpace {
    #[default]
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
}

impl WhiteSpace {
    fn collapses(self) -> bool {
        matches!(self, Self::Normal | Self::Nowrap | Self::PreLine)
    }

    fn keeps_newlines(self) -> bool {
        matches!(self, Self::Pre | Self::PreWrap | Self::PreLine)
    }

    fn wraps(self) -> bool {
        matches!(self, Self::Normal | Self::PreWrap | Self::PreLine)
    }
}

/// `word-break`: `break-word` is `overflow-wrap: anywhere`, which the text style carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WordBreak {
    #[default]
    Normal,
    BreakAll,
}

/// `text-wrap-style`: how a block's lines choose among the places they may break.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextWrap {
    /// Each line as full as it can be (`auto`, `stable`).
    #[default]
    Auto,
    /// Lines of about the same length, for a paragraph of up to six.
    Balance,
    /// The last few lines rebroken where the last would be one short word.
    Pretty,
}

/// `vertical-align`, of a span or a box, against the inline box it is in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    /// A length: raised by it, lowered where it is negative.
    Raised(Pixels),
    Sub,
    Super,
    Middle,
    Top,
    Bottom,
}

/// Where a box's baseline is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Baseline {
    /// Its first line of text's, as layout finds it, or its bottom edge where it has none (an icon, a picture).
    #[default]
    Auto,
    /// Its bottom edge, as a replaced element's, or an `inline-block`'s that clips.
    Bottom,
    /// This far below its top.
    At(Pixels),
}

type Click = Rc<dyn Fn(&MouseUpEvent, &mut Window, &mut App)>;

/// An inline element: what it holds is set in its text style, and its own box is drawn behind each line of it.
/// Styled as an element is: its text style, background, border, radius, and its padding, border and margin, of
/// which the left and right take room in the line.
#[derive(Default)]
pub struct Span {
    style: StyleRefinement,
    align: VerticalAlign,
    white_space: Option<WhiteSpace>,
    word_break: Option<WordBreak>,
    cloned: bool,
    click: Option<Click>,
    tag: Option<u32>,
    host: Option<AnyElement>,
    /// The element it is, where its words can be selected.
    pub(crate) standing: Option<Stand>,
    /// Whether its words are drawn alone, as a pseudo-element's are: no text of the document's.
    pub(crate) drawn_alone: bool,
    /// Whether it is `aria-hidden`: drawn, and not read out.
    pub(crate) unsaid: bool,
}

impl Span {
    pub fn new() -> Self {
        Self::default()
    }

    /// `box-decoration-break: clone`: its border, padding and corners on every line it takes, where a span is
    /// otherwise cut at each line's end (`slice`), with them only where it starts and where it ends.
    pub fn decoration_cloned(mut self) -> Self {
        self.cloned = true;
        self
    }

    pub fn vertical_align(mut self, align: VerticalAlign) -> Self {
        self.align = align;
        self
    }

    pub fn white_space(mut self, white_space: WhiteSpace) -> Self {
        self.white_space = Some(white_space);
        self
    }

    pub fn word_break(mut self, word_break: WordBreak) -> Self {
        self.word_break = Some(word_break);
        self
    }

    /// What a click on it does. It takes the pointer's hand.
    pub fn on_click(
        mut self,
        click: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click = Some(Rc::new(click));
        self
    }

    /// A name [`InlineLayout::span_at`] gives for a point on it.
    pub fn tag(mut self, tag: u32) -> Self {
        self.tag = Some(tag);
        self
    }

    pub(crate) fn has_host(&self) -> bool {
        self.host.is_some()
    }

    /// What stands for it to the pointer, the keyboard and a screen reader, where it is a link among words: an
    /// element with its role, its name and its handlers, laid over its box on the first line it reaches, as wide and
    /// as tall (it fills what it is given), and drawn over its words. It draws nothing of its own.
    pub fn host(mut self, host: impl IntoElement) -> Self {
        self.host = Some(host.into_any_element());
        self
    }
}

impl Styled for Span {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An atomic box in the line: an element measured on its own, as an `inline-block`, an `inline-flex` or a picture.
pub struct Atom {
    element: AnyElement,
    baseline: Baseline,
    /// Where the line is told to put it: where its own element says, if it isn't ([`say_in_line`]).
    align: Option<VerticalAlign>,
    /// Whether it is told to be no wider than a share of its block ([`Said::capped`]).
    capped: Option<bool>,
    /// The element it is, where its words can be selected.
    pub(crate) standing: Option<Stand>,
}

impl Atom {
    pub fn new(element: impl IntoElement) -> Self {
        Atom {
            element: element.into_any_element(),
            baseline: Baseline::Auto,
            align: None,
            capped: None,
            standing: None,
        }
    }

    /// Whether it is no wider than a share of its block, whatever it holds.
    pub(crate) fn capped(mut self, capped: bool) -> Self {
        self.capped = Some(capped);
        self
    }

    pub fn baseline(mut self, baseline: Baseline) -> Self {
        self.baseline = baseline;
        self
    }

    pub fn vertical_align(mut self, align: VerticalAlign) -> Self {
        self.align = Some(align);
        self
    }
}

/// What the outermost element of a box in a line says of itself there.
#[derive(Clone, Copy)]
pub(crate) struct Said {
    /// Where it sits in the line (`vertical-align`).
    pub align: Option<VerticalAlign>,
    /// Whether it is no wider than a share of its block, whatever it holds (`max-width: 100%`).
    pub capped: bool,
}

thread_local! {
    /// Whether a box in a line is being laid out whose own element hasn't been met yet.
    static ASKED: Cell<bool> = const { Cell::new(false) };
    /// What that element says of itself there.
    static SAID: Cell<Option<Said>> = const { Cell::new(None) };
}

/// What an element's own CSS says of it in a line, said as it is laid out: heard where it is the outermost of a box in
/// one. So a component's root is placed by its own module's rule, as on the web, whoever puts it in the line.
pub(crate) fn say_in_line(said: impl FnOnce() -> Said) {
    if ASKED.replace(false) {
        SAID.set(Some(said()));
    }
}

/// Whether what is laid out now is a box in a line, whose own element hasn't been met yet.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn asked() -> bool {
    ASKED.get()
}

/// Lays out a box in a line, and gives back what its own element says of itself there.
fn asking<R>(lay_out: impl FnOnce() -> R) -> (R, Option<Said>) {
    let outer = (ASKED.replace(true), SAID.take());
    let laid = lay_out();
    let said = SAID.replace(outer.1);
    ASKED.set(outer.0);
    (laid, said)
}

enum Item {
    Text(SharedString),
    Open(Box<Span>),
    Close,
    Atom(usize),
    Break,
}

/// The context: a block's inline content. It inherits the text style it is drawn in, as a block's does.
#[derive(Default)]
pub struct Inline {
    items: Vec<Item>,
    atoms: Vec<Option<Atom>>,
    align: Option<TextAlign>,
    left: bool,
    /// Whether each paragraph starts at the side its first letter reads from ([`Self::plaintext`]).
    plaintext: Option<bool>,
    indent: Pixels,
    white_space: Option<WhiteSpace>,
    word_break: WordBreak,
    tab_size: f32,
    wrap: TextWrap,
    ellipsis: bool,
    clamp: Option<usize>,
    layout: InlineLayout,
    /// Where it is in the document, where its words can be selected.
    pick: Option<Pick>,
    drawn: Vec<DrawnAtom>,
    /// The elements that stand for spans ([`Span::host`]), by the span's index, and the text styles they inherit.
    hosts: Vec<(usize, AnyElement, Vec<TextStyleRefinement>)>,
    /// Where each host was placed this frame.
    hosted: Vec<bool>,
    /// Whether a box in it was wider than it, and laid out again in its width.
    fitted: bool,
}

thread_local! {
    /// What the picture measured last says of its shape ([`keeps_its_shape`]).
    static SHAPE: Cell<Option<Size<Pixels>>> = const { Cell::new(None) };
}

/// Said by a picture as it is measured, `size` as it comes out: narrower, it is as much shorter. A line that holds it then
/// knows how tall it is where its block has it narrower, before its block's height is settled, and nothing is laid out
/// again for it.
pub fn keeps_its_shape(size: Size<Pixels>) {
    SHAPE.set(Some(size));
}

struct DrawnAtom {
    element: AnyElement,
    /// Its strut, row and box, once laid out, and where its baseline is taken from.
    strut: Rc<RefCell<Option<(LayoutId, LayoutId, LayoutId)>>>,
    baseline: Baseline,
    /// The text styles of the spans it is in, outermost first, which it inherits.
    inherits: Vec<TextStyleRefinement>,
    /// Whether a line it is on is drawn: not past a clamp, nor hidden by an ellipsis.
    shown: bool,
}

impl DrawnAtom {
    /// Its size laid out in a width, its baseline from its top, and whether it is a picture, which keeps its shape.
    fn measure(
        &mut self,
        width: AvailableSpace,
        window: &mut Window,
        cx: &mut App,
    ) -> (Size<Pixels>, Pixels, bool) {
        SHAPE.take();
        let DrawnAtom {
            element,
            strut,
            baseline,
            inherits,
            ..
        } = self;
        let (measured, found) = inheriting(window, inherits, &mut |window| {
            let measured =
                element.layout_as_root(size(width, AvailableSpace::MaxContent), window, cx);
            let (strut, row, child) = strut.borrow().expect("the box was laid out");
            let (row, child) = (window.layout_bounds(row), window.layout_bounds(child));
            let found = window.layout_bounds(strut).origin.y - row.origin.y;
            // In a width it is given, the row may be wider than the box: as much of it as the box and its margins, taken as
            // alike, take.
            let taken = match width {
                AvailableSpace::Definite(_) => {
                    let margins = (child.left() - row.left()) * 2.;
                    (child.size.width + margins).min(measured.width)
                }
                _ => measured.width,
            };
            (size(taken, measured.height), found)
        });
        let baseline = match *baseline {
            Baseline::Auto => found.max(px(0.)).min(measured.height),
            Baseline::Bottom => measured.height,
            Baseline::At(baseline) => baseline,
        };
        let shaped = SHAPE.take().is_some_and(|shape| {
            (shape.width - measured.width).abs() < px(0.5)
                && (shape.height - measured.height).abs() < px(0.5)
        });
        (measured, baseline, shaped)
    }
}

impl Inline {
    pub fn new() -> Self {
        Inline {
            tab_size: 8.,
            ..Default::default()
        }
    }

    /// Words, in the style of the span they are in.
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.items.push(Item::Text(text.into()));
        self
    }

    /// An inline element and what it holds.
    pub fn span(mut self, span: Span, inside: impl FnOnce(Self) -> Self) -> Self {
        self.items.push(Item::Open(Box::new(span)));
        self = inside(self);
        self.items.push(Item::Close);
        self
    }

    /// An inline element's start, for what walks a tree: everything until [`Self::close`] is inside it.
    pub fn open(mut self, span: Span) -> Self {
        self.items.push(Item::Open(Box::new(span)));
        self
    }

    /// The end of the innermost element open.
    pub fn close(mut self) -> Self {
        self.items.push(Item::Close);
        self
    }

    /// A box on its baseline.
    pub fn atom(self, element: impl IntoElement) -> Self {
        self.atom_with(Atom::new(element))
    }

    pub fn atom_with(mut self, atom: Atom) -> Self {
        self.items.push(Item::Atom(self.atoms.len()));
        self.atoms.push(Some(atom));
        self
    }

    /// A forced break: `<br>`.
    pub fn line_break(mut self) -> Self {
        self.items.push(Item::Break);
        self
    }

    /// `text-align`; the text style's where it isn't set.
    pub fn text_align(mut self, align: TextAlign) -> Self {
        self.align = Some(align);
        self
    }

    /// `text-align: left`: a line that reads from the right is at the left too, where one is at its start otherwise.
    pub fn at_left(mut self, left: bool) -> Self {
        self.left = left;
        self
    }

    /// `unicode-bidi: plaintext`, or not: whether each paragraph starts at the side its first letter reads from, or at its
    /// left. Unsaid, all but code does.
    pub fn plaintext(mut self, plaintext: bool) -> Self {
        self.plaintext = Some(plaintext);
        self
    }

    /// `text-indent`: where the first line starts, before its edge where negative.
    pub fn text_indent(mut self, indent: Pixels) -> Self {
        self.indent = indent;
        self
    }

    /// `white-space`; the text style's (`normal` or `nowrap`) where it isn't set.
    pub fn white_space(mut self, white_space: WhiteSpace) -> Self {
        self.white_space = Some(white_space);
        self
    }

    pub fn word_break(mut self, word_break: WordBreak) -> Self {
        self.word_break = word_break;
        self
    }

    /// `text-wrap-style`: [`TextWrap::Auto`] unless set.
    pub fn text_wrap(mut self, wrap: TextWrap) -> Self {
        self.wrap = wrap;
        self
    }

    /// `text-overflow: ellipsis`, on a block that clips: a line wider than the block ends in "…" where it still
    /// fits, as Chromium truncates it.
    pub fn ellipsis(mut self, ellipsis: bool) -> Self {
        self.ellipsis = ellipsis;
        self
    }

    /// `-webkit-line-clamp` on a `-webkit-box`: only the first `lines` are drawn, and the last of them ends in "…"
    /// where more follow.
    pub fn line_clamp(mut self, lines: usize) -> Self {
        self.clamp = Some(lines);
        self
    }

    /// Its words are selected with the document's ([`super::selection`]), a piece of `pick` for each it was given.
    pub(crate) fn picked(mut self, pick: Pick) -> Self {
        self.pick = Some(pick);
        self
    }

    /// `tab-size`, in spaces: 8 unless set.
    pub fn tab_size(mut self, spaces: f32) -> Self {
        self.tab_size = spaces;
        self
    }

    /// What this context was laid out as, once it has been: kept by what asks where a point or a range is.
    pub fn layout(&self) -> InlineLayout {
        self.layout.clone()
    }
}

/// A text style as lines are made of it.
struct RunStyle {
    text: TextStyle,
    size: Pixels,
    line_height: Pixels,
    /// The font's ascent and descent, rounded as Chromium rounds them: the content area.
    ascent: Pixels,
    descent: Pixels,
    /// With the line height's leading halved around them: what it adds to a line above and below its baseline.
    above: Pixels,
    below: Pixels,
    x_height: Pixels,
    white_space: WhiteSpace,
    word_break: WordBreak,
    /// A space's advance, for tab stops.
    space: Pixels,
    /// What its span's `opacity` and that of each span around it leave of its words, multiplied together.
    opacity: f32,
}

struct SpanBox {
    parent: usize,
    style: usize,
    /// How far its baseline is raised above the root's, or where it is aligned to the line's top or bottom.
    raised: Pixels,
    edge: Option<VerticalAlign>,
    /// What its left and right take of the line: margin, border and padding. Those of a span whose words read from the
    /// right are the other way about (`turned`), as they are read: what takes room before its words, then after.
    left: Pixels,
    right: Pixels,
    turned: bool,
    margin: (Pixels, Pixels),
    padding: Edges<Pixels>,
    border: Edges<Pixels>,
    border_color: Hsla,
    background: Option<Fill>,
    radii: Corners<Pixels>,
    /// Whether each line's fragment has its edges (`box-decoration-break: clone`).
    cloned: bool,
    click: Option<Click>,
    tag: Option<u32>,
}

impl SpanBox {
    fn draws(&self) -> bool {
        self.background.is_some() || self.border != Edges::default()
    }
}

struct AtomBox {
    size: Size<Pixels>,
    /// Its baseline, from its top.
    baseline: Pixels,
    align: VerticalAlign,
    /// Narrower, it is as much shorter.
    shaped: bool,
    /// Whether it is no wider than a share of its block, whatever it holds ([`Said::capped`]).
    capped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    Atom(usize),
    Open,
    Close,
    Break,
    Tab,
}

/// What of a context is read out, in order: words, a box by its place among the boxes, or the part over a span, by its place
/// among those.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    Words(String),
    Atom(usize),
    Host(usize),
}

/// A piece of the context, in order: `at..end` is its place in the context's text.
struct Piece {
    kind: Kind,
    at: usize,
    end: usize,
    /// The span it is in; for an edge, the span it opens or closes.
    span: usize,
    style: usize,
    /// For words: the stretch they were shaped in.
    stretch: usize,
}

/// Words shaped together: neighbours in one font, size, line height and height above the baseline.
struct Stretch {
    range: Range<usize>,
    line: ShapedLine,
    /// Where each of its letters stands, by its place in the words, once asked for: found in a long one without going over
    /// all that is before it.
    letters: OnceCell<Vec<(usize, Pixels)>>,
}

impl Stretch {
    /// How long one is before its letters are looked up.
    const LONG: usize = 256;

    /// The advance of all that is before a place in its words.
    fn before(&self, at: usize) -> Pixels {
        if self.line.len() < Self::LONG || self.line.bidi.is_some() {
            return self.line.advance_before(at);
        }
        let letters = self.letters.get_or_init(|| {
            (self.line.runs.iter())
                .flat_map(|run| &run.glyphs)
                .map(|glyph| (glyph.index, glyph.position.x))
                .collect()
        });
        let from = letters.partition_point(|(index, _)| *index < at);
        letters.get(from).map_or(self.line.width, |(_, x)| *x)
    }
}

/// A place a line may end: before the piece `piece`, at `at` in the text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stop {
    piece: usize,
    at: usize,
    forced: bool,
}

// Nearly every part of a line is words: a box for them would be one more allocation for each.
#[expect(clippy::large_enum_variant)]
enum Part {
    Text {
        line: ShapedLine,
        style: usize,
        range: Range<usize>,
    },
    Atom(usize),
}

/// What a line holds, placed: `x` from the line's start, `top` from the line's top.
struct Frag {
    x: Pixels,
    top: Pixels,
    width: Pixels,
    part: Part,
}

/// A span's box on one line.
struct BoxFrag {
    span: usize,
    x: Range<Pixels>,
    /// Whether the span starts on this line, and ends on it.
    first: bool,
    last: bool,
    /// Its content area's top, from the line's top.
    top: Pixels,
}

struct LineBox {
    top: Pixels,
    /// The "…" that ends it where it is cut short, in the block's style: where it starts, its top, and its words.
    ellipsis: Option<(Pixels, Pixels, ShapedLine)>,
    height: Pixels,
    /// From its top.
    baseline: Pixels,
    /// What it holds, without the spaces that hang at its end.
    width: Pixels,
    /// Where its content starts: the first line's indent.
    indent: Pixels,
    /// Its place in the context's text.
    range: Range<usize>,
    frags: Vec<Frag>,
    boxes: Vec<BoxFrag>,
}

/// Where a context's lines end, and whether one overflowed.
struct Breaks {
    ends: Vec<Stop>,
    overflowed: bool,
}

/// Which way each byte of a context's text reads, and each of its paragraphs starts.
struct Bidi {
    levels: Vec<Level>,
    paragraphs: Vec<(Range<usize>, Level)>,
}

impl Bidi {
    /// Of a text whose paragraphs each start where their first letter reads from, or all `at_left`, whatever is in them.
    fn of(text: &str, at_left: bool) -> Option<Bidi> {
        gpui_kit::has_right_to_left(text).then(|| {
            let base = at_left.then(Level::ltr);
            let (levels, paragraphs) = gpui_kit::reading_levels(text, base);
            Bidi { levels, paragraphs }
        })
    }

    /// Which way the paragraph a byte is in starts.
    fn base(&self, at: usize) -> Level {
        (self.paragraphs.iter().rev())
            .find(|(range, _)| range.start <= at)
            .map_or(Level::ltr(), |(_, level)| *level)
    }

    /// The words `range` as they are shaped alone, away from the words that say which way their brackets face: each of
    /// those that would face the other way is the other one.
    fn facing<'a>(&self, text: &'a str, range: &Range<usize>) -> Cow<'a, str> {
        let words = &text[range.clone()];
        if !words.contains(['(', ')', '[', ']', '{', '}', '<', '>', '«', '»']) {
            return Cow::Borrowed(words);
        }
        let (alone, _) = gpui_kit::reading_levels(words, None);
        let turned = words.char_indices().map(|(at, letter)| {
            match alone[at].is_rtl() == self.levels[range.start + at].is_rtl() {
                true => letter,
                false => match letter {
                    '(' => ')',
                    ')' => '(',
                    '[' => ']',
                    ']' => '[',
                    '{' => '}',
                    '}' => '{',
                    '<' => '>',
                    '>' => '<',
                    '«' => '»',
                    '»' => '«',
                    letter => letter,
                },
            }
        });
        Cow::Owned(turned.collect())
    }
}

struct Laid {
    wrap: Option<Pixels>,
    /// [`Core::least`], as it was laid out.
    least: bool,
    lines: Vec<LineBox>,
    size: Size<Pixels>,
}

/// How large the context is at a width, [`Core::least`] or not, and where its first line's baseline is, its lines let go.
#[derive(Debug)]
struct Tried {
    wrap: Option<Pixels>,
    least: bool,
    size: Size<Pixels>,
    baseline: Option<Pixels>,
}

/// The context, read and shaped, and its lines at the widths asked of it.
struct Core {
    text: String,
    styles: Vec<RunStyle>,
    spans: Vec<SpanBox>,
    pieces: Vec<Piece>,
    /// Where each thing the context was given is in the text ([`InlineLayout::items`]).
    items: Vec<Range<usize>>,
    /// Which of the text is drawn alone ([`Span::drawn_alone`]).
    drawn_alone: Vec<Range<usize>>,
    /// Which of the text is never read out ([`Span::unsaid`]).
    unsaid: Vec<Range<usize>>,
    stretches: Vec<Stretch>,
    atoms: Vec<AtomBox>,
    stops: Vec<Stop>,
    align: TextAlign,
    left: bool,
    indent: Pixels,
    /// Which way each byte reads, where any of them reads from the right.
    bidi: Option<Bidi>,
    tab_size: f32,
    wrap: TextWrap,
    ellipsis: bool,
    clamp: Option<usize>,
    scale: f32,
    laid: Vec<Laid>,
    /// What shapes its words.
    system: Rc<WindowTextSystem>,
    /// Whether it is as narrow as it goes that is asked: its min-content width, in which a word that breaks only where it is
    /// too wide for its line (`overflow-wrap: break-word`) counts whole.
    least: bool,
    /// How large it is at each width asked.
    measured: Vec<Tried>,
    /// Where it was last drawn, and how wide.
    origin: Point<Pixels>,
    width: Pixels,
}

/// What an [`Inline`] was laid out as: where a point falls in it and where a range of it is.
#[derive(Clone, Default)]
pub struct InlineLayout(Rc<RefCell<Option<Core>>>);

impl InlineLayout {
    /// The context's text as it was set: white space collapsed, U+FFFC for each box, a newline for each forced
    /// break. Indices into it are what the rest of this takes and gives.
    pub fn text(&self) -> String {
        (self.0.borrow().as_ref()).map_or_else(String::new, |core| core.text.clone())
    }

    /// How many lines it is drawn in.
    pub(super) fn line_count(&self) -> usize {
        let core = self.0.borrow();
        (core.as_ref().and_then(Core::drawn)).map_or(0, |laid| laid.lines.len())
    }

    /// Keeps the first `lines` it is drawn in, the last of them cut short to end in "…".
    pub(super) fn cut(&self, lines: usize, window: &Window) {
        if let Some(core) = self.0.borrow_mut().as_mut() {
            core.cut(lines, window);
        }
    }

    /// Where each thing the context was given is in its text, in order: words, a span's edges, a box, a break.
    pub(crate) fn items(&self) -> Vec<Range<usize>> {
        (self.0.borrow().as_ref()).map_or_else(Vec::new, |core| core.items.clone())
    }

    /// The index nearest a point of the window: the line it is on or nearest, and the character edge nearest it.
    pub fn index_at(&self, position: Point<Pixels>) -> Option<usize> {
        let core = self.0.borrow();
        let core = core.as_ref()?;
        let laid = core.drawn()?;
        let at = position - core.origin;
        let line = (laid.lines.iter())
            .find(|line| at.y < line.top + line.height)
            .or(laid.lines.last())?;
        let start = core.start_of(line);
        let mut nearest = (Pixels::MAX, line.range.start);
        // Where words of both directions meet, one place is the edge of two: the letter under the point says which.
        let under = (core.bidi.as_ref()).and_then(|_| {
            line.frags.iter().position(|frag| {
                let x = at.x - start - frag.x;
                x >= px(0.) && x < frag.width
            })
        });
        for (index, frag) in line.frags.iter().enumerate() {
            if under.is_some_and(|under| under != index) {
                continue;
            }
            let x = at.x - start - frag.x;
            let (distance, index) = match &frag.part {
                Part::Text { line, range, .. } => {
                    let index = line.closest_index_for_x(x.max(px(0.)).min(frag.width));
                    let distance = (x - line.x_for_index(index)).abs();
                    (distance, range.start + index)
                }
                Part::Atom(_) if x < frag.width / 2. => (x.abs(), core.atom_at(frag)),
                Part::Atom(_) => (
                    (x - frag.width).abs(),
                    core.atom_at(frag) + OBJECT.len_utf8(),
                ),
            };
            if distance < nearest.0 {
                nearest = (distance, index);
            }
        }
        Some(nearest.1)
    }

    /// The boxes of a range of the text, one for each line it reaches, in the window: as tall as the line.
    pub fn bounds_of(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        self.reached(range, false)
    }

    /// The boxes of the letters of a range of the text, one for each line it reaches, in the window: as tall as its
    /// fonts, as a browser's `Range.getBoundingClientRect()` reads them.
    pub fn letters_of(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        self.reached(range, true)
    }

    fn reached(&self, range: Range<usize>, letters: bool) -> Vec<Bounds<Pixels>> {
        let core = self.0.borrow();
        let Some((core, laid)) = core.as_ref().and_then(|core| Some((core, core.drawn()?))) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for line in &laid.lines {
            let start = core.start_of(line);
            let mut across: Option<Range<Pixels>> = None;
            let mut down: Option<Range<Pixels>> = None;
            let mut apart: Vec<(Pixels, Pixels)> = Vec::new();
            for frag in &line.frags {
                let mut high = frag.top..frag.top;
                let (from, to) = match &frag.part {
                    Part::Text {
                        line,
                        range: held,
                        style,
                    } => {
                        let from = range.start.max(held.start);
                        let to = range.end.min(held.end);
                        if from >= to {
                            continue;
                        }
                        high = core.letters(line, *style, frag.top);
                        (
                            line.x_for_index(from - held.start),
                            line.x_for_index(to - held.start),
                        )
                    }
                    Part::Atom(at) if range.contains(&core.atom_at(frag)) => {
                        if let Kind::Atom(atom) = core.pieces[*at].kind {
                            high.end += core.atoms[atom].size.height;
                        }
                        (px(0.), frag.width)
                    }
                    Part::Atom(_) => continue,
                };
                let (from, to) = (start + frag.x + from.min(to), start + frag.x + from.max(to));
                // Words that read the other way can stand between two parts of a range.
                if core.bidi.is_some() && !letters {
                    apart.push((from, to));
                }
                across = Some(match across {
                    Some(across) => across.start.min(from)..across.end.max(to),
                    None => from..to,
                });
                down = Some(match down {
                    Some(down) => down.start.min(high.start)..down.end.max(high.end),
                    None => high,
                });
            }
            apart.sort_by(|one, two| f32::from(one.0).total_cmp(&f32::from(two.0)));
            apart.dedup_by(|next, last| {
                let joined = next.0 - last.1 < px(0.02);
                if joined {
                    last.1 = last.1.max(next.1);
                }
                joined
            });
            if apart.len() > 1 {
                found.extend(apart.into_iter().map(|(from, to)| {
                    Bounds::new(
                        core.origin + point(from, line.top),
                        size(to - from, line.height),
                    )
                }));
                continue;
            }
            if let Some((across, down)) = across.zip(down) {
                let down = match letters {
                    true => down,
                    false => px(0.)..line.height,
                };
                found.push(Bounds::new(
                    core.origin + point(across.start, line.top + down.start),
                    size(across.end - across.start, down.end - down.start),
                ));
            }
        }
        found
    }

    /// The tag of the innermost tagged span whose box a point of the window is on.
    pub fn span_at(&self, position: Point<Pixels>) -> Option<u32> {
        let core = self.0.borrow();
        let core = core.as_ref()?;
        let laid = core.drawn()?;
        let mut found = None;
        for line in &laid.lines {
            for held in &line.boxes {
                let tag = core.spans[held.span].tag;
                if tag.is_some() && core.box_bounds(line, held).contains(&position) {
                    found = tag;
                }
            }
        }
        found
    }

    /// Each line's box in the window and its baseline from its top, for a test and for what draws beside a line.
    pub fn lines(&self) -> Vec<(Bounds<Pixels>, Pixels)> {
        let core = self.0.borrow();
        let Some((core, laid)) = core.as_ref().and_then(|core| Some((core, core.drawn()?))) else {
            return Vec::new();
        };
        (laid.lines.iter())
            .map(|line| {
                let origin = core.origin + point(core.start_of(line), line.top);
                (
                    Bounds::new(origin, size(line.width, line.height)),
                    line.baseline,
                )
            })
            .collect()
    }
}

/// Reads the items into a [`Core`]: styles, spans, pieces and the text, white space collapsed.
struct Reader<'a> {
    window: &'a mut Window,
    core: Core,
    /// The styles' own refinements, by span, for what a box inherits.
    refinements: Vec<TextStyleRefinement>,
    /// The innermost span open.
    open: usize,
    /// Whether a collapsible space would be dropped here: after another, or where a line starts.
    after_space: bool,
}

impl Reader<'_> {
    fn style(&mut self, text: TextStyle, white_space: WhiteSpace, word_break: WordBreak) -> usize {
        let window = &*self.window;
        let (rem, scale) = (window.rem_size(), window.scale_factor());
        let system = window.text_system();
        let font = system.resolve_font(&text.font());
        let size = text.font_size.to_pixels(rem);
        let line_height = system.layout_line_height(&text, rem, scale);
        let (ascent, descent) = (system.ascent(font, size), system.descent(font, size).abs());
        let above = baseline_in_line(line_height * scale, ascent * scale, descent * scale) / scale;
        let space = system
            .shape_line(" ".into(), size, &[text.to_run(1)], None)
            .width;
        self.core.styles.push(RunStyle {
            size,
            line_height,
            ascent: (ascent * scale).round() / scale,
            descent: (descent * scale).round() / scale,
            above,
            below: line_height - above,
            x_height: system.x_height(font, size),
            white_space,
            word_break,
            space,
            opacity: 1.,
            text,
        });
        self.core.styles.len() - 1
    }

    fn style_of(&self, span: usize) -> usize {
        match span {
            ROOT => 0,
            span => self.core.spans[span].style,
        }
    }

    fn raised(&self, span: usize) -> Pixels {
        match span {
            ROOT => px(0.),
            span => self.core.spans[span].raised,
        }
    }

    fn piece(&mut self, kind: Kind, text: &str, span: usize) {
        let at = self.core.text.len();
        self.core.text.push_str(text);
        self.core.pieces.push(Piece {
            kind,
            at,
            end: self.core.text.len(),
            span,
            style: self.style_of(span),
            stretch: usize::MAX,
        });
    }

    fn words(&mut self, words: &str) {
        let style = &self.core.styles[self.style_of(self.open)];
        let white_space = style.white_space;
        let mut run = String::new();
        let mut letters = words.chars().peekable();
        while let Some(letter) = letters.next() {
            match letter {
                '\r' if white_space.keeps_newlines() && letters.peek() == Some(&'\n') => {}
                '\n' if white_space.keeps_newlines() => {
                    self.flush(&mut run);
                    self.piece(Kind::Break, "\n", self.open);
                    self.after_space = true;
                }
                '\t' if !white_space.collapses() => {
                    self.flush(&mut run);
                    self.piece(Kind::Tab, "\t", self.open);
                }
                ' ' | '\t' | '\n' | '\r' | '\u{c}' if white_space.collapses() => {
                    if !self.after_space {
                        run.push(' ');
                    }
                    self.after_space = true;
                }
                letter => {
                    run.push(letter);
                    self.after_space = false;
                }
            }
        }
        self.flush(&mut run);
    }

    fn flush(&mut self, run: &mut String) {
        if !run.is_empty() {
            self.piece(Kind::Text, run, self.open);
            run.clear();
        }
    }

    fn open(&mut self, span: &Span) {
        let parent = self.open;
        let parent_style = &self.core.styles[self.style_of(parent)];
        let (white_space, word_break) = (
            span.white_space.unwrap_or(parent_style.white_space),
            span.word_break.unwrap_or(parent_style.word_break),
        );
        let (parent_size, parent_x) = (parent_style.size, parent_style.x_height);
        // `opacity` fades a span's words and its own box, and a span inside a faded one is faded by both.
        let opacity = parent_style.opacity * span.style.opacity.unwrap_or(1.);
        let mut text = parent_style.text.clone();
        let mut refinement = span.style.text.clone();
        // An em of letter-spacing is of the font of the element that sets it, and what inherits it gets the length.
        if let Some(gpui_kit::LetterSpacing::Em(em)) = refinement.letter_spacing {
            let size = refinement.font_size.unwrap_or(text.font_size);
            let spacing = size.to_pixels(self.window.rem_size()) * em;
            refinement.letter_spacing = Some(gpui_kit::LetterSpacing::Px(spacing));
        }
        text.refine(&refinement);
        self.refinements.push(refinement);
        let style = self.style(text, white_space, word_break);
        self.core.styles[style].opacity = opacity;
        let (above, below) = (self.core.styles[style].above, self.core.styles[style].below);

        let mut own = Style::default();
        own.refine(&span.style);
        let rem = self.window.rem_size();
        let length = |length: gpui_kit::DefiniteLength| length.to_pixels(px(0.).into(), rem);
        let padding = Edges {
            top: length(own.padding.top),
            right: length(own.padding.right),
            bottom: length(own.padding.bottom),
            left: length(own.padding.left),
        };
        let border = Edges {
            top: own.border_widths.top.to_pixels(rem),
            right: own.border_widths.right.to_pixels(rem),
            bottom: own.border_widths.bottom.to_pixels(rem),
            left: own.border_widths.left.to_pixels(rem),
        };
        let margin = |margin: gpui_kit::Length| match margin {
            gpui_kit::Length::Definite(margin) => length(margin),
            // A share of what isn't known here is none of it, and a size's keyword is no margin.
            gpui_kit::Length::Calc(by, _) => by,
            _ => px(0.),
        };
        let margin = (margin(own.margin.left), margin(own.margin.right));
        let raised = self.raised(parent)
            + match span.align {
                VerticalAlign::Raised(by) => by,
                VerticalAlign::Sub => -(parent_size / 5. + px(1.)),
                VerticalAlign::Super => parent_size / 3. + px(1.),
                VerticalAlign::Middle => parent_x / 2. - (above - below) / 2.,
                VerticalAlign::Baseline | VerticalAlign::Top | VerticalAlign::Bottom => px(0.),
            };
        self.core.spans.push(SpanBox {
            parent,
            style,
            raised,
            edge: matches!(span.align, VerticalAlign::Top | VerticalAlign::Bottom)
                .then_some(span.align),
            left: margin.0 + border.left + padding.left,
            right: padding.right + border.right + margin.1,
            turned: false,
            margin,
            padding,
            border,
            border_color: own.border_color.unwrap_or_default().opacity(opacity),
            background: own.background.map(|fill| match fill {
                Fill::Color(background) => Fill::Color(background.opacity(opacity)),
            }),
            radii: Corners {
                top_left: own.corner_radii.top_left.to_pixels(rem),
                top_right: own.corner_radii.top_right.to_pixels(rem),
                bottom_right: own.corner_radii.bottom_right.to_pixels(rem),
                bottom_left: own.corner_radii.bottom_left.to_pixels(rem),
            },
            cloned: span.cloned,
            click: span.click.clone(),
            tag: span.tag,
        });
        self.open = self.core.spans.len() - 1;
        self.piece(Kind::Open, "", self.open);
    }

    fn close(&mut self) {
        if self.open != ROOT {
            self.piece(Kind::Close, "", self.open);
            self.open = self.core.spans[self.open].parent;
        }
    }

    /// The text styles a box in the innermost span inherits, outermost first.
    fn inherits(&self) -> Vec<TextStyleRefinement> {
        let mut inherits = Vec::new();
        let mut span = self.open;
        while span != ROOT {
            inherits.push(self.refinements[span].clone());
            span = self.core.spans[span].parent;
        }
        inherits.reverse();
        inherits
    }
}

/// A box as layout takes it: beside a strut that reports a baseline at its own top, in a row aligned by baselines,
/// so the strut lands where the box's first baseline is.
struct Measured {
    child: AnyElement,
    /// The strut, the row and the box, once laid out.
    strut: Rc<RefCell<Option<(LayoutId, LayoutId, LayoutId)>>>,
}

impl Element for Measured {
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
        let strut = window.request_measured_layout(Style::default(), |_, _, window, _| {
            window.report_first_baseline(px(0.));
            Size::default()
        });
        let child = self.child.request_layout(window, cx);
        // No wider than the width it is laid out in, where it is given one: a box wider than its block is then
        // shrunk to it, as far as its least width, which is how an inline block fits its containing block.
        let mut row = Style {
            display: Display::Flex,
            align_items: Some(AlignItems::Baseline),
            ..Style::default()
        };
        row.max_size.width = relative(1.).into();
        // As wide as that width too, so a share of it in the box's own `max-width` is one; the box is asked how wide it is.
        row.size.width = relative(1.).into();
        let row = window.request_layout(row, [strut, child], cx);
        *self.strut.borrow_mut() = Some((strut, row, child));
        (row, ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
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
        self.child.prepaint(window, cx);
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
        self.child.paint(window, cx);
    }
}

/// Runs `f` with each of these text styles pushed, outermost first.
fn inheriting<R>(
    window: &mut Window,
    styles: &[TextStyleRefinement],
    f: &mut dyn FnMut(&mut Window) -> R,
) -> R {
    match styles.split_first() {
        Some((first, rest)) => {
            window.with_text_style(Some(first.clone()), |window| inheriting(window, rest, f))
        }
        None => f(window),
    }
}

impl Core {
    fn read(inline: &mut Inline, window: &mut Window, cx: &mut App) -> Core {
        let root = window.text_style();
        let white_space = inline.white_space.unwrap_or(match root.white_space {
            gpui_kit::WhiteSpace::Normal => WhiteSpace::Normal,
            gpui_kit::WhiteSpace::Nowrap => WhiteSpace::Nowrap,
        });
        let mut reader = Reader {
            core: Core {
                text: String::new(),
                styles: Vec::new(),
                spans: Vec::new(),
                pieces: Vec::new(),
                items: Vec::new(),
                drawn_alone: Vec::new(),
                unsaid: Vec::new(),
                stretches: Vec::new(),
                atoms: Vec::new(),
                stops: Vec::new(),
                align: inline.align.unwrap_or(root.text_align),
                left: inline.left,
                // As its padding is, to the 64th of a pixel under it, so one undoes the other (`padding-left: 2ch;
                // text-indent: -2ch`).
                indent: {
                    let units = 64. * window.scale_factor();
                    px((f32::from(inline.indent) * units).trunc() / units)
                },
                bidi: None,
                tab_size: inline.tab_size,
                wrap: inline.wrap,
                ellipsis: inline.ellipsis,
                clamp: inline.clamp.filter(|lines| *lines > 0),
                scale: window.scale_factor(),
                laid: Vec::new(),
                system: window.text_system().clone(),
                least: false,
                measured: Vec::new(),
                origin: Point::default(),
                width: px(0.),
            },
            window,
            refinements: Vec::new(),
            open: ROOT,
            after_space: true,
        };
        reader.style(root, white_space, inline.word_break);
        let mut alone = false;
        // Whether each span open is one that isn't read out.
        let mut silent: Vec<bool> = Vec::new();
        for item in std::mem::take(&mut inline.items) {
            let from = reader.core.text.len();
            match item {
                Item::Text(words) => {
                    reader.words(&words);
                    if alone {
                        reader.core.drawn_alone.push(from..reader.core.text.len());
                    }
                    if silent.contains(&true) {
                        reader.core.unsaid.push(from..reader.core.text.len());
                    }
                }
                Item::Open(mut span) => {
                    alone = span.drawn_alone;
                    silent.push(span.unsaid);
                    let host = span.host.take();
                    reader.open(&span);
                    if let Some(host) = host {
                        inline.hosts.push((reader.open, host, reader.inherits()));
                    }
                }
                Item::Close => {
                    alone = false;
                    silent.pop();
                    reader.close();
                }
                Item::Break => {
                    reader.piece(Kind::Break, "\n", reader.open);
                    reader.after_space = true;
                }
                Item::Atom(index) => {
                    let Some(atom) = inline.atoms[index].take() else {
                        reader.core.items.push(from..from);
                        continue;
                    };
                    let inherits = reader.inherits();
                    let strut = Rc::new(RefCell::new(None));
                    let element = Measured {
                        child: atom.element,
                        strut: strut.clone(),
                    }
                    .into_any_element();
                    let mut drawn = DrawnAtom {
                        element,
                        strut,
                        baseline: atom.baseline,
                        inherits,
                        shown: false,
                    };
                    let ((measured, baseline, shaped), said) =
                        asking(|| drawn.measure(AvailableSpace::MaxContent, reader.window, cx));
                    reader.core.atoms.push(AtomBox {
                        size: measured,
                        baseline,
                        align: (atom.align.or(said.and_then(|said| said.align)))
                            .unwrap_or_default(),
                        capped: (atom.capped.or(said.map(|said| said.capped))).unwrap_or(true),
                        shaped,
                    });
                    inline.drawn.push(drawn);
                    let mut object = [0; 4];
                    reader.piece(
                        Kind::Atom(reader.core.atoms.len() - 1),
                        OBJECT.encode_utf8(&mut object),
                        reader.open,
                    );
                    reader.after_space = false;
                }
            }
            reader.core.items.push(from..reader.core.text.len());
        }
        while reader.open != ROOT {
            reader.close();
        }
        let Reader {
            mut core, window, ..
        } = reader;
        let at_left = match inline.plaintext {
            Some(plaintext) => !plaintext,
            None => core.styles[0].text.font_family == crate::fonts::Family::Mono.name(),
        };
        core.bidi = Bidi::of(&core.text, at_left);
        if let Some(bidi) = &core.bidi {
            let opens = (core.pieces.iter()).filter(|piece| piece.kind == Kind::Open);
            for (piece, level) in
                opens.filter_map(|piece| Some((piece, bidi.levels.get(piece.at)?)))
            {
                let span = &mut core.spans[piece.span];
                span.turned = level.is_rtl();
                if span.turned {
                    std::mem::swap(&mut span.left, &mut span.right);
                }
            }
        }
        core.shape(window);
        core.find_stops();
        core
    }

    /// Whether two neighbouring runs of words are shaped as one: the same font, size and place on the line.
    fn shaped_together(&self, one: &Piece, two: &Piece) -> bool {
        let (a, b) = (&self.styles[one.style], &self.styles[two.style]);
        let raised = |piece: &Piece| match piece.span {
            ROOT => (px(0.), None),
            span => (self.spans[span].raised, self.spans[span].edge),
        };
        a.text.font() == b.text.font()
            && a.size == b.size
            && a.line_height == b.line_height
            && raised(one) == raised(two)
    }

    fn run(&self, piece: &Piece, range: Range<usize>) -> TextRun {
        let style = &self.styles[piece.style];
        let mut run = style.text.to_run(range.len());
        if style.opacity != 1. {
            let fade = |colour: Hsla| colour.opacity(style.opacity);
            run.color = run.color.opacity(style.opacity);
            run.background_color = run.background_color.map(fade);
            if let Some(line) = run.underline.as_mut() {
                line.color = line.color.map(fade);
            }
            if let Some(line) = run.strikethrough.as_mut() {
                line.color = line.color.map(fade);
            }
        }
        run
    }

    /// The words `range` shaped as one line, from the piece `first`, which holds its start.
    fn shape_words(&self, first: usize, range: Range<usize>, window: &Window) -> ShapedLine {
        let runs: Vec<TextRun> = (self.pieces[first..].iter())
            .take_while(|piece| piece.at < range.end)
            .filter(|piece| piece.kind == Kind::Text)
            .map(|piece| self.run(piece, piece.at.max(range.start)..piece.end.min(range.end)))
            .filter(|run| run.len > 0)
            .collect();
        self.shape_alone(
            range,
            self.styles[self.pieces[first].style].size,
            &runs,
            window,
        )
    }

    fn shape_alone(
        &self,
        range: Range<usize>,
        size: Pixels,
        runs: &[TextRun],
        window: &Window,
    ) -> ShapedLine {
        let words: SharedString = self.text[range.clone()].to_string().into();
        let facing = (self.bidi.as_ref()).map(|bidi| bidi.facing(&self.text, &range));
        match facing {
            Some(Cow::Owned(facing)) => {
                let mut line = (window.text_system()).shape_line(facing.into(), size, runs, None);
                line.text = words;
                line
            }
            _ => window.text_system().shape_line(words, size, runs, None),
        }
    }

    /// Shapes each stretch of words whole, which a line's breaks are measured on.
    fn shape(&mut self, window: &Window) {
        let mut at = 0;
        while at < self.pieces.len() {
            if self.pieces[at].kind != Kind::Text {
                at += 1;
                continue;
            }
            // The stretch runs on through the edges of spans that take no room, to words set alike.
            let (first, mut last) = (at, at);
            let mut next = at + 1;
            while let Some(piece) = self.pieces.get(next) {
                match piece.kind {
                    Kind::Text if self.shaped_together(&self.pieces[first], piece) => last = next,
                    Kind::Open if self.spans[piece.span].left == px(0.) => {}
                    Kind::Close if self.spans[piece.span].right == px(0.) => {}
                    _ => break,
                }
                next += 1;
            }
            let range = self.pieces[first].at..self.pieces[last].end;
            let runs: Vec<TextRun> = (self.pieces[first..=last].iter())
                .filter(|piece| piece.kind == Kind::Text)
                .map(|piece| self.run(piece, piece.at..piece.end))
                .collect();
            let size = self.styles[self.pieces[first].style].size;
            let line = self.shape_alone(range.clone(), size, &runs, window);
            for piece in &mut self.pieces[first..=last] {
                piece.stretch = self.stretches.len();
            }
            self.stretches.push(Stretch {
                range,
                line,
                letters: OnceCell::new(),
            });
            at = last + 1;
        }
    }

    /// Where a line may end, as Chromium's line breaker has it: after a run of spaces, whatever follows it (UAX #14
    /// keeps a full stop, a comma, a slash or a closing bracket with the word before the space, and Chromium asks
    /// nothing of what follows one); between two ASCII characters by its own table (`ascii`: no break after "/",
    /// one before "(", one after "-" and "?"), otherwise where UAX #14 allows over the whole text; on either side
    /// of a box, unless the character there glues; between any two letters of `break-all`; kept where the
    /// character before allows wrapping; and after each forced break.
    fn find_stops(&mut self) {
        if self.text.is_empty() {
            // Nothing but the edges of spans: one line of them.
            self.stops.push(Stop {
                piece: self.pieces.len(),
                at: 0,
                forced: true,
            });
            return;
        }
        let uax: std::collections::HashSet<usize> =
            unicode_line_breaks(&self.text).into_iter().collect();
        let mut letters = std::collections::HashSet::new();
        for piece in &self.pieces {
            if piece.kind == Kind::Text
                && self.styles[piece.style].word_break == WordBreak::BreakAll
            {
                letters.extend(
                    GraphemeClusterSegmenter::new()
                        .segment_str(&self.text[piece.at..piece.end])
                        .map(|offset| piece.at + offset),
                );
            }
        }
        let tabled = |letter: char| ('!'..='~').contains(&letter);
        let glues = |letter: char| {
            matches!(
                letter,
                '\u{a0}' | '\u{202f}' | '\u{2007}' | '\u{2011}' | '\u{2060}' | '\u{feff}'
            )
        };
        // What Chromium's breaker ends a line after without asking what follows (`IsBreakableSpace`).
        let space = |letter: char| matches!(letter, ' ' | '\t');
        let chars: Vec<(usize, char)> = self.text.char_indices().collect();
        let mut piece = 0;
        for index in 1..=chars.len() {
            let offset = chars
                .get(index)
                .map_or(self.text.len(), |(offset, _)| *offset);
            let before = chars[index - 1].1;
            let after = chars.get(index).map(|(_, letter)| *letter);
            // The piece that holds the character before it.
            while self.pieces[piece].end < offset || self.pieces[piece].at == self.pieces[piece].end
            {
                piece += 1;
            }
            let held = &self.pieces[piece];
            let style = &self.styles[held.style];
            let break_all = style.word_break == WordBreak::BreakAll;
            let forced = held.kind == Kind::Break || after.is_none();
            let allowed = match after {
                _ if forced => true,
                _ if !style.white_space.wraps() => false,
                None => true,
                // A box is an opportunity on both sides; a space after it ends the line with it.
                Some(after) if before == OBJECT || after == OBJECT => {
                    !after.is_whitespace() && !glues(before) && !glues(after)
                }
                // After the last of a run of spaces: ".agents/skills" after "skills, " starts a line whole
                // rather than breaking between its letters, as a word alone on the line would.
                Some(after) if space(before) => !space(after),
                Some(after) if tabled(before) && tabled(after) => {
                    if before == '-' && after.is_ascii_digit() {
                        // A minus sign stays with its number; "ABCD-1234" breaks.
                        index >= 2 && chars[index - 2].1.is_ascii_alphanumeric()
                    } else {
                        let table = if break_all {
                            &ascii::BREAK_ALL
                        } else {
                            &ascii::NORMAL
                        };
                        table[before as usize - 0x21] >> (after as usize - 0x21) & 1 == 1
                    }
                }
                Some(after) => {
                    uax.contains(&offset)
                        || break_all
                            && before.is_alphanumeric()
                            && after.is_alphanumeric()
                            && letters.contains(&offset)
                }
            };
            if !allowed {
                continue;
            }
            // Inside its words, or before the piece after it: past the ends of the spans that close there, which
            // stay on the line, and before the starts of those that open, which go to the next.
            let mut stop = piece;
            if offset == held.end {
                stop += 1;
                while (self.pieces.get(stop)).is_some_and(|piece| piece.kind == Kind::Close) {
                    stop += 1;
                }
            }
            self.stops.push(Stop {
                piece: if after.is_none() {
                    self.pieces.len()
                } else {
                    stop
                },
                at: offset,
                forced,
            });
        }
    }

    /// How far into the line `at` is, by the shaping of the whole stretch.
    /// The piece of words a place in the text is in, the pieces standing in its order.
    fn words_at(&self, at: usize) -> usize {
        let from = self.pieces.partition_point(|piece| piece.end <= at);
        (self.pieces[from..].iter())
            .position(|piece| piece.kind == Kind::Text)
            .map(|index| from + index)
            .expect("the words have a piece")
    }

    fn across(&self, piece: &Piece, at: usize) -> Pixels {
        let stretch = &self.stretches[piece.stretch];
        stretch.before(at - stretch.range.start)
    }

    /// A text's width as layout takes it: its glyphs' advances rounded up to a LayoutUnit, a 64th of a device
    /// pixel (`ShapeResult::SnappedWidth`, `LayoutUnit::FromFloatCeil`), less the hair a sum of floats is over.
    fn snapped(&self, width: Pixels) -> Pixels {
        let units = f32::from(width) * self.scale * 64.;
        px((units - 1. / 64.).ceil() / 64. / self.scale)
    }

    fn next_tab(&self, x: Pixels, style: usize) -> Pixels {
        let stop = self.styles[style].space * self.tab_size;
        if stop <= px(0.) {
            return x;
        }
        stop * ((x / stop).floor() + 1.)
    }

    /// Measures from one stop to another: where the line has got to, and where its last printed thing ends, which
    /// is what must fit (spaces at the end of a line hang).
    fn walk(&self, from: Stop, to: Stop, (mut x, mut fit): (Pixels, Pixels)) -> (Pixels, Pixels) {
        for index in from.piece..self.pieces.len().min(to.piece + 1) {
            let piece = &self.pieces[index];
            if piece.kind == Kind::Text {
                let start = piece.at.max(from.at);
                let end = if index == to.piece {
                    piece.end.min(to.at)
                } else {
                    piece.end
                };
                if start >= end {
                    continue;
                }
                let printed = self.text[start..end].trim_end_matches(' ').len();
                let origin = self.across(piece, start);
                if printed > 0 {
                    fit = x + self.across(piece, start + printed) - origin;
                }
                x += self.across(piece, end) - origin;
                if self.styles[piece.style].white_space == WhiteSpace::Pre {
                    // The spaces of `pre` don't hang: they are as wide as letters.
                    fit = x;
                }
                continue;
            }
            if index == to.piece {
                break;
            }
            match piece.kind {
                Kind::Atom(atom) => {
                    x += self.atoms[atom].size.width;
                    fit = x;
                }
                Kind::Open => x += self.spans[piece.span].left,
                Kind::Close => {
                    x += self.spans[piece.span].right;
                    if self.spans[piece.span].right > px(0.) {
                        fit = x;
                    }
                }
                Kind::Tab => x = self.next_tab(x, piece.style),
                Kind::Break | Kind::Text => {}
            }
        }
        (x, fit)
    }

    /// Where a line that can't hold its first word breaks inside it, under `overflow-wrap: anywhere` or `break-word`:
    /// after the last letter that fits, or after the first where none does. The letter it ends in is as wide as it is by
    /// itself, not as kerned to the next: Chromium shapes the end of such a line again.
    fn inside(&self, from: Stop, to: Stop, room: Pixels, cloned: &[Pixels]) -> Option<Stop> {
        // The last that fits and the one before it, each with where the line ends there.
        let mut found: Option<(Stop, Pixels)> = None;
        let mut before: Option<(Stop, Pixels)> = None;
        let lead = cloned[from.piece];
        let mut reached = (from, (lead, lead));
        for index in from.piece..self.pieces.len().min(to.piece + 1) {
            let piece = &self.pieces[index];
            // Words that don't wrap don't break inside either: `white-space: nowrap` holds over
            // `overflow-wrap: anywhere`.
            let style = &self.styles[piece.style];
            let breaks = match style.text.overflow_wrap {
                OverflowWrap::Normal => false,
                OverflowWrap::Anywhere => true,
                OverflowWrap::BreakWord => !self.least,
            };
            if piece.kind != Kind::Text || !breaks || !style.white_space.wraps() {
                continue;
            }
            let start = piece.at.max(from.at);
            let end = if index == to.piece {
                piece.end.min(to.at)
            } else {
                piece.end
            };
            if start >= end {
                continue;
            }
            for offset in GraphemeClusterSegmenter::new().segment_str(&self.text[start..end]) {
                let stop = Stop {
                    piece: index,
                    at: start + offset,
                    forced: false,
                };
                if stop.at <= from.at || stop.at >= to.at {
                    continue;
                }
                let measured = self.walk(reached.0, stop, reached.1);
                reached = (stop, measured);
                // Chromium counts a cloned span's left edge here and not its right, which may hang past the line. Where
                // a letter stands far into a long word is a sum of as many floats as it has before it, a thousandth of
                // a pixel out.
                let over = measured.1 > room + px(1. / 512.);
                if over && found.is_some() {
                    return self.ending(before, found, room);
                }
                (before, found) = (found, Some((stop, measured.1)));
                if over {
                    return Some(stop);
                }
            }
        }
        self.ending(before, found, room)
    }

    /// Of the last two places a word can be cut at in `room`, the later whose last letter fits by itself.
    fn ending(
        &self,
        before: Option<(Stop, Pixels)>,
        found: Option<(Stop, Pixels)>,
        room: Pixels,
    ) -> Option<Stop> {
        let (stop, end) = found?;
        let Some((before, from)) = before.filter(|(before, _)| before.piece == stop.piece) else {
            return Some(stop);
        };
        let run = self.run(&self.pieces[stop.piece], before.at..stop.at);
        let letter = self.text[before.at..stop.at].to_string().into();
        let size = self.styles[self.pieces[stop.piece].style].size;
        let alone = self.system.shape_line(letter, size, &[run], None).width;
        // Where nothing kerns, its width by itself is a sum of floats away.
        let over = from + alone > room + px(1. / 64.) && alone > end - from;
        Some(if over { before } else { stop })
    }

    /// What the spans open at each piece take of every line they go on to, at its start: the left edges of those whose
    /// decoration is cloned. Their right edges take nothing of a line they are cut at: Chromium lets those hang past
    /// it, and counts one only where its span ends.
    fn cloned_edges(&self) -> Vec<Pixels> {
        let mut edges = px(0.);
        (self.pieces.iter())
            .map(|piece| {
                let before = edges;
                let span = (self.spans.get(piece.span)).filter(|span| span.cloned);
                match (piece.kind, span) {
                    (Kind::Open, Some(span)) => edges += span.left,
                    (Kind::Close, Some(span)) => edges -= span.left,
                    _ => {}
                }
                before
            })
            .collect()
    }

    /// How wide a line from one stop to another is: to the end of its last printed thing.
    fn width_between(&self, from: Stop, to: Stop, cloned: &[Pixels]) -> Pixels {
        let lead = cloned[from.piece];
        self.walk(from, to, (lead, lead)).1
    }

    /// Where each line ends, first-fit: as full as the room `room` gives the line of each index lets it be, for no
    /// more than `most` lines.
    fn greedy(
        &self,
        room: &dyn Fn(usize) -> Option<Pixels>,
        cloned: &[Pixels],
        most: usize,
    ) -> Breaks {
        let mut breaks = Breaks {
            ends: Vec::new(),
            overflowed: false,
        };
        let content = (self.pieces.iter())
            .any(|piece| !matches!(piece.kind, Kind::Open | Kind::Close))
            || self
                .spans
                .iter()
                .any(|span| span.left + span.right != px(0.));
        let mut start = Stop {
            piece: 0,
            at: 0,
            forced: false,
        };
        let mut next = 0;
        while content && next < self.stops.len() && breaks.ends.len() < most {
            let room = room(breaks.ends.len());
            let lead = cloned[start.piece];
            let mut reached = (start, (lead, lead));
            let mut fits = None;
            let mut index = next;
            let end = loop {
                let stop = self.stops[index];
                let measured = self.walk(reached.0, stop, reached.1);
                if room.is_none_or(|room| measured.1 <= room) {
                    if stop.forced {
                        break stop;
                    }
                    fits = Some(stop);
                    reached = (stop, measured);
                    index += 1;
                    continue;
                }
                break match fits {
                    Some(fits) => fits,
                    None => {
                        // Its first word is wider than the line: it overflows, or breaks inside the word.
                        breaks.overflowed = true;
                        (self.inside(start, stop, room.unwrap_or_default(), cloned)).unwrap_or(stop)
                    }
                };
            };
            breaks.ends.push(end);
            start = Stop {
                forced: false,
                ..end
            };
            while (self.stops.get(next))
                .is_some_and(|stop| (stop.at, stop.piece) <= (end.at, end.piece))
            {
                next += 1;
            }
        }
        breaks
    }

    /// The room a line of `index` has in a block `wrap` wide: less the indent on the first.
    fn room(&self, index: usize, wrap: Pixels) -> Pixels {
        match index {
            0 => wrap - self.indent,
            _ => wrap,
        }
    }

    /// Chromium's `ScoreLineBreaker` (`score_line_breaker.cc`): among the places a line may break from the window's
    /// start `from` to the end of its paragraph `to`, the breaks that make `lines` lines with the least score, the
    /// first of them the block's line `first`. A line scores the square of the room it leaves; each line costs
    /// four times the block's width times its font size; a break before the paragraph's last word costs 10000, and
    /// under `pretty` the last line scores no room but four times what its start costs. `None` where it can't say,
    /// as Chromium falls back to the first-fit breaks then.
    fn score(
        &self,
        (from, to): (Stop, Stop),
        (first, lines): (usize, usize),
        wrap: Pixels,
        balanced: bool,
        cloned: &[Pixels],
    ) -> Option<Vec<Stop>> {
        const OVERFULL: f32 = 1e12;
        let mut candidates = vec![from];
        candidates.extend(
            (self.stops.iter()).filter(|stop| stop.at > from.at && stop.at < to.at && !stop.forced),
        );
        candidates.push(to);
        let count = candidates.len();
        // At least three places to break, besides the window's ends.
        if count < 5 {
            return None;
        }
        let mut penalty = vec![0f32; count];
        penalty[count - 2] += 10000.;
        let line_penalty = f32::from(wrap) * f32::from(self.styles[0].size) * 4.;
        // `AddEpsilon`: a layout unit's worth more room, as its first-fit breaker has.
        let room = |line: usize| f32::from(self.room(first + line, wrap)) + 1. / 64.;
        // Each break's best score, the break before it on that path, and how many lines the path has.
        let mut scores: Vec<(f32, usize, usize)> = vec![(0., 0, 0)];
        let mut active = 0;
        for end in 1..count {
            let last = end == count - 1;
            let mut best = f32::MAX;
            let mut best_prev = 0;
            if let Some(&(_, _, line)) = scores.get(active) {
                let mut last_line = line;
                let mut available = room(line);
                let mut best_hope = 0f32;
                // A start that overfills the line to this end overfills it to every later end: those after it
                // are where the next ends start looking.
                let mut overfull = active;
                for start in active..end {
                    let (start_score, _, line) = scores[start];
                    if line != last_line {
                        last_line = line;
                        if room(line) != available {
                            available = room(line);
                            best_hope = 0.;
                        }
                    }
                    if start_score + best_hope >= best {
                        continue;
                    }
                    let width = self.width_between(candidates[start], candidates[end], cloned);
                    let delta = available - f32::from(width);
                    let (mut width_score, mut additional) = (0., 0.);
                    if delta < 0. {
                        width_score = OVERFULL;
                        overfull = start + 1;
                    } else {
                        if last && !balanced {
                            additional = 4. * penalty[start];
                        } else {
                            width_score = delta * delta;
                        }
                        best_hope = width_score;
                    }
                    let score = start_score + width_score + additional;
                    if score <= best {
                        best = score;
                        best_prev = start;
                    }
                }
                active = overfull;
            }
            scores.push((
                best + penalty[end] + line_penalty,
                best_prev,
                scores[best_prev].2 + 1,
            ));
        }
        let mut ends = Vec::new();
        let mut at = count - 1;
        while at > 0 {
            ends.push(candidates[at]);
            at = scores[at].1;
        }
        ends.reverse();
        (ends.len() == lines).then_some(ends)
    }

    /// `text-wrap: pretty`, as Chromium has it: in each paragraph whose last line is one word shorter than a third
    /// of the line, its last four lines (or fewer) rebroken by [`Self::score`].
    fn pretty(&self, ends: &mut [Stop], wrap: Pixels, cloned: &[Pixels]) {
        let mut first = 0;
        for last in 0..ends.len() {
            if !ends[last].forced && last + 1 < ends.len() {
                continue;
            }
            let (paragraph, from) = (last + 1 - first, first);
            first = last + 1;
            if paragraph < 2 {
                continue;
            }
            let start_of = |index: usize| match index {
                0 => Stop {
                    piece: 0,
                    at: 0,
                    forced: false,
                },
                index => Stop {
                    forced: false,
                    ..ends[index - 1]
                },
            };
            let (short, end) = (start_of(last), ends[last]);
            // They are in their order.
            let after = self.stops.partition_point(|stop| stop.at <= short.at);
            let one_word = (self.stops.get(after)).is_none_or(|stop| stop.at >= end.at);
            let width = self.width_between(short, end, cloned);
            if !one_word || width >= self.room(last, wrap) / 3. {
                continue;
            }
            let lines = paragraph.min(4);
            let window = last + 1 - lines;
            debug_assert!(window >= from);
            if let Some(better) = self.score(
                (start_of(window), end),
                (window, lines),
                wrap,
                false,
                cloned,
            ) {
                ends[window..=last].copy_from_slice(&better);
            }
        }
    }

    /// `text-wrap: balance`, as Chromium has it: a first paragraph of two to six lines rebroken by [`Self::score`],
    /// or, where that can't say, every line broken at the narrowest width (to a pixel) that makes no more lines.
    fn balance(&self, breaks: &mut Breaks, wrap: Pixels, cloned: &[Pixels]) {
        const MOST: usize = 6;
        let ends = &mut breaks.ends;
        let Some(last) = ends.iter().position(|end| end.forced) else {
            return;
        };
        if !(1..MOST).contains(&last) {
            return;
        }
        let start = Stop {
            piece: 0,
            at: 0,
            forced: false,
        };
        if let Some(better) = self.score((start, ends[last]), (0, last + 1), wrap, true, cloned) {
            ends[..=last].copy_from_slice(&better);
            return;
        }
        // Bisecting, in layout units of 1/64 px, from four fifths of the lines' mean width to the block's; not where a
        // line is ended by force (a `<br>`, a kept newline), as Chromium's `DidAppendForcedBreak` disables it.
        let lines = ends.len();
        if lines > MOST || self.pieces.iter().any(|piece| piece.kind == Kind::Break) {
            return;
        }
        let mut from = start;
        let mut sum = px(0.);
        for end in ends.iter() {
            sum += self.width_between(from, *end, cloned);
            from = Stop {
                forced: false,
                ..*end
            };
        }
        let unit = |width: Pixels| (f32::from(width) * 64.).round() as i32;
        let lowest = unit(sum / lines as f32 * 0.8);
        // The block's width in whole layout units, none narrower than it.
        let widest = (f32::from(wrap) * 64.).ceil() as i32;
        let slack = px(1. / 2048. / self.scale);
        let at = |width: i32| {
            let wrap = px(width as f32 / 64.);
            self.greedy(
                &|line| Some(self.room(line, wrap) + slack),
                cloned,
                lines + 1,
            )
        };
        let (mut lower, mut upper) = (lowest, widest);
        while lower + 64 < upper {
            let middle = (upper + lower) / 2;
            let broken = at(middle);
            if broken.overflowed || broken.ends.len() > lines {
                lower = middle;
            } else {
                upper = middle;
            }
        }
        // Where even the block's width overflows or takes more lines, its first-fit breaks stand.
        let broken = at(upper);
        if !broken.overflowed && broken.ends.len() <= lines {
            *ends = broken.ends;
        }
    }

    /// Cuts a line too wide for `room` short with "…" in the block's style, as Chromium's `LineTruncator` does:
    /// from its end, each thing that doesn't leave room for the "…" after it is hidden, and the first that does is
    /// followed by it, words cut at the last letter that fits; the line's first thing is never hidden.
    fn truncate(&self, line: &mut LineBox, room: Pixels, window: &Window) {
        let root = &self.styles[0];
        let ellipsis: SharedString = "…".into();
        // Chromium shapes it by the font alone: the words' `letter-spacing` isn't its.
        let mut run = root.text.to_run(ellipsis.len());
        run.font.letter_spacing = px(0.);
        // Chromium draws no line under it, nor through it.
        (run.underline, run.strikethrough) = (None, None);
        let shaped = (window.text_system()).shape_line(ellipsis, root.size, &[run], None);
        let wide = self.snapped(shaped.width);
        let mut keep = line.frags.len();
        let mut after = None;
        for index in (0..line.frags.len()).rev() {
            let first = index == 0;
            let frag = &line.frags[index];
            let space = room - frag.x;
            if space <= px(0.) {
                if !first {
                    keep = index;
                }
                continue;
            }
            let space = space - wide;
            if space >= frag.width {
                (keep, after) = (index + 1, Some(frag.x + frag.width));
                break;
            }
            let cut = match &frag.part {
                Part::Text {
                    line: words, range, ..
                } => {
                    let bounds: Vec<usize> = GraphemeClusterSegmenter::new()
                        .segment_str(&self.text[range.clone()])
                        .collect();
                    let fits = (bounds.iter().rev())
                        .find(|&&at| words.advance_before(at) <= space)
                        .copied()
                        .unwrap_or(0);
                    // Nothing of it, or all of it: hidden, unless it is the line's first, which keeps a letter
                    // and gives one up.
                    let at = match fits == 0 || fits == range.len() {
                        false => Some(fits),
                        true if !first => None,
                        true if fits == 0 => bounds.get(1).copied(),
                        true => bounds.iter().rev().nth(1).copied(),
                    };
                    at.filter(|at| *at > 0)
                        .map(|at| range.start..range.start + at)
                }
                Part::Atom(_) => None,
            };
            match (cut, &frag.part) {
                (
                    Some(range),
                    Part::Text {
                        style, line: whole, ..
                    },
                ) => {
                    let style = *style;
                    // What is kept is as it was shaped whole, as Chromium keeps it: an Arabic letter goes on joining the
                    // one cut away after it, where shaped by itself it would end the word, some pixels wider than it was
                    // measured, and push the "…" past the room.
                    let words = whole.split_at(range.len()).0;
                    let frag = &mut line.frags[index];
                    frag.width = words.width;
                    frag.part = Part::Text {
                        line: words,
                        style,
                        range,
                    };
                    (keep, after) = (index + 1, Some(frag.x + frag.width));
                    break;
                }
                (None, Part::Atom(_)) if first => {
                    (keep, after) = (index + 1, Some(frag.x + frag.width));
                    break;
                }
                _ if !first => keep = index,
                _ => {}
            }
        }
        let Some(after) = after else {
            return;
        };
        // The spans' boxes stay as they were, as Chromium's do: what they hold is hidden, not taken out.
        line.frags.truncate(keep);
        line.width = line.width.max(after + wide);
        let above = baseline_in_line(
            root.line_height * self.scale,
            shaped.ascent * self.scale,
            shaped.descent * self.scale,
        ) / self.scale;
        line.ellipsis = Some((after, line.baseline - above, shaped));
    }

    /// Breaks the context into lines no wider than `wrap`, as its `text-wrap` asks, and places what each holds; a
    /// line clamp keeps the first few, and an ellipsis cuts short a line that overflows.
    /// `whole`, with all of its lines; else with its first alone, where only its size is asked: at the least width of a long
    /// text each letter may be a line, and a million of them take gigabytes.
    fn lay_out(&self, wrap: Option<Pixels>, whole: bool, window: &Window) -> Laid {
        // A line fits where it is up to a LayoutUnit, a 64th of a device pixel, over its room, as Chromium's
        // line breaker has it (`LineBreaker::AvailableWidthToFit` adds an epsilon to the width it has).
        let slack = px(1. / 64. / self.scale);
        let cloned = self.cloned_edges();
        let room = |line: usize| wrap.map(|wrap| self.room(line, wrap) + slack);
        let mut breaks = self.greedy(&room, &cloned, usize::MAX);
        // Chromium rebreaks no lines where one overflows, or a span's decoration is cloned, or a clamp cuts the
        // paragraph short: what a clamp keeps is the first lines as they first fit.
        if let Some(wrap) = wrap
            && !breaks.overflowed
            && !self.spans.iter().any(|span| span.cloned)
            && self.clamp.is_none_or(|lines| breaks.ends.len() <= lines)
        {
            match self.wrap {
                TextWrap::Pretty => self.pretty(&mut breaks.ends, wrap, &cloned),
                TextWrap::Balance => self.balance(&mut breaks, wrap, &cloned),
                TextWrap::Auto => {}
            }
        }
        let ends = breaks.ends;
        let shown = self.clamp.map_or(ends.len(), |lines| lines.min(ends.len()));
        let mut lines: Vec<LineBox> = Vec::new();
        // How far down they reach, how wide the widest is, and whether one ends where none is forced.
        let (mut bottom, mut widest, mut unforced) = (px(0.), px(0.), false);
        let mut open: Vec<usize> = Vec::new();
        let mut carried: Vec<usize> = Vec::new();
        let mut start = Stop {
            piece: 0,
            at: 0,
            forced: false,
        };
        for (index, &end) in ends[..shown].iter().enumerate() {
            let indent = if index == 0 { self.indent } else { px(0.) };
            let mut line = self.line(start, end, indent, &mut open, &mut carried, window);
            line.top = bottom;
            if let Some(wrap) = wrap {
                let room = wrap - indent;
                let clamped = index + 1 == shown && shown < ends.len();
                // By the same LayoutUnit, and the hair a sum of floats is over.
                if clamped || self.ellipsis && line.width > room + slack * 1.04 {
                    self.truncate(&mut line, room, window);
                }
            }
            self.seen(&mut line, start, end);
            bottom = line.top + line.height;
            widest = widest.max(line.indent + line.width);
            unforced |= !self.forced_at(line.range.end);
            if whole || lines.is_empty() {
                lines.push(line);
            }
            start = Stop {
                forced: false,
                ..end
            };
        }
        let wrapped = shown > 1 && unforced;
        Laid {
            wrap,
            least: self.least,
            size: size(
                match wrap {
                    // A block that wrapped is as wide as it was given, as CSS's fit-content is. One that cuts its
                    // lines short is as wide as they are whole: `text-overflow` changes nothing of the layout, so its
                    // least width (min-content) is never what the ellipsis leaves.
                    Some(wrap) if wrapped => widest.max(wrap),
                    _ => widest,
                },
                bottom,
            ),
            lines,
        }
    }

    fn forced_at(&self, at: usize) -> bool {
        at == self.text.len() || self.text[..at].ends_with('\n')
    }

    /// One line's content, from one stop to another, shaped and placed.
    fn line(
        &self,
        from: Stop,
        to: Stop,
        indent: Pixels,
        open: &mut Vec<usize>,
        carried: &mut Vec<usize>,
        window: &Window,
    ) -> LineBox {
        // A collapsible space that ends the line isn't set at all; a kept one hangs.
        let last = (self.pieces[from.piece..self.pieces.len().min(to.piece + 1)].iter())
            .rev()
            .find(|piece| match piece.kind {
                Kind::Text => piece.at.max(from.at) < piece.end.min(to.at),
                Kind::Atom(_) | Kind::Tab => piece.at < to.at,
                _ => false,
            });
        let cut = last
            .filter(|piece| {
                piece.kind == Kind::Text
                    && self.styles[piece.style].white_space.collapses()
                    && self.text[..piece.end.min(to.at)].ends_with(' ')
            })
            .map(|piece| piece.end.min(to.at) - 1);
        // The last thing the line holds. A span that opens after it (before only the space that ended the line)
        // has no box on this line: it opens on the next, as Chromium has it.
        let within = from.piece..self.pieces.len().min(to.piece + 1);
        let holds = |index: usize| {
            let piece = &self.pieces[index];
            match piece.kind {
                Kind::Text => {
                    let end = piece.end.min(to.at).min(cut.unwrap_or(usize::MAX));
                    piece.at.max(from.at) < end
                }
                _ if index == to.piece => false,
                Kind::Atom(_) | Kind::Tab => true,
                Kind::Open => self.spans[piece.span].left != px(0.),
                Kind::Close => self.spans[piece.span].right != px(0.),
                Kind::Break => false,
            }
        };
        let last_held = within.clone().rev().find(|&index| holds(index));

        let mut line = LineBox {
            // Its place in the block is its caller's to say.
            top: px(0.),
            height: px(0.),
            baseline: px(0.),
            width: px(0.),
            indent,
            ellipsis: None,
            range: from.at..to.at,
            frags: Vec::new(),
            boxes: Vec::new(),
        };
        // Its boxes: those open from the line before, then each as it opens.
        let mut boxes: Vec<usize> = Vec::new();
        let mut x = px(0.);
        for &span in open.iter() {
            boxes.push(line.boxes.len());
            // One whose decoration is cloned starts again here, with its left edge.
            let held = &self.spans[span];
            line.boxes.push(BoxFrag {
                span,
                x: match held.cloned {
                    true => x + held.margin.0..x,
                    false => px(0.)..px(0.),
                },
                first: held.cloned,
                last: false,
                top: px(0.),
            });
            if held.cloned {
                x += held.left;
            }
        }
        // The words being gathered for one shaping, and the edges of spans met inside them.
        struct Gathered {
            range: Range<usize>,
            first: usize,
            x: Pixels,
            edges: Vec<(usize, bool, usize)>,
        }
        let mut gathered: Option<Gathered> = None;
        // The spans the line before left to this one open here.
        for span in carried.drain(..) {
            open.push(span);
            boxes.push(line.boxes.len());
            line.boxes.push(BoxFrag {
                span,
                x: x + self.spans[span].margin.0..x,
                first: true,
                last: false,
                top: px(0.),
            });
            x += self.spans[span].left;
        }
        let flush = |gathered: &mut Option<Gathered>, line: &mut LineBox, x: &mut Pixels| {
            let Some(words) = gathered.take() else {
                return;
            };
            let first = &self.pieces[words.first];
            let stretch = &self.stretches[first.stretch];
            let shaped = if words.range == stretch.range {
                stretch.line.clone()
            } else {
                self.shape_words(words.first, words.range.clone(), window)
            };
            // Each text is an item of its own to Chromium, though it shapes them together (a text node of the web
            // kit's, or a span's words): as wide as its glyphs' advances rounded up to a LayoutUnit
            // (`ShapeResult::SnappedWidth`), and the next begins where it ends.
            let parts: Vec<(usize, Range<usize>)> = (self.pieces[words.first..].iter())
                .enumerate()
                .take_while(|(_, piece)| piece.at < words.range.end)
                .filter(|(_, piece)| piece.kind == Kind::Text)
                .map(|(index, piece)| {
                    let part = piece.at.max(words.range.start)..piece.end.min(words.range.end);
                    (words.first + index, part)
                })
                .filter(|(_, part)| part.start < part.end)
                .collect();
            let mut starts_at: Vec<(usize, Pixels)> = Vec::with_capacity(parts.len() + 1);
            let mut at_x = words.x;
            if parts.len() == 1 {
                let width = self.snapped(shaped.width);
                starts_at.push((words.range.start, at_x));
                line.frags.push(Frag {
                    x: at_x,
                    top: px(0.),
                    width,
                    part: Part::Text {
                        line: shaped,
                        style: first.style,
                        range: words.range.clone(),
                    },
                });
                at_x += width;
            } else {
                let mut cursor = shaped.cursor();
                for (piece, part) in parts {
                    let own = cursor.take_until(part.end - words.range.start);
                    let width = self.snapped(own.width);
                    starts_at.push((part.start, at_x));
                    line.frags.push(Frag {
                        x: at_x,
                        top: px(0.),
                        width,
                        part: Part::Text {
                            line: own,
                            style: self.pieces[piece].style,
                            range: part,
                        },
                    });
                    at_x += width;
                }
            }
            starts_at.push((words.range.end, at_x));
            // A span's edge among the words is where the text after it begins.
            for (held, starts, at) in words.edges {
                let edge = (starts_at.iter().rev())
                    .find(|(offset, _)| *offset <= at)
                    .map_or(words.x, |(_, x)| *x);
                match starts {
                    true => line.boxes[held].x.start = edge,
                    false => line.boxes[held].x.end = edge,
                }
            }
            *x = at_x;
        };
        for index in from.piece..self.pieces.len().min(to.piece + 1) {
            let piece = &self.pieces[index];
            if piece.kind == Kind::Text {
                let start = piece.at.max(from.at);
                let mut end = if index == to.piece {
                    piece.end.min(to.at)
                } else {
                    piece.end
                };
                if let Some(cut) = cut {
                    end = end.min(cut);
                }
                if start >= end {
                    continue;
                }
                match &mut gathered {
                    Some(words)
                        if words.range.end == start
                            && self.pieces[words.first].stretch == piece.stretch =>
                    {
                        words.range.end = end
                    }
                    _ => {
                        flush(&mut gathered, &mut line, &mut x);
                        gathered = Some(Gathered {
                            range: start..end,
                            first: index,
                            x,
                            edges: Vec::new(),
                        });
                    }
                }
                continue;
            }
            if index == to.piece {
                break;
            }
            let trails = last_held.is_none_or(|last| index > last);
            match piece.kind {
                Kind::Open if trails => carried.push(piece.span),
                Kind::Close if trails && carried.last() == Some(&piece.span) => {
                    carried.pop();
                }
                Kind::Open => {
                    let span = &self.spans[piece.span];
                    if span.left != px(0.) {
                        flush(&mut gathered, &mut line, &mut x);
                    }
                    open.push(piece.span);
                    boxes.push(line.boxes.len());
                    line.boxes.push(BoxFrag {
                        span: piece.span,
                        x: x + span.margin.0..x,
                        first: true,
                        last: false,
                        top: px(0.),
                    });
                    match &mut gathered {
                        Some(words) => words.edges.push((line.boxes.len() - 1, true, piece.at)),
                        None => x += span.left,
                    }
                }
                Kind::Close => {
                    let span = &self.spans[piece.span];
                    if span.right != px(0.) {
                        flush(&mut gathered, &mut line, &mut x);
                    }
                    open.pop();
                    let Some(held) = boxes.pop() else {
                        continue;
                    };
                    line.boxes[held].last = true;
                    match &mut gathered {
                        Some(words) => words.edges.push((held, false, piece.at)),
                        None => {
                            line.boxes[held].x.end = x + span.right - span.margin.1;
                            x += span.right;
                        }
                    }
                }
                Kind::Atom(atom) => {
                    flush(&mut gathered, &mut line, &mut x);
                    let width = self.atoms[atom].size.width;
                    line.frags.push(Frag {
                        x,
                        top: px(0.),
                        width,
                        part: Part::Atom(index),
                    });
                    x += width;
                }
                Kind::Tab => {
                    flush(&mut gathered, &mut line, &mut x);
                    x = self.next_tab(x, piece.style);
                }
                Kind::Break | Kind::Text => {}
            }
        }
        flush(&mut gathered, &mut line, &mut x);
        // Its width is to the end of its last printed thing: spaces kept at its end hang past it where it wraps, and
        // where it ends its paragraph take their room, as Chromium aligns them (those that collapse are gone).
        let mut printed = (line.frags.iter())
            .map(|frag| match &frag.part {
                Part::Text { line, .. } => {
                    let printed = match to.forced {
                        true => line.text.len(),
                        false => line.text.trim_end_matches(' ').len(),
                    };
                    match printed {
                        0 => px(0.),
                        printed => frag.x + self.snapped(line.advance_before(printed)),
                    }
                }
                Part::Atom(_) => frag.x + frag.width,
            })
            .chain(
                (line.boxes.iter())
                    .filter(|held| held.last && self.spans[held.span].right > px(0.))
                    .map(|held| held.x.end + self.spans[held.span].margin.1),
            )
            .fold(px(0.), Pixels::max);
        // The spans still open go on to the next line: cut here, or, their decoration cloned, ended here with
        // their right edges, the innermost first.
        for held in boxes.into_iter().rev() {
            let span = &self.spans[line.boxes[held].span];
            if span.cloned {
                printed = printed.max(line.boxes[held].x.start - span.margin.0 + span.left);
                line.boxes[held].x.end = printed + span.right - span.margin.1;
                line.boxes[held].last = true;
                printed += span.right;
            } else {
                line.boxes[held].x.end = x;
            }
        }
        line.width = printed;
        self.stack(&mut line);
        line
    }

    /// Puts what a line holds, placed in the order it is read, where it is seen (UAX #9): each stretch of words that
    /// read one way, each box, and the edges of the spans around them, which stand on the side their words start and
    /// end on. A span whose words come apart has a box around each part.
    fn seen(&self, line: &mut LineBox, from: Stop, to: Stop) {
        let Some(bidi) = &self.bidi else {
            return;
        };
        let base = bidi.base(line.range.start);
        enum Held {
            Frag(Box<Frag>),
            /// The start or the end of a box of the line.
            Edge(usize, bool),
            Tab,
        }
        struct Item {
            held: Held,
            level: Level,
            width: Pixels,
            /// The boxes around it.
            boxes: Vec<usize>,
        }
        // Spaces that end the line go with the paragraph (L1).
        let printed = line.range.start + self.text[line.range.clone()].trim_end_matches(' ').len();
        let level_at = |at: usize| match at < printed {
            true => bidi.levels[at],
            false => base,
        };
        let mut items: Vec<Item> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut opened = 0;
        // What a box starts with says which way its start reads: none yet for those just opened.
        let edge = |items: &mut Vec<Item>, open: &[usize], held: usize, starts: bool| {
            items.push(Item {
                held: Held::Edge(held, starts),
                level: base,
                width: px(0.),
                boxes: open.to_vec(),
            });
        };
        let mut frags = std::mem::take(&mut line.frags).into_iter().peekable();
        // The spans that go on from the line before are open from its start, those carried to it opening there.
        while let Some(held) = line.boxes.get(opened) {
            let earlier = (self.pieces.iter())
                .position(|piece| piece.kind == Kind::Open && piece.span == held.span);
            if earlier.is_none_or(|piece| piece >= from.piece) {
                break;
            }
            open.push(opened);
            if held.first {
                edge(&mut items, &open, opened, true);
            }
            opened += 1;
        }
        for index in from.piece..self.pieces.len().min(to.piece + 1) {
            let piece = &self.pieces[index];
            match piece.kind {
                Kind::Text => {
                    while let Some(frag) = frags.next_if(|frag| match &frag.part {
                        Part::Text { range, .. } => range.start < piece.end,
                        Part::Atom(_) => false,
                    }) {
                        let Part::Text { line, style, range } = frag.part else {
                            continue;
                        };
                        let mut start = range.start;
                        while start < range.end {
                            let level = level_at(start);
                            let end = (start..range.end)
                                .find(|at| level_at(*at) != level || *at == printed && *at > start)
                                .unwrap_or(range.end);
                            let own = start - range.start..end - range.start;
                            let words = line.stretch(own, level.is_rtl());
                            let width = match (start..end) == range {
                                true => frag.width,
                                false => words.width,
                            };
                            items.push(Item {
                                level,
                                width,
                                boxes: open.clone(),
                                held: Held::Frag(Box::new(Frag {
                                    x: px(0.),
                                    top: frag.top,
                                    width,
                                    part: Part::Text {
                                        line: words,
                                        style,
                                        range: start..end,
                                    },
                                })),
                            });
                            start = end;
                        }
                    }
                }
                _ if index == to.piece => break,
                Kind::Atom(_) => {
                    let found =
                        frags.next_if(|frag| matches!(frag.part, Part::Atom(at) if at == index));
                    if let Some(frag) = found {
                        items.push(Item {
                            level: bidi.levels[piece.at],
                            width: frag.width,
                            boxes: open.clone(),
                            held: Held::Frag(Box::new(frag)),
                        });
                    }
                }
                Kind::Open => {
                    if (line.boxes.get(opened)).is_some_and(|held| held.span == piece.span) {
                        open.push(opened);
                        edge(&mut items, &open, opened, true);
                        opened += 1;
                    }
                }
                Kind::Close => {
                    let held = open.last().copied();
                    if let Some(held) = held.filter(|held| line.boxes[*held].span == piece.span) {
                        edge(&mut items, &open, held, false);
                        open.pop();
                    }
                }
                Kind::Tab => items.push(Item {
                    held: Held::Tab,
                    level: base,
                    width: self.styles[piece.style].space * self.tab_size,
                    boxes: open.clone(),
                }),
                Kind::Break => {}
            }
        }
        for held in open.into_iter().rev() {
            if line.boxes[held].last {
                let boxes = vec![held];
                edge(&mut items, &boxes, held, false);
            }
        }
        // An edge reads as what is next to it inside its span.
        let reads: Vec<Option<Level>> = (items.iter())
            .map(|item| matches!(item.held, Held::Frag(_)).then_some(item.level))
            .collect();
        for index in 0..items.len() {
            let Held::Edge(held, starts) = items[index].held else {
                continue;
            };
            let level = match starts {
                true => reads[index..].iter().flatten().next(),
                false => reads[..index].iter().rev().flatten().next(),
            };
            let item = &mut items[index];
            item.level = level.copied().unwrap_or(base);
            let span = &self.spans[line.boxes[held].span];
            item.width = match starts != item.level.is_rtl() {
                true if span.turned => span.right,
                false if span.turned => span.left,
                true => span.left,
                false => span.right,
            };
        }
        let blank = |item: &Item| match &item.held {
            Held::Frag(frag) => match &frag.part {
                Part::Text { range, .. } => self.text[range.clone()].trim().is_empty(),
                Part::Atom(_) => false,
            },
            _ => false,
        };
        let hangs: Pixels = (items.iter().rev())
            .take_while(|item| blank(item))
            .map(|item| item.width)
            .fold(px(0.), |all, width| all + width);
        let levels: Vec<Level> = items.iter().map(|item| item.level).collect();
        let order = BidiInfo::reorder_visual(&levels);

        // Where each stands: against the line's right, after its "…", where one from the right is cut short, as the line is
        // still as wide as it was whole; or with the spaces that hang past its left before its start.
        let kept = (items.iter()).fold(px(0.), |all, item| all + item.width);
        let mut dots = px(0.);
        let mut x = match (&line.ellipsis, base.is_rtl()) {
            (Some((_, _, shaped)), true) => {
                dots = (line.width - kept - self.snapped(shaped.width)).max(px(0.));
                dots + self.snapped(shaped.width)
            }
            (None, true) if !self.forced_at(to.at) => -hangs,
            _ => px(0.),
        };
        let mut boxes: Vec<BoxFrag> = Vec::new();
        for (held, spanned) in line.boxes.iter().enumerate() {
            let span = &self.spans[spanned.span];
            let mut x = x;
            let mut part: Option<BoxFrag> = None;
            for &index in &order {
                let item = &items[index];
                if !item.boxes.contains(&held) {
                    boxes.extend(part.take());
                    x += item.width;
                    continue;
                }
                let own = matches!(item.held, Held::Edge(edge, _) if edge == held);
                let at_left = own && part.is_none();
                let part = part.get_or_insert(BoxFrag {
                    span: spanned.span,
                    x: x..x,
                    first: false,
                    last: false,
                    top: spanned.top,
                });
                if at_left {
                    part.x.start = x + span.margin.0;
                    part.first = true;
                } else if own {
                    part.last = true;
                }
                x += item.width;
                part.x.end = match own && !at_left {
                    true => x - span.margin.1,
                    false => x,
                };
            }
            boxes.extend(part);
        }
        line.boxes = boxes;
        for index in order {
            let item = &mut items[index];
            if let Held::Frag(frag) = &mut item.held {
                frag.x = x;
            }
            x += item.width;
        }
        line.frags = (items.into_iter())
            .filter_map(|item| match item.held {
                Held::Frag(frag) => Some(*frag),
                Held::Edge(..) | Held::Tab => None,
            })
            .collect();
        if let Some((at, ..)) = line.ellipsis.as_mut() {
            *at = match base.is_rtl() {
                true => dots,
                false => x,
            };
        }
    }

    /// Stands what a line holds on its baseline, and makes the line as tall as they need.
    fn stack(&self, line: &mut LineBox) {
        let root = &self.styles[0];
        // From the root's baseline, downwards: the line's top and bottom so far.
        let (mut top, mut bottom) = (-root.above, root.below);
        let edge = |span: usize| match span {
            ROOT => None,
            span => self.spans[span].edge,
        };
        let raised = |span: usize| match span {
            ROOT => px(0.),
            span => self.spans[span].raised,
        };
        for held in &line.boxes {
            let style = &self.styles[self.spans[held.span].style];
            if edge(held.span).is_none() {
                top = top.min(-raised(held.span) - style.above);
                bottom = bottom.max(-raised(held.span) + style.below);
            }
        }
        // Each box's top from the root's baseline, or the edge of the line it is aligned to.
        let mut atoms: Vec<(usize, Result<Pixels, VerticalAlign>, Pixels)> = Vec::new();
        for (index, frag) in line.frags.iter().enumerate() {
            let Part::Atom(piece) = frag.part else {
                continue;
            };
            let piece = &self.pieces[piece];
            let Kind::Atom(atom) = piece.kind else {
                continue;
            };
            let atom = &self.atoms[atom];
            let parent = &self.styles[piece.style];
            let baseline = -raised(piece.span);
            let height = atom.size.height;
            let place = match atom.align {
                VerticalAlign::Top | VerticalAlign::Bottom => Err(atom.align),
                VerticalAlign::Baseline => Ok(baseline - atom.baseline),
                VerticalAlign::Raised(by) => Ok(baseline - by - atom.baseline),
                VerticalAlign::Sub => Ok(baseline + parent.size / 5. + px(1.) - atom.baseline),
                VerticalAlign::Super => Ok(baseline - parent.size / 3. - px(1.) - atom.baseline),
                // Its middle at half the parent's x-height above the baseline, the half rounded as Chromium's.
                VerticalAlign::Middle => {
                    let half =
                        ((parent.x_height / 2.) * self.scale * 64.).round() / 64. / self.scale;
                    Ok(baseline - half - height / 2.)
                }
            };
            if let Ok(place) = place {
                top = top.min(place);
                bottom = bottom.max(place + height);
            }
            atoms.push((index, place, height));
        }
        // What is aligned to the line's top or bottom makes it taller where it is taller, downwards from the top
        // and upwards from the bottom.
        for &(_, place, height) in &atoms {
            match place {
                Err(VerticalAlign::Bottom) => top = top.min(bottom - height),
                Err(_) => bottom = bottom.max(top + height),
                Ok(_) => {}
            }
        }
        for held in &line.boxes {
            let style = &self.styles[self.spans[held.span].style];
            match edge(held.span) {
                Some(VerticalAlign::Bottom) => top = top.min(bottom - style.line_height),
                Some(_) => bottom = bottom.max(top + style.line_height),
                None => {}
            }
        }
        line.height = bottom - top;
        line.baseline = -top;
        // A span aligned to an edge: where its own baseline is, from the root's.
        let baseline_of = |span: usize| {
            let mut at = span;
            while at != ROOT && self.spans[at].edge.is_none() {
                at = self.spans[at].parent;
            }
            if at == ROOT {
                return -raised(span);
            }
            let style = &self.styles[self.spans[at].style];
            let own = match self.spans[at].edge {
                Some(VerticalAlign::Bottom) => bottom - style.below,
                _ => top + style.above,
            };
            own - (raised(span) - raised(at))
        };
        for (index, place, height) in atoms {
            line.frags[index].top = match place {
                Ok(place) => place - top,
                Err(VerticalAlign::Bottom) => bottom - height - top,
                Err(_) => px(0.),
            };
        }
        let scale = self.scale;
        for frag in &mut line.frags {
            if let Part::Text {
                line: shaped,
                style,
                range,
            } = &frag.part
            {
                let style = &self.styles[*style];
                let piece = &self.pieces[self.words_at(range.start)];
                // Where GPUI draws a line's baseline in a box as tall as its line height.
                let above = baseline_in_line(
                    style.line_height * scale,
                    shaped.ascent * scale,
                    shaped.descent * scale,
                ) / scale;
                frag.top = baseline_of(piece.span) - above - top;
            }
        }
        for held in &mut line.boxes {
            let style = &self.styles[self.spans[held.span].style];
            held.top = baseline_of(held.span) - style.ascent - top;
        }
    }

    /// What is read out of it, in the order it stands: its words, without those that aren't read, its boxes, and the
    /// parts over its spans (`hosts`, by their spans), each after the words in it and before the boxes. A span its margin sets apart is apart as
    /// it is read too, as a page's is, whose words are read as a text of their own.
    fn reading(&self, hosts: &[usize]) -> Vec<Read> {
        let unsaid = |at: usize| self.unsaid.iter().any(|range| range.contains(&at));
        // The outermost span around `span` with a part over it: the words in it are read before it.
        let mut hosted = vec![false; self.spans.len().max(1)];
        hosts.iter().for_each(|span| hosted[*span] = true);
        let around = |mut span: usize| {
            let mut found = None;
            while span != ROOT {
                if hosted[span] {
                    found = Some(span);
                }
                span = self.spans[span].parent;
            }
            found
        };
        // The parts read with each such span: its own, and those over spans within it.
        let mut over: HashMap<usize, Vec<usize>> = HashMap::new();
        for (at, span) in hosts.iter().enumerate() {
            if let Some(around) = around(*span) {
                over.entry(around).or_default().push(at);
            }
        }
        let mut read = Vec::new();
        // Where the boxes in the span with a part over it begin: a link's picture is read after the link.
        let mut held = None;
        let mut words = String::new();
        let mut parted = false;
        let flush = |words: &mut String, read: &mut Vec<Read>| {
            if !words.is_empty() {
                read.push(Read::Words(std::mem::take(words)));
            }
        };
        for piece in &self.pieces {
            match piece.kind {
                Kind::Open => parted |= self.spans[piece.span].margin.0 > Pixels::ZERO,
                Kind::Close => {
                    parted |= self.spans[piece.span].margin.1 > Pixels::ZERO;
                    if around(piece.span) == Some(piece.span) {
                        flush(&mut words, &mut read);
                        let over = over.remove(&piece.span).unwrap_or_default();
                        let at = held.take().unwrap_or(read.len());
                        read.splice(at..at, over.into_iter().map(Read::Host));
                    }
                }
                Kind::Atom(atom) => {
                    flush(&mut words, &mut read);
                    if around(piece.span).is_some() {
                        held.get_or_insert(read.len());
                    }
                    read.push(Read::Atom(atom));
                }
                Kind::Text | Kind::Break | Kind::Tab => {
                    let text = &self.text[piece.at..piece.end];
                    for (at, letter) in text.char_indices() {
                        if unsaid(piece.at + at) {
                            continue;
                        }
                        let ends = words.chars().next_back().is_some_and(|last| last != ' ');
                        if std::mem::take(&mut parted) && ends && !letter.is_whitespace() {
                            words.push(' ');
                        }
                        words.push(if letter == '\n' { ' ' } else { letter });
                    }
                }
            }
        }
        flush(&mut words, &mut read);
        read
    }

    /// The lines at a width, laid out once for each width asked.
    fn at_width(&mut self, wrap: Option<Pixels>, window: &Window) -> &Laid {
        let found =
            (self.laid.iter()).position(|laid| laid.wrap == wrap && laid.least == self.least);
        let index = found.unwrap_or_else(|| {
            let laid = self.laid_at(wrap, true, window);
            self.laid.push(laid);
            self.laid.len() - 1
        });
        &self.laid[index]
    }

    fn laid_at(&mut self, wrap: Option<Pixels>, whole: bool, window: &Window) -> Laid {
        let fitted = self.fit(wrap);
        let laid = self.lay_out(wrap, whole, window);
        for (index, size, baseline) in fitted {
            (self.atoms[index].size, self.atoms[index].baseline) = (size, baseline);
        }
        laid
    }

    /// How large it is at a width, and where its first line's baseline is. Its lines are kept only where they may be the
    /// ones drawn: at its least width each word, or each letter, is one.
    fn measure(&mut self, wrap: Option<Pixels>, window: &Window) -> (Size<Pixels>, Option<Pixels>) {
        let known = (self.measured.iter()).find(|at| at.wrap == wrap && at.least == self.least);
        if let Some(known) = known {
            return (known.size, known.baseline);
        }
        // Those at its widest and its least are drawn nowhere.
        let of = |laid: &Laid| (laid.size, laid.lines.first().map(|line| line.baseline));
        let (size, baseline) = match wrap.is_none_or(|wrap| wrap <= px(0.)) {
            true => of(&self.laid_at(wrap, false, window)),
            false => of(self.at_width(wrap, window)),
        };
        self.measured.push(Tried {
            wrap,
            least: self.least,
            size,
            baseline,
        });
        (size, baseline)
    }

    /// Has each picture wider than `wrap` as narrow as it and as much shorter, and each box told to be no wider than its
    /// block as narrow, as they are drawn there; what each was.
    fn fit(&mut self, wrap: Option<Pixels>) -> Vec<(usize, Size<Pixels>, Pixels)> {
        let Some(wrap) = wrap.filter(|wrap| *wrap > px(0.)) else {
            return Vec::new();
        };
        (self.atoms.iter_mut().enumerate())
            .filter(|(_, atom)| (atom.shaped || atom.capped) && atom.size.width > wrap)
            .map(|(index, atom)| {
                let was = (index, atom.size, atom.baseline);
                let share = match atom.shaped {
                    true => wrap / atom.size.width,
                    false => 1.,
                };
                atom.size = size(wrap, atom.size.height * share);
                atom.baseline *= share;
                was
            })
            .collect()
    }

    fn drawn(&self) -> Option<&Laid> {
        (self.laid.iter()).find(|laid| laid.wrap == Some(self.width) && !laid.least)
    }

    fn cut(&mut self, lines: usize, window: &Window) {
        let width = self.width;
        if self.bidi.is_some() {
            // Its lines are cut before they are put in the order they are seen.
            self.clamp = Some(lines);
            self.laid.retain(|laid| laid.wrap != Some(width));
            self.at_width(Some(width), window);
            return;
        }
        let Some(at) = (self.laid.iter()).position(|laid| laid.wrap == Some(width) && !laid.least)
        else {
            return;
        };
        self.laid[at].lines.truncate(lines);
        if let Some(mut last) = self.laid[at].lines.pop() {
            let room = width - last.indent;
            self.truncate(&mut last, room, window);
            self.laid[at].lines.push(last);
        }
    }

    /// Where a line's content starts across the context: its indent, and what `text-align` leaves before it.
    fn start_of(&self, line: &LineBox) -> Pixels {
        let free = self.width - line.indent - line.width;
        if self.starts_at_right(line) {
            // Its indent is at its right, and a line too wide for the block runs past the left of it.
            return match self.align {
                TextAlign::Center => free.max(px(0.)) / 2.,
                TextAlign::Left if self.left => free.min(px(0.)),
                TextAlign::Left | TextAlign::Right => free,
            };
        }
        let free = free.max(px(0.));
        line.indent
            + match self.align {
                TextAlign::Left => px(0.),
                TextAlign::Center => free / 2.,
                TextAlign::Right => free,
            }
    }

    fn starts_at_right(&self, line: &LineBox) -> bool {
        (self.bidi.as_ref()).is_some_and(|bidi| bidi.base(line.range.start).is_rtl())
    }

    fn atom_at(&self, frag: &Frag) -> usize {
        match frag.part {
            Part::Atom(piece) => self.pieces[piece].at,
            Part::Text { ref range, .. } => range.start,
        }
    }

    /// Where words of a line stand down it, `top` being the top of their fragment: as tall as their font's ascent and
    /// descent.
    fn letters(&self, shaped: &ShapedLine, style: usize, top: Pixels) -> Range<Pixels> {
        let style = &self.styles[style];
        let above = baseline_in_line(
            style.line_height * self.scale,
            shaped.ascent * self.scale,
            shaped.descent * self.scale,
        ) / self.scale;
        let top = top + above - style.ascent;
        top..top + style.ascent + style.descent
    }

    /// A span's box on a line, in the window: its content area and its padding and border around it.
    fn box_bounds(&self, line: &LineBox, held: &BoxFrag) -> Bounds<Pixels> {
        let span = &self.spans[held.span];
        let style = &self.styles[span.style];
        let top = line.top + held.top - span.padding.top - span.border.top;
        let height = style.ascent
            + style.descent
            + span.padding.top
            + span.padding.bottom
            + span.border.top
            + span.border.bottom;
        Bounds::new(
            self.origin + point(self.start_of(line) + held.x.start, top),
            size(held.x.end - held.x.start, height),
        )
    }
}

impl Element for Inline {
    type RequestLayoutState = ();
    type PrepaintState = Vec<(Hitbox, Click)>;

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
        let core = Core::read(self, window, cx);
        *self.layout.0.borrow_mut() = Some(core);
        let layout = self.layout.clone();
        let id =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let mut core = layout.0.borrow_mut();
                let Some(core) = core.as_mut() else {
                    return Size::default();
                };
                let wrap = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    AvailableSpace::MinContent => Some(px(0.)),
                    AvailableSpace::MaxContent => None,
                });
                core.least = known.width.is_none() && available.width == AvailableSpace::MinContent;
                let (size, baseline) = core.measure(wrap, window);
                if let Some(baseline) = baseline {
                    window.report_first_baseline(baseline);
                }
                size
            });
        (id, ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        // A box in it that was fitted to its width is as wide as it would be no more; and what stands for a span is laid out
        // by it, as it is drawn.
        let whole = !self.fitted && self.hosts.is_empty();
        whole && self.drawn.iter_mut().all(|drawn| drawn.element.again())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let mut places = Vec::new();
        let mut clicks = Vec::new();
        // A box wider than the block is laid out again in the block's width, now that it is known: an inline block
        // is as wide as what it holds, but no wider than its containing block where it can be narrower, and a
        // `max-width` of a share of the block is that share. Words that never wrap can't be: it is as wide as they are.
        let wide: Vec<(usize, bool)> = {
            let core = self.layout.0.borrow();
            core.as_ref().map_or_else(Vec::new, |core| {
                (core.atoms.iter().enumerate())
                    .filter(|(_, atom)| atom.size.width > bounds.size.width)
                    .map(|(index, atom)| (index, atom.capped))
                    .collect()
            })
        };
        self.fitted = !wide.is_empty();
        let fitted: Vec<_> = (wide.into_iter())
            .map(|(index, capped)| {
                let atom = &mut self.drawn[index];
                let least = match capped {
                    true => px(0.),
                    false => atom.measure(AvailableSpace::MinContent, window, cx).0.width,
                };
                let width = AvailableSpace::Definite(bounds.size.width.max(least));
                (index, atom.measure(width, window, cx))
            })
            .collect();
        {
            let mut core = self.layout.0.borrow_mut();
            let Some(core) = core.as_mut() else {
                return clicks;
            };
            for (index, (size, baseline, _)) in fitted {
                if size != core.atoms[index].size {
                    core.atoms[index].size = size;
                    core.atoms[index].baseline = baseline;
                    core.laid.clear();
                    core.measured.clear();
                }
            }
            core.origin = bounds.origin;
            core.width = bounds.size.width;
            core.least = false;
            core.at_width(Some(bounds.size.width), window);
            // The lines at the other widths tried are drawn nowhere, and this is kept for as long as it shows.
            core.laid.retain(|laid| laid.wrap == Some(core.width));
        }
        super::clamp::placed(&self.layout, window);
        {
            let core = self.layout.0.borrow();
            let Some((core, laid)) = core.as_ref().and_then(|core| Some((core, core.drawn()?)))
            else {
                return clicks;
            };
            for line in &laid.lines {
                let start = core.start_of(line);
                for frag in &line.frags {
                    if let Part::Atom(piece) = frag.part
                        && let Kind::Atom(atom) = core.pieces[piece].kind
                    {
                        let at = point(start + frag.x, line.top + frag.top);
                        places.push((atom, bounds.origin + at));
                    }
                }
                for held in &line.boxes {
                    if let Some(click) = &core.spans[held.span].click {
                        let hitbox = window
                            .insert_hitbox(core.box_bounds(line, held), HitboxBehavior::Normal);
                        clicks.push((hitbox, click.clone()));
                    }
                }
            }
        }
        if let Some(pick) = &self.pick {
            super::selection::placed(pick, &self.layout, bounds, window, cx);
        }
        for drawn in &mut self.drawn {
            drawn.shown = false;
        }
        // Each span's host over its boxes on every line it reaches, as a browser boxes a link that wraps: from
        // its first line's top to its last's bottom, as wide as the widest reach of its lines.
        let boxes: Vec<Option<Bounds<Pixels>>> = {
            let core = self.layout.0.borrow();
            let mut reach: HashMap<usize, Bounds<Pixels>> = HashMap::new();
            if let Some((core, laid)) = core.as_ref().and_then(|core| Some((core, core.drawn()?)))
                && !self.hosts.is_empty()
            {
                for line in &laid.lines {
                    for held in &line.boxes {
                        let one = core.box_bounds(line, held);
                        (reach.entry(held.span))
                            .and_modify(|all| *all = all.union(&one))
                            .or_insert(one);
                    }
                }
            }
            (self.hosts.iter())
                .map(|(span, ..)| reach.get(span).copied())
                .collect()
        };
        self.hosted = vec![false; self.hosts.len()];
        // Its words are read out in their order among its boxes and its spans' parts, which say what they hold themselves.
        let reading = {
            let spans: Vec<usize> = self.hosts.iter().map(|(span, ..)| *span).collect();
            (self.layout.0.borrow().as_ref()).map_or_else(Vec::new, |core| core.reading(&spans))
        };
        for read in reading {
            match read {
                Read::Words(words) => window.accessible_text(&words, bounds),
                Read::Atom(atom) => {
                    // One past where its line was cut short isn't there.
                    let Some((_, origin)) = places.iter().find(|(placed, _)| *placed == atom)
                    else {
                        continue;
                    };
                    let DrawnAtom {
                        element,
                        inherits,
                        shown,
                        ..
                    } = &mut self.drawn[atom];
                    *shown = true;
                    inheriting(window, inherits, &mut |window| {
                        element.prepaint_at(*origin, window, cx);
                    });
                }
                Read::Host(host) => {
                    let Some(at) = boxes[host] else {
                        continue;
                    };
                    self.hosted[host] = true;
                    let (_, host, inherits) = &mut self.hosts[host];
                    inheriting(window, inherits, &mut |window| {
                        host.prepaint_as_root(
                            at.origin,
                            at.size.map(AvailableSpace::Definite),
                            window,
                            cx,
                        );
                    });
                }
            }
        }
        clicks
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        clicks: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        {
            let core = self.layout.0.borrow();
            let Some((core, laid)) = core.as_ref().and_then(|core| Some((core, core.drawn()?)))
            else {
                return;
            };
            // Each span's own box, behind the words: outer ones first, as they open.
            for line in &laid.lines {
                for held in &line.boxes {
                    let span = &core.spans[held.span];
                    if !span.draws() {
                        continue;
                    }
                    // Its left edge is on its first line and its right on its last.
                    let (left, right) = (held.first, held.last);
                    let radius = |shown: bool, radius: Pixels| if shown { radius } else { px(0.) };
                    window.paint_quad(quad(
                        core.box_bounds(line, held),
                        Corners {
                            top_left: radius(left, span.radii.top_left),
                            bottom_left: radius(left, span.radii.bottom_left),
                            top_right: radius(right, span.radii.top_right),
                            bottom_right: radius(right, span.radii.bottom_right),
                        },
                        match span.background.clone() {
                            Some(Fill::Color(background)) => background,
                            None => gpui_kit::transparent_black().into(),
                        },
                        Edges {
                            left: radius(left, span.border.left),
                            right: radius(right, span.border.right),
                            ..span.border
                        },
                        span.border_color,
                        gpui_kit::BorderStyle::default(),
                    ));
                }
            }
            // What of it is selected, behind the words.
            let picked = match &self.pick {
                Some(pick) => super::selection::boxes(pick, &self.layout, cx),
                None => Vec::new(),
            };
            let selected = colour(cx.theme().tokens.selection);
            for bounds in &picked {
                window.paint_quad(gpui_kit::fill(*bounds, selected));
            }
            for line in &laid.lines {
                let start = core.origin + point(core.start_of(line), line.top);
                #[cfg(any(test, feature = "test-support"))]
                let kept = window.painted_text_mut().map(|painted| painted.len());
                let mut words = |window: &mut Window, cx: &mut App| {
                    for frag in &line.frags {
                        if let Part::Text {
                            line: shaped,
                            style,
                            ..
                        } = &frag.part
                        {
                            let _ = shaped.paint(
                                start + point(frag.x, frag.top),
                                core.styles[*style].line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                    if let Some((x, top, shaped)) = &line.ellipsis {
                        let _ = shaped.paint(
                            start + point(*x, *top),
                            core.styles[0].line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                };
                words_in_parts(
                    &picked,
                    start.y..start.y + line.height,
                    window,
                    cx,
                    &mut words,
                );
                #[cfg(any(test, feature = "test-support"))]
                if let Some(kept) = kept {
                    record(core, line, kept, window);
                }
            }
        }
        for DrawnAtom {
            element,
            inherits,
            shown,
            ..
        } in &mut self.drawn
        {
            if *shown {
                inheriting(window, inherits, &mut |window| element.paint(window, cx));
            }
        }
        for ((_, host, inherits), hosted) in self.hosts.iter_mut().zip(&self.hosted) {
            if *hosted {
                inheriting(window, inherits, &mut |window| host.paint(window, cx));
            }
        }
        for (hitbox, click) in clicks.drain(..) {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && hitbox.is_hovered(window)
                {
                    click(event, window, cx);
                }
            });
        }
    }
}

/// Paints a line's `words`, those of them in one of the `picked` boxes, which are on the line where they are down it as it
/// is, in the ink of what is selected, as base.css's `::selection` has them.
fn words_in_parts(
    picked: &[Bounds<Pixels>],
    down: Range<Pixels>,
    window: &mut Window,
    cx: &mut App,
    words: &mut dyn FnMut(&mut Window, &mut App),
) {
    let mut across: Vec<Range<Pixels>> = (picked.iter())
        .filter(|bounds| down.contains(&bounds.center().y))
        .map(|bounds| bounds.left()..bounds.right())
        .collect();
    if across.is_empty() {
        return words(window, cx);
    }
    across.sort_by_key(|one| one.start);
    let whole = window.content_mask().bounds;
    let part = |from: Pixels, to: Pixels| {
        let from = from.max(whole.left()).min(whole.right());
        let to = to.max(from).min(whole.right());
        let bounds = Bounds::from_corners(point(from, whole.top()), point(to, whole.bottom()));
        gpui_kit::ContentMask { bounds }
    };
    let ink = colour(cx.theme().tokens.t_1);
    #[cfg(any(test, feature = "test-support"))]
    let kept = window.painted_text_mut().map(|painted| painted.len());
    #[cfg(any(test, feature = "test-support"))]
    let mut first = None;
    let mut from = whole.left();
    for picked in across.iter().chain([&(whole.right()..whole.right())]) {
        window.with_content_mask(Some(part(from, picked.start)), |window| words(window, cx));
        // They are one line's words, however many times they are drawn.
        #[cfg(any(test, feature = "test-support"))]
        if let Some((kept, painted)) = kept.zip(window.painted_text_mut()) {
            let once = *first.get_or_insert(painted.len());
            painted.truncate(once);
            for piece in &mut painted[kept..] {
                piece.content_mask = whole;
            }
        }
        if !picked.is_empty() {
            let mask = part(picked.start, picked.end);
            let bounds = mask.bounds;
            window.with_content_mask(Some(mask), |window| {
                window.with_paint_ink(bounds, [(0., ink), (1., ink)], |window| words(window, cx))
            });
        }
        from = picked.end;
    }
    #[cfg(any(test, feature = "test-support"))]
    if let Some((once, painted)) = first.zip(window.painted_text_mut()) {
        painted.truncate(once);
    }
}

/// Makes one record of a line's words out of those GPUI kept of its pieces, as a browser gives one box for a line
/// of a block: its words joined as they are in the text (a box among them is a block of its own), from its first
/// printed letter to its last, as tall as the tallest of its fonts.
#[cfg(any(test, feature = "test-support"))]
fn record(core: &Core, line: &LineBox, kept: usize, window: &mut Window) {
    // A font's metrics are whole device pixels, as Chromium rounds them.
    let scale = window.scale_factor();
    let whole = |metric: Pixels| (metric * scale).round() / scale;
    let Some(painted) = window.painted_text_mut() else {
        return;
    };
    let pieces: Vec<gpui_kit::PaintedText> = painted.drain(kept..).collect();
    let Some(first) = pieces.first() else {
        return;
    };
    let words: String = (line.frags.iter())
        .filter_map(|frag| match &frag.part {
            Part::Text { range, .. } => Some(&core.text[range.clone()]),
            Part::Atom(_) => None,
        })
        .collect();
    let mut words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.ellipsis.is_some() {
        words.push('…');
    }
    let baseline = |piece: &gpui_kit::PaintedText| piece.bounds.origin.y + piece.baseline;
    let mut joined = first.clone();
    let right = (pieces.iter())
        .map(|piece| piece.bounds.right())
        .fold(first.bounds.right(), Pixels::max);
    let left = (pieces.iter())
        .map(|piece| piece.bounds.left())
        .fold(first.bounds.left(), Pixels::min);
    joined.bounds.origin.x = left;
    joined.bounds.size.width = right - left;
    joined.ascent = (pieces.iter())
        .map(|piece| whole(piece.ascent) - (baseline(piece) - baseline(first)))
        .fold(whole(first.ascent), Pixels::max);
    joined.descent = (pieces.iter())
        .map(|piece| whole(piece.descent) + (baseline(piece) - baseline(first)))
        .fold(whole(first.descent), Pixels::max);
    joined.text = words.into();
    joined.whole = line.ellipsis.is_some().then(|| {
        let start = (line.frags.iter()).find_map(|frag| match &frag.part {
            Part::Text { range, .. } => Some(range.start),
            Part::Atom(_) => None,
        });
        let whole = start.map_or("", |start| &core.text[start..]);
        whole.replace('\u{fffc}', " ").into()
    });
    painted.push(joined.clone());
    #[cfg(feature = "test-support")]
    if !core.drawn_alone.is_empty() {
        let alone = |at: usize| core.drawn_alone.iter().any(|range| range.contains(&at));
        let start = (line.frags.iter()).find_map(|frag| match &frag.part {
            Part::Text { range, .. } => Some(range.start),
            Part::Atom(_) => None,
        });
        let end = (line.frags.iter().rev()).find_map(|frag| match &frag.part {
            Part::Text { range, .. } => Some(range.end),
            Part::Atom(_) => None,
        });
        let end = match line.ellipsis {
            Some(_) => Some(core.text.len()),
            None => end,
        };
        if let (Some(start), Some(end)) = (start, end)
            && (start..end).any(alone)
        {
            let said: String = (core.text.get(start..end).unwrap_or_default())
                .char_indices()
                .filter(|(at, _)| !alone(start + at))
                .map(|(_, letter)| match letter {
                    '\u{fffc}' => ' ',
                    letter => letter,
                })
                .collect();
            crate::observe::set_said(&joined, &said);
        }
    }
    #[cfg(feature = "test-support")]
    if line.ellipsis.is_none() && (line.frags.iter()).any(|frag| matches!(frag.part, Part::Atom(_)))
    {
        crate::observe::set_among(&joined, runs(core, line, &joined));
    }
    #[cfg(feature = "test-support")]
    if !line.boxes.is_empty() {
        crate::observe::set_spans(&joined, spans(core, line, &joined));
    }
}

/// The words of a line in each span of its own (inline code, a link), each where it stands, the outer before the inner.
#[cfg(feature = "test-support")]
fn spans(core: &Core, line: &LineBox, whole: &gpui_kit::PaintedText) -> Vec<gpui_kit::PaintedText> {
    let start = core.origin.x + core.start_of(line);
    (line.boxes.iter())
        .filter_map(|held| {
            let bounds = core.box_bounds(line, held);
            let words: String = (line.frags.iter())
                .filter(|frag| {
                    let middle = start + frag.x + frag.width / 2.;
                    bounds.left() <= middle && middle <= bounds.right()
                })
                .filter_map(|frag| match &frag.part {
                    Part::Text { range, .. } => Some(&core.text[range.clone()]),
                    Part::Atom(_) => None,
                })
                .collect();
            let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut span = whole.clone();
            span.bounds.origin.x = bounds.left();
            span.bounds.size.width = bounds.size.width;
            span.text = words.into();
            (!span.text.is_empty()).then_some(span)
        })
        .collect()
}

/// A line's words between the boxes set among them, each run where it stands.
#[cfg(feature = "test-support")]
fn runs(core: &Core, line: &LineBox, whole: &gpui_kit::PaintedText) -> Vec<gpui_kit::PaintedText> {
    let words = (line.frags.iter()).filter(|frag| matches!(frag.part, Part::Text { .. }));
    let Some(first) = words.map(|frag| frag.x).reduce(Pixels::min) else {
        return Vec::new();
    };
    let start = whole.bounds.left() - first;
    (line.frags)
        .split(|frag| matches!(frag.part, Part::Atom(_)))
        .filter_map(|frags| {
            let left = (frags.iter()).map(|frag| frag.x).reduce(Pixels::min)?;
            let right = (frags.iter())
                .map(|frag| frag.x + frag.width)
                .reduce(Pixels::max)?;
            let words: String = (frags.iter())
                .filter_map(|frag| match &frag.part {
                    Part::Text { range, .. } => Some(&core.text[range.clone()]),
                    Part::Atom(_) => None,
                })
                .collect();
            let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut run = whole.clone();
            run.bounds.origin.x = start + left;
            run.bounds.size.width = right - left;
            run.text = words.into();
            (!run.text.is_empty()).then_some(run)
        })
        .collect()
}

/// Out of every part being drawn, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget() {
    ASKED.take();
    SAID.take();
    SHAPE.take();
}

#[cfg(test)]
mod tests {
    //! The fixtures in `tests/inline/fixtures.json`, set here and held to what Chromium made of the same HTML in the
    //! kit's fonts (`tests/inline/chromium.json`, written by `conformance/web/inlineFixtures.ts`): the box of every
    //! piece of text on every line, of every span's fragments and of every box, and the block's height (its width
    //! too where it is a flex item, `shrinks`). A fixture is added there and Chromium read again:
    //! `bun apps/native/conformance/web/inlineFixtures.ts`, from the repository's root.

    use gpui_kit::{
        AvailableSpace, FontWeight, ParentElement as _, TextAlign, canvas, div, point, px, size,
    };
    use serde_json::Value;

    use super::*;
    use crate::{
        fonts::Family,
        text::{Line, Type, Typed as _},
    };

    #[derive(Debug)]
    struct Rect {
        kind: &'static str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    }

    impl Core {
        /// Every box Chromium would give for the context, in the order of its pieces, from the block's corner.
        fn rects(&self) -> Vec<Rect> {
            let laid = self.drawn().expect("drawn");
            let mut rects = Vec::new();
            let rect = |kind, bounds: Bounds<Pixels>| Rect {
                kind,
                x: (bounds.origin.x - self.origin.x).into(),
                y: (bounds.origin.y - self.origin.y).into(),
                w: bounds.size.width.into(),
                h: bounds.size.height.into(),
            };
            for (index, piece) in self.pieces.iter().enumerate() {
                for line in &laid.lines {
                    let start = self.origin + point(self.start_of(line), line.top);
                    match piece.kind {
                        Kind::Open => {
                            for held in line.boxes.iter().filter(|held| held.span == piece.span) {
                                rects.push(rect("span", self.box_bounds(line, held)));
                            }
                        }
                        Kind::Text => {
                            for frag in &line.frags {
                                let Part::Text {
                                    line: shaped,
                                    style,
                                    range,
                                } = &frag.part
                                else {
                                    continue;
                                };
                                let (from, to) =
                                    (piece.at.max(range.start), piece.end.min(range.end));
                                if from >= to {
                                    continue;
                                }
                                let high = self.letters(shaped, *style, frag.top);
                                let spans = shaped.spans_of(from - range.start..to - range.start);
                                let (Some(first), Some(last)) = (spans.first(), spans.last())
                                else {
                                    continue;
                                };
                                let (from, to) = (first.start, last.end);
                                rects.push(rect(
                                    "text",
                                    Bounds::new(
                                        start + point(frag.x + from, high.start),
                                        size(to - from, high.end - high.start),
                                    ),
                                ));
                            }
                        }
                        Kind::Atom(atom) => {
                            for frag in &line.frags {
                                if matches!(frag.part, Part::Atom(at) if at == index) {
                                    rects.push(rect(
                                        "box",
                                        Bounds::new(
                                            start + point(frag.x, frag.top),
                                            self.atoms[atom].size,
                                        ),
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            rects
        }
    }

    fn align_of(value: &Value) -> VerticalAlign {
        match value {
            Value::Number(by) => VerticalAlign::Raised(px(by.as_f64().unwrap() as f32)),
            Value::String(named) => match named.as_str() {
                "middle" => VerticalAlign::Middle,
                "top" => VerticalAlign::Top,
                "bottom" => VerticalAlign::Bottom,
                "sub" => VerticalAlign::Sub,
                "super" => VerticalAlign::Super,
                other => panic!("vertical-align: {other}"),
            },
            _ => VerticalAlign::Baseline,
        }
    }

    fn white_space_of(value: &Value) -> Option<WhiteSpace> {
        Some(match value.as_str()? {
            "nowrap" => WhiteSpace::Nowrap,
            "pre" => WhiteSpace::Pre,
            "pre-wrap" => WhiteSpace::PreWrap,
            "pre-line" => WhiteSpace::PreLine,
            _ => WhiteSpace::Normal,
        })
    }

    fn build(mut inline: Inline, items: &[Value]) -> Inline {
        let number = |value: &Value| value.as_f64().map(|value| value as f32);
        for item in items {
            if let Some(words) = item.as_str() {
                inline = inline.text(words.to_string());
            } else if item.get("br").is_some() {
                inline = inline.line_break();
            } else if let Some(words) = item.get("chip").and_then(Value::as_str) {
                inline = inline.atom(
                    div()
                        .flex()
                        .type_style(Type::new(400., 11., Line::Px(14.), Family::Mono))
                        .py(px(1.))
                        .px(px(5.))
                        .border_1()
                        .child(words.to_string()),
                );
            } else if let Some(held) = item.get("box") {
                let (w, h) = (number(&held["w"]).unwrap(), number(&held["h"]).unwrap());
                inline = inline.atom_with(
                    Atom::new(div().w(px(w)).h(px(h))).vertical_align(align_of(&held["valign"])),
                );
            } else if let Some(style) = item.get("span") {
                let mut span = Span::new().vertical_align(align_of(&style["valign"]));
                if style["mono"] == true {
                    span = span.family(Family::Mono);
                }
                if let Some(size) = number(&style["size"]) {
                    span = span.text_size(px(size));
                }
                if let Some(weight) = number(&style["weight"]) {
                    span = span.font_weight(FontWeight(weight));
                }
                if let Some(line) = number(&style["line"]) {
                    span = span.line_height(px(line));
                }
                if style["lineNormal"] == true {
                    span = span.line_height(gpui_kit::line_height_normal());
                }
                if let Some(pad) = style["pad"].as_array() {
                    let side = |at: usize| px(number(&pad[at]).unwrap());
                    span = span.pt(side(0)).pr(side(1)).pb(side(2)).pl(side(3));
                }
                if let Some(border) = number(&style["border"]) {
                    span = span.border(px(border));
                }
                if style["bg"] == true {
                    span = span.bg(gpui_kit::rgb(0xdddddd));
                }
                if let Some(radius) = number(&style["radius"]) {
                    span = span.rounded(px(radius));
                }
                if let Some(white_space) = white_space_of(&style["whiteSpace"]) {
                    span = span.white_space(white_space);
                }
                if style["wordBreak"] == "break-all" {
                    span = span.word_break(WordBreak::BreakAll);
                }
                if let Some(tracking) = number(&style["tracking"]) {
                    span = span.letter_spacing(px(tracking));
                }
                if style["clone"] == true {
                    span = span.decoration_cloned();
                }
                if style["anywhere"] == true {
                    span = span.overflow_wrap(gpui_kit::OverflowWrap::Anywhere);
                }
                inline = inline.open(span);
                inline = build(inline, style_items(item));
                inline = inline.close();
            }
        }
        inline
    }

    /// A test app that shapes words in the kit's fonts, as the gallery's does: GPUI's own test app measures every
    /// letter the same.
    fn app() -> gpui_kit::TestAppContext {
        // A Mac's platform must be made on the main thread, which a test's isn't: its text system, CoreText's, is made
        // alone, as the platform would make it.
        #[cfg(target_os = "macos")]
        let text_system: std::sync::Arc<dyn gpui_kit::PlatformTextSystem> =
            std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new());
        // Windows' headless platform shapes nothing (every letter the same): DirectWrite's text system, made alone.
        #[cfg(windows)]
        let text_system: std::sync::Arc<dyn gpui_kit::PlatformTextSystem> = std::sync::Arc::new(
            gpui_platform_windows::DirectWriteTextSystem::new().expect("DirectWrite"),
        );
        #[cfg(not(any(target_os = "macos", windows)))]
        let text_system = gpui_kit::platform::current_platform(true).text_system();
        let app = gpui_kit::TestAppContext::build_with_text_system(
            gpui_kit::TestDispatcher::new(0),
            None,
            text_system,
        );
        app.update(|cx| {
            gpui_kit::base::init(cx);
            crate::fonts::load(cx);
            crate::Theme::set(crate::Appearance::Light, cx);
        });
        app
    }

    /// Pieces of text that touch on one line as one: Chromium gives the spaces that start or end a kept line
    /// boxes of their own.
    fn joined(rects: Vec<Rect>) -> Vec<Rect> {
        let mut joined: Vec<Rect> = Vec::new();
        for rect in rects {
            // A mark that only says which way words read.
            if rect.kind == "text" && rect.w.abs() < 0.1 {
                continue;
            }
            match joined.last_mut() {
                Some(last)
                    if last.kind == "text"
                        && rect.kind == "text"
                        && (last.y - rect.y).abs() < 0.01
                        && (last.x + last.w - rect.x).abs() < 0.05 =>
                {
                    last.w += rect.w
                }
                // Or, read from the right, the next on its left.
                Some(last)
                    if last.kind == "text"
                        && rect.kind == "text"
                        && (last.y - rect.y).abs() < 0.01
                        && (rect.x + rect.w - last.x).abs() < 0.15 =>
                {
                    (last.x, last.w) = (rect.x, last.w + rect.w)
                }
                _ => joined.push(rect),
            }
        }
        joined
    }

    fn style_items(item: &Value) -> &[Value] {
        item["items"].as_array().map_or(&[], Vec::as_slice)
    }

    #[test]
    fn sets_lines_as_chromium_does() {
        let fixtures: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/inline/fixtures.json")).unwrap();
        let chromium: Value =
            serde_json::from_str(include_str!("../../tests/inline/chromium.json")).unwrap();
        let only = std::env::var("INLINE_FIXTURE").ok();
        let mut app = app();
        let cx = app.add_empty_window();
        // Chromium's boxes were read at one device pixel to a CSS pixel.
        cx.simulate_scale_factor_change(1.);
        let mut failed = Vec::new();
        for fixture in &fixtures {
            let name = fixture["name"].as_str().unwrap();
            if only.as_deref().is_some_and(|only| !name.contains(only)) {
                continue;
            }
            let width = fixture["width"].as_f64().unwrap() as f32;
            let mut inline = Inline::new();
            if let Some(white_space) = white_space_of(&fixture["whiteSpace"]) {
                inline = inline.white_space(white_space);
            }
            if let Some(indent) = fixture["indent"].as_f64() {
                inline = inline.text_indent(px(indent as f32));
            }
            inline = match fixture["align"].as_str() {
                Some("center") => inline.text_align(TextAlign::Center),
                Some("right") => inline.text_align(TextAlign::Right),
                _ => inline,
            };
            inline = match fixture["textWrap"].as_str() {
                Some("balance") => inline.text_wrap(TextWrap::Balance),
                Some("pretty") => inline.text_wrap(TextWrap::Pretty),
                _ => inline,
            };
            inline = inline.ellipsis(fixture["ellipsis"] == true);
            if let Some(lines) = fixture["clamp"].as_u64() {
                inline = inline.line_clamp(lines as usize);
            }
            let inline = build(inline, fixture["items"].as_array().unwrap());
            let layout = inline.layout();
            let anywhere = fixture["overflowWrap"] == "anywhere";
            let shrinks = fixture["shrinks"] == true;
            let mut inline = Some(inline);
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    let mut block = div().root_type(&theme);
                    // The page the fixtures were read on breaks no word unless it says so.
                    block = block.overflow_wrap(match anywhere {
                        true => gpui_kit::OverflowWrap::Anywhere,
                        false => gpui_kit::OverflowWrap::Normal,
                    });
                    let block = block.child(inline.take().unwrap());
                    // A flex item in a row that wide: as wide as its words, shrunk no further than they let it.
                    match shrinks {
                        true => div().flex().w(px(width)).child(block),
                        false => block.w(px(width)),
                    }
                },
            );
            let core = layout.0.borrow();
            let core = core.as_ref().unwrap();
            let rects = joined(core.rects());
            let height: f32 = core.drawn().unwrap().size.height.into();
            let wanted = &chromium[name];
            let wanted_rects: Vec<Value> = joined(
                (wanted["rects"].as_array().unwrap().iter())
                    .map(|rect| {
                        let of = |key: &str| rect[key].as_f64().unwrap() as f32;
                        Rect {
                            kind: match rect["kind"].as_str().unwrap() {
                                "text" => "text",
                                "span" => "span",
                                _ => "box",
                            },
                            x: of("x"),
                            y: of("y"),
                            w: of("w"),
                            h: of("h"),
                        }
                    })
                    .collect(),
            )
            .iter()
            .map(|rect| {
                serde_json::json!({"kind": rect.kind, "x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h})
            })
            .collect();
            let mut wrong = Vec::new();
            if (height - wanted["height"].as_f64().unwrap() as f32).abs() > 0.05 {
                wrong.push(format!("height {height}, Chromium's {}", wanted["height"]));
            }
            if let Some(wide) = wanted["width"].as_f64()
                && (f32::from(core.width) - wide as f32).abs() > 0.5
            {
                wrong.push(format!("width {}, Chromium's {wide}", core.width));
            }
            // A line cut short keeps, in Chromium, the boxes of what it hides: it is held to where its ink ends.
            if let Some(inks) = wanted["ink"].as_array() {
                let laid = core.drawn().unwrap();
                let ends: Vec<f32> = (laid.lines.iter())
                    .map(|line| {
                        let end = match &line.ellipsis {
                            Some((x, _, shaped)) => *x + shaped.width,
                            None => line.width,
                        };
                        (core.start_of(line) + end).into()
                    })
                    .collect();
                let off = ends.len() != inks.len()
                    || (ends.iter().zip(inks))
                        .any(|(end, ink)| (end - ink.as_f64().unwrap() as f32).abs() > 1.5);
                if off {
                    wrong.push(format!("lines end at {ends:?}, Chromium's ink at {inks:?}"));
                }
                // The spans' boxes, what they hide and all.
                let spans: Vec<(f32, f32)> = (rects.iter())
                    .filter(|rect| rect.kind == "span")
                    .map(|rect| (rect.x, rect.w))
                    .collect();
                let wanted_spans: Vec<(f32, f32)> = (wanted_rects.iter())
                    .filter(|rect| rect["kind"] == "span")
                    .map(|rect| {
                        (
                            rect["x"].as_f64().unwrap() as f32,
                            rect["w"].as_f64().unwrap() as f32,
                        )
                    })
                    .collect();
                let span_off = spans.len() != wanted_spans.len()
                    || (spans.iter().zip(&wanted_spans)).any(|(span, wanted)| {
                        (span.0 - wanted.0).abs() > 0.5 || (span.1 - wanted.1).abs() > 0.5
                    });
                if span_off {
                    wrong.push(format!("spans {spans:?}, Chromium's {wanted_spans:?}"));
                }
                if !wrong.is_empty() {
                    failed.push(format!("{name}:\n  {}", wrong.join("\n  ")));
                }
                continue;
            }
            if rects.len() != wanted_rects.len() {
                wrong.push(format!(
                    "{} boxes, Chromium's {}",
                    rects.len(),
                    wanted_rects.len()
                ));
            }
            for (index, (rect, wanted)) in rects.iter().zip(&wanted_rects).enumerate() {
                let of = |key: &str| wanted[key].as_f64().unwrap() as f32;
                let off = (rect.x - of("x")).abs() > 0.5
                    || (rect.w - of("w")).abs() > 0.5
                    || (rect.y - of("y")).abs() > 0.05
                    || (rect.h - of("h")).abs() > 0.05
                    || rect.kind != wanted["kind"];
                if off {
                    wrong.push(format!("{index}: {rect:?}, Chromium's {wanted}"));
                }
            }
            if !wrong.is_empty() {
                // Which letter has room it shouldn't, on a system whose shaper isn't at hand: a mark for the direction
                // took a space's on macOS.
                for stretch in core.stretches.iter().filter(|_| core.bidi.is_some()) {
                    let words = &core.text[stretch.range.clone()];
                    let letters = words.char_indices().map(|(at, letter)| {
                        let next = at + letter.len_utf8();
                        let room = (stretch.line.spans_of(at..next).iter())
                            .map(|span| f32::from(span.end - span.start))
                            .sum::<f32>();
                        format!("{letter:?} {room:.2}")
                    });
                    let letters = letters.collect::<Vec<_>>().join(", ");
                    wrong.push(format!(
                        "as shaped, {:.2} wide: {letters}; its glyphs begin at {:?}",
                        f32::from(stretch.line.width),
                        (stretch.line.runs.iter().flat_map(|run| run.glyphs.iter()))
                            .map(|glyph| (glyph.index, f32::from(glyph.position.x)))
                            .collect::<Vec<_>>()
                    ));
                }
                failed.push(format!("{name}:\n  {}", wrong.join("\n  ")));
            }
        }
        assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    }

    /// A line isn't cut for being up to a 64th of a pixel over its room.
    #[test]
    fn a_line_a_hair_over_its_room_is_whole() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let mut draw = |width: Option<f32>| {
            let words = Inline::new().text("Ready for the person.");
            let inline = words.white_space(WhiteSpace::Nowrap).ellipsis(true);
            let layout = inline.layout();
            let mut inline = Some(inline);
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let block = div().root_type(cx.theme());
                    let block = match width {
                        Some(width) => block.w(px(width)),
                        None => block,
                    };
                    block.child(inline.take().unwrap())
                },
            );
            let core = layout.0.borrow();
            let line = &core.as_ref().unwrap().drawn().unwrap().lines[0];
            (f32::from(line.width), line.ellipsis.is_some())
        };
        let (whole, _) = draw(None);
        let under = (whole * 64.).floor() / 64.;
        assert!(!draw(Some(under)).1);
        assert!(draw(Some(under - 2. / 64.)).1);
    }

    /// What is kept of a word cut short is no wider than it was in it, whatever its last letter is where a word ends: here an
    /// A drawn under the V after it, and in Arabic a letter that joins the next.
    #[test]
    fn a_word_cut_short_is_as_it_was_shaped_whole() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let whole = "VAVAVAVAVAVAVAVAVAVAVAVA";
        for room in 60..90 {
            let inline = Inline::new()
                .text(whole)
                .white_space(WhiteSpace::Nowrap)
                .ellipsis(true);
            let layout = inline.layout();
            let mut inline = Some(inline);
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let block = div().root_type(cx.theme()).w(px(room as f32));
                    block.child(inline.take().unwrap())
                },
            );
            let core = layout.0.borrow();
            let line = &core.as_ref().unwrap().drawn().unwrap().lines[0];
            let (at, _, dots) = line.ellipsis.as_ref().expect("it is cut");
            assert!(
                *at + dots.width <= px(room as f32 + 0.02),
                "in {room}: {at}"
            );
        }
    }

    /// A line that starts at its right and is cut short ends in its "…" at the left of what is kept, against the
    /// block's right; and what is selected of a line with words of both directions is each part of it where it stands.
    #[test]
    fn words_from_the_right_are_cut_and_selected_as_they_are_read() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let mut draw = |inline: Inline, width: f32| {
            let layout = inline.layout();
            let mut inline = Some(inline);
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    let block = div().root_type(&theme).w(px(width));
                    block.child(inline.take().unwrap())
                },
            );
            layout
        };
        let from_right = "\u{200f}\u{202e}one two three four five six\u{202c}";
        let words = Inline::new()
            .text(from_right)
            .white_space(WhiteSpace::Nowrap);
        let cut = draw(words.ellipsis(true), 100.);
        let core = cut.0.borrow();
        let core = core.as_ref().unwrap();
        let line = &core.drawn().unwrap().lines[0];
        let (at, _, dots) = line.ellipsis.as_ref().unwrap();
        let left = (line.frags.iter())
            .map(|frag| frag.x)
            .fold(px(900.), Pixels::min);
        let right = (line.frags.iter())
            .map(|frag| frag.x + frag.width)
            .fold(px(0.), Pixels::max);
        assert!(
            (left - *at - dots.width).abs() < px(0.1),
            "{left} after {at} and {}",
            dots.width
        );
        // All of it in the block, its first word against the right.
        let start = core.start_of(line);
        assert!(start + *at >= px(-0.1), "{start} {at}");
        assert!(
            (start + right - px(100.)).abs() < px(0.1),
            "{start} {right}"
        );

        let mixed = draw(Inline::new().text("ab \u{202e}cdef\u{202c} gh"), 300.);
        let text = mixed.text();
        let to = text.find('d').unwrap() + 1;
        // "ab ", then "fe" stands between it and "dc".
        let boxes = mixed.bounds_of(0..to);
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        assert!(boxes[0].right() < boxes[1].left());
        // A press at each end of a letter finds the caret there.
        let at = point(boxes[1].right() - px(0.5), boxes[1].center().y);
        assert_eq!(mixed.index_at(at), text.find('c'));
    }

    /// A row that aligns its items by their baselines (`align-items: baseline`) is given each text's first
    /// baseline, plain text's and an inline context's alike, so words of several sizes and in boxes of their own
    /// stand on one line, as in Chromium. GPUI gave Taffy none, and the items' bottoms were aligned.
    #[test]
    fn a_row_aligns_its_items_by_their_first_baselines() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                div()
                    .root_type(&theme)
                    .flex()
                    .items_baseline()
                    .child(div().text_size(px(11.)).child("Small"))
                    .child(div().text_size(px(20.)).child("Large"))
                    .child(div().pt(px(9.)).pb(px(2.)).child("Padded"))
                    .child(
                        div()
                            .w(px(120.))
                            .child("Two lines of words, the first one's"),
                    )
                    .child(
                        Inline::new()
                            .text("In ")
                            .span(Span::new().text_size(px(17.)), |inline| inline.text("line")),
                    )
                    // GPUI's text cut with "…", measured again at the width it was cut at.
                    .child(
                        div()
                            .w(px(60.))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child("Cut words, too long for this"),
                    )
                    .child(
                        Inline::new()
                            .ellipsis(true)
                            .white_space(WhiteSpace::Nowrap)
                            .text("Inline cut ")
                            .span(Span::new().text_size(px(15.)), |inline| {
                                inline.text("words that are too long")
                            }),
                    )
            },
        );
        let lines = cx.update(|window, _| window.take_painted_text());
        let baseline_of = |starts: &str| -> f32 {
            let line = (lines.iter())
                .find(|line| line.text.starts_with(starts))
                .unwrap_or_else(|| panic!("no line starts with {starts:?}: {lines:?}"));
            (line.bounds.origin.y + line.baseline).into()
        };
        let large = baseline_of("Large");
        for starts in ["Small", "Padded", "Two lines", "In ", "Cut", "Inline cut"] {
            let baseline = baseline_of(starts);
            assert!(
                (baseline - large).abs() < 0.05,
                "{starts:?} stands at {baseline}, \"Large\" at {large}"
            );
        }
        // The tallest above its baseline sets the row: the box with 9px over its words.
        assert!(large > 18., "the row's baseline is at {large}");
    }

    /// A line cut short with "…" starts where its line does, as Chromium sets a line that overflows, though its
    /// block aligns right: GPUI's own text and the inline context alike.
    #[test]
    fn a_cut_line_starts_at_the_start() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                div()
                    .root_type(&theme)
                    .w(px(97.))
                    .child(
                        div()
                            .text_right()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child("Plain words, too long for this"),
                    )
                    .child(
                        Inline::new()
                            .text_align(TextAlign::Right)
                            .ellipsis(true)
                            .white_space(WhiteSpace::Nowrap)
                            .text("Inline ")
                            .span(Span::new().font_weight(FontWeight::BOLD), |inline| {
                                inline.text("words, too long")
                            }),
                    )
            },
        );
        let lines = cx.update(|window, _| window.take_painted_text());
        for line in &lines {
            assert!(
                f32::from(line.bounds.left()) < 0.5,
                "{:?} starts at {:?}",
                line.text,
                line.bounds.left()
            );
        }
        assert_eq!(lines.len(), 2, "{lines:?}");
    }

    /// Where Chromium cuts a line: its "…" is as wide as the font alone has it, 9.94 px here, not 9.875 as the words'
    /// letter-spacing would, so 160.83 px of words don't fit with it in 170.70 and do in 171 (a board's folded row).
    #[test]
    fn an_ellipsis_is_measured_without_the_words_letter_spacing() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        let mut cut_at = |width: f32| -> String {
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    let words = div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child("Phone pairs with this Mac over Wi-Fi");
                    let block = div().root_type(&theme).text_size(px(11.5));
                    block.w(px(width)).child(words)
                },
            );
            let lines = cx.update(|window, _| window.take_painted_text());
            lines[0].text.to_string()
        };
        assert_eq!(cut_at(170.703_12), "Phone pairs with this Mac ov…");
        assert_eq!(cut_at(171.), "Phone pairs with this Mac ove…");
    }

    /// What stands over a span, as a link's part over its words, is read where it stands among the words.
    #[test]
    fn a_part_over_a_span_is_read_among_the_words() {
        let mut app = app();
        let cx = app.add_empty_window();
        let mut link = Span::new();
        link.unsaid = true;
        let inline = Inline::new()
            .text("Read ")
            .open(link)
            .text("the runbook")
            .close()
            .text(" first");
        let layout = inline.layout().clone();
        cx.draw(Point::default(), AvailableSpace::min_size(), |_, _| inline);
        let read = (layout.0.borrow().as_ref()).map(|core| core.reading(&[0]));
        let words = |words: &str| Read::Words(words.to_owned());
        let wanted = vec![words("Read "), Read::Host(0), words(" first")];
        assert_eq!(read, Some(wanted));
    }

    /// A span its margin sets apart is read apart from the words before it; one that touches them is read as one word.
    #[test]
    fn what_a_margin_sets_apart_is_read_apart() {
        let mut app = app();
        let cx = app.add_empty_window();
        let read = |margin: f32, cx: &mut gpui_kit::VisualTestContext| {
            let inline = Inline::new()
                .text("PR 12")
                .open(Span::new().ml(px(margin)))
                .text("kestrel/api")
                .close();
            let layout = inline.layout().clone();
            cx.draw(Point::default(), AvailableSpace::min_size(), |_, _| inline);
            (layout.0.borrow().as_ref()).map(|core| core.reading(&[]))
        };
        let words = |words: &str| Some(vec![Read::Words(words.to_owned())]);
        assert_eq!(read(6., cx), words("PR 12 kestrel/api"));
        assert_eq!(read(0., cx), words("PR 12kestrel/api"));
    }

    /// An inline block wider than its block is no wider than it where it may be narrower: `max-width: 100%` is the
    /// block's width, and a box that cuts its own words short shrinks to it, as a title's button does.
    #[test]
    fn a_box_wider_than_its_block_keeps_to_it() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = |seen: &Rc<RefCell<Vec<Bounds<Pixels>>>>| {
            let seen = seen.clone();
            canvas(
                move |bounds, _, _| seen.borrow_mut().push(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                div()
                    .root_type(&theme)
                    .w(px(120.))
                    .child(
                        Inline::new().white_space(WhiteSpace::Nowrap).atom(
                            div()
                                .relative()
                                .max_w(relative(1.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child("Words much too long for the block they are in")
                                .child(record(&seen)),
                        ),
                    )
                    .child(
                        Inline::new()
                            .text("Short ")
                            .atom(div().relative().w(px(40.)).h(px(10.)).child(record(&seen))),
                    )
            },
        );
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[0].size.width, px(120.), "the box keeps to its block");
        assert_eq!(seen[0].left(), px(0.));
        assert_eq!(
            seen[1].size.width,
            px(40.),
            "a box that fits is as wide as it is"
        );
    }

    /// A picture wider than its block keeps to it and its shape, and what comes after it stands right under it: the
    /// block is as tall as the picture is drawn.
    #[test]
    fn a_picture_wider_than_its_block_is_as_much_shorter_and_so_is_its_block() {
        use crate::foundations::picture::Raster;

        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let image = std::sync::Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(400, 200),
        )]));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = |seen: &Rc<RefCell<Vec<Bounds<Pixels>>>>| {
            let seen = seen.clone();
            canvas(
                move |bounds, _, _| seen.borrow_mut().push(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                let picture = div()
                    .relative()
                    .min_w_0()
                    .child(Raster::new(image))
                    .child(record(&seen));
                div()
                    .root_type(&theme)
                    .w(px(100.))
                    .child(Inline::new().atom(picture))
                    .child(div().relative().h(px(10.)).child(record(&seen)))
            },
        );
        let seen = seen.borrow();
        assert_eq!(seen[0].size, size(px(100.), px(50.)), "{seen:?}");
        // Under it, but for the room a line keeps under its baseline.
        assert!(
            seen[1].top() >= px(50.) && seen[1].top() < px(62.),
            "{seen:?}"
        );
    }

    /// The line a clamp over blocks ends at says there is more: words of its own block, or of one after it.
    #[test]
    fn a_clamp_counts_the_lines_of_its_blocks() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let mut drawn = |lines: usize, blocks: &[&'static str]| {
            cx.update(|window, _| window.keep_painted_text(true));
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    let blocks = (blocks.iter()).map(|words| Inline::new().text(*words));
                    let blocks = div().children(blocks);
                    let blocks = crate::text::clamp::clamped(lines, blocks);
                    div().root_type(&theme).w(px(200.)).child(blocks)
                },
            );
            let painted = cx.update(|window, _| window.take_painted_text());
            (painted.iter().map(|line| line.text.to_string())).collect::<Vec<_>>()
        };
        let long =
            "Words enough to take three lines of a block two hundred pixels wide, and a few more";
        let within = drawn(2, &["One", long]);
        assert_eq!(within.len(), 2, "{within:?}");
        assert_eq!(within[0], "One");
        assert!(within[1].ends_with('…'), "{within:?}");
        assert_eq!(drawn(2, &["One", "Two", "Three"])[..2], ["One", "Two…"]);
        assert_eq!(drawn(2, &["One", "Two"]), ["One", "Two"]);
    }

    /// A paragraph a clamp cuts short keeps its first lines as they first fit: Chromium neither balances nor
    /// prettifies it. One the clamp leaves whole is balanced as ever.
    #[test]
    fn a_clamped_paragraph_breaks_first_fit() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let words = "A new version is ready with fixes for the review panel and the status line when a \
                     workspace is asleep or far away from here today ok";
        let first_line =
            |wrap: TextWrap, clamp: Option<usize>, cx: &mut gpui_kit::VisualTestContext| {
                cx.update(|window, _| window.keep_painted_text(true));
                cx.draw(
                    point(px(0.), px(0.)),
                    size(px(900.), px(900.)).map(AvailableSpace::Definite),
                    |_, cx| {
                        let theme = *cx.theme();
                        let mut inline = Inline::new().text_wrap(wrap).text(words);
                        if let Some(clamp) = clamp {
                            inline = inline.line_clamp(clamp);
                        }
                        div().root_type(&theme).w(px(260.)).child(inline)
                    },
                );
                let lines = cx.update(|window, _| window.take_painted_text());
                (lines[0].text.to_string(), lines.len())
            };
        let (plain, count) = first_line(TextWrap::Auto, None, cx);
        assert!(count > 2, "{count} lines");
        let (balanced, _) = first_line(TextWrap::Balance, None, cx);
        assert_ne!(balanced, plain, "balancing shortens the first line");
        assert_eq!(
            first_line(TextWrap::Balance, Some(2), cx),
            (plain.clone(), 2)
        );
        assert_eq!(first_line(TextWrap::Pretty, Some(2), cx).0, plain);
        assert_eq!(first_line(TextWrap::Balance, Some(count), cx).0, balanced);
    }

    /// Balancing by bisection never takes more lines than first-fit: it bisects from the block's own width, rounded
    /// up to a layout unit, not down below what the first line needs. Two lines, the first exactly as wide as the
    /// block and no narrower width holding them in two, stay two.
    #[test]
    fn balancing_never_takes_more_lines() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        let laid_out =
            |cx: &mut gpui_kit::VisualTestContext, words: String, wrap: Option<Pixels>| {
                let inline = Inline::new().text_wrap(TextWrap::Balance).text(words);
                let layout = inline.layout();
                let mut inline = Some(inline);
                cx.draw(
                    point(px(0.), px(0.)),
                    size(px(900.), px(900.)).map(AvailableSpace::Definite),
                    |_, cx| {
                        let theme = *cx.theme();
                        div().root_type(&theme).child(inline.take().unwrap())
                    },
                );
                cx.update(|window, _| {
                    let mut core = layout.0.borrow_mut();
                    let laid = core.as_mut().unwrap().at_width(wrap, window);
                    // Its first line's advance as it was shaped, which layout rounds up to a layout unit.
                    let advance = match &laid.lines[0].frags[0].part {
                        Part::Text { line, .. } => line.width,
                        Part::Atom(_) => unreachable!("the line is words"),
                    };
                    (advance, laid.lines.len())
                })
            };
        // A first line whose advance falls short of a layout unit by less than half of one.
        let (wrap, words) = [
            "Read", "Run", "Ask", "Open", "Keep", "Send", "Make", "Plan", "Take", "Look",
        ]
        .into_iter()
        .find_map(|first| {
            let (width, _) = laid_out(cx, format!("{first} the"), None);
            let units = f32::from(width) * 64.;
            (units.fract() > 0.05 && units.fract() < 0.45)
                .then(|| (width, format!("{first} the {first}the")))
        })
        .expect("a first line between layout units");
        assert_eq!(
            laid_out(cx, words.clone(), Some(wrap)).1,
            2,
            "{words:?} at {wrap:?}"
        );
    }

    /// GPUI's own words, in no paragraph of the kit's, are cut at the letters the fixtures hold the kit's to.
    #[test]
    fn plain_words_are_cut_where_the_kits_are() {
        let fixtures: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/inline/fixtures.json")).unwrap();
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        let mut read = 0;
        for fixture in &fixtures {
            let name = fixture["name"].as_str().unwrap();
            if !name.starts_with("a cut word") {
                continue;
            }
            read += 1;
            let words = fixture["items"][0].as_str().unwrap().to_owned();
            let width = fixture["width"].as_f64().unwrap() as f32;
            let mut lines = |inline: bool| -> Vec<String> {
                cx.draw(
                    point(px(0.), px(0.)),
                    size(px(900.), px(900.)).map(AvailableSpace::Definite),
                    |_, cx| {
                        let theme = *cx.theme();
                        let block = (div().root_type(&theme).w(px(width)))
                            .overflow_wrap(gpui_kit::OverflowWrap::Anywhere);
                        match inline {
                            true => block.child(Inline::new().text(words.clone())),
                            false => block.child(words.clone()),
                        }
                    },
                );
                cx.update(|window, _| window.take_painted_text())
                    .iter()
                    .map(|line| line.text.to_string())
                    .collect()
            };
            assert_eq!(lines(false), lines(true), "{name}");
        }
        assert!(read > 0);
    }

    /// Words are measured at more widths than one, at their least each letter a line where they may break anywhere, and
    /// what shows is kept: only the lines drawn are, or a long thread holds many times its text.
    #[test]
    fn only_the_lines_drawn_are_kept() {
        let mut app = app();
        let cx = app.add_empty_window();
        let inline = Inline::new()
            .text("Words of a thread, long enough for two lines or more in a narrow item");
        let layout = inline.layout();
        let mut inline = Some(inline);
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                let item = div()
                    .flex_shrink(1.)
                    .overflow_wrap(gpui_kit::OverflowWrap::Anywhere)
                    .child(inline.take().unwrap());
                (div().root_type(&theme).flex().w(px(200.))).child(item)
            },
        );
        let core = layout.0.borrow();
        let core = core.as_ref().unwrap();
        assert!(core.measured.len() > 1, "{:?}", core.measured);
        assert_eq!(core.laid.len(), 1);
        let drawn = core.drawn().expect("the lines drawn").lines.len();
        assert!((2..6).contains(&drawn), "{drawn}");
    }

    /// Words in a flex item wrap at the width the item is given in the end, not at its basis: a row 200px wide holds
    /// a 150px box and an item whose words would be wider than the row, which shrinks to 50px.
    #[test]
    fn words_in_a_flex_item_wrap_at_its_final_width() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        let words = "Words that are far too wide";
        for basis in [None, Some(120.)] {
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    let item = |child: AnyElement| {
                        let item = div().flex_shrink(1.).min_w_0().child(child);
                        match basis {
                            Some(basis) => item.flex_basis(px(basis)),
                            None => item.flex_grow(1.),
                        }
                    };
                    div()
                        .root_type(&theme)
                        .flex()
                        .flex_col()
                        .w(px(200.))
                        .child(
                            div()
                                .flex()
                                .child(div().w(px(150.)).flex_none())
                                .child(item(words.into_any_element())),
                        )
                        .child(
                            div()
                                .flex()
                                .child(div().w(px(150.)).flex_none())
                                .child(item(
                                    Inline::new()
                                        .text("Inline ")
                                        .span(Span::new().font_weight(FontWeight::BOLD), |inline| {
                                            inline.text(words)
                                        })
                                        .into_any_element(),
                                )),
                        )
                },
            );
            let lines = cx.update(|window, _| window.take_painted_text());
            assert!(lines.len() > 4, "{basis:?}: {lines:?}");
            for line in &lines {
                let right = f32::from(line.bounds.right());
                assert!(right <= 200.5, "{basis:?}: {:?} ends at {right}", line.text);
            }
        }
        // And an item that grows from a narrow basis to a width that holds its words sets them on one line.
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                let item = |child: AnyElement| div().flex_basis(px(40.)).flex_grow(1.).child(child);
                div()
                    .root_type(&theme)
                    .flex()
                    .flex_col()
                    .w(px(500.))
                    .child(div().flex().child(item(words.into_any_element())))
                    .child(
                        div().flex().child(item(
                            Inline::new()
                                .text("Inline ")
                                .span(Span::new().font_weight(FontWeight::BOLD), |inline| {
                                    inline.text(words)
                                })
                                .into_any_element(),
                        )),
                    )
            },
        );
        let lines = cx.update(|window, _| window.take_painted_text());
        assert_eq!(lines.len(), 2, "{lines:?}");
    }

    /// Text with a curly apostrophe is as wide as Chromium sets it (113.78px): the kit's fonts are each made of
    /// several subset files, and the merged font swapped the apostrophe for a copy that kerns with nothing.
    #[test]
    fn a_curly_apostrophe_kerns_as_chromiums_does() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                div()
                    .root_type(&theme)
                    .text_size(px(12.5))
                    .child("Reads ana\u{2019}s branch")
            },
        );
        let lines = cx.update(|window, _| window.take_painted_text());
        let width: f32 = lines[0].bounds.size.width.into();
        // Where it is off, what the platform's text system found of the kit's font, for telling a fallback from a
        // difference of shaping.
        let found = cx.update(|_, cx| {
            let text_system = cx.text_system();
            let inter = text_system.resolve_font(&gpui_kit::font("Inter Variable"));
            let names = text_system.all_font_names();
            format!(
                "Inter Variable listed: {}; its ascent at 12.5px {:?}, units per em {}",
                names.iter().any(|name| name == "Inter Variable"),
                text_system.ascent(inter, px(12.5)),
                text_system.units_per_em(inter),
            )
        });
        assert!(
            (width - 113.78).abs() < 0.2,
            "{width}px wide, Chromium's 113.78 ({found})"
        );
    }

    /// Each text is an item of its own to Chromium, as wide as its own advance rounded up to a 64th of a pixel, and
    /// the next begins where it ends: "+" and "48" side by side (the two text nodes React makes of `+{count}`) are a
    /// 64th wider than "+48" in one, though they are shaped, and kerned, together. The widths are Chromium's, of
    /// two text nodes and of one in the kit's fonts with the root's letter-spacing; the line painted is as wide.
    #[test]
    fn each_text_is_as_wide_as_its_own_advance_rounded_up() {
        let cases: [(Family, f32, &[&str], f32, f32); 4] = [
            (Family::Mono, 11., &["+", "48"], 19.625, 19.609375),
            (Family::Mono, 11., &["\u{2212}", "9"], 13.09375, 13.078125),
            (
                Family::Sans,
                11.5,
                &["\u{b7} ", "localhost:5173"],
                82.890625,
                82.875,
            ),
            (
                Family::Sans,
                13.,
                &["All ", "3", " checks passed"],
                121.8125,
                121.796875,
            ),
        ];
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        for (family, font_size, parts, apart, whole) in cases {
            let split =
                (parts.iter()).fold(Inline::new(), |inline, part| inline.text(part.to_string()));
            let joined = Inline::new().text(parts.concat());
            let layouts = [split.layout(), joined.layout()];
            let mut rows = Some([split, joined]);
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    // The root's letter-spacing is of its own size, and inherited as that length.
                    div().root_type(&theme).child(
                        div()
                            .family(family)
                            .text_size(px(font_size))
                            .w(px(400.))
                            .children(rows.take().unwrap()),
                    )
                },
            );
            let painted = cx.update(|window, _| window.take_painted_text());
            for (index, wanted) in [apart, whole].into_iter().enumerate() {
                let laid: f32 = layouts[index].lines()[0].0.size.width.into();
                let drawn: f32 = painted[index].bounds.size.width.into();
                assert_eq!(
                    (laid, drawn),
                    (wanted, wanted),
                    "{parts:?}, {} text(s), laid out and painted",
                    [parts.len(), 1][index]
                );
            }
        }
    }

    /// `white-space: pre` keeps the spaces that end a line, before a newline and at the paragraph's end alike: they
    /// are as wide as letters, and the block is as wide as they make its lines. The widths are Chromium's, of a flex
    /// item in the root's type.
    #[test]
    fn pre_keeps_the_spaces_that_end_its_lines() {
        let cases: [(&str, &[f32]); 4] = [
            ("Hello   ", &[41.78125]),
            ("Hello   \nab", &[41.78125, 15.140625]),
            ("Hello   \nab  ", &[41.78125, 22.3125]),
            ("a\n   ", &[7.25, 10.78125]),
        ];
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        for (words, wanted) in cases {
            let inline = Inline::new().white_space(WhiteSpace::Pre).text(words);
            let layout = inline.layout();
            let mut inline = Some(inline);
            cx.draw(
                point(px(0.), px(0.)),
                size(px(900.), px(900.)).map(AvailableSpace::Definite),
                |_, cx| {
                    let theme = *cx.theme();
                    div()
                        .root_type(&theme)
                        .flex()
                        .w(px(300.))
                        .child(inline.take().unwrap())
                },
            );
            let widths: Vec<f32> = (layout.lines().iter())
                .map(|(bounds, _)| bounds.size.width.into())
                .collect();
            assert_eq!(widths, wanted, "{words:?}");
        }
    }

    /// Plain text breaks where Chromium breaks it: never after a slash, after a hyphen between letters, and the
    /// table GPUI's wrapper reads is the one this module reads.
    #[test]
    fn plain_text_breaks_by_chromiums_table() {
        let text = "src/refunds/router.ts re-run -1 A-1";
        let stops = gpui_kit::line_break_opportunities(text);
        let after = |part: &str| text.find(part).unwrap() + part.len();
        assert!(!stops.contains(&after("src/")));
        assert!(!stops.contains(&after("refunds/")));
        assert!(stops.contains(&after("router.ts ")));
        assert!(stops.contains(&after("re-")));
        assert!(!stops.contains(&after(" -")));
        assert!(stops.contains(&after("A-")));
        for before in '!'..='~' {
            for after in '!'..='~' {
                if before == '-' && after.is_ascii_digit() {
                    continue;
                }
                let ours =
                    ascii::NORMAL[before as usize - 0x21] >> (after as usize - 0x21) & 1 == 1;
                assert_eq!(
                    gpui_kit::ascii_line_break(None, before, after),
                    Some(ours),
                    "between {before:?} and {after:?}"
                );
            }
        }
        // And GPUI's own text wraps by it: a path too long for its block overflows whole.
        let mut app = app();
        let cx = app.add_empty_window();
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            point(px(0.), px(0.)),
            size(px(900.), px(900.)).map(AvailableSpace::Definite),
            |_, cx| {
                let theme = *cx.theme();
                div()
                    .root_type(&theme)
                    .overflow_wrap(OverflowWrap::Normal)
                    .w(px(90.))
                    .child("open src/refunds/router.ts now")
            },
        );
        let lines: Vec<String> = cx
            .update(|window, _| window.take_painted_text())
            .iter()
            .map(|line| line.text.to_string())
            .collect();
        assert_eq!(lines, ["open", "src/refunds/router.ts", "now"]);
    }
}
