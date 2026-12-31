//! An element's CSS, as a browser computes what the gallery's HTML elements need of it: the declarations of the
//! browser's own sheet for the tag, of each CSS-module class registered for it, and of its inline `style` (React's:
//! camelCase, a number in px), each over the last. A value reads `var(--token)` through the theme, or a custom property
//! an ancestor set; lengths are px, `em`, `rem`, `%`, `vw` and `vh`, and `calc()`, `min()` and `max()` where the
//! stories use them.
//!
//! What GPUI's style can't say is noted where it's read: grid tracks other than equal `1fr`s are laid out by the
//! element (`html.rs`), per-side border colours take the last side's, and a percentage radius is a share of the
//! box's shorter side, a circle's corner where CSS draws an ellipse's on a box that isn't square.

use std::{fmt::Write as _, rc::Rc};

use crate::{text::Case, theme::colour};

mod calc;
mod engine;
mod fade;
pub(super) mod layers;
mod layout;

pub use crate::text::inline::{TextWrap, VerticalAlign, WhiteSpace, WordBreak};
use althar_tokens::{
    self as tokens, Filter, Value as Token,
    oklab::{from_oklab_f32, to_oklab_f32},
};
pub use engine::{Animation, Extra, Placement, Transform, Transition, Vertical};
pub use fade::{Fade, Place};
pub use gpui_kit::OverflowWrap;
use gpui_kit::{
    AbsoluteLength, BackdropFilter, BorderStyle, BoxShadow, DefiniteLength, FontStyle, FontWeight,
    Hsla, Length, Overflow, Position, ScrollbarColor, ScrollbarGutter, ScrollbarSize, SharedString,
    Styled, TextAlign, TextOverflow, line_height_normal, point, px, relative,
};

/// `list-style-type`: what a list item's `::marker` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListType {
    Disc,
    Circle,
    Square,
    Decimal,
    None,
}

impl ListType {
    /// The marker of the item `ordinal` (from 1), as Chromium's `::marker` sets it outside the item: its words and a
    /// space after them, which a line doesn't drop.
    pub fn marker(self, ordinal: usize) -> Option<String> {
        Some(match self {
            ListType::Disc => "•\u{a0}".into(),
            ListType::Circle => "◦\u{a0}".into(),
            ListType::Square => "▪\u{a0}".into(),
            ListType::Decimal => format!("{ordinal}.\u{a0}"),
            ListType::None => return None,
        })
    }
}

/// A length as CSS writes it, before what it is relative to is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Len {
    Px(f32),
    /// Times the element's font size (its parent's, for `font-size` itself).
    Em(f32),
    /// A share of its containing block, 50% as 0.5.
    Percent(f32),
    Auto,
    /// `min(560px, 100%)`: a share, no more than a length.
    AtMost(f32, f32),
    /// `max(8px, 30%)`: a share, no less than a length.
    AtLeast(f32, f32),
    /// `clamp(200px, 50%, 400px)`: a share, between two lengths, the lesser winning where they cross.
    Clamped {
        least: f32,
        share: f32,
        most: f32,
    },
    /// `calc(100% + 8px)`: a share of its containing block and so much px. A size, a margin, an inset and a move
    /// (`translate`) hold both. A padding or a gap of it isn't read ([`Css::declare`]), so what was declared before
    /// it stands rather than its share alone.
    Calc {
        px: f32,
        share: f32,
    },
    /// So many of the element's line heights and so much px, `calc((1lh - 14px) / 2)`: px once the line height is
    /// known ([`Css::settle`]).
    Lh {
        px: f32,
        lh: f32,
    },
    /// So many advances of "0" in the element's font, `4ch`: px once the font is known ([`Css::settle_zeros`]).
    Ch(f32),
    /// `max-content`: as wide as what it holds is at its widest, whatever room there is.
    MaxContent,
    /// `min-content`: as wide as what it holds is at its narrowest.
    MinContent,
    /// `fit-content`: as wide as what it holds, in the room there is.
    FitContent,
}

impl Len {
    /// In px, where it is relative to the font size alone.
    pub fn px(self, em: f32) -> Option<f32> {
        match self {
            Len::Px(px) => Some(px),
            Len::Em(times) => Some(times * em),
            _ => None,
        }
    }

    fn length(self, em: f32) -> Length {
        match self {
            Len::Px(px) => gpui_kit::px(px).into(),
            Len::Em(times) => gpui_kit::px(times * em).into(),
            Len::Percent(share) => relative(share).into(),
            Len::AtMost(_, share) | Len::AtLeast(_, share) | Len::Clamped { share, .. } => {
                relative(share).into()
            }
            Len::Calc { px, share } => Length::Calc(gpui_kit::px(px), share),
            Len::Lh { px, .. } => gpui_kit::px(px).into(),
            // Half an em, as CSS takes it where the font can't be measured.
            Len::Ch(zeros) => gpui_kit::px(zeros * em / 2.).into(),
            Len::Auto => Length::Auto,
            Len::MaxContent => Length::MaxContent,
            Len::MinContent => Length::MinContent,
            Len::FitContent => Length::FitContent,
        }
    }

    fn definite(self, em: f32) -> DefiniteLength {
        match self {
            Len::Percent(share)
            | Len::AtMost(_, share)
            | Len::AtLeast(_, share)
            | Len::Clamped { share, .. }
            | Len::Calc { share, .. } => relative(share),
            other => gpui_kit::px(other.px(em).unwrap_or(0.)).into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    ListItem,
    /// `display: -webkit-box`, for a line clamp.
    WebkitBox,
    Contents,
    None,
}

impl Display {
    /// Whether it sits in a line of text, as an inline box does.
    pub fn inline(self) -> bool {
        matches!(
            self,
            Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid
        )
    }
}

/// A grid track of `grid-template-columns`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    /// `Nfr`, at least its content (`1fr`) or at least nothing (`minmax(0, 1fr)`).
    Fr { share: f32, min_zero: bool },
    /// A fixed length.
    Fixed(Len),
    /// `minmax(0, <length>)`: shares the room, up to the length.
    UpTo(f32),
    /// `auto`, `max-content`, `min-content`: as wide as what it holds.
    Content,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    End,
    Center,
    Stretch,
    Baseline,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineHeight {
    /// `normal`: the font's own ascent, descent and line gap ([`line_height_normal`]).
    Normal,
    Times(f32),
    Len(Len),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Colour(Hsla),
}

/// What the element's CSS comes to: each property it sets, `None` where it sets nothing (and so inherits, or is the
/// browser's initial value).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Css {
    pub display: Option<Display>,
    pub position: Option<Position>,
    /// `top`, `right`, `bottom`, `left`.
    pub inset: [Option<Len>; 4],
    pub width: Option<Len>,
    pub height: Option<Len>,
    pub min_width: Option<Len>,
    pub min_height: Option<Len>,
    pub max_width: Option<Len>,
    pub max_height: Option<Len>,
    /// `margin`, top, right, bottom, left.
    pub margin: [Option<Len>; 4],
    pub padding: [Option<Len>; 4],
    pub border: [Option<f32>; 4],
    pub border_colour: Option<Hsla>,
    /// How a border's line is broken up, one way for every side, as the engine draws a box's borders.
    pub border_line: Option<BorderStyle>,
    pub radius: [Option<Len>; 4],
    pub background: Option<Paint>,
    pub shadows: Option<Vec<BoxShadow>>,
    /// `backdrop-filter`: `None` too where it says `none`.
    pub backdrop: Option<BackdropFilter>,
    pub opacity: Option<f32>,
    pub overflow: Option<(Overflow, Overflow)>,
    /// `scrollbar-width`, `scrollbar-color` and `scrollbar-gutter`, of the scrollbars GPUI draws for what scrolls.
    pub scrollbar_size: Option<ScrollbarSize>,
    pub scrollbar_color: Option<ScrollbarColor>,
    pub scrollbar_gutter: Option<ScrollbarGutter>,
    pub flex_direction: Option<gpui_kit::FlexDirection>,
    pub flex_wrap: Option<gpui_kit::FlexWrap>,
    pub grow: Option<f32>,
    pub shrink: Option<f32>,
    pub basis: Option<Len>,
    pub align_items: Option<Align>,
    pub align_self: Option<Align>,
    pub align_content: Option<Align>,
    pub justify_content: Option<Align>,
    pub justify_items: Option<Align>,
    pub justify_self: Option<Align>,
    pub row_gap: Option<Len>,
    pub column_gap: Option<Len>,
    pub columns: Option<Vec<Track>>,
    pub zoom: Option<f32>,
    pub scale: Option<f32>,
    pub list_style: Option<bool>,
    /// `list-style-type`, which `list_style` says is or isn't `none`; it inherits.
    pub list_type: Option<ListType>,
    // What inherits.
    pub colour: Option<Hsla>,
    pub fonts: Option<Rc<[SharedString]>>,
    pub font_size: Option<Len>,
    pub weight: Option<f32>,
    pub italic: Option<bool>,
    pub line_height: Option<LineHeight>,
    pub letter_spacing: Option<Len>,
    pub tabular: Option<bool>,
    /// `font-kerning: none`.
    pub unkerned: Option<bool>,
    pub underline: Option<bool>,
    /// `text-decoration-line: line-through`.
    pub line_through: Option<bool>,
    /// `text-decoration-color`: a colour, or `None` for `currentColor`, each run's own. It goes with the element's
    /// own line, as its thickness does: neither inherits.
    pub decoration_colour: Option<Option<Hsla>>,
    /// `text-decoration-thickness`: a length, or `None` for `auto` (and `from-font`), a tenth of the font's size.
    pub decoration_thickness: Option<Option<Len>>,
    /// `text-decoration-style`: how an underline is broken up.
    pub decoration_line: Option<BorderStyle>,
    /// `text-underline-offset`: a length, or `None` for `auto`; it inherits.
    pub underline_offset: Option<Option<Len>>,
    pub case: Option<Option<Case>>,
    pub nowrap: Option<bool>,
    pub text_align: Option<TextAlign>,
    /// `text-align: left`, which a line that reads from the right keeps to, as one that says `start` doesn't.
    pub text_left: bool,
    /// `unicode-bidi: plaintext`: each of its paragraphs starts at the side its first letter reads from, not at its left.
    pub plaintext: bool,
    pub ellipsis: Option<bool>,
    /// `box-decoration-break: clone`: an inline element's border, padding and corners on every line it takes.
    pub decoration_clone: Option<bool>,
    pub line_clamp: Option<usize>,
    /// Whether its background's colour is one `color-mix()` made, a token's or one written so: not one of CSS's
    /// legacy colours (hex, `rgb()`), so a change to or from it is drawn in Oklab, as Chromium draws it (CSS Color
    /// 4), where one between two legacy colours is drawn in sRGB.
    pub background_mixed: bool,
    /// Its background's colour where it is the element's own thinned, `color-mix(in srgb, currentColor <share>,
    /// transparent)`: how much of it.
    pub background_current: Option<f32>,
    /// What `currentColor` is to it, once its style is resolved.
    pub current: Option<Hsla>,
    /// `white-space`, whole (`nowrap` above is whether it is `nowrap` or `pre`); it inherits.
    pub white_space: Option<WhiteSpace>,
    /// `word-break: break-all`, or `normal`; it inherits.
    pub word_break: Option<WordBreak>,
    /// `text-wrap-style` (and `text-wrap`'s): `balance`, `pretty`, or `auto`; it inherits.
    pub text_wrap: Option<TextWrap>,
    /// `overflow-wrap` (and `word-wrap`): `anywhere` and `break-word`, or `normal`; it inherits.
    pub overflow_wrap: Option<OverflowWrap>,
    /// `text-indent`; it inherits.
    pub text_indent: Option<Len>,
    /// `vertical-align`, of an inline box; it doesn't inherit.
    pub vertical_align: Option<Vertical>,
    /// What the kit's engine reads beyond the box and the text.
    pub extra: Extra,
    /// Custom properties it sets (`--measure`), as written, for what it holds to read.
    pub vars: Vec<(Rc<str>, Rc<str>)>,
    /// The properties it couldn't read, and why.
    pub unread: Vec<String>,
}

/// What a value reads through: the theme's tokens, the custom properties set above, the viewport.
pub struct Reading<'a> {
    pub theme: &'static tokens::Theme,
    /// A custom property an ancestor (or this element) set, by name; and, by [`CURRENT`], the element's own colour
    /// as CSS writes one, where it is known: what `currentColor` is.
    pub var: &'a dyn Fn(&str) -> Option<Rc<str>>,
    pub viewport: (f32, f32),
}

/// The name [`Reading::var`] is asked the element's colour by.
pub const CURRENT: &str = "currentcolor";

/// The name [`Reading::var`] is asked the size of the element's container by: the content box of the nearest
/// element above it with a `container-type`, its width and its height in px (`540 300`), each the viewport's
/// where no container above has one that way. What the container units are shares of (`cqw`, `cqi`).
pub const CONTAINER: &str = "container-size";

thread_local! {
    /// Whether a style was read by the window's size ([`by_viewport`]).
    static VIEWPORT_READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The device pixels to a CSS pixel where what is drawn next is drawn.
    static DEVICE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
}

/// Says how many device pixels a CSS pixel is in the window being drawn, for what Chromium rounds to them as its
/// style is made: a line under words ([`Css::underlined`]).
pub fn drawn_at(scale: f32) {
    DEVICE.set(scale);
}

/// What [`Reading::var`] answers for a custom property that is guaranteed-invalid where it is read: set to
/// `initial`, or to a value whose `var()` couldn't be worked out. A `var()` of it takes its fallback, never a token
/// of the theme's of that name.
pub const INVALID: &str = "\u{0}invalid";

/// The function a custom property's value holds a token of the theme's in once it is worked out (`--ink:
/// var(--t-2)` holds `-althar-token(--t-2)`): the theme's own, as a browser substitutes it where it is declared, so a
/// property of the token's name set further down (EdgeSheet's `--t-2`) doesn't change it.
pub const TOKEN: &str = "-althar-token";

/// `colour` as CSS writes one, for [`Reading::var`] to answer [`CURRENT`] with.
pub fn written(colour: Hsla) -> Rc<str> {
    let rgba = gpui_kit::Rgba::from(colour);
    format!(
        "rgba({}, {}, {}, {})",
        rgba.r * 255.,
        rgba.g * 255.,
        rgba.b * 255.,
        rgba.a
    )
    .into()
}

/// One piece of a value.
#[derive(Clone, Debug, PartialEq)]
enum Term {
    Number(f32),
    Dimension(f32, String),
    Percent(f32),
    Ident(String),
    Hash(String),
    Function(String, String),
    Quoted(String),
    Token(Token),
    Comma,
    Slash,
}

impl Css {
    /// Reads CSS declarations (`display: grid; gap: 6px`) over what's read already.
    pub fn read_text(&mut self, css: &str, reading: &Reading) {
        for declaration in css.split(';') {
            if let Some((name, value)) = declaration.split_once(':') {
                let value = value.trim().trim_end_matches("!important").trim();
                self.declare(name.trim(), value, reading);
            }
        }
    }

    /// One declaration: `name` in kebab case, as CSS writes it.
    pub fn declare(&mut self, name: &str, value: &str, reading: &Reading) {
        if name.starts_with("--") {
            self.vars.push((name.into(), value.into()));
            return;
        }
        // The app's lines run from left to right, so where a line ends is its right.
        let name = match name {
            "inset-inline-start" => "left",
            "inset-inline-end" => "right",
            "inset-block-start" => "top",
            "inset-block-end" => "bottom",
            name => name,
        };
        let done = match value {
            "inherit" => self.inherit(name),
            "unset" | "revert" | "revert-layer" => self.unset(name),
            "initial" => self.initial(name),
            _ => false,
        };
        if done {
            return;
        }
        let terms = match expand(terms(value), reading, 0) {
            Some(terms) => terms,
            None => {
                // Invalid at computed-value time: it still wins the cascade, and is as if `unset`, not what an
                // earlier declaration set.
                self.unset(name);
                self.unread
                    .push(format!("{name}: {value} (a var() nothing sets)"));
                return;
            }
        };
        if !self.property(name, &terms, reading) {
            self.unread.push(format!("{name}: {value}"));
        }
    }

    /// `inherit` (and `unset`, of a property that inherits): what an earlier declaration set is dropped, so the
    /// element takes its parent's. Whether `name` is a property that can.
    fn inherit(&mut self, name: &str) -> bool {
        match name {
            "color" => self.colour = None,
            // Its parent's, which its style doesn't know: given to it as the tree is resolved.
            "border-radius" => {
                self.radius = [None; 4];
                self.extra.radius_inherited = true;
            }
            "font" => {
                self.extra.fonts_inherited = true;
                self.fonts = None;
                self.font_size = None;
                self.weight = None;
                self.italic = None;
                self.line_height = None;
            }
            "font-family" => {
                self.extra.fonts_inherited = true;
                self.fonts = None;
            }
            "font-size" => self.font_size = None,
            "font-weight" => self.weight = None,
            "font-style" => self.italic = None,
            "line-height" => self.line_height = None,
            "letter-spacing" => self.letter_spacing = None,
            "text-align" => self.text_align = None,
            "text-transform" => self.case = None,
            "white-space" => {
                self.nowrap = None;
                self.white_space = None;
            }
            "word-break" => self.word_break = None,
            "text-wrap" | "text-wrap-style" => self.text_wrap = None,
            "overflow-wrap" => self.overflow_wrap = None,
            "text-indent" => self.text_indent = None,
            "text-underline-offset" => self.underline_offset = None,
            "cursor" => self.extra.cursor = None,
            "font-variant-numeric" => self.tabular = None,
            "font-kerning" => self.unkerned = None,
            "list-style" | "list-style-type" => (self.list_style, self.list_type) = (None, None),
            "visibility" => self.extra.visible = None,
            "writing-mode" => self.extra.vertical = None,
            _ => return false,
        }
        true
    }

    /// `unset`: what an earlier declaration set is dropped, so a property that inherits takes its parent's and one
    /// that doesn't its initial value. Whether `name` is a property it knows.
    fn unset(&mut self, name: &str) -> bool {
        self.inherit(name) || self.initial(name)
    }

    /// `initial`, of a property that doesn't inherit: what an earlier declaration set is dropped, as `None` is its
    /// initial value. Whether `name` is such a property.
    fn initial(&mut self, name: &str) -> bool {
        let side = |side: &str| match side {
            "top" | "block-start" => Some(0),
            "right" | "inline-end" => Some(1),
            "bottom" | "block-end" => Some(2),
            "left" | "inline-start" => Some(3),
            _ => None,
        };
        let extra = &mut self.extra;
        match name {
            "display" => self.display = None,
            "position" => {
                self.position = None;
                (self.extra.positioned, self.extra.sticky) = (None, None);
            }
            "inset" => self.inset = [None; 4],
            "top" | "right" | "bottom" | "left" => {
                self.inset[side(name).unwrap_or(0)] = None;
            }
            "width" => self.width = None,
            "height" => self.height = None,
            "min-width" => self.min_width = None,
            "min-height" => self.min_height = None,
            "max-width" => self.max_width = None,
            "max-height" => self.max_height = None,
            "margin" => self.margin = [None; 4],
            "padding" => self.padding = [None; 4],
            "margin-block" | "margin-inline" | "padding-block" | "padding-inline" => {
                let slot = match name.starts_with("margin") {
                    true => &mut self.margin,
                    false => &mut self.padding,
                };
                let (first, second) = match name.ends_with("block") {
                    true => (0, 2),
                    false => (1, 3),
                };
                slot[first] = None;
                slot[second] = None;
            }
            "border" => {
                self.border = [None; 4];
                self.border_colour = None;
                self.border_line = None;
            }
            "border-style" => self.border_line = None,
            "border-width" => self.border = [None; 4],
            "border-top-width" => self.border[0] = None,
            "border-right-width" => self.border[1] = None,
            "border-bottom-width" => self.border[2] = None,
            "border-left-width" => self.border[3] = None,
            "border-color" => self.border_colour = None,
            "border-radius" => self.radius = [None; 4],
            name if corner(name).is_some() => {
                self.radius[corner(name).expect("a corner")] = None;
            }
            "background" | "background-color" => {
                self.background = None;
                (self.background_mixed, self.background_current) = (false, None);
                if name == "background" {
                    extra.layers = None;
                }
            }
            "background-image" => extra.layers = None,
            "box-shadow" => self.shadows = None,
            "backdrop-filter" => self.backdrop = None,
            "opacity" => self.opacity = None,
            "overflow" => self.overflow = None,
            "overflow-x" => {
                if let Some((x, _)) = &mut self.overflow {
                    *x = Overflow::Visible;
                }
            }
            "overflow-y" => {
                if let Some((_, y)) = &mut self.overflow {
                    *y = Overflow::Visible;
                }
            }
            "flex-direction" => self.flex_direction = None,
            "flex-wrap" => self.flex_wrap = None,
            "flex" => (self.grow, self.shrink, self.basis) = (None, None, None),
            "flex-grow" => self.grow = None,
            "flex-shrink" => self.shrink = None,
            "flex-basis" => self.basis = None,
            "align-items" => self.align_items = None,
            "align-self" => self.align_self = None,
            "align-content" => self.align_content = None,
            "justify-content" => self.justify_content = None,
            "justify-items" => self.justify_items = None,
            "justify-self" => self.justify_self = None,
            "place-items" => {
                (self.align_items, self.justify_items) = (None, None);
                (extra.safe_align, extra.safe_justify) = (None, None);
            }
            "place-content" => (self.align_content, self.justify_content) = (None, None),
            "place-self" => (self.align_self, self.justify_self) = (None, None),
            "gap" | "grid-gap" => (self.row_gap, self.column_gap) = (None, None),
            "row-gap" => self.row_gap = None,
            "column-gap" => self.column_gap = None,
            "grid-template-columns" => (self.columns, extra.template_columns) = (None, None),
            "columns" | "column-count" | "column-width" => extra.multicol = None,
            "zoom" => self.zoom = None,
            "scale" => self.scale = None,
            "text-decoration" => {
                self.underline = None;
                self.line_through = None;
                self.decoration_colour = None;
                self.decoration_thickness = None;
                self.decoration_line = None;
            }
            "text-decoration-line" => {
                self.underline = None;
                self.line_through = None;
            }
            "text-decoration-color" => self.decoration_colour = None,
            "text-decoration-thickness" => self.decoration_thickness = None,
            "text-overflow" => self.ellipsis = None,
            "scrollbar-width" => self.scrollbar_size = None,
            "scrollbar-color" => self.scrollbar_color = None,
            "scrollbar-gutter" => self.scrollbar_gutter = None,
            "box-decoration-break" | "-webkit-box-decoration-break" => self.decoration_clone = None,
            "-webkit-line-clamp" | "line-clamp" => self.line_clamp = None,
            "vertical-align" => self.vertical_align = None,
            "transition" => {
                extra.transitions = None;
                extra.transition_duration = None;
                extra.transition_delay = None;
                extra.transition_easing = None;
            }
            "transition-duration" => extra.transition_duration = None,
            "transition-delay" => extra.transition_delay = None,
            "transition-timing-function" => extra.transition_easing = None,
            "animation" => {
                extra.animations = None;
                extra.animation_duration = None;
                extra.animation_delay = None;
                extra.animation_count = None;
                extra.animation_paused = None;
            }
            "animation-duration" => extra.animation_duration = None,
            "animation-delay" => extra.animation_delay = None,
            "animation-iteration-count" => extra.animation_count = None,
            "animation-play-state" => extra.animation_paused = None,
            "transform" => extra.transform = None,
            "rotate" => extra.rotate = None,
            "clip-path" => extra.clip = None,
            "mask-image" | "-webkit-mask-image" | "mask" => {
                (extra.fade, extra.masks) = (None, None);
            }
            "background-position" => extra.layers_at = None,
            "background-clip" | "-webkit-background-clip" => extra.filled = false,
            "translate" => extra.translate = None,
            "transform-origin" => extra.origin = None,
            "will-change" => extra.whole = false,
            "outline" => (extra.outline, extra.outline_line) = (None, None),
            "outline-offset" => extra.outline_offset = None,
            "scroll-padding" => extra.scroll_padding = [None; 4],
            "scroll-padding-top" => extra.scroll_padding[0] = None,
            "scroll-padding-inline" => {
                (extra.scroll_padding[1], extra.scroll_padding[3]) = (None, None);
            }
            "outline-color" => {
                if let Some((_, colour)) = &mut extra.outline {
                    *colour = None;
                }
            }
            "content" => (extra.content, extra.content_attr) = (None, None),
            "z-index" => extra.z_index = None,
            "isolation" => extra.isolated = None,
            "user-select" => extra.selects = None,
            "pointer-events" => extra.pointer_events = None,
            "grid-template-rows" => extra.template_rows = None,
            "grid-auto-rows" => extra.auto_row_sizes = None,
            "grid-auto-columns" => extra.auto_column_sizes = None,
            "grid-auto-flow" => extra.flow_column = None,
            "grid-column" => extra.column = None,
            "grid-area" => (extra.area, extra.row, extra.column) = (None, None, None),
            "grid-template-areas" => extra.areas = None,
            "grid-template" => (extra.template_rows, extra.template_columns) = (None, None),
            "grid-row" => extra.row = None,
            "container-type" => extra.container = None,
            "container-name" => extra.container_name = None,
            "container" => (extra.container, extra.container_name) = (None, None),
            "aspect-ratio" => extra.aspect_ratio = None,
            "order" => extra.order = None,
            // Its initial value, where base.css's `border-box` on everything is what `None` stands for.
            "box-sizing" => extra.content_box = Some(true),
            _ => {
                let Some((property, at)) = name.split_once('-') else {
                    return false;
                };
                let Some(at) = side(at.trim_end_matches("-width")) else {
                    return false;
                };
                match property {
                    "margin" => self.margin[at] = None,
                    "padding" => self.padding[at] = None,
                    "border" => self.border[at] = None,
                    _ => return false,
                }
            }
        }
        true
    }

    /// Sets a property from its terms; whether it read them.
    fn property(&mut self, name: &str, terms: &[Term], reading: &Reading) -> bool {
        // `calc()` of a share and px is held whole by a size, a margin, an inset and a move. Elsewhere, as in a
        // padding, the share alone would be wrong: it isn't read, so what an earlier declaration set stands, and it is
        // named in `unread`.
        let whole = matches!(
            name,
            "top"
                | "right"
                | "bottom"
                | "left"
                | "inset"
                | "translate"
                | "transform"
                | "width"
                | "height"
                | "min-width"
                | "min-height"
                | "max-width"
                | "max-height"
                | "inline-size"
                | "block-size"
                | "flex-basis"
        ) || name.starts_with("margin")
            || name.starts_with("background")
            || name.starts_with("mask")
            || name.starts_with("-webkit-mask")
            || name == "clip-path";
        if !whole
            && terms.iter().any(|term| {
                matches!(term, Term::Function(calc, _) if calc == "calc")
                    && matches!(length(term, reading), Some(Len::Calc { .. }))
            })
        {
            return false;
        }
        let one = || match terms {
            [one] => Some(one),
            _ => None,
        };
        let one_length = |reading: &Reading| one().and_then(|term| length(term, reading));
        // A size may be what the element holds, too.
        let one_size = |reading: &Reading| match one() {
            Some(Term::Ident(word)) if word == "max-content" => Some(Len::MaxContent),
            Some(Term::Ident(word)) if word == "min-content" => Some(Len::MinContent),
            Some(Term::Ident(word)) if word == "fit-content" => Some(Len::FitContent),
            _ => one_length(reading),
        };
        let ident = || match one() {
            Some(Term::Ident(ident)) => Some(ident.as_str()),
            _ => None,
        };
        if let Some(read) = self.engine(name, terms, reading) {
            return read;
        }
        match name {
            "display" => {
                self.display = Some(match ident() {
                    Some("block") => Display::Block,
                    Some("inline") => Display::Inline,
                    Some("inline-block") => Display::InlineBlock,
                    Some("flex") => Display::Flex,
                    Some("inline-flex") => Display::InlineFlex,
                    Some("grid") => Display::Grid,
                    Some("inline-grid") => Display::InlineGrid,
                    Some("list-item") => Display::ListItem,
                    Some("-webkit-box") => Display::WebkitBox,
                    Some("contents") => Display::Contents,
                    Some("none") => Display::None,
                    _ => return false,
                })
            }
            "position" => {
                let said = ident();
                self.position = Some(match said {
                    Some("relative" | "static" | "sticky") => Position::Relative,
                    Some("absolute" | "fixed") => Position::Absolute,
                    _ => return false,
                });
                self.extra.positioned = Some(said != Some("static"));
                self.extra.sticky = Some(said == Some("sticky"));
            }
            "top" | "right" | "bottom" | "left" => {
                let side = ["top", "right", "bottom", "left"]
                    .iter()
                    .position(|side| *side == name)
                    .unwrap_or(0);
                let Some(len) = one_length(reading) else {
                    return false;
                };
                self.inset[side] = Some(len);
            }
            "inset" => {
                return sides(terms, reading).is_some_and(|sides| {
                    self.inset = sides.map(Some);
                    true
                });
            }
            "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height"
            | "inline-size" | "block-size" => {
                let len = match ident() {
                    Some("none") => None,
                    _ => match one_size(reading) {
                        Some(len) => Some(len),
                        None => return false,
                    },
                };
                let slot = match name {
                    "width" | "inline-size" => &mut self.width,
                    "height" | "block-size" => &mut self.height,
                    "min-width" => &mut self.min_width,
                    "min-height" => &mut self.min_height,
                    "max-width" => &mut self.max_width,
                    _ => &mut self.max_height,
                };
                *slot = len;
            }
            "margin" | "padding" => {
                let Some(sides) = sides(terms, reading) else {
                    return false;
                };
                let slot = if name == "margin" {
                    &mut self.margin
                } else {
                    &mut self.padding
                };
                *slot = sides.map(Some);
            }
            "margin-top"
            | "margin-right"
            | "margin-bottom"
            | "margin-left"
            | "padding-top"
            | "padding-right"
            | "padding-bottom"
            | "padding-left"
            | "margin-block-start"
            | "margin-block-end"
            | "margin-inline-start"
            | "margin-inline-end"
            | "padding-block-start"
            | "padding-block-end"
            | "padding-inline-start"
            | "padding-inline-end" => {
                let Some(len) = one_length(reading) else {
                    return false;
                };
                let (property, side) = name.split_once('-').unwrap_or((name, ""));
                let side = match side {
                    "top" | "block-start" => 0,
                    "right" | "inline-end" => 1,
                    "bottom" | "block-end" => 2,
                    _ => 3,
                };
                let slot = if property == "margin" {
                    &mut self.margin
                } else {
                    &mut self.padding
                };
                slot[side] = Some(len);
            }
            "margin-block" | "margin-inline" | "padding-block" | "padding-inline" => {
                let lens: Option<Vec<Len>> =
                    terms.iter().map(|term| length(term, reading)).collect();
                let Some(lens) = lens.filter(|lens| matches!(lens.len(), 1 | 2)) else {
                    return false;
                };
                let (start, end) = (lens[0], *lens.last().unwrap_or(&lens[0]));
                let slot = if name.starts_with("margin") {
                    &mut self.margin
                } else {
                    &mut self.padding
                };
                let (first, second) = if name.ends_with("block") {
                    (0, 2)
                } else {
                    (3, 1)
                };
                slot[first] = Some(start);
                slot[second] = Some(end);
            }
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" | "border-block"
            | "border-inline" => {
                let Some((width, colour)) = border(terms, reading) else {
                    return false;
                };
                if let Some(line) = terms.iter().find_map(line_of) {
                    self.border_line = Some(line);
                }
                let sides: &[usize] = match name {
                    "border-top" => &[0],
                    "border-right" => &[1],
                    "border-bottom" => &[2],
                    "border-left" => &[3],
                    "border-block" => &[0, 2],
                    "border-inline" => &[1, 3],
                    _ => &[0, 1, 2, 3],
                };
                for side in sides {
                    self.border[*side] = Some(width);
                }
                if let Some(colour) = colour {
                    self.border_colour = Some(colour);
                }
            }
            "border-width" => {
                let Some(sides) = sides(terms, reading) else {
                    return false;
                };
                self.border = sides.map(|len| len.px(13.));
            }
            "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" => {
                let Some(width) = one().and_then(|term| length(term, reading)) else {
                    return false;
                };
                let side = match name {
                    "border-top-width" => 0,
                    "border-right-width" => 1,
                    "border-bottom-width" => 2,
                    _ => 3,
                };
                self.border[side] = width.px(13.);
            }
            // One colour for every side, as the engine draws borders: a side's own colour is the border's.
            "border-color" | "border-top-color" | "border-right-color" | "border-bottom-color"
            | "border-left-color" => {
                let Some(colour) = one().and_then(|term| colour_of(term, reading)) else {
                    return false;
                };
                self.border_colour = Some(colour);
            }
            "border-style" | "border-top-style" | "border-right-style" | "border-bottom-style"
            | "border-left-style" => {
                if let Some(line) = one().and_then(line_of) {
                    self.border_line = Some(line);
                }
            }
            "border-radius" => {
                let Some(sides) = sides(terms, reading) else {
                    return false;
                };
                self.radius = sides.map(Some);
                self.extra.radius_inherited = false;
            }
            name if let Some(corner) = corner(name) => {
                let Some(radius) = one_length(reading) else {
                    return false;
                };
                self.radius[corner] = Some(radius);
            }
            "background"
                if terms
                    .iter()
                    .any(|term| matches!(term, Term::Function(name, _) if name.ends_with("-gradient"))) =>
            {
                let Some((layers, under)) = layers::shorthand(terms, reading) else {
                    return false;
                };
                (self.extra.layers, self.extra.filled) = (Some(layers), false);
                (self.background_mixed, self.background_current) = (false, None);
                self.background = under.map(Paint::Colour);
            }
            "background" | "background-color" => {
                if name == "background" {
                    (self.extra.layers, self.extra.filled) = (None, false);
                }
                // A token's gradient (`--desk`) is drawn as one written out is.
                if let Some(Term::Token(Token::Gradient(gradient))) = one() {
                    (self.extra.layers, self.extra.filled) =
                        (Some(vec![layers::of_token(gradient)]), false);
                    (self.background, self.background_mixed) = (None, false);
                    self.background_current = None;
                    return true;
                }
                self.background_mixed = one().is_some_and(mixed_colour);
                self.background_current = one().and_then(thinned_current);
                self.background = Some(match one() {
                    Some(Term::Ident(none)) if none == "none" => {
                        Paint::Colour(gpui_kit::transparent_black())
                    }
                    Some(term) => match colour_of(term, reading) {
                        Some(colour) => Paint::Colour(colour),
                        None => return false,
                    },
                    None => return false,
                })
            }
            "box-shadow" => {
                let Some(shadows) = shadows(terms, reading) else {
                    return false;
                };
                self.shadows = Some(shadows);
            }
            "backdrop-filter" => {
                let Some(backdrop) = backdrop(terms, reading) else {
                    return false;
                };
                self.backdrop = backdrop;
            }
            // A `drop-shadow()` as the shadow of its box, in the corners it has: what it holds fills it.
            "filter" if let [Term::Function(name, inner)] = terms && name == "drop-shadow" => {
                let Some(shadows) = expand(self::terms(inner), reading, 0)
                    .and_then(|inner| shadows(&inner, reading))
                else {
                    return false;
                };
                self.shadows = Some(shadows);
            }
            // Of any other `filter`, what darkens, a wash of black over what it holds, as brightness multiplies, and what
            // takes of its colour.
            "filter" => {
                let (mut brightness, mut saturation) = (1., 1.);
                for term in terms {
                    let (name, inner) = match term {
                        Term::Ident(none) if none == "none" && terms.len() == 1 => continue,
                        Term::Function(name, inner) => (name.as_str(), inner),
                        _ => return false,
                    };
                    let amount = match self::terms(inner).as_slice() {
                        [Term::Percent(share)] => Some(share / 100.),
                        [term] => number_in(term, reading),
                        _ => None,
                    };
                    let Some(amount) = amount.filter(|amount| *amount >= 0.) else {
                        return false;
                    };
                    match name {
                        "brightness" if amount <= 1. => brightness *= amount,
                        "saturate" if amount <= 1. => saturation *= amount,
                        // More than all of it is all of it.
                        "grayscale" => saturation *= 1. - amount.min(1.),
                        _ => return false,
                    }
                }
                self.extra.brightness = Some(brightness);
                self.extra.saturation = Some(saturation);
            }
            "opacity" => {
                let Some(opacity) = one().and_then(|term| number_in(term, reading)) else {
                    return false;
                };
                // A number outside 0 to 1 is clamped to them.
                self.opacity = Some(opacity.clamp(0., 1.));
            }
            "overflow" | "overflow-x" | "overflow-y" => {
                let read = |ident: &str| match ident {
                    "visible" => Some(Overflow::Visible),
                    "clip" => Some(Overflow::Clip),
                    "hidden" => Some(Overflow::Hidden),
                    // Both scroll what overflows, with a scrollbar where it does.
                    "auto" | "scroll" => Some(Overflow::Scroll),
                    _ => None,
                };
                let idents: Option<Vec<Overflow>> = terms
                    .iter()
                    .map(|term| match term {
                        Term::Ident(ident) => read(ident),
                        _ => None,
                    })
                    .collect();
                let Some(idents) = idents.filter(|idents| matches!(idents.len(), 1 | 2)) else {
                    return false;
                };
                let (x, y) = (idents[0], *idents.last().unwrap_or(&idents[0]));
                let (before_x, before_y) = self
                    .overflow
                    .unwrap_or((Overflow::Visible, Overflow::Visible));
                self.overflow = Some(match name {
                    "overflow-x" => (x, before_y),
                    "overflow-y" => (before_x, x),
                    _ => (x, y),
                });
            }
            "flex-direction" => {
                self.flex_direction = Some(match ident() {
                    Some("row") => gpui_kit::FlexDirection::Row,
                    Some("row-reverse") => gpui_kit::FlexDirection::RowReverse,
                    Some("column") => gpui_kit::FlexDirection::Column,
                    Some("column-reverse") => gpui_kit::FlexDirection::ColumnReverse,
                    _ => return false,
                })
            }
            "flex-wrap" => {
                self.flex_wrap = Some(match ident() {
                    Some("wrap") => gpui_kit::FlexWrap::Wrap,
                    Some("wrap-reverse") => gpui_kit::FlexWrap::WrapReverse,
                    Some("nowrap") => gpui_kit::FlexWrap::NoWrap,
                    _ => return false,
                })
            }
            "flex" => {
                let (grow, shrink, basis) = match terms {
                    [Term::Ident(none)] if none == "none" => (0., 0., Len::Auto),
                    [Term::Ident(auto)] if auto == "auto" => (1., 1., Len::Auto),
                    [Term::Number(grow)] => (*grow, 1., Len::Percent(0.)),
                    [Term::Number(grow), Term::Number(shrink)] => {
                        (*grow, *shrink, Len::Percent(0.))
                    }
                    [Term::Number(grow), Term::Number(shrink), basis] => {
                        let Some(basis) = length(basis, reading) else {
                            return false;
                        };
                        (*grow, *shrink, basis)
                    }
                    [basis] => match length(basis, reading) {
                        Some(basis) => (1., 1., basis),
                        None => return false,
                    },
                    _ => return false,
                };
                self.grow = Some(grow);
                self.shrink = Some(shrink);
                self.basis = Some(basis);
            }
            "flex-grow" | "flex-shrink" => {
                let Some(factor) = one().and_then(number) else {
                    return false;
                };
                if name == "flex-grow" {
                    self.grow = Some(factor);
                } else {
                    self.shrink = Some(factor);
                }
            }
            "flex-basis" => {
                let Some(basis) = one_size(reading) else {
                    return false;
                };
                self.basis = Some(basis);
            }
            "align-items" | "align-self" | "align-content" | "justify-content"
            | "justify-items" | "justify-self" => {
                // An overflow position before it (`safe center`) is read past: what overflows is placed as the
                // alignment says, as `unsafe` would.
                let named = match terms {
                    [Term::Ident(position), Term::Ident(one)]
                        if matches!(position.as_str(), "safe" | "unsafe") =>
                    {
                        Some(one.as_str())
                    }
                    _ => ident(),
                };
                let Some(align) = named.and_then(align) else {
                    return false;
                };
                // `safe`, of what places each item: one that overflows starts at the edge ([`Extra::safe_align`]).
                let safe = matches!(terms, [Term::Ident(position), _] if position == "safe");
                let slot = match name {
                    "align-items" => {
                        self.extra.safe_align = Some(safe);
                        &mut self.align_items
                    }
                    "align-self" => &mut self.align_self,
                    "align-content" => &mut self.align_content,
                    "justify-content" => &mut self.justify_content,
                    "justify-items" => {
                        self.extra.safe_justify = Some(safe);
                        &mut self.justify_items
                    }
                    _ => &mut self.justify_self,
                };
                *slot = Some(align);
            }
            "place-items" | "place-content" | "place-self" => {
                // Each alignment, with whether an overflow position before it says `safe` (`safe center`).
                let mut aligns: Vec<(Align, bool)> = Vec::new();
                let mut safe = false;
                for term in terms {
                    match term {
                        Term::Ident(position) if matches!(position.as_str(), "safe" | "unsafe") => {
                            safe = position == "safe";
                        }
                        Term::Ident(ident) => {
                            let Some(align) = align(ident) else {
                                return false;
                            };
                            aligns.push((align, std::mem::take(&mut safe)));
                        }
                        _ => return false,
                    }
                }
                if !matches!(aligns.len(), 1 | 2) {
                    return false;
                }
                let ((block, safe_block), (inline, safe_inline)) =
                    (aligns[0], *aligns.last().unwrap_or(&aligns[0]));
                match name {
                    "place-items" => {
                        self.align_items = Some(block);
                        self.justify_items = Some(inline);
                        self.extra.safe_align = Some(safe_block);
                        self.extra.safe_justify = Some(safe_inline);
                    }
                    "place-content" => {
                        self.align_content = Some(block);
                        self.justify_content = Some(inline);
                    }
                    _ => {
                        self.align_self = Some(block);
                        self.justify_self = Some(inline);
                    }
                }
            }
            "gap" | "row-gap" | "column-gap" | "grid-gap" => {
                let lens: Option<Vec<Len>> =
                    terms.iter().map(|term| length(term, reading)).collect();
                let Some(lens) = lens.filter(|lens| matches!(lens.len(), 1 | 2)) else {
                    return false;
                };
                let (row, column) = (lens[0], *lens.last().unwrap_or(&lens[0]));
                match name {
                    "row-gap" => self.row_gap = Some(row),
                    "column-gap" => self.column_gap = Some(row),
                    _ => {
                        self.row_gap = Some(row);
                        self.column_gap = Some(column);
                    }
                }
            }
            "grid-template-columns" => {
                let Some(tracks) = tracks(terms, reading) else {
                    return false;
                };
                self.columns = Some(tracks);
            }
            "zoom" | "scale" => {
                let factor = match one() {
                    Some(Term::Percent(share)) => share / 100.,
                    Some(Term::Ident(none)) if none == "none" && name == "scale" => 1.,
                    term => match term.and_then(|term| number_in(term, reading)) {
                        Some(factor) => factor,
                        None => return false,
                    },
                };
                if name == "zoom" {
                    self.zoom = Some(factor);
                } else {
                    self.scale = Some(factor);
                }
            }
            "list-style" | "list-style-type" => {
                // The shorthand's type, among its position and its picture.
                let named = terms.iter().find_map(|term| match term {
                    Term::Ident(word) => match word.as_str() {
                        "disc" => Some(ListType::Disc),
                        "circle" => Some(ListType::Circle),
                        "square" => Some(ListType::Square),
                        "decimal" => Some(ListType::Decimal),
                        "none" => Some(ListType::None),
                        _ => None,
                    },
                    _ => None,
                });
                self.list_style = Some(named != Some(ListType::None));
                self.list_type = named.or(self.list_type);
            }
            "color" => {
                let Some(colour) = one().and_then(|term| colour_of(term, reading)) else {
                    return false;
                };
                self.colour = Some(colour);
            }
            "font" => return self.font(terms, reading),
            "font-family" => {
                let Some(fonts) = families(terms) else {
                    return false;
                };
                self.fonts = Some(fonts);
            }
            "font-size" => {
                let Some(size) = one_length(reading) else {
                    return false;
                };
                self.font_size = Some(size);
            }
            "font-weight" => {
                let Some(weight) = one().and_then(weight) else {
                    return false;
                };
                self.weight = Some(weight);
            }
            "font-style" => self.italic = Some(ident() == Some("italic")),
            "line-height" => {
                self.line_height = Some(match one() {
                    Some(Term::Ident(normal)) if normal == "normal" => LineHeight::Normal,
                    Some(term) => match number_in(term, reading) {
                        Some(times) => LineHeight::Times(times),
                        None => match length(term, reading) {
                            Some(len) => LineHeight::Len(len),
                            None => return false,
                        },
                    },
                    None => return false,
                })
            }
            "letter-spacing" => {
                let Some(spacing) = (match ident() {
                    Some("normal") => Some(Len::Px(0.)),
                    _ => one_length(reading),
                }) else {
                    return false;
                };
                self.letter_spacing = Some(spacing);
            }
            "font-variant-numeric" => self.tabular = Some(ident() == Some("tabular-nums")),
            "font-kerning" => self.unkerned = Some(ident() == Some("none")),
            "text-decoration" | "text-decoration-line" => {
                // The shorthand says its line's colour and thickness too: `currentColor` and `auto` where it
                // doesn't write them, and how the line is broken up. A `wavy` one is drawn solid.
                let (mut colour, mut thickness) = (None, None);
                for term in terms {
                    match term {
                        Term::Ident(word)
                            if matches!(
                                word.as_str(),
                                "none"
                                    | "underline"
                                    | "overline"
                                    | "line-through"
                                    | "solid"
                                    | "double"
                                    | "dotted"
                                    | "dashed"
                                    | "wavy"
                                    | "auto"
                                    | "from-font"
                            ) || word.eq_ignore_ascii_case(CURRENT) => {}
                        term => match (colour_of(term, reading), length(term, reading)) {
                            (Some(read), _) => colour = Some(read),
                            (None, Some(read)) => thickness = Some(read),
                            (None, None) => return false,
                        },
                    }
                }
                if name == "text-decoration" {
                    self.decoration_colour = Some(colour);
                    self.decoration_thickness = Some(thickness);
                    // `auto` is a thickness here, and a whole line is `solid`'s, or no style's.
                    self.decoration_line = Some(terms.iter().find_map(line_of).unwrap_or_default());
                } else if colour.is_some() || thickness.is_some() {
                    return false;
                }
                self.line_through = Some(
                    terms
                        .iter()
                        .any(|term| *term == Term::Ident("line-through".into())),
                );
                self.underline = Some(
                    terms
                        .iter()
                        .any(|term| *term == Term::Ident("underline".into())),
                );
            }
            "text-decoration-color" => {
                self.decoration_colour = Some(match one() {
                    Some(Term::Ident(word)) if word.eq_ignore_ascii_case(CURRENT) => None,
                    Some(term) => match colour_of(term, reading) {
                        Some(colour) => Some(colour),
                        None => return false,
                    },
                    None => return false,
                });
            }
            "text-decoration-thickness" | "text-underline-offset" => {
                let read = match ident() {
                    Some("auto" | "from-font") => None,
                    _ => match one_length(reading) {
                        // A share is of the font's size.
                        Some(Len::Percent(share)) => Some(Len::Em(share)),
                        Some(len) => Some(len),
                        None => return false,
                    },
                };
                match name {
                    "text-underline-offset" => self.underline_offset = Some(read),
                    _ => self.decoration_thickness = Some(read),
                }
            }
            "text-transform" => {
                self.case = Some(match ident() {
                    Some("uppercase") => Some(Case::Upper),
                    Some("lowercase") => Some(Case::Lower),
                    Some("capitalize") => Some(Case::Capitalize),
                    Some("none") => None,
                    _ => return false,
                })
            }
            // The shorthand sets its mode, `wrap` unless it says `nowrap`, beside its style, which is the inline
            // formatting context's ([`Css::text_wrap`]).
            "text-wrap" => {
                self.nowrap = Some(
                    terms
                        .iter()
                        .any(|term| matches!(term, Term::Ident(word) if word == "nowrap")),
                )
            }
            "white-space" | "text-wrap-mode" => {
                self.nowrap = Some(matches!(ident(), Some("nowrap" | "pre")));
            }
            "text-align" => {
                self.text_left = ident() == Some("left");
                self.text_align = Some(match ident() {
                    Some("left" | "start") => TextAlign::Left,
                    Some("center") => TextAlign::Center,
                    Some("right" | "end") => TextAlign::Right,
                    _ => return false,
                })
            }
            "text-overflow" => self.ellipsis = Some(ident() == Some("ellipsis")),
            "box-decoration-break" | "-webkit-box-decoration-break" => {
                self.decoration_clone = Some(ident() == Some("clone"))
            }
            "-webkit-line-clamp" | "line-clamp" => {
                let Some(lines) = one().and_then(number) else {
                    return false;
                };
                self.line_clamp = Some(lines as usize);
            }
            "scrollbar-width" => {
                self.scrollbar_size = Some(match ident() {
                    Some("auto") => ScrollbarSize::Auto,
                    Some("thin") => ScrollbarSize::Thin,
                    Some("none") => ScrollbarSize::None,
                    _ => return false,
                })
            }
            "scrollbar-color" => {
                self.scrollbar_color = match terms {
                    [Term::Ident(auto)] if auto == "auto" => None,
                    [thumb, track] => {
                        let (Some(thumb), Some(track)) =
                            (colour_of(thumb, reading), colour_of(track, reading))
                        else {
                            return false;
                        };
                        Some(ScrollbarColor { thumb, track })
                    }
                    _ => return false,
                }
            }
            "scrollbar-gutter" => {
                let both = (terms.iter())
                    .any(|term| matches!(term, Term::Ident(word) if word == "both-edges"));
                self.scrollbar_gutter = Some(match ident() {
                    Some("stable") => ScrollbarGutter::Stable,
                    _ if both => ScrollbarGutter::StableBothEdges,
                    Some("auto") => ScrollbarGutter::Auto,
                    _ => return false,
                })
            }
            "will-change" => {
                self.extra.whole = (terms.iter())
                    .any(|term| matches!(term, Term::Ident(what) if what == "transform"));
            }
            // What changes nothing the gallery draws: a container's queries are its parts' measured widths, and the
            // pointer and selection aren't shown.
            "container-type"
            | "container-name"
            | "container"
            | "cursor"
            | "-webkit-box-orient"
            | "pointer-events"
            | "contain"
            | "font-feature-settings"
            | "-webkit-font-smoothing"
            | "text-rendering"
            | "outline"
            | "vertical-align"
            | "word-break"
            | "overflow-wrap"
            | "fill"
            | "stroke"
            // What a native window has no part in, or does its own way.
            | "-moz-osx-font-smoothing"
            | "text-size-adjust"
            | "color-scheme"
            | "appearance"
            | "touch-action"
            | "-webkit-tap-highlight-color"
            // The legacy clip of what is hidden from the eye alone, which its size and its overflow already hide.
            | "clip" => {}
            "unicode-bidi" => {
                self.plaintext = ident() == Some("plaintext");
                return self.plaintext;
            }
            _ => return false,
        }
        true
    }

    /// The `font` shorthand: `[italic] [weight] size[/line-height] family`.
    fn font(&mut self, terms: &[Term], reading: &Reading) -> bool {
        let mut at = 0;
        let mut weight_set = None;
        let mut italic = false;
        while let Some(term) = terms.get(at) {
            match term {
                Term::Ident(style) if style == "italic" || style == "oblique" => italic = true,
                Term::Ident(normal) if normal == "normal" => {}
                Term::Number(_) | Term::Ident(_)
                    if weight(term).is_some() && weight_set.is_none() =>
                {
                    weight_set = weight(term)
                }
                _ => break,
            }
            at += 1;
        }
        let Some(size) = terms.get(at).and_then(|term| length(term, reading)) else {
            return false;
        };
        at += 1;
        let mut line = None;
        if terms.get(at) == Some(&Term::Slash) {
            let Some(term) = terms.get(at + 1) else {
                return false;
            };
            line = Some(match number(term) {
                Some(times) => LineHeight::Times(times),
                None => match length(term, reading) {
                    Some(len) => LineHeight::Len(len),
                    None => return false,
                },
            });
            at += 2;
        }
        let Some(fonts) = families(&terms[at..]) else {
            return false;
        };
        // As in CSS, the shorthand sets each of its longhands, to its initial value where it doesn't say.
        self.weight = Some(weight_set.unwrap_or(400.));
        self.italic = Some(italic);
        self.font_size = Some(size);
        self.line_height = Some(line.unwrap_or(LineHeight::Normal));
        self.fonts = Some(fonts);
        true
    }

    /// Whether it draws a box of its own a run of text can't carry: padding, a border, a background, a size.
    pub fn boxed(&self) -> bool {
        self.padding.iter().any(Option::is_some)
            || self
                .border
                .iter()
                .any(|width| width.is_some_and(|width| width > 0.))
            || self.background.is_some()
            || self.shadows.is_some()
            || self.backdrop.is_some()
            || self.width.is_some()
            || self.height.is_some()
            || self.radius.iter().any(Option::is_some)
            || self.margin.iter().any(Option::is_some)
            || self.position.is_some()
            || self
                .display
                .is_some_and(|display| display != Display::Inline)
            || self.zoom.is_some()
            || self.scale.is_some()
            || self.opacity.is_some()
    }

    /// The element's own font size in px, its parent's being `parent`.
    pub fn font_px(&self, parent: f32) -> f32 {
        match self.font_size {
            Some(Len::Px(px)) => px,
            Some(Len::Em(times)) => times * parent,
            Some(Len::Percent(share)) => share * parent,
            _ => parent,
        }
    }

    /// Whether a length of it counts line heights, and so needs [`Css::settle`].
    pub fn counts_lines(&self) -> bool {
        self.lens().any(|len| matches!(len, Len::Lh { .. }))
    }

    /// Every length of its box.
    fn lens(&self) -> impl Iterator<Item = &Len> {
        let Css {
            inset,
            width,
            height,
            min_width,
            min_height,
            max_width,
            max_height,
            margin,
            padding,
            basis,
            row_gap,
            column_gap,
            ..
        } = self;
        inset
            .iter()
            .chain(margin)
            .chain(padding)
            .chain([
                width, height, min_width, min_height, max_width, max_height, basis, row_gap,
                column_gap,
            ])
            .flatten()
    }

    /// Whether a length of it counts advances of "0" (`4ch`), and so needs [`Css::settle_zeros`].
    pub fn counts_zeros(&self) -> bool {
        (self.lens().chain(&self.text_indent)).any(|len| matches!(len, Len::Ch(_)))
    }

    /// Every length of its box, to settle.
    fn lens_mut(&mut self) -> impl Iterator<Item = &mut Len> {
        let Css {
            inset,
            width,
            height,
            min_width,
            min_height,
            max_width,
            max_height,
            margin,
            padding,
            basis,
            row_gap,
            column_gap,
            ..
        } = self;
        inset
            .iter_mut()
            .chain(margin)
            .chain(padding)
            .chain([
                width, height, min_width, min_height, max_width, max_height, basis, row_gap,
                column_gap,
            ])
            .flatten()
    }

    /// Its lengths that count line heights (`1lh`), as px now the line height is known.
    pub fn settle(&mut self, line_height: f32) {
        for len in self.lens_mut() {
            if let Len::Lh { px, lh } = *len {
                *len = Len::Px(px + lh * line_height);
            }
        }
    }

    /// Its lengths that count advances of "0" (`4ch`), and its `text-indent`, as px now `zero`, the advance of "0" in
    /// the element's font at its size, is known.
    pub fn settle_zeros(&mut self, zero: f32) {
        let mut indent = self.text_indent;
        for len in self.lens_mut().chain(&mut indent) {
            if let Len::Ch(zeros) = *len {
                *len = Len::Px(zeros * zero);
            }
        }
        self.text_indent = indent;
    }

    /// Sets its box on `div`, `em` being its own font size: everything but how it lays out what it holds, which
    /// [`crate::tree::html`] decides.
    pub fn apply_box<E: Styled>(&self, mut div: E, em: f32) -> E {
        let style = div.style();
        if let Some(position) = self.position {
            style.position = Some(position);
        }
        // Of a box that sticks, they say how far it is kept in, not where it is laid out; of one said to be in its place
        // (`position: static`, where a wider layout has it stick), nothing.
        let [top, right, bottom, left] = match (self.extra.sticky, self.extra.positioned) {
            (Some(true), _) | (_, Some(false)) => [None; 4],
            _ => self.inset,
        };
        let inset = &mut style.inset;
        for (slot, len) in [
            (&mut inset.top, top),
            (&mut inset.right, right),
            (&mut inset.bottom, bottom),
            (&mut inset.left, left),
        ] {
            if let Some(len) = len {
                *slot = Some(len.length(em));
            }
        }
        if let Some(width) = self.width {
            style.size.width = Some(width.length(em));
        }
        if let Some(height) = self.height {
            style.size.height = Some(height.length(em));
        }
        for (slot, len) in [
            (&mut style.min_size.width, self.min_width),
            (&mut style.min_size.height, self.min_height),
            (&mut style.max_size.width, self.max_width),
            (&mut style.max_size.height, self.max_height),
        ] {
            if let Some(len) = len {
                *slot = Some(len.length(em));
            }
        }
        // A size of `min()`, `max()` or `clamp()` of a share and lengths: the share as the size, and the lengths as
        // the least and the most it is, under the `max-` and over the `min-` it declares beside them, as CSS clamps
        // the size it comes to.
        for (size, least_slot, most_slot, declared) in [
            (
                self.width,
                &mut style.min_size.width,
                &mut style.max_size.width,
                (self.min_width, self.max_width),
            ),
            (
                self.height,
                &mut style.min_size.height,
                &mut style.max_size.height,
                (self.min_height, self.max_height),
            ),
        ] {
            let (least, most) = match size {
                Some(Len::AtMost(most, _)) => (None, Some(most)),
                Some(Len::AtLeast(least, _)) => (Some(least), None),
                Some(Len::Clamped { least, most, .. }) => (Some(least), Some(most)),
                _ => continue,
            };
            // A `max-` or `min-` that is a share stands alone: GPUI's length is one or the other.
            let over = declared.0.map(|len| len.px(em));
            let under = declared.1.map(|len| len.px(em));
            if let (Some(most), Some(under)) = (most, under.unwrap_or(Some(f32::INFINITY))) {
                *most_slot = Some(px(most.min(under)).into());
            }
            if let (Some(least), Some(over)) = (least, over.unwrap_or(Some(0.))) {
                let least = least.min(under.flatten().unwrap_or(f32::INFINITY));
                *least_slot = Some(px(least.max(over)).into());
            }
        }
        let [top, right, bottom, left] = self.margin;
        let margin = &mut style.margin;
        for (slot, len) in [
            (&mut margin.top, top),
            (&mut margin.right, right),
            (&mut margin.bottom, bottom),
            (&mut margin.left, left),
        ] {
            if let Some(len) = len {
                *slot = Some(len.length(em));
            }
        }
        let [top, right, bottom, left] = self.padding;
        let padding = &mut style.padding;
        for (slot, len) in [
            (&mut padding.top, top),
            (&mut padding.right, right),
            (&mut padding.bottom, bottom),
            (&mut padding.left, left),
        ] {
            if let Some(len) = len {
                *slot = Some(len.definite(em));
            }
        }
        let [top, right, bottom, left] = self.border;
        let border = &mut style.border_widths;
        for (slot, width) in [
            (&mut border.top, top),
            (&mut border.right, right),
            (&mut border.bottom, bottom),
            (&mut border.left, left),
        ] {
            if let Some(width) = width {
                *slot = Some(AbsoluteLength::Pixels(px(width)));
            }
        }
        if let Some(colour) = self.border_colour {
            style.border_color = Some(colour);
        }
        if let Some(line) = self.border_line {
            style.border_style = Some(line);
        }
        // A percentage radius is a share of the box as it is drawn, its border box, whatever sizes it: its width,
        // its insets, what it holds (vendor patch 0015). A length takes the corner back from a share set before it.
        let [top_left, top_right, bottom_right, bottom_left] = self.radius;
        let (corners, shares) = (&mut style.corner_radii, &mut style.corner_shares);
        for (slot, share, len) in [
            (&mut corners.top_left, &mut shares.top_left, top_left),
            (&mut corners.top_right, &mut shares.top_right, top_right),
            (
                &mut corners.bottom_right,
                &mut shares.bottom_right,
                bottom_right,
            ),
            (
                &mut corners.bottom_left,
                &mut shares.bottom_left,
                bottom_left,
            ),
        ] {
            match len {
                Some(Len::Percent(of)) => *share = Some(Some(of)),
                Some(len) => {
                    if let Some(radius) = len.px(em) {
                        *slot = Some(AbsoluteLength::Pixels(px(radius)));
                        *share = Some(None);
                    }
                }
                None => {}
            }
        }
        match &self.background {
            Some(Paint::Colour(colour)) => style.background = Some((*colour).into()),
            None => {}
        }
        if let Some(shadows) = &self.shadows {
            style.box_shadow = Some(back_to_front(shadows));
        }
        if let Some(backdrop) = self.backdrop {
            style.backdrop = Some(backdrop);
        }
        if let Some(opacity) = self.opacity {
            style.opacity = Some(opacity);
        }
        if let Some((x, y)) = self.overflows() {
            style.overflow.x = Some(x);
            style.overflow.y = Some(y);
        }
        if self.scrollbar_size.is_some() {
            style.scrollbar_size = self.scrollbar_size;
        }
        if self.scrollbar_color.is_some() {
            style.scrollbar_color = self.scrollbar_color;
        }
        if self.scrollbar_gutter.is_some() {
            style.scrollbar_gutter = self.scrollbar_gutter;
        }
        let clear = self
            .extra
            .scroll_padding
            .map(|by| by.map(|by| px(by).into()));
        let at = &mut style.scroll_padding;
        for (edge, by) in [&mut at.top, &mut at.right, &mut at.bottom, &mut at.left]
            .into_iter()
            .zip(clear)
        {
            if by.is_some() {
                *edge = by;
            }
        }
        if let Some(grow) = self.grow {
            style.flex_grow = Some(grow);
        }
        if let Some(shrink) = self.shrink {
            style.flex_shrink = Some(shrink);
        }
        if let Some(basis) = self.basis {
            style.flex_basis = Some(basis.length(em));
        }
        if let Some(align) = self.align_self {
            style.align_self = Some(match align {
                Align::Start => gpui_kit::AlignSelf::FlexStart,
                Align::End => gpui_kit::AlignSelf::FlexEnd,
                Align::Center => gpui_kit::AlignSelf::Center,
                Align::Baseline => gpui_kit::AlignSelf::Baseline,
                _ => gpui_kit::AlignSelf::Stretch,
            });
        }
        div = self.apply_text(div, em);
        div
    }

    /// `overflow`, each way, as it computes: `visible` beside a way that hides or scrolls is `auto`, which scrolls
    /// what overflows (css-overflow-3, 3.1). `None` where neither is said.
    pub fn overflows(&self) -> Option<(Overflow, Overflow)> {
        let contains = |way: Overflow| matches!(way, Overflow::Hidden | Overflow::Scroll);
        self.overflow.map(|ways| match ways {
            (Overflow::Visible, y) if contains(y) => (Overflow::Scroll, y),
            (x, Overflow::Visible) if contains(x) => (x, Overflow::Scroll),
            ways => ways,
        })
    }

    /// Whether it is a scroll container, which `hidden` makes one too and `clip` doesn't.
    pub fn scrolls_inside(&self) -> bool {
        let contains = |way| matches!(way, Overflow::Hidden | Overflow::Scroll);
        (self.overflows()).is_some_and(|(x, y)| contains(x) || contains(y))
    }

    /// The line under its words, of a font `em` px, `offset` being its `text-underline-offset` in px, its own or
    /// the one it inherits (`None` for `auto`): as thick and as far under the baseline as Chromium draws it, in
    /// whole device pixels ([`drawn_at`]).
    ///
    /// Its thickness is the length rounded, or a tenth of the font's size (`TextDecorationThickness::Resolve`),
    /// never under a pixel, and what is painted of it rounded down (`RoundDownThickness`,
    /// decoration_line_painter.cc). Its top is the offset rounded under the baseline; with no offset said, a gap
    /// of half its thickness, rounded up, and a pixel at least (`ComputeUnderlineOffsetAuto`,
    /// text_decoration_offset.cc).
    pub fn underlined(&self, em: f32, offset: Option<f32>) -> gpui_kit::UnderlineStyle {
        let scale = DEVICE.get();
        let thickness = match self
            .decoration_thickness
            .flatten()
            .and_then(|len| len.px(em))
        {
            Some(length) => (length * scale).round(),
            None => em * scale / 10.,
        }
        .max(1.);
        let below = match offset {
            Some(offset) => (offset * scale).round(),
            None => (thickness / 2.).ceil().max(1.),
        };
        gpui_kit::UnderlineStyle {
            thickness: px(thickness.floor() / scale),
            color: self.decoration_colour.flatten(),
            wavy: false,
            line: self.decoration_line.unwrap_or_default(),
            offset: Some(px(below / scale)),
        }
    }

    /// Sets what its text inherits on `div`, `em` being its own font size.
    pub fn apply_text<E: Styled>(&self, mut div: E, em: f32) -> E {
        if let Some(colour) = self.colour {
            div = div.text_color(colour);
        }
        if let Some(fonts) = &self.fonts
            && let Some((first, rest)) = fonts.split_first()
        {
            let text = div.text_style();
            text.font_family = Some(first.clone());
            text.font_fallbacks = Some(gpui_kit::FontFallbacks::from_fonts(
                rest.iter().map(ToString::to_string).collect(),
            ));
        }
        if self.font_size.is_some() {
            div = div.text_size(px(em));
        }
        if let Some(weight) = self.weight {
            div = div.font_weight(FontWeight(weight));
        }
        if let Some(wrap) = self.overflow_wrap {
            div.text_style().overflow_wrap = Some(wrap);
        }
        if let Some(italic) = self.italic {
            div.text_style().font_style = Some(if italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            });
        }
        match self.line_height {
            Some(LineHeight::Normal) => div.text_style().line_height = Some(line_height_normal()),
            Some(LineHeight::Times(times)) => div.text_style().line_height = Some(relative(times)),
            Some(LineHeight::Len(len)) => {
                div.text_style().line_height = Some(match len {
                    // A percentage is of the font's size.
                    Len::Percent(share) => relative(share),
                    _ => len
                        .px(em)
                        .map_or(line_height_normal(), |line| px(line).into()),
                })
            }
            None => {}
        }
        match self.letter_spacing {
            Some(Len::Em(times)) => div = div.letter_spacing_em(times),
            Some(Len::Px(spacing)) => div = div.letter_spacing(px(spacing)),
            _ => {}
        }
        // Letters set apart aren't joined; where a module takes the root's spacing off, they are again.
        let together = matches!(self.letter_spacing, Some(Len::Em(0.) | Len::Px(0.)));
        let unkerned = self.unkerned == Some(true);
        if self.tabular == Some(true) || together || unkerned {
            let mut features = crate::fonts::features(!together, self.tabular == Some(true));
            if unkerned {
                std::sync::Arc::make_mut(&mut features.0).push(("kern".to_owned(), 0));
            }
            div = div.font_features(features);
        }
        if let Some(underline) = self.underline {
            let offset = self.underline_offset.flatten().and_then(|len| len.px(em));
            div.text_style().underline = underline.then(|| self.underlined(em, offset));
        }
        if let Some(through) = self.line_through {
            // A tenth of the font's size, as Chromium's `auto` thickness is, and never under a pixel.
            let scale = DEVICE.get();
            let thickness = match self
                .decoration_thickness
                .flatten()
                .and_then(|len| len.px(em))
            {
                Some(length) => (length * scale).round(),
                None => em * scale / 10.,
            }
            .max(1.);
            div.text_style().strikethrough = through.then(|| gpui_kit::StrikethroughStyle {
                // GPUI lets go of a part of a device pixel, and strikes by the whole of it.
                thickness: px(thickness / scale),
                color: self.decoration_colour.flatten(),
            });
        }
        if let Some(nowrap) = self.nowrap {
            div.text_style().white_space = Some(if nowrap {
                gpui_kit::WhiteSpace::Nowrap
            } else {
                gpui_kit::WhiteSpace::Normal
            });
        }
        if let Some(align) = self.text_align {
            div.text_style().text_align = Some(align);
        }
        if self.ellipsis == Some(true) {
            div.text_style().text_overflow = Some(TextOverflow::Truncate("…".into()));
        }
        if let Some(lines) = self.line_clamp
            && self.display == Some(Display::WebkitBox)
        {
            div = div.line_clamp(lines);
            div.text_style().text_overflow = Some(TextOverflow::Truncate("…".into()));
        }
        div
    }
}

/// A CSS length (`640px`, `100vw`, `var(--measure)`) in px, where it is one without a box to be relative to.
pub fn px_of(value: &str, reading: &Reading) -> Option<f32> {
    match expand(terms(value), reading, 0)?.as_slice() {
        [one] => length(one, reading)?.px(13.),
        _ => None,
    }
}

/// A CSS colour (`#5b4bd6`, `rgba(…)`, `color-mix(in oklab, …, var(--n-1))`) as `theme` has its tokens, where it is
/// one that asks nothing of an element.
pub fn colour_in(value: &str, theme: &'static tokens::Theme) -> Option<tokens::Rgba> {
    let reading = Reading {
        theme,
        var: &|_| None,
        viewport: (0., 0.),
    };
    match expand(terms(value), &reading, 0)?.as_slice() {
        [one] => {
            let read = gpui_kit::Rgba::from(colour_of(one, &reading)?);
            Some(tokens::Rgba::new(read.r, read.g, read.b, read.a))
        }
        _ => None,
    }
}

/// React's style key as CSS names it: `paddingTop` is `padding-top`, `WebkitLineClamp` `-webkit-line-clamp`.
pub fn kebab(key: &str) -> String {
    if key.starts_with("--") {
        return key.to_owned();
    }
    let mut name = String::with_capacity(key.len() + 4);
    for letter in key.chars() {
        if letter.is_ascii_uppercase() {
            name.push('-');
            name.push(letter.to_ascii_lowercase());
        } else {
            name.push(letter);
        }
    }
    if key.starts_with("ms") && key[2..].starts_with(|letter: char| letter.is_ascii_uppercase()) {
        name.insert(0, '-');
    }
    name
}

/// The corner a radius of its own rounds, from the top left round to the bottom left: the app's lines run from left to
/// right, so where a line starts is its left.
fn corner(name: &str) -> Option<usize> {
    Some(match name {
        "border-top-left-radius" | "border-start-start-radius" => 0,
        "border-top-right-radius" | "border-start-end-radius" => 1,
        "border-bottom-right-radius" | "border-end-end-radius" => 2,
        "border-bottom-left-radius" | "border-end-start-radius" => 3,
        _ => return None,
    })
}

/// The properties React writes a bare number for as itself, not in px.
pub fn unitless(name: &str) -> bool {
    matches!(
        name,
        "opacity"
            | "z-index"
            | "flex"
            | "flex-grow"
            | "flex-shrink"
            | "font-weight"
            | "line-height"
            | "zoom"
            | "scale"
            | "-webkit-line-clamp"
            | "line-clamp"
            | "order"
            | "aspect-ratio"
            | "grid-row"
            | "grid-column"
            | "fill-opacity"
            | "stroke-opacity"
            | "tab-size"
    )
}

/// A value split into its terms, at the top level.
fn terms(value: &str) -> Vec<Term> {
    let mut found = Vec::new();
    let chars: Vec<char> = value.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        let letter = chars[at];
        if letter.is_whitespace() {
            at += 1;
            continue;
        }
        if letter == ',' {
            found.push(Term::Comma);
            at += 1;
            continue;
        }
        if letter == '/' {
            found.push(Term::Slash);
            at += 1;
            continue;
        }
        if letter == '"' || letter == '\'' {
            let (said, end) = quoted(&chars, at + 1, letter);
            found.push(Term::Quoted(said));
            at = end;
            continue;
        }
        // A word, a number or a function, to the next space, comma or slash outside brackets.
        let start = at;
        let mut depth = 0;
        while at < chars.len() {
            match chars[at] {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' | '/' if depth == 0 => break,
                other if other.is_whitespace() && depth == 0 => break,
                _ => {}
            }
            at += 1;
        }
        let word: String = chars[start..at].iter().collect();
        found.push(term(&word));
    }
    found
}

/// The string that starts at `at` and ends at `quote`, its escapes read (`'\\2212'` is a minus sign: up to six
/// hexadecimal digits, and a space that ends them; any other character after a backslash, itself), and where what
/// follows it starts.
fn quoted(chars: &[char], mut at: usize, quote: char) -> (String, usize) {
    let mut said = String::new();
    while let Some(letter) = chars.get(at).copied() {
        at += 1;
        if letter == quote {
            break;
        }
        if letter != '\\' {
            said.push(letter);
            continue;
        }
        let digits: String = chars[at..]
            .iter()
            .take(6)
            .take_while(|digit| digit.is_ascii_hexdigit())
            .collect();
        if digits.is_empty() {
            said.extend(chars.get(at));
            at += 1;
            continue;
        }
        at += digits.len();
        if chars.get(at).is_some_and(|after| after.is_whitespace()) {
            at += 1;
        }
        let code = u32::from_str_radix(&digits, 16).ok();
        said.push(code.and_then(char::from_u32).unwrap_or('\u{fffd}'));
    }
    (said, at)
}

fn term(word: &str) -> Term {
    if let Some(open) = word.find('(')
        && word.ends_with(')')
    {
        return Term::Function(
            word[..open].to_ascii_lowercase(),
            word[open + 1..word.len() - 1].to_owned(),
        );
    }
    if let Some(hash) = word.strip_prefix('#') {
        return Term::Hash(hash.to_owned());
    }
    let digits = word
        .char_indices()
        .take_while(|(at, letter)| {
            letter.is_ascii_digit()
                || *letter == '.'
                || (*at == 0 && (*letter == '-' || *letter == '+'))
        })
        .count();
    let (number, unit) = word.split_at(digits);
    match number.parse::<f32>() {
        Ok(number) if unit.is_empty() => Term::Number(number),
        Ok(number) if unit == "%" => Term::Percent(number),
        Ok(number) if unit.chars().all(|letter| letter.is_ascii_alphabetic()) => {
            Term::Dimension(number, unit.to_ascii_lowercase())
        }
        _ => Term::Ident(word.to_ascii_lowercase()),
    }
}

/// Terms with each `var()` put in: a custom property set above, as its own terms, or a token of the theme; `None`
/// where one is neither and has no fallback.
fn expand(terms: Vec<Term>, reading: &Reading, depth: usize) -> Option<Vec<Term>> {
    if depth > 8 {
        return None;
    }
    let mut expanded = Vec::with_capacity(terms.len());
    for term in terms {
        match term {
            Term::Function(name, inner) if name == "var" => {
                let (variable, fallback) = match inner.split_once(',') {
                    Some((variable, fallback)) => (variable.trim(), Some(fallback.trim())),
                    None => (inner.trim(), None),
                };
                let own = (reading.var)(variable);
                // A token of the theme's, where nothing of its name is set above; a guaranteed-invalid property
                // takes its fallback.
                let token = match own {
                    None => reading.theme.get(variable),
                    Some(_) => None,
                };
                match (own, token) {
                    (Some(own), _) if &*own != INVALID => {
                        expanded.extend(expand(self::terms(&own), reading, depth + 1)?);
                    }
                    (_, Some(token)) => expanded.push(Term::Token(token)),
                    _ => expanded.extend(expand(self::terms(fallback?), reading, depth + 1)?),
                }
            }
            Term::Function(name, inner) if name == TOKEN => {
                expanded.push(Term::Token(reading.theme.get(inner.trim())?));
            }
            other => expanded.push(other),
        }
    }
    Some(expanded)
}

/// A number without a unit, as a token too, where it reads no custom property.
fn number(term: &Term) -> Option<f32> {
    // Its lengths read with no viewport and no custom property: a number's `calc()` is of numbers.
    let none = |_: &str| None;
    number_in(
        term,
        &Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (0., 0.),
        },
    )
}

/// A number without a unit, as a token too: a `calc()` of numbers reads its `var()`s through `reading`, as
/// `calc(0.35 + var(--l, 0) * 0.65)` does.
fn number_in(term: &Term, reading: &Reading) -> Option<f32> {
    match term {
        Term::Number(number) => Some(*number),
        Term::Token(Token::Number(number)) => Some(*number),
        Term::Function(name, inner) if name == "calc" => calc::calc_number(inner, reading),
        _ => None,
    }
}

/// The window's size, where a style goes by it.
pub(super) fn viewport_read(viewport: (f32, f32)) -> (f32, f32) {
    VIEWPORT_READ.set(true);
    viewport
}

/// What `reads` gives, and whether it went by the window's size: what it styles is then another as the window is resized, and
/// nothing else is.
pub(super) fn by_viewport<R>(reads: impl FnOnce() -> R) -> (R, bool) {
    let around = VIEWPORT_READ.replace(false);
    let read = reads();
    let by_it = VIEWPORT_READ.replace(around);
    (read, by_it)
}

fn length(term: &Term, reading: &Reading) -> Option<Len> {
    let viewport = || viewport_read(reading.viewport);
    // A container's size, asked only where a unit is a share of it: the viewport's where nothing says one
    // (css-contain-3, 6: "the small viewport size for that axis").
    let container = || {
        let said = (reading.var)(CONTAINER)?;
        let (across, down) = said.split_once(' ')?;
        Some((across.parse::<f32>().ok()?, down.parse::<f32>().ok()?))
    };
    Some(match term {
        Term::Number(zero) if *zero == 0. => Len::Px(0.),
        Term::Dimension(number, unit) => match unit.as_str() {
            "px" => Len::Px(*number),
            "em" => Len::Em(*number),
            "rem" => Len::Px(number * 16.),
            "vw" => Len::Px(number * viewport().0 / 100.),
            "vh" => Len::Px(number * viewport().1 / 100.),
            "vmin" => {
                let (width, height) = viewport();
                Len::Px(number * width.min(height) / 100.)
            }
            "vmax" => {
                let (width, height) = viewport();
                Len::Px(number * width.max(height) / 100.)
            }
            // The kit writes across the page: its inline size is its width.
            "cqw" | "cqi" | "cqh" | "cqb" | "cqmin" | "cqmax" => {
                let (across, down) = container().unwrap_or_else(viewport);
                let of = match unit.as_str() {
                    "cqw" | "cqi" => across,
                    "cqh" | "cqb" => down,
                    "cqmin" => across.min(down),
                    _ => across.max(down),
                };
                Len::Px(number * of / 100.)
            }
            "lh" => Len::Lh {
                px: 0.,
                lh: *number,
            },
            "ch" => Len::Ch(*number),
            _ => return None,
        },
        Term::Percent(share) => Len::Percent(share / 100.),
        Term::Ident(auto) if auto == "auto" => Len::Auto,
        Term::Token(Token::Length(px)) => Len::Px(*px),
        Term::Token(Token::Percent(share)) => Len::Percent(*share),
        Term::Token(Token::Clamp(clamp)) => Len::Px(clamp.at(viewport().0)),
        Term::Token(Token::Number(zero)) if *zero == 0. => Len::Px(0.),
        Term::Function(name, inner) => return function_length(name, inner, reading),
        _ => return None,
    })
}

/// `calc()`, `min()`, `max()` and `clamp()` of lengths, where what they come to can be said as one length.
fn function_length(name: &str, inner: &str, reading: &Reading) -> Option<Len> {
    let terms = expand(terms(inner), reading, 0)?;
    match name {
        "calc" => calc::calc(inner, reading),
        "min" | "max" | "clamp" => {
            let lens: Option<Vec<Len>> = terms
                .split(|term| *term == Term::Comma)
                .map(|part| match part {
                    [one] => length(one, reading),
                    _ => None,
                })
                .collect();
            let lens = lens?;
            // Each as px, or as a share of the containing block; an em, which the font size isn't here for, as
            // neither.
            let part = |len: &Len| match *len {
                Len::Px(px) => Some((Some(px), None)),
                Len::Percent(share) => Some((None, Some(share))),
                _ => None,
            };
            let parts: Vec<(Option<f32>, Option<f32>)> =
                lens.iter().map(part).collect::<Option<_>>()?;
            let pxs = || parts.iter().filter_map(|(px, _)| *px);
            let shares = || parts.iter().filter_map(|(_, share)| *share);
            match name {
                // Shares are of the same length, so the least of them is the least share.
                "min" => match (pxs().reduce(f32::min), shares().reduce(f32::min)) {
                    (Some(most), Some(share)) => Some(Len::AtMost(most, share)),
                    (Some(px), None) => Some(Len::Px(px)),
                    (None, Some(share)) => Some(Len::Percent(share)),
                    (None, None) => None,
                },
                "max" => match (pxs().reduce(f32::max), shares().reduce(f32::max)) {
                    (Some(least), Some(share)) => Some(Len::AtLeast(least, share)),
                    (Some(px), None) => Some(Len::Px(px)),
                    (None, Some(share)) => Some(Len::Percent(share)),
                    (None, None) => None,
                },
                // `clamp(least, value, most)` is `max(least, min(value, most))`.
                _ => match parts.as_slice() {
                    [(Some(least), _), (Some(value), _), (Some(most), _)] => {
                        Some(Len::Px(value.min(*most).max(*least)))
                    }
                    [(Some(least), _), (Some(most), _), (_, Some(share))]
                    | [(Some(least), _), (_, Some(share)), (Some(most), _)] => Some(Len::Clamped {
                        least: *least,
                        share: *share,
                        most: *most,
                    }),
                    [(_, Some(share)), (Some(value), _), (Some(most), _)] => {
                        Some(Len::AtLeast(value.min(*most), *share))
                    }
                    _ => None,
                },
            }
        }
        _ => None,
    }
}

/// One to four lengths, as `margin` and `padding` take them, to the four sides.
fn sides(terms: &[Term], reading: &Reading) -> Option<[Len; 4]> {
    let lens: Option<Vec<Len>> = terms.iter().map(|term| length(term, reading)).collect();
    Some(match lens?.as_slice() {
        [all] => [*all; 4],
        [block, inline] => [*block, *inline, *block, *inline],
        [top, inline, bottom] => [*top, *inline, *bottom, *inline],
        [top, right, bottom, left] => [*top, *right, *bottom, *left],
        _ => return None,
    })
}

fn align(ident: &str) -> Option<Align> {
    Some(match ident {
        "start" | "flex-start" | "self-start" | "left" => Align::Start,
        "end" | "flex-end" | "self-end" | "right" => Align::End,
        "center" => Align::Center,
        "stretch" | "normal" => Align::Stretch,
        "baseline" | "first" => Align::Baseline,
        "space-between" => Align::SpaceBetween,
        "space-around" => Align::SpaceAround,
        "space-evenly" => Align::SpaceEvenly,
        _ => return None,
    })
}

fn weight(term: &Term) -> Option<f32> {
    match term {
        Term::Number(weight) if (1. ..=1000.).contains(weight) => Some(*weight),
        Term::Ident(bold) if bold == "bold" || bold == "bolder" => Some(700.),
        Term::Ident(normal) if normal == "normal" || normal == "lighter" => Some(400.),
        Term::Token(Token::Number(weight)) => Some(*weight),
        _ => None,
    }
}

/// A name in one of the tokens' stacks, `monospace` by the font it is here: no font has that name, and what the stack's own
/// lack would come from another. Its other generic names are left out as fonts nobody has, as what Inter lacks is the
/// system's to find.
pub fn stacked(name: &'static str) -> &'static str {
    match name {
        "monospace" => MONOSPACE,
        own => own,
    }
}

/// The font a browser takes here for a generic family a stack names, or the name as it is.
fn generic(name: &str) -> &str {
    match name {
        "sans-serif" => SANS_SERIF,
        "system-ui" | "-apple-system" => "Inter",
        "monospace" | "ui-monospace" => MONOSPACE,
        "serif" => "DejaVu Serif",
        own => own,
    }
}

/// What Chromium reads `sans-serif` as where the person chose nothing else: Arial's measures, whoever cut them.
/// `monospace`: what a browser sets code in where nothing names a family.
pub const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

const SANS_SERIF: &str = if cfg!(target_os = "macos") {
    "Helvetica"
} else if cfg!(target_os = "windows") {
    "Arial"
} else {
    "Liberation Sans"
};

/// A font stack: a token's, or names written out.
fn families(terms: &[Term]) -> Option<Rc<[SharedString]>> {
    if let [Term::Token(Token::Fonts(stack))] = terms {
        return Some(
            stack
                .iter()
                .map(|name| SharedString::new_static(stacked(name)))
                .collect(),
        );
    }
    let mut names = Vec::new();
    let mut name = String::new();
    for term in terms {
        match term {
            Term::Comma => {
                if !name.is_empty() {
                    names.push(SharedString::from(std::mem::take(&mut name)));
                }
            }
            Term::Quoted(own) => name.push_str(own),
            Term::Ident(own) => {
                if !name.is_empty() {
                    name.push(' ');
                }
                // As the stack names it: a generic family by the font a browser takes for it here.
                let _ = write!(name, "{}", generic(own));
            }
            Term::Token(Token::Fonts(stack)) => names.extend(
                stack
                    .iter()
                    .map(|name| SharedString::new_static(stacked(name))),
            ),
            _ => return None,
        }
    }
    if !name.is_empty() {
        names.push(name.into());
    }
    (!names.is_empty()).then(|| names.into())
}

/// Whether a colour is one `color-mix()` made, as the tokens mix one or as it is written here, and so not one of
/// CSS's legacy colours.
fn mixed_colour(term: &Term) -> bool {
    match term {
        Term::Token(Token::Colour(rgba)) => !rgba.legacy,
        Term::Function(name, _) => name == "color-mix",
        _ => false,
    }
}

/// How much of the element's own colour `color-mix(in srgb, currentColor <share>, transparent)` keeps.
fn thinned_current(term: &Term) -> Option<f32> {
    let Term::Function(name, inner) = term else {
        return None;
    };
    let parts = (name == "color-mix").then(|| terms(inner))?;
    match parts.as_slice() {
        [
            Term::Ident(within),
            Term::Ident(space),
            Term::Comma,
            Term::Ident(current),
            Term::Percent(share),
            Term::Comma,
            Term::Ident(none),
        ] if within == "in"
            && space == "srgb"
            && current.eq_ignore_ascii_case(CURRENT)
            && none == "transparent" =>
        {
            Some(share / 100.)
        }
        _ => None,
    }
}

/// A colour as CSS writes one, or a token's.
fn colour_of(term: &Term, reading: &Reading) -> Option<Hsla> {
    Some(match term {
        Term::Token(Token::Colour(rgba)) => colour(*rgba),
        Term::Hash(hex) => colour(hex_colour(hex)?),
        // The element's own colour, which whoever knows it says as the custom properties are said.
        Term::Ident(name) if name.eq_ignore_ascii_case(CURRENT) => {
            match terms(&(reading.var)(CURRENT)?).as_slice() {
                [current] => colour_of(current, reading)?,
                _ => return None,
            }
        }
        Term::Ident(name) => colour(match name.as_str() {
            "transparent" => tokens::Rgba::new(0., 0., 0., 0.),
            "white" => tokens::Rgba::hex(0xffffff),
            "black" => tokens::Rgba::hex(0x000000),
            "red" => tokens::Rgba::hex(0xff0000),
            "green" => tokens::Rgba::hex(0x008000),
            "blue" => tokens::Rgba::hex(0x0000ff),
            "gray" | "grey" => tokens::Rgba::hex(0x808080),
            _ => return None,
        }),
        Term::Function(name, inner) if name == "rgb" || name == "rgba" => {
            let parts: Vec<Term> = expand(terms(inner), reading, 0)?
                .into_iter()
                .filter(|term| !matches!(term, Term::Comma | Term::Slash))
                .collect();
            let share = |term: &Term| match term {
                Term::Number(alpha) | Term::Token(Token::Number(alpha)) => Some(*alpha),
                Term::Percent(share) => Some(share / 100.),
                Term::Token(Token::Percent(share)) => Some(*share),
                _ => None,
            };
            // `rgba(var(--channels), 0.5)`: a token of channels is an opaque colour.
            if let [Term::Token(Token::Colour(rgba)), rest @ ..] = parts.as_slice() {
                let alpha = match rest {
                    [] => 1.,
                    [alpha] => share(alpha)?,
                    _ => return None,
                };
                return Some(colour(tokens::Rgba::new(
                    rgba.r,
                    rgba.g,
                    rgba.b,
                    rgba.a * alpha,
                )));
            }
            let channel = |term: &Term| match term {
                Term::Number(value) => Some(value / 255.),
                Term::Percent(share) => Some(share / 100.),
                _ => None,
            };
            let alpha = match parts.get(3) {
                Some(alpha) => share(alpha)?,
                None => 1.,
            };
            colour(tokens::Rgba::new(
                channel(parts.first()?)?,
                channel(parts.get(1)?)?,
                channel(parts.get(2)?)?,
                alpha,
            ))
        }
        // `color-mix(in srgb, <colour> <share>, <colour> <share>)`, as CSS Color 5 mixes two colours in sRGB:
        // premultiplied, by shares that are brought to a whole, the result's alpha scaled where they come to less.
        Term::Function(name, inner) if name == "color-mix" => {
            let parts = expand(terms(inner), reading, 0)?;
            let mut items = parts.split(|term| *term == Term::Comma);
            let oklab = match items.next()? {
                [Term::Ident(within), Term::Ident(space)] if within == "in" && space == "srgb" => {
                    false
                }
                [Term::Ident(within), Term::Ident(space)] if within == "in" && space == "oklab" => {
                    true
                }
                _ => return None,
            };
            let read = |item: &[Term]| -> Option<(tokens::Rgba, Option<f32>)> {
                let mut found = None;
                let mut share = None;
                for term in item {
                    match term {
                        Term::Percent(percent) => share = Some(percent / 100.),
                        Term::Token(Token::Percent(percent)) => share = Some(*percent),
                        // A share worked out, `calc(13% * var(--glow-strength, 1))`.
                        Term::Function(name, _) if name == "calc" => match length(term, reading)? {
                            Len::Percent(of) => share = Some(of),
                            // None of it (`calc(0 * 100%)`), whatever the unit was.
                            Len::Px(0.) => share = Some(0.),
                            _ => return None,
                        },
                        term => found = Some(gpui_kit::Rgba::from(colour_of(term, reading)?)),
                    }
                }
                found.map(|rgba| (tokens::Rgba::new(rgba.r, rgba.g, rgba.b, rgba.a), share))
            };
            let (first, first_share) = read(items.next()?)?;
            let (second, second_share) = read(items.next()?)?;
            let (first_share, second_share) = match (first_share, second_share) {
                (Some(first), Some(second)) => (first, second),
                (Some(first), None) => (first, 1. - first),
                (None, Some(second)) => (1. - second, second),
                (None, None) => (0.5, 0.5),
            };
            let whole = first_share + second_share;
            if whole <= 0. {
                return None;
            }
            let (one, two) = (first_share / whole, second_share / whole);
            let alpha = first.a * one + second.a * two;
            if oklab {
                // In OKLab, premultiplied as in sRGB, and back to sRGB.
                let lab = |c: tokens::Rgba| to_oklab_f32([c.r, c.g, c.b]);
                let (a, b) = (lab(first), lab(second));
                let mix = |x: f32, y: f32| match alpha {
                    0. => 0.,
                    alpha => (x * first.a * one + y * second.a * two) / alpha,
                };
                let [r, g, bl] =
                    from_oklab_f32([mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]);
                return Some(colour(tokens::Rgba::new(r, g, bl, alpha * whole.min(1.))));
            }
            let mix = |a: f32, b: f32| match alpha {
                0. => 0.,
                alpha => (a * first.a * one + b * second.a * two) / alpha,
            };
            colour(tokens::Rgba::new(
                mix(first.r, second.r),
                mix(first.g, second.g),
                mix(first.b, second.b),
                alpha * whole.min(1.),
            ))
        }
        _ => return None,
    })
}

fn hex_colour(hex: &str) -> Option<tokens::Rgba> {
    let digits: Vec<u32> = hex
        .chars()
        .map(|digit| digit.to_digit(16))
        .collect::<Option<_>>()?;
    let (channels, double) = match digits.len() {
        3 | 4 => (digits.clone(), true),
        6 | 8 => (
            digits
                .chunks(2)
                .map(|pair| pair[0] * 16 + pair[1])
                .collect(),
            false,
        ),
        _ => return None,
    };
    let channel = |at: usize| {
        channels
            .get(at)
            .map(|value| if double { value * 17 } else { *value } as f32 / 255.)
    };
    Some(tokens::Rgba::new(
        channel(0)?,
        channel(1)?,
        channel(2)?,
        channel(3).unwrap_or(1.),
    ))
}

/// How a line of a border, an outline or an underline is broken up, where the term says: a `double` one is whole.
fn line_of(term: &Term) -> Option<BorderStyle> {
    let Term::Ident(word) = term else { return None };
    match word.as_str() {
        "solid" | "double" | "auto" => Some(BorderStyle::Solid),
        "dashed" => Some(BorderStyle::Dashed),
        "dotted" => Some(BorderStyle::Dotted),
        _ => None,
    }
}

/// `1px solid <colour>`, `0`, `none`: the width and any colour.
fn border(terms: &[Term], reading: &Reading) -> Option<(f32, Option<Hsla>)> {
    let mut width = 0.;
    let mut colour = None;
    let mut styled = false;
    for term in terms {
        match term {
            Term::Ident(style)
                if matches!(style.as_str(), "solid" | "dashed" | "dotted" | "double") =>
            {
                styled = true
            }
            Term::Ident(none) if none == "none" || none == "hidden" => return Some((0., None)),
            term => {
                if let Some(len) = length(term, reading) {
                    width = len.px(13.)?;
                } else {
                    colour = Some(colour_of(term, reading)?);
                }
            }
        }
    }
    // A width with no style draws nothing, as `border: 1px red` does.
    Some((if styled { width } else { 0. }, colour))
}

/// A `backdrop-filter`: a blur, and how saturated what is blurred is. `None` where it asks for a filter nothing draws.
#[expect(clippy::option_option, reason = "what isn't read, and `none`")]
fn backdrop(terms: &[Term], reading: &Reading) -> Option<Option<BackdropFilter>> {
    if matches!(terms, [Term::Ident(none)] if none == "none") {
        return Some(None);
    }
    let mut found = BackdropFilter {
        blur: px(0.),
        saturation: 1.,
    };
    for term in terms {
        match term {
            Term::Token(Token::Filters(filters)) => {
                for filter in *filters {
                    match filter {
                        Filter::Blur(blur) => found.blur = px(*blur),
                        Filter::Saturate(saturation) => found.saturation = *saturation,
                        Filter::Opacity(_) | Filter::DropShadow(_) => return None,
                    }
                }
            }
            Term::Function(name, inner) if name == "blur" => {
                let [blur]: [Term; 1] = self::terms(inner).try_into().ok()?;
                found.blur = px(length(&blur, reading)?.px(13.)?);
            }
            Term::Function(name, inner) if name == "saturate" => {
                let [saturation]: [Term; 1] = self::terms(inner).try_into().ok()?;
                found.saturation = match saturation {
                    Term::Percent(percent) => percent / 100.,
                    saturation => number_in(&saturation, reading)?,
                };
            }
            _ => return None,
        }
    }
    Some(Some(found))
}

/// A `box-shadow` list: tokens of shadows, or shadows written out.
/// CSS's `box-shadow` as GPUI paints a list: CSS has its first in front, and GPUI paints each over the one before it.
pub(super) fn back_to_front(shadows: &[BoxShadow]) -> Vec<BoxShadow> {
    shadows.iter().rev().cloned().collect()
}

fn shadows(terms: &[Term], reading: &Reading) -> Option<Vec<BoxShadow>> {
    if let [Term::Ident(none)] = terms
        && none == "none"
    {
        return Some(Vec::new());
    }
    let mut found = Vec::new();
    for layer in terms.split(|term| *term == Term::Comma) {
        if let [Term::Token(Token::Shadows(list))] = layer {
            found.extend(list.iter().map(|shadow| BoxShadow {
                color: colour(shadow.colour),
                offset: point(px(shadow.x), px(shadow.y)),
                blur_radius: px(shadow.sigma()),
                spread_radius: px(shadow.spread),
                inset: shadow.inset,
            }));
            continue;
        }
        let mut inset = false;
        let mut lengths = Vec::new();
        let mut shade = None;
        for term in layer {
            match term {
                Term::Ident(own) if own == "inset" => inset = true,
                term => {
                    if let Some(len) = length(term, reading) {
                        lengths.push(len.px(13.)?);
                    } else {
                        shade = Some(colour_of(term, reading)?);
                    }
                }
            }
        }
        if lengths.len() < 2 {
            return None;
        }
        let at = |index: usize| lengths.get(index).copied().unwrap_or(0.);
        found.push(BoxShadow {
            color: shade.unwrap_or_else(|| gpui_kit::black().opacity(1.)),
            offset: point(px(at(0)), px(at(1))),
            // CSS's blur radius is twice the deviation GPUI's shader takes (`althar_tokens::Shadow::sigma`).
            blur_radius: px(at(2) / 2.),
            spread_radius: px(at(3)),
            inset,
        });
    }
    Some(found)
}

/// How many times `repeat()` repeats: a whole number, a custom property's as well.
fn repeats(count: &[Term], reading: &Reading) -> Option<usize> {
    let [count] = count else {
        return None;
    };
    number_in(count, reading)
        .filter(|count| *count >= 1. && count.fract() == 0.)
        .map(|count| count as usize)
}

/// `grid-template-columns`' tracks, with `repeat(<n>, …)` written out.
fn tracks(terms: &[Term], reading: &Reading) -> Option<Vec<Track>> {
    let mut found = Vec::new();
    for term in terms {
        match term {
            Term::Function(name, inner) if name == "repeat" => {
                // Its comma is the first once what it holds is read: `var(--columns, 4)` has one of its own.
                let held = expand(self::terms(inner), reading, 0)?;
                let comma = held.iter().position(|term| matches!(term, Term::Comma))?;
                let count = repeats(&held[..comma], reading)?;
                let each = tracks(&held[comma + 1..], reading)?;
                for _ in 0..count {
                    found.extend(each.iter().copied());
                }
            }
            Term::Function(name, inner) if name == "minmax" => {
                let parts = expand(self::terms(inner), reading, 0)?;
                let [least, Term::Comma, most] = parts.as_slice() else {
                    return None;
                };
                let zero = length(least, reading) == Some(Len::Px(0.));
                found.push(match most {
                    Term::Dimension(share, unit) if unit == "fr" => Track::Fr {
                        share: *share,
                        min_zero: zero,
                    },
                    most => match length(most, reading)? {
                        Len::Px(most) if zero => Track::UpTo(most),
                        len => Track::Fixed(len),
                    },
                });
            }
            Term::Dimension(share, unit) if unit == "fr" => found.push(Track::Fr {
                share: *share,
                min_zero: false,
            }),
            Term::Ident(content)
                if matches!(
                    content.as_str(),
                    "auto" | "max-content" | "min-content" | "fit-content"
                ) =>
            {
                found.push(Track::Content)
            }
            term => found.push(Track::Fixed(length(term, reading)?)),
        }
    }
    (!found.is_empty()).then_some(found)
}

/// `color-mix()` of two opaque colours, `progress` of it `to`: in Oklab, or else in sRGB. For what eases an ink the scene
/// draws, where no stylesheet is read for each frame.
pub fn mix_inks(
    from: gpui_kit::Hsla,
    to: gpui_kit::Hsla,
    progress: f32,
    oklab: bool,
) -> gpui_kit::Hsla {
    if from == to || progress >= 1. {
        return to;
    }
    let of = |ink: gpui_kit::Hsla| {
        let gpui_kit::Rgba { r, g, b, .. } = ink.into();
        [r, g, b]
    };
    let mix = |from: [f32; 3], to: [f32; 3]| {
        [0, 1, 2].map(|at| from[at] + (to[at] - from[at]) * progress)
    };
    let [r, g, b] = match oklab {
        true => from_oklab_f32(mix(to_oklab_f32(of(from)), to_oklab_f32(of(to)))),
        false => mix(of(from), of(to)),
    };
    gpui_kit::Rgba { r, g, b, a: 1. }.into()
}

#[cfg(test)]
mod oklab_tests {
    use super::*;

    #[test]
    fn mixes_in_oklab_as_chromium_does() {
        // color-mix(in oklab, red 50%, blue): Chromium's oklab(0.5399 0.0962 -0.0906), rgb(140 83 162) near enough
        let (red, blue) = (to_oklab_f32([1., 0., 0.]), to_oklab_f32([0., 0., 1.]));
        let mixed = from_oklab_f32([0, 1, 2].map(|at| (red[at] + blue[at]) / 2.));
        assert_eq!(mixed.map(|c| (c * 255.).round()), [140., 83., 162.]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(declarations: &[(&str, &str)]) -> Css {
        let none = |_: &str| None;
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (800., 600.),
        };
        let mut css = Css::default();
        for (name, value) in declarations {
            css.declare(name, value, &reading);
        }
        css
    }

    /// An ink eased by the scene is what the stylesheet's `color-mix()` makes of it.
    #[test]
    fn mixes_inks_as_a_stylesheet_does() {
        let theme = tokens::Theme::LIGHT;
        let ink = |colour| crate::theme::colour(colour);
        for (space, oklab) in [("oklab", true), ("srgb", false)] {
            for share in [0., 12.5, 40., 77., 100.] {
                let said = format!("color-mix(in {space}, var(--add-sign) {share}%, var(--t-2))");
                let sheet = ink(colour_in(&said, &tokens::Theme::LIGHT).expect("a colour"));
                let mixed = mix_inks(ink(theme.t_2), ink(theme.add_sign), share / 100., oklab);
                let of = |ink: gpui_kit::Hsla| gpui_kit::Rgba::from(ink);
                let (sheet, mixed) = (of(sheet), of(mixed));
                let off = (sheet.r - mixed.r).abs().max((sheet.g - mixed.g).abs());
                let off = off.max((sheet.b - mixed.b).abs());
                assert!(off < 1. / 255., "{said}: {sheet:?}, {mixed:?}");
            }
        }
    }

    /// `scroll-padding` and its sides reach the engine, which keeps what Tab reaches clear of them.
    #[test]
    fn a_scroller_keeps_its_scroll_padding() {
        let kept = |css: Css| {
            css.extra
                .scroll_padding
                .map(|side| side.unwrap_or_default())
        };
        let all = read(&[("scroll-padding", "36px 0 8px")]);
        assert_eq!(kept(all), [36., 0., 8., 0.]);
        let across = read(&[("scroll-padding-inline", "32px")]);
        assert_eq!(kept(across), [0., 32., 0., 32.]);
        let top = read(&[("scroll-padding-top", "calc(30px + var(--under, 24px))")]);
        assert_eq!(kept(top), [54., 0., 0., 0.]);
    }

    /// A diff's picked lines are tinted by a shadow wider than any of them.
    #[test]
    fn reads_shares_of_the_viewports_longer_and_shorter_sides() {
        let spread = |value: &str| {
            let css = read(&[("box-shadow", &format!("inset 0 0 0 {value} #000000"))]);
            f32::from(css.shadows.unwrap()[0].spread_radius)
        };
        assert_eq!((spread("100vmax"), spread("50vmin")), (800., 300.));
    }

    /// A phone's rim: the ring named first lies over the wider one named after it, so it is painted last.
    #[test]
    fn paints_the_first_shadow_in_front() {
        let css = read(&[("box-shadow", "0 0 0 6px #ffffff, 0 0 0 7px #000000")]);
        let spreads: Vec<f32> = back_to_front(&css.shadows.unwrap())
            .iter()
            .map(|shadow| f32::from(shadow.spread_radius))
            .collect();
        assert_eq!(spreads, [7., 6.]);
    }

    /// `text-wrap` sets the mode beside the style: `wrap` unless it says `nowrap`, whatever it says of the style.
    /// A side's own width is that side's alone, over what its shorthand said.
    /// A share of a mix worked out, as a project's wash says it: `calc(13% * var(--glow-strength, 1))`.
    #[test]
    fn a_mix_takes_a_share_worked_out() {
        let none = |_: &str| None;
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (800., 600.),
        };
        let mixed = |share: &str| {
            colour_of(
                &terms(&format!("color-mix(in srgb, #ff0000 {share}, transparent)"))[0],
                &reading,
            )
        };
        // None of a colour is the other alone, and still a colour.
        assert_eq!(mixed("calc(0 * 100%)"), mixed("0%"));
        let worked = mixed("calc(13% * var(--glow-strength, 1))");
        assert!(worked.is_some());
        assert_eq!(worked, mixed("13%"));
        assert_eq!(mixed("calc(13% * var(--unsaid, 0.5))"), mixed("6.5%"));
    }

    #[test]
    fn a_border_side_takes_its_own_width() {
        let css = read(&[
            ("border-bottom", "1px solid red"),
            ("border-bottom-width", "1.5px"),
        ]);
        assert_eq!(css.border, [None, None, Some(1.5), None]);
    }

    #[test]
    fn text_wrap_sets_its_mode() {
        let stable = read(&[("white-space", "nowrap"), ("text-wrap", "stable")]);
        assert_eq!(stable.nowrap, Some(false));
        assert_eq!(stable.white_space, Some(WhiteSpace::Normal));
        let balanced = read(&[("text-wrap", "nowrap balance")]);
        assert_eq!(balanced.nowrap, Some(true));
        assert_eq!(balanced.white_space, Some(WhiteSpace::Nowrap));
        assert_eq!(balanced.text_wrap, Some(TextWrap::Balance));
        let kept = read(&[("white-space", "pre-wrap"), ("text-wrap", "balance")]);
        assert_eq!(kept.white_space, Some(WhiteSpace::PreWrap));
    }

    /// A padding of `calc()` of a share and px isn't read, and the padding declared before it stands.
    #[test]
    fn calc_of_a_share_and_px_is_not_a_padding() {
        let css = read(&[("padding-top", "30px"), ("padding-top", "calc(46% + 38px)")]);
        assert_eq!(css.padding[0], Some(Len::Px(30.)));
        assert_eq!(css.unread, ["padding-top: calc(46% + 38px)"]);
    }

    /// The drawer's level is one over what floats, as its `calc()` says.
    #[test]
    fn a_level_is_worked_out_from_a_tokens() {
        let css = read(&[("z-index", "calc(var(--z-float) + 1)")]);
        assert_eq!(css.unread, [""; 0]);
        assert_eq!(css.extra.z_index, Some(Some(31)));
    }

    /// What a wide layout keeps in sight and a narrow one lays out in its place (`position: static`) isn't moved by the
    /// `top` it stuck at: a task's outputs stood 20 px low in a narrow window.
    #[test]
    fn what_is_laid_out_in_its_place_is_not_moved_by_where_it_stuck() {
        let top = |position: &str| {
            let css = read(&[
                ("position", "sticky"),
                ("top", "20px"),
                ("position", position),
            ]);
            css.apply_box(gpui_kit::div(), 13.).style().inset.top
        };
        assert_eq!(top("static"), None);
        assert_eq!(top("sticky"), None);
        assert_eq!(top("relative"), Some(gpui_kit::px(20.).into()));
    }

    /// An inset, a size and a margin of `calc()` of a share and px hold both, and a size may be its content's.
    #[test]
    fn a_share_and_px_are_one_length() {
        let css = read(&[
            ("bottom", "calc(100% + 8px)"),
            ("margin-bottom", "calc(10% - 2px)"),
            ("width", "calc(100% - 24px)"),
            ("max-width", "max-content"),
        ]);
        assert_eq!(css.unread, [""; 0]);
        let mut div = css.apply_box(gpui_kit::div(), 16.);
        let style = div.style();
        let calc = |by: f32, share: f32| Some(Length::Calc(gpui_kit::px(by), share));
        assert_eq!(style.inset.bottom, calc(8., 1.));
        assert_eq!(style.margin.bottom, calc(-2., 0.1));
        assert_eq!(style.size.width, calc(-24., 1.));
        assert_eq!(style.max_size.width, Some(Length::MaxContent));
    }

    /// `min()`, `max()` and `clamp()` of a share and lengths keep the share and the lengths that hold it; of
    /// lengths alone they are one length.
    #[test]
    fn min_max_and_clamp_keep_a_share_between_lengths() {
        let width = |value: &str| read(&[("width", value)]).width;
        assert_eq!(width("min(78%, 540px)"), Some(Len::AtMost(540., 0.78)));
        assert_eq!(
            width("min(540px, 78%, 600px)"),
            Some(Len::AtMost(540., 0.78))
        );
        assert_eq!(width("max(8px, 30%)"), Some(Len::AtLeast(8., 0.3)));
        assert_eq!(
            width("clamp(200px, 50%, 400px)"),
            Some(Len::Clamped {
                least: 200.,
                share: 0.5,
                most: 400.
            })
        );
        assert_eq!(
            width("clamp(50%, 300px, 400px)"),
            Some(Len::AtLeast(300., 0.5))
        );
        assert_eq!(width("clamp(10px, 300px, 40px)"), Some(Len::Px(40.)));
        assert_eq!(width("min(50%, 20%)"), Some(Len::Percent(0.2)));
        // The lengths hold the share as a `min-` and a `max-`, under the `max-width` beside them.
        let css = read(&[
            ("width", "clamp(200px, 50%, 400px)"),
            ("max-width", "300px"),
        ]);
        let mut div = gpui_kit::div();
        div = css.apply_box(div, 16.);
        assert_eq!(div.style().size.width, Some(relative(0.5).into()));
        assert_eq!(div.style().min_size.width, Some(gpui_kit::px(200.).into()));
        assert_eq!(div.style().max_size.width, Some(gpui_kit::px(300.).into()));
    }

    /// A `calc()` of numbers is worked out whole, its `var()` read where one is set and its fallback where none is:
    /// `opacity: calc(0.35 + var(--l, 0) * 0.65)` is 1 at `--l: 1`.
    #[test]
    fn a_calc_of_numbers_reads_its_custom_properties() {
        let opacity = |level: Option<&'static str>| {
            let var = move |name: &str| (name == "--l").then_some(level?.into());
            let reading = Reading {
                theme: &tokens::Theme::LIGHT,
                var: &var,
                viewport: (800., 600.),
            };
            let mut css = Css::default();
            css.declare("opacity", "calc(0.35 + var(--l, 0) * 0.65)", &reading);
            assert_eq!(css.unread, [""; 0]);
            css.opacity.expect("an opacity")
        };
        assert!((opacity(Some("1")) - 1.).abs() < 1e-6);
        assert!((opacity(Some("0.5")) - 0.675).abs() < 1e-6);
        assert!((opacity(None) - 0.35).abs() < 1e-6);
    }

    /// `ch` is read, and is px once the advance of "0" is known, in `text-indent` too.
    #[test]
    fn a_ch_is_px_once_its_zero_is_known() {
        let mut css = read(&[
            ("min-width", "4ch"),
            ("padding-left", "2ch"),
            ("text-indent", "-2ch"),
        ]);
        assert_eq!(css.min_width, Some(Len::Ch(4.)));
        assert!(css.counts_zeros());
        css.settle_zeros(6.5);
        assert_eq!(css.min_width, Some(Len::Px(26.)));
        assert_eq!(css.padding[3], Some(Len::Px(13.)));
        assert_eq!(css.text_indent, Some(Len::Px(-13.)));
        assert!(!css.counts_zeros());
    }

    /// `transition-delay` alone is over every transition's, until a `transition` after it says them all again.
    #[test]
    fn a_transitions_delay_is_read_on_its_own() {
        let none = |_: &str| None;
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (800., 600.),
        };
        let mut css = Css::default();
        css.declare("transition", "opacity 200ms linear", &reading);
        css.declare("transition-delay", "120ms", &reading);
        assert_eq!(
            css.extra.transition_delay,
            Some(std::time::Duration::from_millis(120))
        );
        css.declare("transition", "opacity 200ms linear", &reading);
        assert_eq!(css.extra.transition_delay, None);
    }

    /// `transition-duration`'s list is each transition's in turn, round again where they are more, and
    /// `transition-timing-function` is over every one's until a `transition` says them again.
    #[test]
    fn a_list_of_durations_is_each_transitions_and_an_easing_every_ones() {
        let none = |_: &str| None;
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (800., 600.),
        };
        let mut css = Css::default();
        css.declare(
            "transition",
            "opacity 200ms linear, width 200ms linear, color 200ms linear",
            &reading,
        );
        css.declare("transition-duration", "10ms, 20ms", &reading);
        css.declare("transition-timing-function", "ease-out", &reading);
        let transitions = css.extra.transitions.clone().expect("transitions");
        let lasts: Vec<u128> = (transitions.iter())
            .map(|transition| transition.duration.as_millis())
            .collect();
        assert_eq!(lasts, [10, 20, 10]);
        assert!(css.extra.transition_easing.is_some());
        assert_eq!(css.unread, [] as [&str; 0]);
        css.declare("transition", "opacity 200ms linear", &reading);
        assert_eq!(css.extra.transition_easing, None);
    }

    /// `mask-image: linear-gradient()` is read along the box, from its top or its left, and `content: attr()` as the
    /// attribute it says; a radial mask, one at an angle and two at once are not.
    #[test]
    fn reads_a_linear_mask_and_an_attribute_said() {
        let none = |_: &str| None;
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (800., 600.),
        };
        let fade = |value: &str| {
            let mut css = Css::default();
            css.declare("mask-image", value, &reading);
            let fade = css.extra.fade?.into_iter().next()?;
            Some((fade.down, fade.along(100., 10.)))
        };
        assert_eq!(
            fade("linear-gradient(90deg, transparent, #000 50%, transparent)"),
            Some((false, vec![(0., 0.), (0.5, 1.), (1., 0.)]))
        );
        assert_eq!(
            fade("linear-gradient(to left, transparent, #000 28px)"),
            Some((false, vec![(0.72, 1.), (1., 0.)]))
        );
        assert_eq!(
            fade("linear-gradient(#000 calc(100% - 20px), transparent)"),
            Some((true, vec![(0.8, 1.), (1., 0.)]))
        );
        assert_eq!(fade("linear-gradient(45deg, transparent, #000)"), None);
        assert_eq!(fade("radial-gradient(circle, #000, transparent)"), None);
    }

    /// `transform: rotate()` and `rotate` are read as quarter turns, at any angle, and `clip-path` as a square
    /// `inset()`: any other shape is unread, so the element is drawn as it is laid out.
    #[test]
    fn reads_quarter_turns_and_square_insets() {
        let none = |_: &str| None;
        let reading = Reading {
            theme: &tokens::Theme::LIGHT,
            var: &none,
            viewport: (800., 600.),
        };
        let turns = |value: &str| {
            let mut css = Css::default();
            css.declare("transform", value, &reading);
            css.extra.transform.map(|transform| transform.turns)
        };
        assert_eq!(turns("rotate(90deg)"), Some(1.));
        assert_eq!(turns("rotate(-90deg) scale(0.4)"), Some(-1.));
        assert_eq!(turns("rotate(180deg)"), Some(2.));
        assert_eq!(turns("translateY(-50%) rotate(0.75turn)"), Some(3.));
        assert_eq!(turns("rotate(-45deg)"), Some(-0.5));
        assert_eq!(turns("rotate(360deg)"), Some(4.));
        // One axis alone, and never a mirror.
        let across = |value: &str| {
            let mut css = Css::default();
            css.declare("transform", value, &reading);
            css.extra.transform.map(|transform| transform.across)
        };
        assert_eq!(across("scaleX(0.3)"), Some(0.3));
        assert_eq!(across("scaleX(-1)"), None);
        // A move after a turn is along the turned axes, and a turn may be worked out.
        let fanned = |value: &str| {
            let two = |name: &str| (name == "--i").then(|| "2".into());
            let mut css = Css::default();
            css.declare(
                "transform",
                value,
                &Reading {
                    theme: &tokens::Theme::LIGHT,
                    var: &two,
                    viewport: (800., 600.),
                },
            );
            css.extra.transform
        };
        assert_eq!(
            fanned("skewX(-9deg)").map(|leaning| leaning.lean),
            Some(-0.1)
        );
        let turned = fanned("rotate(calc(var(--i) * 45deg)) translateX(4px)").unwrap();
        assert_eq!(turned.turns, 1.);
        let Len::Px(down) = turned.y else {
            panic!("moved by {:?}", turned.y)
        };
        assert!((down - 4.).abs() < 0.001);
        assert_eq!(turns("rotate(90deg) translateX(50%)"), None);
        let mut css = Css::default();
        css.declare("rotate", "180deg", &reading);
        css.declare("clip-path", "inset(50%)", &reading);
        assert_eq!(css.extra.rotate, Some(2.));
        assert_eq!(css.extra.clip, Some(Some([Len::Percent(0.5); 4])));
        css.declare("clip-path", "inset(-10px -8px 0 -8px)", &reading);
        assert_eq!(
            css.extra.clip,
            Some(Some([
                Len::Px(-10.),
                Len::Px(-8.),
                Len::Px(0.),
                Len::Px(-8.)
            ]))
        );
        assert_eq!(css.unread, [""; 0]);
        css.declare("clip-path", "inset(0 0 100% 0 round 12px)", &reading);
        css.declare("clip-path", "polygon(50% 0, 100% 100%, 0 100%)", &reading);
        assert_eq!(css.unread.len(), 2);
        css.declare("rotate", "45deg", &reading);
        assert_eq!(css.extra.rotate, Some(0.5));
        css.declare("rotate", "x 45deg", &reading);
        assert_eq!(css.unread.len(), 3);
        assert_eq!(css.extra.rotate, Some(0.5));
    }

    /// ControlCenter's columns: a custom property with a fallback has a comma of its own, inside `repeat()`'s count.
    #[test]
    fn repeats_as_many_times_as_a_property_says() {
        let columns = |value: &str| {
            let css = read(&[("grid-template-columns", value)]);
            assert_eq!(css.unread, Vec::<String>::new());
            css
        };
        assert_eq!(
            columns("repeat(var(--columns, 4), minmax(0, 1fr))"),
            columns("repeat(4, minmax(0, 1fr))")
        );
    }

    #[test]
    fn reads_an_inset_by_the_way_the_line_runs() {
        assert_eq!(
            read(&[("inset-inline-end", "4px"), ("inset-block-start", "2px")]),
            read(&[("right", "4px"), ("top", "2px")])
        );
    }

    /// A string's escapes are the characters they stand for, and `attr()` names what the element says itself.
    #[test]
    fn reads_what_a_pseudo_element_says() {
        let said = |value: &str| read(&[("content", value)]).extra.content.flatten();
        assert_eq!(said("'\\2212'").as_deref(), Some("\u{2212}"));
        assert_eq!(said("'a\\b7  b'").as_deref(), Some("a\u{b7} b"));
        assert_eq!(said("'it\\'s'").as_deref(), Some("it's"));
        assert_eq!(said("none"), None);
        let own = read(&[("content", "attr(data-words)")]);
        assert_eq!(own.extra.content_attr.as_deref(), Some("data-words"));
        let after = read(&[("content", "attr(data-words)"), ("content", "'+'")]);
        assert_eq!(after.extra.content_attr, None);
    }

    /// `scale: var(--scale-pop)`, a sheet's `grow`: what it grows from, by the theme's own share.
    #[test]
    fn a_scale_of_its_own_reads_a_token() {
        let css = read(&[("scale", "var(--scale-pop)")]);
        assert_eq!((css.scale, css.unread), (Some(0.96), Vec::new()));
        assert_eq!(read(&[("scale", "0.4")]).scale, Some(0.4));
        assert_eq!(read(&[("scale", "0.4"), ("scale", "none")]).scale, Some(1.));
    }

    /// A split button's halves: the corners where they meet are square, over the button's own.
    #[test]
    fn a_corner_is_rounded_on_its_own() {
        let half = read(&[
            ("border-radius", "7px"),
            ("border-start-end-radius", "0"),
            ("border-end-end-radius", "0"),
        ]);
        let (round, square) = (Some(Len::Px(7.)), Some(Len::Px(0.)));
        assert_eq!(half.radius, [round, square, square, round]);
        assert_eq!(half.unread, Vec::<String>::new());
        let last = read(&[("border-bottom-left-radius", "10px")]);
        assert_eq!(last.radius, [None, None, None, Some(Len::Px(10.))]);
    }

    #[test]
    fn a_line_above_and_below_and_a_picture_darkened_are_read() {
        let lined = read(&[("border-block", "1px solid red")]);
        assert_eq!(lined.border, [Some(1.), None, Some(1.), None]);
        assert_eq!(
            read(&[("filter", "brightness(0.97)")]).extra.brightness,
            Some(0.97)
        );
        let none = read(&[("filter", "brightness(0.97)"), ("filter", "none")]);
        assert_eq!(none.extra.brightness, Some(1.));
        let saturation = |filter: &str| {
            let css = read(&[("filter", filter)]);
            (css.extra.saturation, css.unread.len())
        };
        assert_eq!(saturation("saturate(0.6)"), (Some(0.6), 0));
        assert_eq!(saturation("grayscale(1)"), (Some(0.), 0));
        assert_eq!(saturation("grayscale(25%)"), (Some(0.75), 0));
        assert_eq!(saturation("none"), (Some(1.), 0));
        // More colour than it has isn't drawn.
        assert_eq!(saturation("saturate(1.5)"), (None, 1));
        assert_eq!(saturation("saturate(0.6) blur(2px)"), (None, 1));
        let token = read(&[("filter", "drop-shadow(0 2px 6px var(--shadow))")]);
        assert!(token.shadows.is_some_and(|shadows| shadows.len() == 1));
        // A shadow of what it draws is its box's, as `box-shadow` says one.
        let dropped = read(&[("filter", "drop-shadow(0 2px 6px rgba(0, 0, 0, 0.1))")]);
        let boxed = read(&[("box-shadow", "0 2px 6px rgba(0, 0, 0, 0.1)")]);
        assert!(dropped.unread.is_empty() && dropped.shadows.is_some());
        assert_eq!(dropped.shadows, boxed.shadows);
        let inherits = read(&[("border-radius", "4px"), ("border-radius", "inherit")]);
        assert!(inherits.extra.radius_inherited && inherits.radius == [None; 4]);
        // Code that inherits its font isn't set in a browser's monospace.
        assert!(read(&[("font", "inherit")]).extra.fonts_inherited);
        assert!(read(&[("font-family", "inherit")]).extra.fonts_inherited);
        assert!(!read(&[("font-size", "inherit")]).extra.fonts_inherited);
        let own = read(&[("border-radius", "inherit"), ("border-radius", "4px")]);
        assert!(!own.extra.radius_inherited);
    }
}
