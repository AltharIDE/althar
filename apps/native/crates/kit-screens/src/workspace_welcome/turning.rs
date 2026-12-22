//! A page turning into the next (`morph.ts`): the title and the line, and the eyebrow where both pages have one, go from
//! where they stood into where their match stands, at its size, the old clearing before the new comes in; the rest of the
//! page before fades out over the new one, which fades in under it.
//!
//! The web lays still copies of the page before over the next. Here the page before is drawn again, still, from its
//! number: [`Stand`] keeps where the card and each piece stood in the window, and [`Still`] draws a copy there, moved.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    motion::{LINEAR, Moved, Timing, mix},
    observe::gliding,
};
use althar_tokens::{CubicBezier, Easing};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Edges, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Point, Position, Size, Style, Window, point,
    px, size,
};

/// What of a page goes into the next's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Piece {
    Eyebrow,
    Title,
    Line,
}

impl Piece {
    pub(super) const ALL: [Piece; 3] = [Piece::Eyebrow, Piece::Title, Piece::Line];

    /// How big its type is on a page, in px, and whether it is centred there; none where the page has none. `card`, how
    /// wide the page's card is, and `whole`, the window.
    pub(super) fn on(self, page: usize, card: f32, whole: f32) -> Option<(f32, bool)> {
        Some(match (page, self) {
            (0, Piece::Eyebrow) => (11.5, false),
            // Smaller in the narrowest window, of the 640 px the page has inside its padding.
            (0, Piece::Title) if card - 56. <= 640. => (40., false),
            (0, Piece::Title) => (52., false),
            (1, Piece::Title) => (34., false),
            (0 | 1, Piece::Line) => (14.5, false),
            (2, Piece::Eyebrow) => (11.5, true),
            (2, Piece::Title) => ((whole * 0.064).clamp(44., 72.), true),
            (2, Piece::Line) => (15., true),
            _ => return None,
        })
    }
}

/// How far a piece's words stand past its box, over and under it, its type `font` px: what the web lines up is its
/// letters, each measure of them a whole pixel, which a title's tight lines are shorter than and a line's are not.
fn past(page: usize, piece: Piece, font: f32) -> (f32, f32) {
    let line = |font: f32, height: f32| {
        let letters = (font * 0.96875).round() + (font * 0.241_211).round();
        let over = ((font * height - letters) / 2.).floor();
        (-over, letters - font * height + over)
    };
    match piece {
        Piece::Eyebrow => (0., 0.),
        Piece::Line => line(font, 1.5),
        // The arrival's starts with its small "Welcome to".
        Piece::Title if page == super::LAST => (line(font * 0.36, 1.02).0, line(font, 1.02).1),
        Piece::Title => line(font, 1.02),
    }
}

/// How a turn is paced: how long it takes, how fast the old page clears, and when the new one comes in and for how long.
pub(super) struct Pace {
    pub glide: Timing,
    out: Duration,
    in_at: Duration,
    in_for: Duration,
}

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// From one page of the card to another.
static STEP: Pace = Pace {
    glide: Timing {
        duration: ms(560),
        easing: Easing::CubicBezier(CubicBezier::new(0.4, 0., 0.1, 1.)),
    },
    out: ms(200),
    in_at: ms(140),
    in_for: ms(320),
};
/// The card opening into the window, or closing back from it.
static OPENING: Pace = Pace {
    glide: Timing {
        duration: ms(960),
        easing: Easing::CubicBezier(CubicBezier::new(0.55, 0., 0.15, 1.)),
    },
    out: ms(300),
    in_at: ms(320),
    in_for: ms(520),
};

impl Pace {
    /// How far the page before has cleared, as its opacity.
    pub(super) fn out(&self, elapsed: Duration) -> f32 {
        1. - share(elapsed, Duration::ZERO, self.out)
    }

    /// How far the new page has come in, as its opacity.
    pub(super) fn comes(&self, elapsed: Duration) -> f32 {
        share(elapsed, self.in_at, self.in_for)
    }
}

fn share(elapsed: Duration, after: Duration, length: Duration) -> f32 {
    let linear = Timing {
        duration: length,
        easing: LINEAR,
    };
    linear.after(after, elapsed)
}

/// How a piece fades, by how far its turn is: the old clears by 0.38 of it, the new comes in from 0.3 to 0.8.
fn fades(old: bool, along: f32) -> f32 {
    match old {
        true => 1. - (along / 0.38).clamp(0., 1.),
        false => ((along - 0.3) / 0.5).clamp(0., 1.),
    }
}

/// What stands where in the window: the card, its paper and its head, and each piece by its page.
#[derive(Default)]
pub(super) struct Stood {
    pub card: Bounds<Pixels>,
    pub paper: Bounds<Pixels>,
    pub head: Bounds<Pixels>,
    pieces: HashMap<(usize, Piece), Bounds<Pixels>>,
}

pub(super) type Stands = Rc<RefCell<Stood>>;

/// A turn under way.
#[derive(Clone, Copy)]
pub(super) struct Turning {
    pub from: usize,
    pub to: usize,
    pub since: Instant,
    /// Where the card, its paper and its head stood as it was asked for.
    pub card: Bounds<Pixels>,
    pub paper: Bounds<Pixels>,
    pub head: Bounds<Pixels>,
}

impl Turning {
    pub(super) fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.since)
    }

    /// Whether what goes across has yet to land.
    pub(super) fn runs(&self, now: Instant) -> bool {
        self.elapsed(now) < self.pace().glide.duration
    }

    /// Whether anything of it still moves: opened, the paper melts a while longer.
    pub(super) fn shows(&self, now: Instant) -> bool {
        self.runs(now) || self.opens() && self.elapsed(now) < MELTS
    }

    pub(super) fn pace(&self) -> &'static Pace {
        match self.opens() || self.closes() {
            true => &OPENING,
            false => &STEP,
        }
    }

    pub(super) fn opens(&self) -> bool {
        self.to == super::LAST
    }

    pub(super) fn closes(&self) -> bool {
        self.from == super::LAST
    }

    /// Whether a piece of the page turned from goes into one on the page turned to.
    pub(super) fn pairs(&self, piece: Piece) -> bool {
        let on = |page| piece.on(page, 0., 0.).is_some();
        on(self.from) && on(self.to)
    }

    /// The paper as far as it is, going to `to`: where it stands, how round its corners are, and how much it shows.
    /// Opening, it stands past the window's edges a while as it goes.
    fn paper(&self, to: Bounds<Pixels>, elapsed: Duration) -> (Bounds<Pixels>, f32, f32) {
        let along = self.pace().glide.progress(elapsed);
        let go = |a: Pixels, b: Pixels| a + (b - a) * along;
        let at = Bounds::new(
            point(
                go(self.paper.left(), to.left()),
                go(self.paper.top(), to.top()),
            ),
            size(
                go(self.paper.size.width, to.size.width),
                go(self.paper.size.height, to.size.height),
            ),
        );
        // Its corners are scaled with it, from the card's.
        let (card, shows) = match self.opens() {
            true => (
                self.paper,
                1. - share(elapsed, MELTS.mul_f32(0.4), MELTS.mul_f32(0.6)),
            ),
            false => (
                to,
                share(elapsed, Duration::ZERO, self.pace().glide.duration / 2),
            ),
        };
        let round = 20. * f32::from(at.size.width) / f32::from(card.size.width).max(1.);
        (at, round, shows)
    }
}

/// How long the paper takes to go, opened into the window.
const MELTS: Duration = ms(1300);
/// How far past the window's edges it grows, so its corners are never seen there.
pub(super) const PAST: Pixels = px(32.);

/// What a [`Stand`] keeps the place of.
#[derive(Clone, Copy)]
pub(super) enum What {
    Card,
    /// The head, which comes from where it was, that much of the way still to go.
    Head(Option<(Bounds<Pixels>, f32)>),
    Piece(usize, Piece),
}

/// A part whose place in the window is kept as it is drawn, for a turn to read.
pub(super) struct Stand {
    pub stands: Stands,
    pub what: What,
    pub child: AnyElement,
}

impl Element for Stand {
    type RequestLayoutState = ();
    /// What is left of a pixel it is moved by, which it is painted by.
    type PrepaintState = Point<Pixels>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Point<Pixels> {
        let mut offset = Point::default();
        {
            let mut stood = self.stands.borrow_mut();
            match self.what {
                What::Card => stood.card = bounds,
                What::Head(gliding) => {
                    if let Some((from, left)) = gliding {
                        offset = (from.origin - bounds.origin) * left;
                    }
                    stood.head = Bounds::new(bounds.origin + offset, bounds.size);
                }
                What::Piece(page, piece) => {
                    stood.pieces.insert((page, piece), bounds);
                }
            }
        }
        let (whole, rest) = Moved::whole(offset, window.scale_factor());
        gliding(offset, 1., None, || {
            window.with_element_offset(whole, |window| {
                Moved::painted(1., rest, bounds.origin, window, |window| {
                    self.child.prepaint(window, cx)
                })
            });
        });
        rest
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        rest: &mut Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        Moved::painted(1., *rest, bounds.origin, window, |window| {
            self.child.paint(window, cx)
        });
    }
}

/// Draws a copy at its opacity and its size, and how big its type is, or how round its corners are.
pub(super) type Makes = Box<dyn Fn(f32, Size<Pixels>, f32) -> AnyElement>;
/// A copy, where it is laid, and how far it is moved from there and scaled.
type Laid = (AnyElement, Bounds<Pixels>, (Point<Pixels>, f32));
/// What a page's piece says, its type that big, no wider than it is.
pub(super) type Words = Box<dyn Fn(usize, f32) -> AnyElement>;

/// A still copy laid over the page: the card before, where it stood, or a piece on its way; and the card's paper, on its.
pub(super) enum Copied {
    Card(Option<AnyElement>),
    /// A piece of the page turned from (`old`), or its match, coming from there.
    Piece {
        piece: Piece,
        old: bool,
        words: Words,
        makes: Makes,
    },
    /// The paper.
    Paper(Makes),
}

/// Where what a piece says starts, or its middle where it meets its match by that.
/// `past`: how far its letters stand past it, over and under.
fn anchor(
    at: Bounds<Pixels>,
    past: (f32, f32),
    wide: Pixels,
    centred: bool,
    center: bool,
) -> Point<Pixels> {
    let (over, under) = past;
    let left = match centred {
        true => at.left() + (at.size.width - wide) / 2.,
        false => at.left(),
    };
    match center {
        true => point(left + wide / 2., at.center().y + px((under - over) / 2.)),
        false => point(left, at.top() - px(over)),
    }
}

/// How far a copy at `a` moves, and by what it scales about its top left, to have its words on those at `b`.
fn onto(
    (a, a_at): (Bounds<Pixels>, Point<Pixels>),
    b_at: Point<Pixels>,
    scale: f32,
) -> (Point<Pixels>, f32) {
    (b_at - a.origin - (a_at - a.origin) * scale, scale)
}

pub(super) struct Still {
    pub turning: Turning,
    pub stands: Stands,
    pub elapsed: Duration,
    pub copied: Copied,
}

impl Still {
    /// What is drawn, and where. `bounds`: what it is laid over.
    fn laid(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Option<Laid> {
        let turning = self.turning;
        let still = (Point::default(), 1.);
        match &mut self.copied {
            Copied::Card(card) => Some((card.take()?, turning.card, still)),
            Copied::Paper(makes) => {
                let to = match turning.opens() {
                    true => bounds.dilate(PAST),
                    false => bounds,
                };
                let (at, round, shows) = turning.paper(to, self.elapsed);
                self.stands.borrow_mut().paper = at;
                Some((makes(shows, at.size, round), at, still))
            }
            Copied::Piece {
                piece,
                old,
                words,
                makes,
            } => {
                let (page, other) = match *old {
                    true => (turning.from, turning.to),
                    false => (turning.to, turning.from),
                };
                let whole = f32::from(window.viewport_size().width);
                let (at, match_at, card) = {
                    let stood = self.stands.borrow();
                    let at = |page| stood.pieces.get(&(page, *piece)).copied();
                    (at(page)?, at(other)?, stood.card)
                };
                let on = |page: usize| {
                    let card = if page == turning.from {
                        turning.card
                    } else {
                        card
                    };
                    piece.on(page, card.size.width.into(), whole)
                };
                let ((font, centred), (match_font, match_centred)) = (on(page)?, on(other)?);
                let center = centred || match_centred;
                // How wide what it says is: its own words', or as many of them as its box has room for in a line.
                let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
                let mut wide =
                    |page, font| words(page, font).layout_as_root(free, window, cx).width;
                let (words, match_words) = (wide(page, font), wide(other, match_font));
                let scale = match_font / font;
                let (by, scale) = onto(
                    (
                        at,
                        anchor(
                            at,
                            past(page, *piece, font),
                            words.min(at.size.width),
                            centred,
                            center,
                        ),
                    ),
                    anchor(
                        match_at,
                        past(other, *piece, match_font),
                        match_words.min(match_at.size.width),
                        match_centred,
                        center,
                    ),
                    scale,
                );
                let glide = &turning.pace().glide;
                let along = glide.progress(self.elapsed);
                let away = if *old { along } else { 1. - along };
                let time = share(self.elapsed, Duration::ZERO, glide.duration);
                let (by, scale) = (by * away, mix(1., scale, away));
                let copy = Moved::new(makes(fades(*old, time), at.size, font), by, scale)
                    .origin(point(0., 0.));
                Some((copy.into_any_element(), at, (by, scale)))
            }
        }
    }
}

impl Element for Still {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(px(0.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let (mut copy, at, (by, scale)) = self.laid(bounds, window, cx)?;
        copy.layout_as_root(at.size.map(AvailableSpace::Definite), window, cx);
        gliding(by, scale, None, || {
            window.with_absolute_element_offset(at.origin, |window| copy.prepaint(window, cx));
        });
        Some(copy)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        copy: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(copy) = copy {
            copy.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32, wide: f32, tall: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(wide), px(tall)))
    }

    #[test]
    fn the_old_clears_before_the_new_comes_in() {
        assert_eq!((fades(true, 0.), fades(false, 0.)), (1., 0.));
        assert_eq!((fades(true, 0.38), fades(false, 0.3)), (0., 0.));
        assert_eq!((fades(true, 1.), fades(false, 0.8)), (0., 1.));
    }

    #[test]
    fn a_titles_letters_stand_past_its_box() {
        // As Chromium has them: 63 px of letters in a line of 53.04, and 41 in one of 34.68.
        let near = |(over, under): (f32, f32), to: (f32, f32)| {
            assert!(
                (over - to.0).abs() < 0.01 && (under - to.1).abs() < 0.01,
                "{over} {under}"
            );
        };
        near(past(0, Piece::Title, 52.), (5., 4.96));
        near(past(1, Piece::Title, 34.), (4., 2.32));
        near(past(2, Piece::Title, 57.6), (2., 5.25));
        near(past(0, Piece::Line, 14.5), (-2., -2.75));
    }

    #[test]
    fn words_go_onto_their_match_by_their_start_or_by_their_middles() {
        // From a title at 52 px to one at 34, both from their left.
        let (from, to) = (at(56., 319., 788., 53.), at(56., 228., 788., 35.));
        let (a, b) = (
            anchor(from, (0., 0.), px(400.), false, false),
            anchor(to, (0., 0.), px(262.), false, false),
        );
        assert_eq!(
            onto((from, a), b, 34. / 52.),
            (point(px(0.), px(-91.)), 34. / 52.)
        );
        // Onto a centred one: their middles meet, whatever stands left of the words.
        let to = at(300., 100., 200., 20.);
        let a = anchor(from, (0., 0.), px(400.), false, true);
        let b = anchor(to, (0., 0.), px(100.), true, true);
        assert_eq!(a, point(px(256.), px(345.5)));
        assert_eq!(b, point(px(400.), px(110.)));
        let (by, scale) = onto((from, a), b, 0.5);
        assert_eq!(from.origin + by + (a - from.origin) * scale, b);
    }

    fn turning(from: usize, to: usize) -> Turning {
        Turning {
            from,
            to,
            since: Instant::now(),
            card: at(100., 100., 880., 600.),
            paper: at(100., 100., 880., 600.),
            head: at(100., 100., 880., 40.),
        }
    }

    #[test]
    fn only_what_both_pages_have_goes_across() {
        assert!(turning(0, 1).pairs(Piece::Title) && turning(0, 2).pairs(Piece::Eyebrow));
        assert!(!turning(0, 1).pairs(Piece::Eyebrow) && !turning(1, 2).pairs(Piece::Eyebrow));
    }

    #[test]
    fn the_paper_grows_from_the_card_then_goes() {
        let (opening, whole) = (turning(0, 2), at(-32., -32., 1144., 864.));
        let (stands, round, shows) = opening.paper(whole, Duration::ZERO);
        assert_eq!((stands, round, shows), (opening.paper, 20., 1.));
        let (stands, _, shows) = opening.paper(whole, MELTS);
        assert_eq!((stands, shows), (whole, 0.));
        // Closing, it is whole by halfway, and lands on the card's own corners.
        let mut closing = turning(2, 1);
        closing.paper = whole;
        assert_eq!(closing.paper(closing.card, Duration::ZERO).2, 0.);
        assert_eq!(closing.paper(closing.card, ms(480)).2, 1.);
        assert_eq!(
            closing.paper(closing.card, ms(960)),
            (closing.card, 20., 1.)
        );
    }
}
