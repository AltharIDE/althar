//! What the kit's engine reads of an element's CSS beyond its box and its text: what moves it (`transition`,
//! `animation`, `transform`), its outline, its cursor, a pseudo-element's `content`, and where it sits in a grid.

use std::{rc::Rc, time::Duration};

use althar_tokens::{CubicBezier, Easing, LinearPoint, Value as Token};
use gpui_kit::{BorderStyle, CursorStyle, GridTrack, Hsla, OverflowWrap, SharedString, TrackSize};

use crate::text::inline::{TextWrap, VerticalAlign, WhiteSpace, WordBreak};

use super::{
    Css, Fade, Len, Reading, Term, calc, colour_of, expand,
    layout::{auto_tracks, grid_tracks},
    length, line_of, number, sides, terms, tracks,
};

/// One property's `transition`.
#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    /// The property, `all` for every one.
    pub property: SharedString,
    pub duration: Duration,
    pub easing: Easing,
    pub delay: Duration,
}

/// One `animation`.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// Its `@keyframes`.
    pub name: SharedString,
    pub duration: Duration,
    pub easing: Easing,
    pub delay: Duration,
    /// How many times it runs; infinite is `f32::INFINITY`.
    pub count: f32,
    pub alternate: bool,
    pub reverse: bool,
    /// `animation-fill-mode`: whether its first frame holds before it starts, and its last after it ends.
    pub backwards: bool,
    pub forwards: bool,
    pub paused: bool,
}

/// A `transform`, as far as the kit's motion draws one: moved, scaled the same both ways, turned about its origin and
/// leaning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub x: Len,
    pub y: Len,
    pub scale: f32,
    /// `scaleX()`, where it isn't a mirror: how wide a box is drawn, against the width it is laid out at.
    pub across: f32,
    /// `rotate()`, in quarter turns clockwise: -1 for `-90deg`, 4 all the way round.
    pub turns: f32,
    /// `skewX()`, in quarter turns: what is over its origin leans to the right by a negative one. Its words and icons
    /// alone, as GPUI leans no box, and not eased.
    pub lean: f32,
}

impl Transform {
    pub const NONE: Transform = Transform {
        x: Len::Px(0.),
        y: Len::Px(0.),
        scale: 1.,
        turns: 0.,
        across: 1.,
        lean: 0.,
    };
}

/// An angle (`90deg`, `-20deg`, `0.5turn`), in quarter turns clockwise.
fn quarters(term: &Term, reading: &Reading) -> Option<f32> {
    match term {
        Term::Number(zero) if *zero == 0. => Some(0.),
        Term::Dimension(degrees, unit) if unit == "deg" => Some(degrees / 90.),
        Term::Dimension(turns, unit) if unit == "turn" => Some(turns * 4.),
        // Degrees by a number, as a fan turns each card by its place.
        Term::Function(name, inner) if name == "calc" && inner.contains("deg") => {
            Some(super::calc::calc_number(&inner.replace("deg", ""), reading)? / 90.)
        }
        _ => None,
    }
}

/// `vertical-align`: a keyword, or how far above the baseline (a share is of the line's height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Vertical {
    Baseline,
    Sub,
    Super,
    Middle,
    Top,
    Bottom,
    Raised(Len),
}

impl Vertical {
    /// As the inline formatting context takes it, `em` being the box's font size and `line` its line height.
    pub fn of(self, em: f32, line: f32) -> VerticalAlign {
        match self {
            Vertical::Baseline => VerticalAlign::Baseline,
            Vertical::Sub => VerticalAlign::Sub,
            Vertical::Super => VerticalAlign::Super,
            Vertical::Middle => VerticalAlign::Middle,
            Vertical::Top => VerticalAlign::Top,
            Vertical::Bottom => VerticalAlign::Bottom,
            Vertical::Raised(Len::Percent(share)) => {
                VerticalAlign::Raised(gpui_kit::px(share * line))
            }
            Vertical::Raised(len) => VerticalAlign::Raised(gpui_kit::px(len.px(em).unwrap_or(0.))),
        }
    }
}

/// `grid-column` or `grid-row`: the line it starts at (from 1; negative from the end), and how many tracks it spans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub start: Option<i16>,
    pub end: Option<i16>,
    pub span: Option<u16>,
}

/// What the engine reads beyond the box and the text; each `None` where the element sets nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub transitions: Option<Vec<Transition>>,
    /// What rules of its classes that don't apply to it now would ease (`.settled .title { transition: color }`, before
    /// the line has settled): one that comes with a new value eases from what this is.
    pub awaited: Vec<Transition>,
    pub animations: Option<Vec<Animation>>,
    /// `transition-duration` and `animation-duration` set on their own, over every transition's and animation's:
    /// base.css's reduced-motion rule.
    pub transition_duration: Option<Duration>,
    /// `transition-delay` set on its own, over every transition's.
    pub transition_delay: Option<Duration>,
    /// `transition-timing-function` set on its own, over every transition's.
    pub transition_easing: Option<Easing>,
    pub animation_duration: Option<Duration>,
    pub animation_delay: Option<Duration>,
    pub animation_count: Option<f32>,
    /// `animation-play-state` set on its own, over every animation's: whether they are paused.
    pub animation_paused: Option<bool>,
    pub transform: Option<Transform>,
    /// `rotate`, the property, in quarter turns clockwise.
    pub rotate: Option<f32>,
    /// `clip-path: inset()`: how far in from its top, right, bottom and left what it paints is cut, a share being
    /// of its box; `Some(None)` for `none`.
    pub clip: Option<Option<[Len; 4]>>,
    /// `mask-image`: how what it paints fades along its box; `Some(None)` for `none`.
    pub fade: Option<Vec<Fade>>,
    /// `translate`, the property.
    pub translate: Option<(Len, Len)>,
    /// `filter: brightness()`, darker than it is.
    pub brightness: Option<f32>,
    /// `filter: saturate()` and `grayscale()`: how much of its colour is left.
    pub saturation: Option<f32>,
    /// `border-radius: inherit`.
    pub radius_inherited: bool,
    /// `font-family: inherit`: its parent's fonts, over those a browser's own sheet gives code.
    pub fonts_inherited: bool,
    /// `transform-origin`, each a share of the box (0.5 its middle).
    pub origin: Option<(f32, f32)>,
    /// `will-change: transform`: it stands on a whole pixel whether or not anything moves it.
    pub whole: bool,
    /// `outline`: its width and colour; a width of 0 for `none`.
    pub outline: Option<(f32, Option<Hsla>)>,
    pub outline_offset: Option<f32>,
    /// `background-image`'s gradients, the top one first.
    pub layers: Option<Vec<super::layers::Layer>>,
    /// `background-position`, the first there is: what an animation moves the layers by.
    pub layers_at: Option<[super::fade::Place; 2]>,
    /// `mask-image`'s gradients where they aren't linear: they cut what `layers` paint, and nothing else it holds.
    pub masks: Option<Vec<super::layers::Layer>>,
    /// `background-clip: text`: the layers fill the words, and nothing behind them.
    pub filled: bool,
    /// How the outline's line is broken up.
    pub outline_line: Option<BorderStyle>,
    /// `scroll-padding`, in px, from the top round: what a scroller keeps clear at its edges of what is scrolled into its
    /// view.
    pub scroll_padding: [Option<f32>; 4],
    pub cursor: Option<CursorStyle>,
    /// `content`: `Some(None)` for `none` and `normal`.
    pub content: Option<Option<SharedString>>,
    /// `content: attr(data-words)`: the attribute whose value it is, read off the pseudo-element's own element.
    pub content_attr: Option<SharedString>,
    /// `z-index`: `Some(None)` for `auto`.
    pub z_index: Option<Option<i32>>,
    /// `isolation`: whether what stacks inside it stacks among itself alone.
    pub isolated: Option<bool>,
    /// Whether `position` is other than `static`, so it can lie over what is around it.
    pub positioned: Option<bool>,
    /// `position: sticky`: laid out where it is, and moved as what scrolls it scrolls, by its insets ([`super::super::sticky`]).
    pub sticky: Option<bool>,
    /// `pointer-events`: whether the pointer reaches it.
    pub pointer_events: Option<bool>,
    /// `user-select`: whether its words can be selected ([`crate::text::selection`]).
    pub selects: Option<bool>,
    /// `visibility`: whether it is drawn.
    pub visible: Option<bool>,
    /// `grid-template-columns` and `grid-template-rows`, as GPUI's grid takes a track list.
    pub template_columns: Option<Vec<GridTrack>>,
    pub template_rows: Option<Vec<GridTrack>>,
    pub auto_row_sizes: Option<Vec<TrackSize>>,
    pub auto_column_sizes: Option<Vec<TrackSize>>,
    /// `grid-auto-flow: column`.
    pub flow_column: Option<bool>,
    pub column: Option<Placement>,
    pub row: Option<Placement>,
    /// `grid-area` by name: the area of its grid's `grid-template-areas` it fills, which its grid places it by.
    pub area: Option<SharedString>,
    /// `grid-template-areas`: each row's cells, by the name of the area each is in (`.` for none).
    pub areas: Option<Rc<[Vec<SharedString>]>>,
    /// `container-type` other than `normal`, and its `container-name`.
    pub container: Option<bool>,
    pub container_name: Option<SharedString>,
    /// Whether it is a container down the page too (`container-type: size`), for the units that are shares of a
    /// container's height.
    pub container_block: Option<bool>,
    pub aspect_ratio: Option<f32>,
    pub order: Option<i32>,
    /// `box-sizing: content-box`: its sizes are its content box's, its padding and border added around them.
    pub content_box: Option<bool>,
    /// `align-items: safe center` and `justify-items: safe center` (and `place-items`'s): an item that overflows its
    /// container starts at its edge, where the scroll reaches it, rather than spilling off both.
    pub safe_align: Option<bool>,
    pub safe_justify: Option<bool>,
    /// `columns`: how many columns it sets its children in and how wide each is at least, the first of them `None`
    /// for `auto`; `Some((None, None))` sets it in none.
    pub multicol: Option<(Option<u16>, Option<f32>)>,
    /// `writing-mode`: whether its lines read down the page and go right to left (`vertical-rl`).
    pub vertical: Option<bool>,
}

impl Extra {
    /// Whether an animation of it runs for ever: it loops, and nothing waits for it to settle.
    pub fn loops(&self) -> bool {
        self.animations.iter().flatten().any(|animation| {
            self.animation_count
                .unwrap_or(animation.count)
                .is_infinite()
        })
    }
}

const EASE: Easing = Easing::CubicBezier(CubicBezier::new(0.25, 0.1, 0.25, 1.));
const EASE_IN: Easing = Easing::CubicBezier(CubicBezier::new(0.42, 0., 1., 1.));
const EASE_OUT: Easing = Easing::CubicBezier(CubicBezier::new(0., 0., 0.58, 1.));
const EASE_IN_OUT: Easing = Easing::CubicBezier(CubicBezier::new(0.42, 0., 0.58, 1.));
const LINEAR: Easing = Easing::Linear(&[LinearPoint::new(0., 0.), LinearPoint::new(1., 1.)]);
/// `steps(1)`, `step-end`: the start held to the end.
const STEP_END: Easing = Easing::Linear(&[
    LinearPoint::new(0., 0.),
    LinearPoint::new(1., 0.),
    LinearPoint::new(1., 1.),
]);
const STEP_START: Easing = Easing::Linear(&[
    LinearPoint::new(0., 0.),
    LinearPoint::new(0., 1.),
    LinearPoint::new(1., 1.),
]);

fn time(term: &Term, reading: &Reading) -> Option<Duration> {
    // To the microsecond: a time a float can't hold (120 ms) is itself, not a nanosecond short of it.
    let millis = |number: f32| Duration::from_micros((number.max(0.) * 1000.).round() as u64);
    match term {
        Term::Dimension(number, unit) if unit == "ms" => Some(millis(*number)),
        Term::Dimension(number, unit) if unit == "s" => Some(millis(number * 1000.)),
        Term::Number(zero) if *zero == 0. => Some(Duration::ZERO),
        Term::Token(Token::Duration(duration)) => Some(*duration),
        // `calc(var(--i) * 90ms + 80ms)`.
        Term::Function(name, inner) if name == "calc" => {
            super::calc::calc_ms(inner, reading).map(millis)
        }
        _ => None,
    }
}

fn easing(term: &Term, reading: &Reading) -> Option<Easing> {
    Some(match term {
        Term::Token(Token::Easing(easing)) => *easing,
        Term::Ident(name) => match name.as_str() {
            "ease" => EASE,
            "ease-in" => EASE_IN,
            "ease-out" => EASE_OUT,
            "ease-in-out" => EASE_IN_OUT,
            "linear" => LINEAR,
            "step-end" => STEP_END,
            "step-start" => STEP_START,
            _ => return None,
        },
        Term::Function(name, inner) if name == "cubic-bezier" => {
            let numbers: Option<Vec<f32>> = expand(terms(inner), reading, 0)?
                .iter()
                .filter(|term| **term != Term::Comma)
                .map(number)
                .collect();
            match numbers?.as_slice() {
                [x1, y1, x2, y2] => Easing::CubicBezier(CubicBezier::new(*x1, *y1, *x2, *y2)),
                _ => return None,
            }
        }
        Term::Function(name, inner) if name == "steps" => match inner.trim() {
            "1" | "1, end" | "1, jump-end" => STEP_END,
            "1, start" | "1, jump-start" => STEP_START,
            _ => return None,
        },
        _ => return None,
    })
}

/// A comma-separated list's items.
fn items(terms: &[Term]) -> impl Iterator<Item = &[Term]> {
    terms.split(|term| *term == Term::Comma)
}

fn transitions(terms: &[Term], reading: &Reading) -> Option<Vec<Transition>> {
    if matches!(terms, [Term::Ident(none)] if none == "none") {
        return Some(Vec::new());
    }
    items(terms)
        .map(|item| {
            let mut found = Transition {
                property: "all".into(),
                duration: Duration::ZERO,
                easing: EASE,
                delay: Duration::ZERO,
            };
            let mut times = 0;
            for term in item {
                if let Some(time) = time(term, reading) {
                    match times {
                        0 => found.duration = time,
                        1 => found.delay = time,
                        _ => return None,
                    }
                    times += 1;
                } else if let Some(easing) = easing(term, reading) {
                    found.easing = easing;
                } else if let Term::Ident(property) = term {
                    found.property = property.clone().into();
                } else {
                    return None;
                }
            }
            Some(found)
        })
        .collect()
}

fn animations(terms: &[Term], reading: &Reading) -> Option<Vec<Animation>> {
    if matches!(terms, [Term::Ident(none)] if none == "none") {
        return Some(Vec::new());
    }
    items(terms)
        .map(|item| {
            let mut found = Animation {
                name: "".into(),
                duration: Duration::ZERO,
                easing: EASE,
                delay: Duration::ZERO,
                count: 1.,
                alternate: false,
                reverse: false,
                backwards: false,
                forwards: false,
                paused: false,
            };
            let mut times = 0;
            for term in item {
                if let Some(time) = time(term, reading) {
                    match times {
                        0 => found.duration = time,
                        1 => found.delay = time,
                        _ => return None,
                    }
                    times += 1;
                } else if let Some(easing) = easing(term, reading) {
                    found.easing = easing;
                } else if let Some(count) = number(term) {
                    found.count = count;
                } else if let Term::Ident(word) = term {
                    match word.as_str() {
                        "infinite" => found.count = f32::INFINITY,
                        "alternate" => found.alternate = true,
                        "reverse" => found.reverse = true,
                        "alternate-reverse" => (found.alternate, found.reverse) = (true, true),
                        "normal" | "running" => {}
                        "forwards" => found.forwards = true,
                        "backwards" => found.backwards = true,
                        "both" => (found.forwards, found.backwards) = (true, true),
                        "paused" => found.paused = true,
                        // Read in one case, so the keyframes are found by name in any.
                        name => found.name = name.to_owned().into(),
                    }
                } else {
                    return None;
                }
            }
            (!found.name.is_empty()).then_some(found)
        })
        .collect()
}

/// `transform`'s functions, where they come to a move and a scale the same both ways.
fn transform(terms: &[Term], reading: &Reading) -> Option<Transform> {
    let mut found = Transform::NONE;
    if matches!(terms, [Term::Ident(none)] if none == "none") {
        return Some(found);
    }
    let add = |to: Len, by: Len| match (to, by) {
        (Len::Px(to), Len::Px(by)) => Some(Len::Px(to + by)),
        (Len::Px(zero), other) | (other, Len::Px(zero)) if zero == 0. => Some(other),
        (Len::Percent(to), Len::Percent(by)) => Some(Len::Percent(to + by)),
        (Len::Em(to), Len::Em(by)) => Some(Len::Em(to + by)),
        (Len::Px(px), Len::Percent(share)) | (Len::Percent(share), Len::Px(px)) => {
            Some(Len::Calc { px, share })
        }
        (Len::Calc { px, share }, Len::Px(by)) => Some(Len::Calc { px: px + by, share }),
        _ => None,
    };
    for term in terms {
        let Term::Function(name, inner) = term else {
            return None;
        };
        let args: Vec<Term> = expand(self::terms(inner), reading, 0)?
            .into_iter()
            .filter(|term| *term != Term::Comma)
            .collect();
        let len = |at: usize| args.get(at).and_then(|term| length(term, reading));
        match (name.as_str(), args.len()) {
            ("scale", 1) => found.scale *= number(&args[0])?,
            ("scale", 2) if number(&args[0]) == number(&args[1]) => {
                found.scale *= number(&args[0])?
            }
            ("scalex", 1) if number(&args[0])? >= 0. => found.across *= number(&args[0])?,
            // A move written after a turn is along the turned axes: read in pixels, not in shares of its box.
            ("translate" | "translatex" | "translatey" | "translate3d", count)
                if found.turns != 0. =>
            {
                let along = |at: usize| match len(at)? {
                    Len::Px(px) => Some(px),
                    _ => None,
                };
                let (x, y) = match (name.as_str(), count) {
                    ("translatey", 1) => (0., along(0)?),
                    ("translate" | "translatex", 1) => (along(0)?, 0.),
                    ("translate" | "translate3d", 2 | 3) => (along(0)?, along(1)?),
                    _ => return None,
                };
                let (sin, cos) = (found.turns * std::f32::consts::FRAC_PI_2).sin_cos();
                found.x = add(found.x, Len::Px(x * cos - y * sin))?;
                found.y = add(found.y, Len::Px(x * sin + y * cos))?;
            }
            ("translate" | "translatex", 1) => found.x = add(found.x, len(0)?)?,
            ("translatey", 1) => found.y = add(found.y, len(0)?)?,
            ("translate" | "translate3d", 2 | 3) => {
                found.x = add(found.x, len(0)?)?;
                found.y = add(found.y, len(1)?)?;
            }
            ("translatez", 1) => {}
            ("rotate" | "rotatez", 1) => found.turns += quarters(&args[0], reading)?,
            ("skewx", 1) => found.lean += quarters(&args[0], reading)?,
            _ => return None,
        }
    }
    Some(found)
}

/// `grid-column: 1 / -1`, `span 2`, `2`, `1 / span 2`.
fn placement(terms: &[Term]) -> Option<Placement> {
    let mut placed = Placement::default();
    let mut sides = terms.split(|term| *term == Term::Slash);
    let side = |terms: &[Term]| match terms {
        [Term::Ident(auto)] if auto == "auto" => Some((None, None)),
        [Term::Number(line)] => Some((Some(*line as i16), None)),
        [Term::Ident(span), Term::Number(count)] if span == "span" => {
            Some((None, Some(*count as u16)))
        }
        _ => None,
    };
    let (start, span) = side(sides.next()?)?;
    placed.start = start;
    placed.span = span;
    if let Some(end) = sides.next() {
        let (end, span) = side(end)?;
        placed.end = end;
        if span.is_some() {
            placed.span = span;
        }
    }
    sides.next().is_none().then_some(placed)
}

/// `grid-area: <row-start> / <column-start> / <row-end> / <column-end>`, each a line, `span <n>` or `auto`: its row
/// and its column.
fn area(terms: &[Term]) -> Option<(Placement, Placement)> {
    let sides: Vec<&[Term]> = terms.split(|term| *term == Term::Slash).collect();
    if sides.is_empty() || sides.len() > 4 {
        return None;
    }
    let side = |at: usize| -> Option<Option<&[Term]>> {
        match sides.get(at) {
            None => Some(None),
            Some(terms) => Some(Some(*terms)),
        }
    };
    let line = |terms: Option<&[Term]>| -> Option<(Option<i16>, Option<u16>)> {
        match terms {
            None => Some((None, None)),
            Some([Term::Ident(auto)]) if auto == "auto" => Some((None, None)),
            Some([Term::Number(line)]) => Some((Some(*line as i16), None)),
            Some([Term::Ident(span), Term::Number(count)]) if span == "span" => {
                Some((None, Some(*count as u16)))
            }
            Some(_) => None,
        }
    };
    let placed = |start: Option<&[Term]>, end: Option<&[Term]>| -> Option<Placement> {
        let (start, start_span) = line(start)?;
        let (end, end_span) = line(end)?;
        Some(Placement {
            start,
            end,
            span: end_span.or(start_span),
        })
    };
    let row = placed(side(0)?, side(2)?)?;
    let column = placed(side(1)?, side(3)?)?;
    Some((row, column))
}

fn cursor(name: &str) -> Option<CursorStyle> {
    Some(match name {
        "default" | "auto" | "progress" | "wait" => CursorStyle::Arrow,
        "pointer" => CursorStyle::PointingHand,
        "text" => CursorStyle::IBeam,
        "grab" => CursorStyle::OpenHand,
        "grabbing" => CursorStyle::ClosedHand,
        "not-allowed" => CursorStyle::OperationNotAllowed,
        "col-resize" | "ew-resize" => CursorStyle::ResizeLeftRight,
        "row-resize" | "ns-resize" => CursorStyle::ResizeUpDown,
        "crosshair" => CursorStyle::Crosshair,
        "help" => CursorStyle::Arrow,
        "zoom-in" | "zoom-out" | "move" | "copy" | "inherit" => CursorStyle::Arrow,
        "nwse-resize" => CursorStyle::ResizeUpLeftDownRight,
        "nesw-resize" => CursorStyle::ResizeUpRightDownLeft,
        _ => return None,
    })
}

impl Css {
    /// Sets one of the engine's properties from its terms: `None` where `name` isn't one of them, else whether it
    /// read them.
    pub(super) fn engine(&mut self, name: &str, terms: &[Term], reading: &Reading) -> Option<bool> {
        // What the inline formatting context reads.
        match name {
            "white-space" | "text-wrap-mode" => {
                self.white_space = match terms {
                    [Term::Ident(word)] => match word.as_str() {
                        "normal" | "wrap" => Some(WhiteSpace::Normal),
                        "nowrap" => Some(WhiteSpace::Nowrap),
                        "pre" => Some(WhiteSpace::Pre),
                        "pre-wrap" | "break-spaces" => Some(WhiteSpace::PreWrap),
                        "pre-line" => Some(WhiteSpace::PreLine),
                        _ => self.white_space,
                    },
                    _ => self.white_space,
                };
                // `nowrap`, for GPUI's own text, is read with the rest.
                return None;
            }
            "text-wrap" | "text-wrap-style" => {
                let mut style = TextWrap::Auto;
                for term in terms {
                    let Term::Ident(word) = term else {
                        return Some(false);
                    };
                    style = match word.as_str() {
                        "auto" | "stable" => TextWrap::Auto,
                        "balance" => TextWrap::Balance,
                        "pretty" => TextWrap::Pretty,
                        "wrap" | "nowrap" if name == "text-wrap" => style,
                        _ => return Some(false),
                    };
                }
                self.text_wrap = Some(style);
                if name == "text-wrap" {
                    // The shorthand sets the mode too: `nowrap` where it says so, and `wrap` where it doesn't, the
                    // way spaces collapse kept. `nowrap`, for GPUI's own text, is read with the rest.
                    let nowrap = (terms.iter())
                        .any(|term| matches!(term, Term::Ident(word) if word == "nowrap"));
                    self.white_space = Some(match (nowrap, self.white_space) {
                        (true, Some(WhiteSpace::Pre | WhiteSpace::PreWrap)) => WhiteSpace::Pre,
                        (true, _) => WhiteSpace::Nowrap,
                        (false, Some(WhiteSpace::Pre | WhiteSpace::PreWrap)) => WhiteSpace::PreWrap,
                        (false, Some(WhiteSpace::PreLine)) => WhiteSpace::PreLine,
                        (false, _) => WhiteSpace::Normal,
                    });
                    return None;
                }
                return Some(true);
            }
            "word-break" => {
                self.word_break = Some(match terms {
                    [Term::Ident(word)] if word == "break-all" => WordBreak::BreakAll,
                    [Term::Ident(word)]
                        if matches!(word.as_str(), "normal" | "keep-all" | "break-word") =>
                    {
                        if word == "break-word" {
                            self.overflow_wrap = Some(OverflowWrap::Anywhere);
                        }
                        WordBreak::Normal
                    }
                    _ => return Some(false),
                });
                return Some(true);
            }
            "overflow-wrap" | "word-wrap" => {
                self.overflow_wrap = Some(match terms {
                    [Term::Ident(word)] if word == "anywhere" => OverflowWrap::Anywhere,
                    [Term::Ident(word)] if word == "break-word" => OverflowWrap::BreakWord,
                    [Term::Ident(word)] if word == "normal" => OverflowWrap::Normal,
                    _ => return Some(false),
                });
                return Some(true);
            }
            "text-indent" => {
                let [term] = terms else {
                    return Some(false);
                };
                self.text_indent = length(term, reading);
                return Some(self.text_indent.is_some());
            }
            "vertical-align" => {
                let [term] = terms else {
                    return Some(false);
                };
                self.vertical_align = match term {
                    Term::Ident(word) => match word.as_str() {
                        "baseline" => Some(Vertical::Baseline),
                        "sub" => Some(Vertical::Sub),
                        "super" => Some(Vertical::Super),
                        "middle" => Some(Vertical::Middle),
                        "top" | "text-top" => Some(Vertical::Top),
                        "bottom" | "text-bottom" => Some(Vertical::Bottom),
                        _ => return Some(false),
                    },
                    term => Some(Vertical::Raised(length(term, reading)?)),
                };
                return Some(true);
            }
            _ => {}
        }
        let Css { extra, columns, .. } = self;
        let one = match terms {
            [one] => Some(one),
            _ => None,
        };
        let ident = match one {
            Some(Term::Ident(ident)) => Some(ident.as_str()),
            _ => None,
        };
        let one_time = one.and_then(|term| time(term, reading));
        fn set<T>(slot: &mut Option<T>, value: Option<T>) -> bool {
            let read = value.is_some();
            if read {
                *slot = value;
            }
            read
        }
        Some(match name {
            // A shorthand sets every longhand of its own: those set on their own before it no longer hold.
            "transition" => {
                let read = set(&mut extra.transitions, transitions(terms, reading));
                if read {
                    extra.transition_duration = None;
                    extra.transition_delay = None;
                    extra.transition_easing = None;
                }
                read
            }
            // A list is each transition's in turn, round again where there are more of them.
            "transition-duration" | "transition-delay" if terms.contains(&Term::Comma) => {
                let times: Option<Vec<Duration>> = (terms.split(|term| *term == Term::Comma))
                    .map(|one| match one {
                        [one] => time(one, reading),
                        _ => None,
                    })
                    .collect();
                let (Some(times), Some(transitions)) = (times, &mut extra.transitions) else {
                    return Some(false);
                };
                for (transition, time) in transitions.iter_mut().zip(times.iter().cycle()) {
                    match name {
                        "transition-delay" => transition.delay = *time,
                        _ => transition.duration = *time,
                    }
                }
                match name {
                    "transition-delay" => extra.transition_delay = None,
                    _ => extra.transition_duration = None,
                }
                true
            }
            "transition-duration" => set(&mut extra.transition_duration, one_time),
            "transition-delay" => set(&mut extra.transition_delay, one_time),
            "transition-timing-function" => set(
                &mut extra.transition_easing,
                one.and_then(|term| easing(term, reading)),
            ),
            "animation" => {
                let read = set(&mut extra.animations, animations(terms, reading));
                if read {
                    extra.animation_duration = None;
                    extra.animation_delay = None;
                    extra.animation_count = None;
                    extra.animation_paused = None;
                }
                read
            }
            "animation-play-state" => set(
                &mut extra.animation_paused,
                match ident {
                    Some("paused") => Some(true),
                    Some("running") => Some(false),
                    _ => None,
                },
            ),
            "animation-duration" => set(&mut extra.animation_duration, one_time),
            "animation-delay" => set(&mut extra.animation_delay, one_time),
            "animation-iteration-count" => set(
                &mut extra.animation_count,
                match ident {
                    Some("infinite") => Some(f32::INFINITY),
                    _ => one.and_then(number),
                },
            ),
            "transform" => set(&mut extra.transform, transform(terms, reading)),
            "rotate" => set(
                &mut extra.rotate,
                match ident {
                    Some("none") => Some(0.),
                    _ => one.and_then(|term| quarters(term, reading)),
                },
            ),
            // `inset()` of lengths and shares of the box, with square corners; `round`, and any other shape, isn't
            // read.
            "clip-path" => set(
                &mut extra.clip,
                match terms {
                    [Term::Ident(none)] if none == "none" => Some(None),
                    [Term::Function(inset, inner)] if inset == "inset" => {
                        expand(self::terms(inner), reading, 0)
                            .and_then(|terms| sides(&terms, reading))
                            .filter(|sides| {
                                sides.iter().all(|side| {
                                    matches!(side, Len::Px(_) | Len::Em(_) | Len::Percent(_))
                                })
                            })
                            .map(Some)
                    }
                    _ => None,
                },
            ),
            "background-image" => set(&mut extra.layers, super::layers::images(terms, reading)),
            "background-clip" | "-webkit-background-clip" => {
                extra.filled = ident == Some("text");
                true
            }
            "background-size" | "background-position" | "background-repeat" => {
                if name == "background-position" {
                    extra.layers_at = super::layers::first_place(terms, reading);
                }
                match &mut extra.layers {
                    Some(layers) => super::layers::lay(layers, name, terms, reading).is_some(),
                    None => true,
                }
            }
            "mask-image" | "-webkit-mask-image" | "mask" => match terms {
                [Term::Ident(none)] if none == "none" => {
                    (extra.fade, extra.masks) = (Some(Vec::new()), None);
                    true
                }
                _ => {
                    // Several are laid as `mask-composite: intersect` lays them, which is how the kit does.
                    let fades: Option<Vec<Fade>> = terms
                        .split(|term| *term == Term::Comma)
                        .map(|mask| Fade::read(mask, reading))
                        .collect();
                    match fades {
                        Some(fades) => {
                            (extra.fade, extra.masks) = (Some(fades), None);
                            true
                        }
                        None => set(&mut extra.masks, super::layers::images(terms, reading)),
                    }
                }
            },
            // Only `intersect` is written, and drawn.
            "mask-composite" => ident == Some("intersect"),
            "translate" => {
                let lens: Option<Vec<Len>> =
                    terms.iter().map(|term| length(term, reading)).collect();
                set(
                    &mut extra.translate,
                    match (ident, lens.as_deref()) {
                        (Some("none"), _) => Some((Len::Px(0.), Len::Px(0.))),
                        (_, Some([x])) => Some((*x, Len::Px(0.))),
                        (_, Some([x, y])) => Some((*x, *y)),
                        _ => None,
                    },
                )
            }
            "transform-origin" => {
                let share = |term: &Term| match term {
                    Term::Ident(side) => match side.as_str() {
                        "left" | "top" => Some(0.),
                        "center" => Some(0.5),
                        "right" | "bottom" => Some(1.),
                        _ => None,
                    },
                    Term::Percent(share) => Some(share / 100.),
                    Term::Number(zero) if *zero == 0. => Some(0.),
                    _ => None,
                };
                let vertical = |term: &Term| matches!(term, Term::Ident(side) if side == "top" || side == "bottom");
                set(
                    &mut extra.origin,
                    match terms {
                        [one] if vertical(one) => share(one).map(|y| (0.5, y)),
                        [one] => share(one).map(|x| (x, 0.5)),
                        [x, y] if vertical(x) => share(y).zip(share(x)),
                        [x, y] => share(x).zip(share(y)),
                        _ => None,
                    },
                )
            }
            "outline" => {
                let mut width = 3.;
                let mut colour = None;
                let mut none = false;
                for term in terms {
                    match term {
                        Term::Ident(word) if word == "none" => none = true,
                        Term::Ident(style)
                            if matches!(style.as_str(), "solid" | "auto" | "dashed" | "dotted") => {
                        }
                        term => match (length(term, reading), colour_of(term, reading)) {
                            (Some(Len::Px(px)), _) => width = px,
                            (_, Some(read)) => colour = Some(read),
                            _ => return Some(false),
                        },
                    }
                }
                extra.outline = Some((if none { 0. } else { width }, colour));
                extra.outline_line = terms.iter().find_map(line_of);
                true
            }
            "outline-offset" => set(
                &mut extra.outline_offset,
                one.and_then(|term| length(term, reading))
                    .and_then(|len| len.px(0.)),
            ),
            "scroll-padding" => match super::sides(terms, reading) {
                Some(sides) => {
                    extra.scroll_padding = sides.map(|len| len.px(0.));
                    true
                }
                None => false,
            },
            "scroll-padding-inline" => {
                let across = one.and_then(|term| length(term, reading));
                let across = across.and_then(|len| len.px(0.));
                (extra.scroll_padding[1], extra.scroll_padding[3]) = (across, across);
                across.is_some()
            }
            "scroll-padding-top" => set(
                &mut extra.scroll_padding[0],
                one.and_then(|term| length(term, reading))
                    .and_then(|len| len.px(0.)),
            ),
            "outline-color" => match one.and_then(|term| colour_of(term, reading)) {
                Some(colour) => {
                    let width = extra.outline.map_or(3., |(width, _)| width);
                    extra.outline = Some((width, Some(colour)));
                    true
                }
                None => false,
            },
            "cursor" => set(&mut extra.cursor, ident.and_then(cursor)),
            "content" => {
                extra.content_attr = match one {
                    Some(Term::Function(attr, name)) if attr == "attr" => {
                        Some(name.trim().to_owned().into())
                    }
                    _ => None,
                };
                let read = extra.content_attr.is_some();
                set(
                    &mut extra.content,
                    match one {
                        Some(Term::Function(..)) if read => Some(Some(SharedString::default())),
                        Some(Term::Quoted(text)) => Some(Some(text.clone().into())),
                        Some(Term::Ident(none)) if none == "none" || none == "normal" => Some(None),
                        _ => None,
                    },
                )
            }
            "z-index" => set(
                &mut extra.z_index,
                match one {
                    Some(Term::Number(level)) => Some(Some(*level as i32)),
                    Some(Term::Token(Token::Z(level))) => Some(Some(*level)),
                    Some(Term::Function(name, inner)) if name == "calc" => {
                        calc::calc_level(inner, reading).map(Some)
                    }
                    Some(Term::Ident(auto)) if auto == "auto" => Some(None),
                    _ => None,
                },
            ),
            "isolation" => set(
                &mut extra.isolated,
                match ident {
                    Some("isolate") => Some(true),
                    Some("auto") => Some(false),
                    _ => None,
                },
            ),
            "pointer-events" => set(
                &mut extra.pointer_events,
                match ident {
                    Some("none") => Some(false),
                    Some("auto" | "all") => Some(true),
                    _ => None,
                },
            ),
            "user-select" | "-webkit-user-select" => set(
                &mut extra.selects,
                match ident {
                    Some("none") => Some(false),
                    Some("text" | "auto" | "all" | "contain") => Some(true),
                    _ => None,
                },
            ),
            "visibility" => set(
                &mut extra.visible,
                match ident {
                    Some("hidden" | "collapse") => Some(false),
                    Some("visible") => Some(true),
                    _ => None,
                },
            ),
            "grid-template-columns" => {
                // The gallery's own grid, of rows of cells, still reads the list its way.
                let read = set(&mut extra.template_columns, grid_tracks(terms, reading));
                if let Some(read) = tracks(terms, reading) {
                    *columns = Some(read);
                }
                read
            }
            "grid-template-rows" => set(&mut extra.template_rows, grid_tracks(terms, reading)),
            "grid-auto-rows" => set(&mut extra.auto_row_sizes, auto_tracks(terms, reading)),
            "grid-auto-columns" => set(&mut extra.auto_column_sizes, auto_tracks(terms, reading)),
            "grid-auto-flow" => set(
                &mut extra.flow_column,
                match ident {
                    Some("column") => Some(true),
                    Some("row") => Some(false),
                    _ => None,
                },
            ),
            "grid-column" => set(&mut extra.column, placement(terms)),
            "grid-row" => set(&mut extra.row, placement(terms)),
            "grid-area" => match terms {
                [Term::Ident(name)] if name != "auto" => {
                    extra.area = Some(name.clone().into());
                    (extra.row, extra.column) = (None, None);
                    true
                }
                // `row-start / column-start / row-end / column-end`, each line a number, `span n` or `auto`.
                _ => match area(terms) {
                    Some((row, column)) => {
                        extra.area = None;
                        (extra.row, extra.column) = (Some(row), Some(column));
                        true
                    }
                    None => false,
                },
            },
            "grid-template-areas" => {
                let rows: Option<Vec<Vec<SharedString>>> = terms
                    .iter()
                    .map(|term| match term {
                        Term::Quoted(row) => Some(
                            row.split_ascii_whitespace()
                                .map(|cell| SharedString::from(cell.to_owned()))
                                .collect(),
                        ),
                        _ => None,
                    })
                    .collect();
                set(
                    &mut extra.areas,
                    rows.filter(|rows| !rows.is_empty()).map(Rc::from),
                )
            }
            // `rows / columns`.
            "grid-template" => {
                let mut halves = terms.split(|term| *term == Term::Slash);
                let (Some(rows), Some(columns), None) =
                    (halves.next(), halves.next(), halves.next())
                else {
                    return Some(false);
                };
                let (Some(rows), Some(columns)) =
                    (grid_tracks(rows, reading), grid_tracks(columns, reading))
                else {
                    return Some(false);
                };
                extra.template_rows = Some(rows);
                extra.template_columns = Some(columns);
                true
            }
            "container-type" => {
                extra.container_block = Some(ident == Some("size"));
                set(
                    &mut extra.container,
                    match ident {
                        Some("normal") => Some(false),
                        Some("inline-size" | "size") => Some(true),
                        _ => None,
                    },
                )
            }
            "container-name" => set(
                &mut extra.container_name,
                ident.map(|name| name.to_owned().into()),
            ),
            // `container: name / inline-size`.
            "container" => match terms {
                [Term::Ident(name), Term::Slash, Term::Ident(kind)] => {
                    extra.container_name = Some(name.clone().into());
                    extra.container = Some(kind != "normal");
                    extra.container_block = Some(kind == "size");
                    true
                }
                [Term::Ident(name)] => {
                    extra.container_name = Some(name.clone().into());
                    true
                }
                _ => false,
            },
            "aspect-ratio" => set(
                &mut extra.aspect_ratio,
                match terms {
                    [Term::Number(ratio)] => Some(*ratio),
                    [Term::Number(width), Term::Slash, Term::Number(height)] if *height != 0. => {
                        Some(width / height)
                    }
                    _ => None,
                },
            ),
            "order" => set(
                &mut extra.order,
                one.and_then(number).map(|order| order as i32),
            ),
            "box-sizing" => set(
                &mut extra.content_box,
                match ident {
                    Some("content-box") => Some(true),
                    Some("border-box") => Some(false),
                    _ => None,
                },
            ),
            // `column-width` in px, as the kit says it: one in em waits for the font, and none is.
            "columns" | "column-count" | "column-width" => {
                let mut said = match name {
                    "columns" => (None, None),
                    _ => extra.multicol.unwrap_or_default(),
                };
                match name {
                    "column-count" => said.0 = None,
                    "column-width" => said.1 = None,
                    _ => {}
                }
                for term in terms {
                    match term {
                        Term::Ident(auto) if &**auto == "auto" => {}
                        Term::Number(count) if *count >= 1. && name != "column-width" => {
                            said.0 = Some(*count as u16)
                        }
                        Term::Dimension(width, unit)
                            if &**unit == "px" && name != "column-count" =>
                        {
                            said.1 = Some(*width)
                        }
                        _ => return Some(false),
                    }
                }
                extra.multicol = Some(said);
                true
            }
            // `sideways-rl` turns every letter, which is all `vertical-rl` does to the Latin the kit sets. Lines
            // that go left to right (`vertical-lr`) aren't drawn.
            "writing-mode" => set(
                &mut extra.vertical,
                match ident {
                    Some("vertical-rl" | "sideways-rl") => Some(true),
                    Some("horizontal-tb") => Some(false),
                    _ => None,
                },
            ),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;

    #[test]
    fn an_area_places_its_row_and_its_column() {
        let one = Placement {
            start: Some(1),
            ..Placement::default()
        };
        assert_eq!(area(&terms("1 / 1")), Some((one, one)));
        assert_eq!(area(&terms("1 / 2 / 3 / 4 / 5")), None);
    }
}
