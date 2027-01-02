//! The scrollbars of whatever scrolls (`overflow: auto`), as Chromium draws them and answers the pointer: one place
//! for every scrolling div and list, so nothing that scrolls draws its own.
//!
//! An app turns them on for all its windows with [`App::set_scrollbars`]; until it does, none is drawn, measured or
//! given room. What doesn't overflow costs a comparison.
//!
//! What scrolls so scrolls by the keys too, as in Chromium: the arrows, Page Up and Page Down, Home and End, and Space
//! move the box the focus is in, or the one pressed last, once nothing else has taken the key.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::{
    AbsoluteLength, Along as _, App, Axis, Bounds, ContentMask, CursorStyle, DispatchPhase, Edges,
    Element, ElementId, EntityId, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, KeyDownEvent, Keystroke, LayoutId, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Overflow, PathBuilder, Pixels, Point, Rgba, Size, Style, Task,
    Window, fill, point, px, size,
};

/// How every box that scrolls shows its scrollbars, but for what its own style says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrollbars {
    /// Whose scrollbars they are; the system's where it says none.
    pub look: Option<ScrollbarLook>,
    /// How thick they are.
    pub size: ScrollbarSize,
    /// What they are painted with.
    pub color: ScrollbarColor,
}

/// Whose scrollbars a window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarLook {
    /// Chromium's own, on Windows and Linux: beside the content, in room taken from it, with an arrow at each end.
    Classic,
    /// macOS's where the person always shows them: beside the content, in room taken from it.
    Beside,
    /// macOS's over the content: shown while it scrolls, and wider under the pointer.
    Overlay,
    /// None drawn, as headless Chromium has it: a stable gutter alone keeps its room.
    Hidden,
}

/// CSS's `scrollbar-width`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ScrollbarSize {
    /// `auto`: as thick as the system has them.
    Auto,
    /// `thin`.
    Thin,
    /// `none`: it scrolls, and shows no scrollbar.
    None,
}

/// CSS's `scrollbar-color`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScrollbarColor {
    /// The part that moves, and the arrows.
    pub thumb: Hsla,
    /// What it moves along.
    pub track: Hsla,
}

/// CSS's `scrollbar-gutter`: the room a vertical scrollbar beside the content takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ScrollbarGutter {
    /// Only where the content overflows.
    Auto,
    /// Whether it overflows or not.
    Stable,
    /// As [`Self::Stable`], and as much on the other side.
    StableBothEdges,
}

impl Scrollbars {
    fn size_in(&self, style: &Style) -> ScrollbarSize {
        style.scrollbar_size.unwrap_or(self.size)
    }
}

impl ScrollbarLook {
    /// The one asked for, or the system's as it is now.
    pub(crate) fn of(scrollbars: &Scrollbars, cx: &App) -> Self {
        if let Some(look) = scrollbars.look {
            look
        } else if !cfg!(target_os = "macos") {
            Self::Classic
        } else if cx.should_auto_hide_scrollbars() {
            Self::Overlay
        } else {
            Self::Beside
        }
    }

    /// How thick the whole scrollbar is, in px.
    fn thickness(self, thin: bool) -> f32 {
        match (self, thin) {
            (Self::Classic, false) => 15.,
            (Self::Classic, true) => 10.,
            (Self::Beside, false) => 15.,
            (Self::Beside, true) => 11.,
            (Self::Overlay, false) => 16.,
            (Self::Overlay, true) => 14.,
            (Self::Hidden, _) if cfg!(target_os = "macos") => 0.,
            (Self::Hidden, thin) => Self::Classic.thickness(thin),
        }
    }

    /// How long an arrow's button is; macOS has none.
    fn button(self, thin: bool) -> f32 {
        match (self, thin) {
            (Self::Classic, false) => 18.,
            (Self::Classic, true) => 12.,
            _ => 0.,
        }
    }

    /// The least the thumb is long.
    fn least_thumb(self, thin: bool) -> f32 {
        match (self, thin) {
            (Self::Classic, false) => 17.,
            (Self::Classic, true) => 11.,
            (Self::Beside, false) => 20.,
            (Self::Beside, true) => 16.,
            (Self::Overlay | Self::Hidden, _) => 26.,
        }
    }

    /// How far a press on the track, or Page Down, goes in a box `visible` px long.
    fn page(self, visible: f32) -> f32 {
        let most = match self {
            Self::Classic => 0.,
            _ => visible - LINE,
        };
        (visible * 0.875).max(most).max(1.)
    }
}

/// How far an arrow goes, in px.
const LINE: f32 = 40.;
/// How long a press is held before it goes on, and between each step then.
const HELD: Duration = Duration::from_millis(if cfg!(target_os = "macos") { 500 } else { 250 });
const AGAIN: Duration = Duration::from_millis(50);
/// How long an overlay scrollbar stays once nothing scrolls, and how long it takes to go, or to widen.
const STAYS: Duration = Duration::from_millis(500);
const FADES: Duration = Duration::from_millis(250);

/// What a window is drawn on, which scrollbars are measured by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    /// How many of its pixels are one of the window's px.
    pub scale: f32,
    /// How far the window is zoomed, which a scrollbar is not.
    pub zoom: f32,
}

impl Screen {
    /// `length` of the screen's px as the whole pixels it is drawn over, in the window's px: Chromium's theme rounds how
    /// thick a scrollbar is, and how far in its thumb is, to the pixels of the display.
    fn whole(self, length: f32) -> Pixels {
        px((length * self.scale / self.zoom).round() / self.scale)
    }
}

/// The room scrollbars beside the content take, asked of the layout for a box that scrolls: nothing for overlays, for
/// one that shows none, or in an app that shows none. As thick on the screen however far the window is zoomed, as in
/// Chromium.
pub(crate) fn reserve(style: &mut Style, screen: Screen, cx: &App) {
    if style.overflow.x != Overflow::Scroll && style.overflow.y != Overflow::Scroll {
        return;
    }
    let Some((scrollbars, look)) = cx.scrollbars else {
        return;
    };
    let size = scrollbars.size_in(style);
    if size == ScrollbarSize::None || look == ScrollbarLook::Overlay {
        return;
    }
    let thick = screen.whole(look.thickness(size == ScrollbarSize::Thin));
    let gutter = style.scrollbar_gutter.unwrap_or(ScrollbarGutter::Auto);
    if look == ScrollbarLook::Hidden && gutter == ScrollbarGutter::Auto {
        return;
    }
    style.scrollbar_width = thick.into();
    style.scrollbar_gutter = Some(gutter);
    if gutter == ScrollbarGutter::StableBothEdges
        && style.overflow.y == Overflow::Scroll
        && let AbsoluteLength::Pixels(left) = &mut style.border_widths.left
    {
        // Only the layout reads this copy of the style: the border as painted is as it was.
        *left += thick;
    }
}

/// The room a vertical scrollbar takes of a list, which lays out its own content.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gutter {
    thick: Pixels,
    when: ScrollbarGutter,
    hidden: bool,
}

/// The room `style`'s vertical scrollbar takes: none for overlays, or in an app that shows none.
pub(crate) fn gutter(style: &Style, screen: Screen, cx: &App) -> Gutter {
    let thick = (cx.scrollbars)
        .filter(|(_, look)| *look != ScrollbarLook::Overlay)
        .and_then(|(scrollbars, look)| match scrollbars.size_in(style) {
            ScrollbarSize::None => None,
            size => Some(look.thickness(size == ScrollbarSize::Thin)),
        });
    Gutter {
        thick: screen.whole(thick.unwrap_or(0.)),
        when: style.scrollbar_gutter.unwrap_or(ScrollbarGutter::Auto),
        hidden: (cx.scrollbars).is_some_and(|(_, look)| look == ScrollbarLook::Hidden),
    }
}

impl Gutter {
    /// How much of it is taken where the content overflows, or doesn't.
    pub(crate) fn right(self, over: bool) -> Pixels {
        if self.when != ScrollbarGutter::Auto || (over && !self.hidden) {
            self.thick
        } else {
            px(0.)
        }
    }

    pub(crate) fn beside(self, mut insets: Edges<Pixels>, over: bool) -> Edges<Pixels> {
        insets.right += self.right(over);
        if self.when == ScrollbarGutter::StableBothEdges {
            insets.left += self.thick;
        }
        insets
    }

    pub(crate) fn changes(self, before: bool, over: bool) -> bool {
        self.right(before) != self.right(over)
    }
}

/// What a box's scrollbars scroll.
pub(crate) trait Scrolls: 'static {
    /// How far it has scrolled: negative, as GPUI moves content.
    fn offset(&self) -> Point<Pixels>;
    fn scroll_to(&self, offset: Point<Pixels>, window: &mut Window, cx: &mut App);
    /// Its thumb is taken hold of, or let go.
    fn held(&self, _: bool) {}
}

/// Where the content of a scrolling box is, for its scrollbars.
pub(crate) struct Scrolling {
    /// The box inside its borders.
    pub inside: Bounds<Pixels>,
    /// The room its scrollbars have beside its content: the vertical one's width, and the horizontal one's height.
    pub room: Size<Pixels>,
    pub offset: Point<Pixels>,
    /// The furthest it scrolls each way.
    pub max: Point<Pixels>,
}

impl Scrolling {
    /// What its content shows in, where scrollbars take room beside it.
    pub(crate) fn beside_scrollbars(&self) -> Option<ContentMask<Pixels>> {
        (self.room.width > px(0.) || self.room.height > px(0.)).then(|| ContentMask {
            bounds: Bounds::new(self.inside.origin, self.inside.size - self.room),
        })
    }
}

/// A part of a scrollbar, as the pointer meets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Back,
    Forward,
    Thumb,
    Track,
}

/// One scrollbar as a frame draws it. Lengths are along its axis, in px of the window.
#[derive(Clone, Debug)]
struct Bar {
    axis: Axis,
    look: ScrollbarLook,
    thin: bool,
    /// How long a px of the screen's is in the window's own, which are larger where it is zoomed.
    unit: f32,
    color: ScrollbarColor,
    bounds: Bounds<Pixels>,
    /// Where the track starts and how long it is, between the arrows.
    track: (f32, f32),
    /// Where the thumb starts and how long it is, where there is room for one.
    thumb: Option<(f32, f32)>,
    visible: f32,
    offset: f32,
    max: f32,
    /// How much of it shows, and how far it has widened under the pointer: overlays alone fall short of 1.
    alpha: f32,
    wide: f32,
}

impl Bar {
    fn new(
        axis: Axis,
        (look, thin, unit): (ScrollbarLook, bool, f32),
        color: ScrollbarColor,
        bounds: Bounds<Pixels>,
        scrolling: &Scrolling,
        scale: f32,
    ) -> Self {
        let round = |length: f32| (length * scale).round() / scale;
        let start = f32::from(bounds.origin.along(axis));
        let length = f32::from(bounds.size.along(axis));
        // A horizontal scrollbar's height comes off what shows down, and a vertical one's width off across.
        let visible = f32::from(scrolling.inside.size.along(axis) - scrolling.room.along(axis));
        let max = f32::from(scrolling.max.along(axis));
        let offset = f32::from(-scrolling.offset.along(axis)).clamp(0., max.max(0.));
        let button = round(look.button(thin) * unit);
        let button = if length < 2. * button {
            round(length / 2.)
        } else {
            button
        };
        let track = (start + button, (length - 2. * button).max(0.));
        let long =
            round(visible / (visible + max) * track.1).max(round(look.least_thumb(thin) * unit));
        let thumb = (max > 0. && long < track.1).then(|| {
            let travel = track.1 - long;
            let at = (offset * travel / max * scale).floor() / scale;
            // Scrolled at all, it has left its end.
            let at = if offset > 0. { at.max(1. / scale) } else { at };
            (track.0 + at.min(travel), long)
        });
        Self {
            axis,
            look,
            thin,
            unit,
            color,
            bounds,
            track,
            thumb,
            visible,
            offset,
            max,
            alpha: 1.,
            wide: 1.,
        }
    }

    fn along(&self, position: Point<Pixels>) -> f32 {
        f32::from(position.along(self.axis))
    }

    fn part_at(&self, position: Point<Pixels>) -> Part {
        let at = self.along(position);
        match self.thumb {
            _ if at < self.track.0 => Part::Back,
            _ if at >= self.track.0 + self.track.1 => Part::Forward,
            Some((start, long)) if (start..start + long).contains(&at) => Part::Thumb,
            _ => Part::Track,
        }
    }

    /// How far the content goes for each px of the thumb.
    fn ratio(&self) -> f32 {
        self.thumb
            .map_or(0., |(_, long)| self.max / (self.track.1 - long))
    }

    /// The box of a length of it, `inset` from its near side and `thick` across.
    fn piece(&self, (start, long): (f32, f32), inset: f32, thick: f32) -> Bounds<Pixels> {
        match self.axis {
            Axis::Vertical => Bounds::new(
                point(self.bounds.origin.x + px(inset), px(start)),
                size(px(thick), px(long)),
            ),
            Axis::Horizontal => Bounds::new(
                point(px(start), self.bounds.origin.y + px(inset)),
                size(px(long), px(thick)),
            ),
        }
    }

    /// Where the thumb is painted: inside the length it moves by, and between the scrollbar's sides.
    fn painted_thumb(&self, (start, long): (f32, f32), scale: f32) -> Bounds<Pixels> {
        let of = |px: f32| px * self.unit;
        let screen = Screen {
            scale,
            zoom: 1. / self.unit,
        };
        let whole = f32::from(screen.whole(self.look.thickness(self.thin)));
        match self.look {
            ScrollbarLook::Classic => {
                let beside = f32::from(screen.whole(if self.thin { 2. } else { 3. }));
                self.piece((start, long), beside, whole - 2. * beside)
            }
            ScrollbarLook::Beside => {
                let (near, far) = if self.thin { (2., 3.) } else { (4., 3.) };
                let (near, far) = (of(near), of(far));
                self.piece((start + of(3.), long - of(6.)), near, whole - near - far)
            }
            ScrollbarLook::Overlay | ScrollbarLook::Hidden => {
                let narrow = of(if self.thin { 10. } else { 12. });
                let girth = ((narrow + (whole - narrow) * self.wide) * scale).round() / scale;
                let thick = (girth - of(5.)).max(of(6.));
                let at = (start + of(2.), long - of(4.));
                self.piece(at, whole - of(2.) - thick, thick)
            }
        }
    }

    fn paint(&self, part: Option<Part>, held: Option<Part>, window: &mut Window) {
        let scale = window.scale_factor();
        if !self.color.track.is_transparent() && self.look != ScrollbarLook::Overlay {
            window.paint_quad(fill(self.bounds, self.color.track));
        }
        let colour = |of: Part| {
            // An overlay's thumb is the colour given, whatever the pointer does.
            let lit = held == Some(of) || (held.is_none() && part == Some(of));
            let colour = if lit && self.look != ScrollbarLook::Overlay {
                standing_out(self.color)
            } else {
                self.color.thumb
            };
            colour.opacity(self.alpha)
        };
        if let Some(thumb) = self.thumb {
            let bounds = self.painted_thumb(thumb, scale);
            let round = bounds.size.width.min(bounds.size.height) / 2.;
            window.paint_quad(fill(bounds, colour(Part::Thumb)).corner_radii(round));
        }
        let button = self.track.0 - f32::from(self.bounds.origin.along(self.axis));
        if button > 0. {
            let whole = f32::from(self.bounds.size.along(self.axis.invert()));
            for (arrow, start) in [
                (Part::Back, self.track.0 - button),
                (Part::Forward, self.track.0 + self.track.1),
            ] {
                let bounds = self.piece((start, button), 0., whole);
                self.paint_arrow(
                    arrow,
                    bounds,
                    held == Some(arrow),
                    colour(arrow),
                    scale,
                    window,
                );
            }
        }
    }

    /// The triangle of an arrow's button, as Chromium's Fluent theme draws it, in whole device pixels.
    fn paint_arrow(
        &self,
        part: Part,
        button: Bounds<Pixels>,
        pressed: bool,
        colour: Hsla,
        scale: f32,
        window: &mut Window,
    ) {
        let device = |length: Pixels| (f32::from(length) * scale).round();
        let (wide, tall) = (device(button.size.width), device(button.size.height));
        let factor = wide.max(tall) / 18.;
        let mut side = ((if pressed { 7. } else { 9. }) * factor).ceil();
        side += (wide.min(tall) - side).rem_euclid(2.);
        let towards = if part == Part::Back { -1. } else { 1. } * factor.round();
        let (mut left, mut top) = (
            (device(button.origin.x) + (wide - side) / 2.).floor(),
            (device(button.origin.y) + (tall - side) / 2.).floor(),
        );
        match self.axis {
            Axis::Vertical => top += towards,
            Axis::Horizontal => left += towards,
        }
        let deep = (side / 2.).floor() + 1.;
        let half = (deep / 2.).floor();
        // Up and right as Chromium writes them; down and left are those over the middle.
        let (tip, base) = match (self.axis, part) {
            (Axis::Vertical, Part::Back) => {
                let base = top + side - half + 1.;
                (base - deep, base)
            }
            (Axis::Vertical, _) => {
                let base = top + half - 1.;
                (base + deep, base)
            }
            (Axis::Horizontal, Part::Back) => {
                let base = left + side - half;
                (base - deep, base)
            }
            (Axis::Horizontal, _) => {
                let base = left + half;
                (base + deep, base)
            }
        };
        let at = |along: f32, across: f32| match self.axis {
            Axis::Vertical => point(px((left + across) / scale), px(along / scale)),
            Axis::Horizontal => point(px(along / scale), px((top + across) / scale)),
        };
        let mut path = PathBuilder::fill();
        path.move_to(at(base, 0.));
        path.line_to(at(base, side));
        path.line_to(at(tip, side / 2.));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
    }
}

/// A thumb's colour, or an arrow's, under the pointer or pressed: what stands out from it as it rests, and from the
/// track (Chromium's `GetContrastingColorForScrollbarPart`).
fn standing_out(color: ScrollbarColor) -> Hsla {
    if color.thumb.is_transparent() {
        return color.thumb;
    }
    let thumb = channels(color.thumb);
    let from_itself = blend_for_contrast(thumb, opaque(thumb), 1.8);
    let shown = blend_for_contrast(from_itself, opaque(channels(color.track)), 1.31);
    let part = |channel: f32| channel / 255.;
    Rgba {
        r: part(shown[0]),
        g: part(shown[1]),
        b: part(shown[2]),
        a: part(shown[3]),
    }
    .into()
}

/// Red, green, blue and alpha, each a whole number to 255 as Skia keeps them.
type Channels = [f32; 4];

fn channels(colour: Hsla) -> Channels {
    let colour = Rgba::from(colour);
    [colour.r, colour.g, colour.b, colour.a].map(|channel| (channel * 255.).round())
}

fn opaque([r, g, b, _]: Channels) -> Channels {
    [r, g, b, 255.]
}

fn luminance([r, g, b, _]: Channels) -> f32 {
    let linear = |channel: f32| {
        let channel = channel / 255.;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn contrast(a: Channels, b: Channels) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

fn blend(over: Channels, under: Channels, share: f32) -> Channels {
    let (over_alpha, under_alpha) = (over[3] * share, under[3] * (1. - share));
    let alpha = over_alpha + under_alpha;
    if alpha == 0. {
        return [0.; 4];
    }
    let mix = |at: usize| ((over[at] * over_alpha + under[at] * under_alpha) / alpha).round();
    [mix(0), mix(1), mix(2), alpha.round()]
}

/// `colour` over `ground`, moved as little towards white or near-black as gives the contrast asked
/// (Chromium's `color_utils::BlendForMinContrast`).
fn blend_for_contrast(colour: Channels, ground: Channels, least: f32) -> Channels {
    let colour = blend(opaque(colour), ground, colour[3] / 255.);
    if contrast(colour, ground) >= least {
        return colour;
    }
    let target = if luminance(ground) < 0.211_692_04 {
        [255.; 4]
    } else {
        [32., 33., 36., 255.]
    };
    let (mut low, mut high, mut best) = (0, 256, target);
    while low < high {
        let share = (low + high) / 2;
        let mixed = blend(target, colour, share as f32 / 255.);
        if contrast(mixed, ground) >= least {
            best = mixed;
            high = share;
        } else {
            low = share + 1;
        }
    }
    best
}

/// CSS's `ease-in-out`.
fn ease(at: f32) -> f32 {
    let at = at.clamp(0., 1.);
    let curve = |t: f32, a: f32, b: f32| {
        let left = 1. - t;
        3. * left * left * t * a + 3. * left * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..16 {
        let middle = (low + high) / 2.;
        if curve(middle, 0.42, 0.58) < at {
            low = middle;
        } else {
            high = middle;
        }
    }
    curve(high, 0., 1.)
}

/// An overlay scrollbar's showing: none has scrolled yet, or since when nothing has kept it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shown {
    /// When it last scrolled, or the pointer last left it.
    kept: Option<Instant>,
    /// Since when the pointer has been over it, which widens it until it goes.
    over: Option<Instant>,
}

impl Shown {
    fn alpha(&self, now: Instant, under_pointer: bool) -> f32 {
        let Some(kept) = self.kept else {
            return 0.;
        };
        if under_pointer {
            return 1.;
        }
        let gone = now.saturating_duration_since(kept + STAYS);
        1. - ease(gone.as_secs_f32() / FADES.as_secs_f32())
    }

    fn wide(&self, now: Instant) -> f32 {
        self.over.map_or(0., |over| {
            ease(now.saturating_duration_since(over).as_secs_f32() / FADES.as_secs_f32())
        })
    }
}

/// A smooth scroll on its way.
#[derive(Clone, Copy, Debug)]
struct Glide {
    axis: Axis,
    /// Whether it goes to the end, wherever that is once it is there: a list guesses how tall what it hasn't shown is.
    to_end: bool,
    from: f32,
    to: f32,
    since: Instant,
    takes: Duration,
}

/// What the pointer holds.
struct Hold {
    axis: Axis,
    part: Part,
    /// Where the pointer took it, along the bar, and how far the content had scrolled.
    at: f32,
    offset: f32,
    /// Goes on with the step while it is held.
    _again: Option<Task<()>>,
}

/// What a box's scrollbars keep from one frame to the next.
#[derive(Default)]
pub(crate) struct ScrollbarState {
    bars: SmallVec<[Bar; 2]>,
    hold: Option<Hold>,
    glide: Option<Glide>,
    offset: Option<Point<Pixels>>,
    /// What the keys go by.
    reach: Option<Reach>,
    shown: Point<Shown>,
    fading: Option<Task<()>>,
}

/// How far a box scrolls, and by how much at a time.
#[derive(Clone, Copy)]
struct Reach {
    look: ScrollbarLook,
    visible: Size<Pixels>,
    /// None the way it doesn't scroll.
    max: Point<Pixels>,
}

pub(crate) type KeptScrollbars = Rc<RefCell<ScrollbarState>>;

impl ScrollbarState {
    fn bar(&self, axis: Axis) -> Option<&Bar> {
        self.bars.iter().find(|bar| bar.axis == axis)
    }
}

/// The scrollbars of a box in one frame, from prepaint to paint.
pub struct DrawnScrollbars {
    bars: SmallVec<[(Bar, Hitbox); 2]>,
    state: KeptScrollbars,
}

/// Lays out the scrollbars of a box whose content is laid out, over it. None where nothing overflows.
pub(crate) fn prepaint(
    style: &Style,
    scrolling: &Scrolling,
    keep: impl FnOnce() -> Option<KeptScrollbars>,
    window: &mut Window,
    cx: &mut App,
) -> Option<DrawnScrollbars> {
    let (scrollbars, look) = cx.scrollbars?;
    let size = scrollbars.size_in(style);
    let shows = |axis: Axis| {
        style.overflow.along(axis) == Overflow::Scroll && scrolling.max.along(axis) > px(0.5)
    };
    if !(shows(Axis::Vertical) || shows(Axis::Horizontal)) {
        return None;
    }
    let state = keep()?;
    let far = |axis: Axis| match shows(axis) {
        true => scrolling.max.along(axis),
        false => px(0.),
    };
    state.borrow_mut().reach = Some(Reach {
        look,
        visible: scrolling.inside.size - scrolling.room,
        max: point(far(Axis::Horizontal), far(Axis::Vertical)),
    });
    // The keys scroll one that shows none.
    if size == ScrollbarSize::None || look == ScrollbarLook::Hidden {
        state.borrow_mut().bars.clear();
        let bars = SmallVec::new();
        return Some(DrawnScrollbars { bars, state });
    }
    let thin = size == ScrollbarSize::Thin;
    let color = style.scrollbar_color.unwrap_or(scrollbars.color);
    let unit = 1. / window.page_zoom();
    let thick = window.screen().whole(look.thickness(thin));
    let inside = scrolling.inside;
    let both = shows(Axis::Vertical) && shows(Axis::Horizontal);
    let scale = window.scale_factor();
    let now = Instant::now();
    let mut kept = state.borrow_mut();
    let before = kept.offset.replace(scrolling.offset);
    let mut bars = SmallVec::<[(Bar, Hitbox); 2]>::new();
    let mut fades = None::<Instant>;
    let mut moving = false;
    for axis in [Axis::Vertical, Axis::Horizontal] {
        if !shows(axis) {
            continue;
        }
        let other = if both { thick } else { px(0.) };
        let bounds = match axis {
            Axis::Vertical => Bounds::new(
                point(inside.right() - thick, inside.top()),
                crate::size(thick, inside.size.height - other),
            ),
            Axis::Horizontal => Bounds::new(
                point(inside.left(), inside.bottom() - thick),
                crate::size(inside.size.width - other, thick),
            ),
        };
        let mut bar = Bar::new(axis, (look, thin, unit), color, bounds, scrolling, scale);
        if look == ScrollbarLook::Overlay {
            let holds = kept.hold.as_ref().is_some_and(|hold| hold.axis == axis);
            let shown = match axis {
                Axis::Vertical => &mut kept.shown.y,
                Axis::Horizontal => &mut kept.shown.x,
            };
            // Heard where it is over the bar, which then asks to be drawn: a move elsewhere draws nothing.
            let under = holds || bounds.contains(&window.mouse_position);
            let scrolled =
                before.is_some_and(|before| before.along(axis) != scrolling.offset.along(axis));
            if scrolled {
                if shown.alpha(now, false) == 0. {
                    // The first scroll shows it at once, wide already where the pointer is over it.
                    shown.over = under.then(|| now - FADES);
                }
                shown.kept = Some(now);
            }
            let alpha = shown.alpha(now, false);
            if alpha == 0. {
                *shown = Shown::default();
            } else if under {
                shown.over.get_or_insert(now);
                shown.kept = Some(now);
            }
            bar.alpha = shown.alpha(now, under);
            bar.wide = shown.wide(now);
            if let Some(since) = shown.kept
                && !under
            {
                fades = fades.max(Some(since + STAYS));
            }
            moving |= bar.alpha > 0. && bar.alpha < 1.;
            moving |= shown.over.is_some() && bar.wide < 1.;
            if bar.alpha == 0. {
                continue;
            }
        }
        // It takes the pointer from what is under it, and leaves the wheel to the box.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
        bars.push((bar, hitbox));
    }
    kept.bars = bars.iter().map(|(bar, _)| bar.clone()).collect();
    if moving {
        window.request_animation_frame();
    } else if let Some(at) = fades {
        // One look again when it starts to go, rather than a frame drawn until then.
        let view = window.current_view();
        let wait = at.saturating_duration_since(now) + Duration::from_millis(1);
        kept.fading = Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            cx.update(|cx| cx.notify(view));
        }));
    } else {
        kept.fading = None;
    }
    drop(kept);
    Some(DrawnScrollbars { bars, state })
}

impl DrawnScrollbars {
    /// Hears the keys in the box, whose hitbox is `inside`: before its content is painted, which is under it in the tree
    /// a key goes up.
    pub(crate) fn hear_keys(
        &self,
        scrolls: Rc<dyn Scrolls>,
        inside: Option<&Hitbox>,
        window: &mut Window,
    ) -> ScrolledByKey {
        let by_key = ScrolledByKey {
            scrolls,
            state: Rc::downgrade(&self.state),
            view: window.current_view(),
        };
        let heard = by_key.clone();
        if let Some(inside) = inside.cloned() {
            let by_key = by_key.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && inside.is_hovered(window) {
                    // A box hears it before those in it, and they come first.
                    window.scrolls_by_key.pressed.insert(0, by_key.clone());
                }
            });
        }
        window.on_key_event(move |event: &KeyDownEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && KeyScroll::of(&event.keystroke).is_some() {
                window.scrolls_by_key.around.push(by_key.clone());
            }
        });
        heard
    }

    /// [`Self::paint`], of a box whose content is `offset` from its place.
    pub(crate) fn paint_scrolling(
        self,
        offset: Rc<RefCell<Point<Pixels>>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint(Rc::new(super::div::ScrolledBox(offset)), window, cx);
    }

    /// Paints them over the content, and hears the pointer on them.
    pub(crate) fn paint(self, scrolls: Rc<dyn Scrolls>, window: &mut Window, cx: &mut App) {
        let view = window.current_view();
        let pointer = window.mouse_position;
        let held = (self.state.borrow().hold.as_ref()).map(|hold| (hold.axis, hold.part));
        for (bar, hitbox) in self.bars {
            let axis = bar.axis;
            let held = held.filter(|(on, _)| *on == axis).map(|(_, part)| part);
            let over = hitbox
                .is_hovered(window)
                .then(|| bar.part_at(pointer))
                .filter(|_| !cx.has_active_drag());
            bar.paint(over, held, window);
            window.set_cursor_style(CursorStyle::Arrow, &hitbox);
            let target = Target {
                scrolls: scrolls.clone(),
                state: self.state.clone(),
                view,
                axis,
            };
            window.on_mouse_event({
                let (target, hitbox) = (target.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                        target.pressed(event, &hitbox, window, cx);
                    }
                }
            });
            window.on_mouse_event({
                let target = target.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let now = (hitbox.is_hovered(window))
                        .then(|| bar.part_at(event.position))
                        .filter(|_| !cx.has_active_drag());
                    target.moved(event, window, cx);
                    if now != over {
                        cx.notify(view);
                    }
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    target.let_go(cx);
                }
            });
        }
    }
}

/// One scrollbar's content, and what it keeps, for what hears the pointer.
#[derive(Clone)]
struct Target {
    scrolls: Rc<dyn Scrolls>,
    state: KeptScrollbars,
    view: EntityId,
    axis: Axis,
}

impl Target {
    fn pressed(&self, event: &MouseDownEvent, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
        cx.stop_propagation();
        window.prevent_default();
        let Some(bar) = self.state.borrow().bar(self.axis).cloned() else {
            return;
        };
        let part = bar.part_at(event.position);
        // Pressed with Shift (or the middle button on Linux), the track brings the thumb there; on a Mac as the person
        // has set it, and the other way with Option.
        let brings = match event.button {
            MouseButton::Left if cfg!(target_os = "macos") => {
                cx.scrollbars_jump() != event.modifiers.alt
            }
            MouseButton::Left => event.modifiers.shift,
            MouseButton::Middle => cfg!(any(target_os = "linux", target_os = "freebsd")),
            _ => return,
        };
        if event.button == MouseButton::Middle && !brings {
            return;
        }
        let at = bar.along(event.position);
        self.state.borrow_mut().glide = None;
        let mut offset = bar.offset;
        let mut hold = part;
        if let Some((_, long)) = bar.thumb
            && part == Part::Track
            && brings
        {
            offset = ((at - long / 2. - bar.track.0) * bar.ratio()).clamp(0., bar.max);
            self.scroll_to(offset, window, cx);
            hold = Part::Thumb;
        }
        let again = (hold != Part::Thumb).then(|| {
            self.step(&bar, hold, window, cx);
            let target = self.clone();
            window.spawn(cx, async move |cx| {
                let mut wait = HELD;
                loop {
                    cx.background_executor().timer(wait).await;
                    wait = AGAIN;
                    if !cx
                        .update(|window, cx| target.again(window, cx))
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
        });
        if hold == Part::Thumb {
            self.scrolls.held(true);
        }
        window.capture_pointer(hitbox.id);
        self.state.borrow_mut().hold = Some(Hold {
            axis: self.axis,
            part: hold,
            at,
            offset,
            _again: again,
        });
        cx.notify(self.view);
    }

    /// Goes on with what is held while the pointer is still on it. Whether to ask again.
    fn again(&self, window: &mut Window, cx: &mut App) -> bool {
        let state = self.state.borrow();
        let Some((part, bar)) = (state.hold.as_ref())
            .filter(|hold| hold.axis == self.axis)
            .map(|hold| hold.part)
            .zip(state.bar(self.axis).cloned())
        else {
            return false;
        };
        drop(state);
        let pointer = window.mouse_position();
        if bar.bounds.contains(&pointer) && bar.part_at(pointer) == part {
            self.step(&bar, part, window, cx);
        }
        true
    }

    /// A line for an arrow, a page for the track, towards the pointer.
    fn step(&self, bar: &Bar, part: Part, window: &mut Window, cx: &mut App) {
        let by = match part {
            Part::Back => -LINE,
            Part::Forward => LINE,
            Part::Track => {
                let page = bar.look.page(bar.visible);
                let before = bar
                    .thumb
                    .is_some_and(|(start, _)| bar.along(window.mouse_position()) < start);
                if before { -page } else { page }
            }
            Part::Thumb => return,
        };
        let to = self.bound_for(bar.offset);
        self.go(bar.offset, (to + by).clamp(0., bar.max), false, window, cx);
    }

    /// Where it is on its way to, or else `at`, where it is.
    fn bound_for(&self, at: f32) -> f32 {
        let glide = self.state.borrow().glide;
        glide
            .filter(|glide| glide.axis == self.axis)
            .map_or(at, |glide| glide.to)
    }

    /// Scrolls it there smoothly, or at once with less motion.
    fn go(&self, from: f32, to: f32, to_end: bool, window: &mut Window, cx: &mut App) {
        let glide = self.state.borrow().glide;
        if cx.reduce_motion() {
            self.scroll_to(to, window, cx);
            if to_end {
                self.clone().settle_at_end(window, ENDS);
            }
            return;
        }
        self.state.borrow_mut().glide = Some(Glide {
            axis: self.axis,
            to_end,
            from,
            to,
            since: Instant::now(),
            // Chromium's: the root of the distance, in sixtieths of a second, to 0.72s.
            takes: Duration::from_secs_f32(((to - from).abs().sqrt() / 60.).min(0.72)),
        });
        if glide.is_none_or(|glide| glide.axis != self.axis) {
            self.clone().glide(window);
        }
    }

    fn glide(self, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            let Some(glide) = self.state.borrow().glide else {
                return;
            };
            if glide.axis != self.axis {
                return;
            }
            let along = glide.since.elapsed().as_secs_f32() / glide.takes.as_secs_f32().max(0.001);
            self.scroll_to(
                glide.from + (glide.to - glide.from) * ease(along),
                window,
                cx,
            );
            if along >= 1. {
                self.state.borrow_mut().glide = None;
                if glide.to_end {
                    self.settle_at_end(window, ENDS);
                }
            } else {
                self.glide(window);
            }
        });
    }

    /// Goes on to the end as what comes into view there says how far it is, `times` frames at the most.
    fn settle_at_end(self, window: &mut Window, times: usize) {
        if times == 0 {
            return;
        }
        window.on_next_frame(move |window, cx| {
            let state = self.state.borrow();
            let Some(reach) = state.reach.filter(|_| state.glide.is_none()) else {
                return;
            };
            drop(state);
            let max = f32::from(reach.max.along(self.axis));
            if max + f32::from(self.scrolls.offset().along(self.axis)) > 0.5 {
                self.scroll_to(max, window, cx);
                self.settle_at_end(window, times - 1);
            }
        });
    }

    fn moved(&self, event: &MouseMoveEvent, window: &mut Window, cx: &mut App) {
        let state = self.state.borrow();
        let Some(hold) =
            (state.hold.as_ref()).filter(|hold| hold.axis == self.axis && hold.part == Part::Thumb)
        else {
            return;
        };
        let Some(bar) = state.bar(self.axis) else {
            return;
        };
        let gone = bar.along(event.position) - hold.at;
        let offset = if strayed(bar, event.position) {
            hold.offset
        } else {
            (hold.offset + gone * bar.ratio()).clamp(0., bar.max)
        };
        if offset == bar.offset {
            return;
        }
        drop(state);
        self.scroll_to(offset, window, cx);
    }

    fn let_go(&self, cx: &mut App) {
        let mut state = self.state.borrow_mut();
        if state
            .hold
            .as_ref()
            .is_none_or(|hold| hold.axis != self.axis)
        {
            return;
        }
        let held = state.hold.take();
        drop(state);
        if held.is_some_and(|hold| hold.part == Part::Thumb) {
            self.scrolls.held(false);
        }
        cx.notify(self.view);
    }

    fn scroll_to(&self, offset: f32, window: &mut Window, cx: &mut App) {
        let to = self
            .scrolls
            .offset()
            .apply_along(self.axis, |_| px(-offset));
        self.scrolls.scroll_to(to, window, cx);
        cx.notify(self.view);
    }
}

/// How many frames a list may take to say where its end is, once it is shown there.
const ENDS: usize = 8;

/// How a key scrolls a box: which way, and whether forward.
#[derive(Clone, Copy, Debug, PartialEq)]
struct KeyScroll {
    axis: Axis,
    by: KeyStep,
    forward: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum KeyStep {
    Line,
    Page,
    End,
}

impl KeyScroll {
    /// As Chromium's `MapKeyCodeForScroll` has it, and a Mac's Command with an arrow.
    fn of(keystroke: &Keystroke) -> Option<KeyScroll> {
        let with = keystroke.modifiers;
        let (axis, by, forward) = match keystroke.key.as_str() {
            "up" => (Axis::Vertical, KeyStep::Line, false),
            "down" => (Axis::Vertical, KeyStep::Line, true),
            "left" => (Axis::Horizontal, KeyStep::Line, false),
            "right" => (Axis::Horizontal, KeyStep::Line, true),
            "pageup" => (Axis::Vertical, KeyStep::Page, false),
            "pagedown" => (Axis::Vertical, KeyStep::Page, true),
            "home" => (Axis::Vertical, KeyStep::End, false),
            "end" => (Axis::Vertical, KeyStep::End, true),
            // With Shift it goes back.
            "space" => {
                let alone = Modifiers {
                    shift: false,
                    ..with
                };
                return (!alone.modified()).then_some(KeyScroll {
                    axis: Axis::Vertical,
                    by: KeyStep::Page,
                    forward: !with.shift,
                });
            }
            _ => return None,
        };
        let upright = axis == Axis::Vertical && by == KeyStep::Line;
        let mac = cfg!(target_os = "macos") && upright && !with.shift && !with.control;
        let by = match (with.alt, with.platform) {
            (false, false) => by,
            (true, false) if mac => KeyStep::Page,
            (false, true) if mac => KeyStep::End,
            _ => return None,
        };
        let held = with.shift || with.control && by != KeyStep::End;
        (!held).then_some(KeyScroll { axis, by, forward })
    }
}

/// A box that the keys scroll.
#[derive(Clone)]
pub(crate) struct ScrolledByKey {
    scrolls: Rc<dyn Scrolls>,
    /// Its scrollbars', gone with it.
    state: Weak<RefCell<ScrollbarState>>,
    view: EntityId,
}

impl ScrolledByKey {
    /// The box as what is in it is brought into view: `inside` is where its content shows, and `clear` what it keeps
    /// clear of that at each edge (`scroll-padding`).
    pub(crate) fn area(self, inside: Bounds<Pixels>, clear: Edges<Pixels>) -> ScrollArea {
        ScrollArea {
            by_key: self,
            inside: inside.extend(clear.map(|by| -*by)),
        }
    }

    /// How far it can scroll each way; none once it is gone.
    pub(crate) fn reach(&self) -> Option<Point<Pixels>> {
        Some(self.state.upgrade()?.borrow().reach?.max)
    }

    pub(crate) fn offset(&self) -> Point<Pixels> {
        self.scrolls.offset()
    }

    /// Put there at once, whatever it was gliding to.
    pub(crate) fn put(&self, offset: Point<Pixels>, window: &mut Window, cx: &mut App) {
        if let Some(state) = self.state.upgrade() {
            state.borrow_mut().glide = None;
        }
        self.scrolls.scroll_to(offset, window, cx);
        cx.notify(self.view);
    }

    /// Whether it had any further to go that way, and so went.
    fn scroll(&self, key: KeyScroll, window: &mut Window, cx: &mut App) -> bool {
        let Some(state) = self.state.upgrade() else {
            return false;
        };
        let Some(reach) = state.borrow().reach else {
            return false;
        };
        let target = Target {
            scrolls: self.scrolls.clone(),
            state,
            view: self.view,
            axis: key.axis,
        };
        let max = f32::from(reach.max.along(key.axis));
        let at = -f32::from(self.scrolls.offset().along(key.axis));
        let from = target.bound_for(at);
        let by = match key.by {
            KeyStep::Line => LINE,
            KeyStep::Page => reach.look.page(f32::from(reach.visible.along(key.axis))),
            KeyStep::End => max,
        };
        let to = match key.forward {
            true => (from + by).min(max),
            false => (from - by).max(0.),
        };
        // Held down at its end, it keeps the key from what is around it until it has got there.
        if to == from {
            return from != at;
        }
        let to_end = key.forward && key.by == KeyStep::End;
        target.go(at, to, to_end, window, cx);
        true
    }
}

/// A box that scrolls, as what is in it is brought into view.
#[derive(Clone)]
pub(crate) struct ScrollArea {
    by_key: ScrolledByKey,
    /// Where its content shows, but for what it keeps clear at its edges.
    inside: Bounds<Pixels>,
}

impl std::fmt::Debug for ScrollArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollArea")
            .field("inside", &self.inside)
            .finish_non_exhaustive()
    }
}

impl ScrollArea {
    /// Scrolls what is in `bounds` into view, as Chromium does what it focuses: not at all where it shows whole, to the
    /// nearest edge where a part of it does, else to the middle. How far that moved it.
    pub(crate) fn reveal(
        &self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Point<Pixels> {
        let reach = (self.by_key.state.upgrade()).and_then(|state| {
            let mut state = state.borrow_mut();
            state.glide = None;
            state.reach
        });
        let Some(reach) = reach else {
            return Point::default();
        };
        let at = self.by_key.scrolls.offset();
        let to = |axis: Axis| {
            let (start, size) = (bounds.origin.along(axis), bounds.size.along(axis));
            let (from, room) = (self.inside.origin.along(axis), self.inside.size.along(axis));
            let by = shown_by(start - from, size, room);
            (at.along(axis) - by).clamp(-reach.max.along(axis), px(0.))
        };
        let to = point(to(Axis::Horizontal), to(Axis::Vertical));
        if to == at {
            return Point::default();
        }
        self.by_key.scrolls.scroll_to(to, window, cx);
        cx.notify(self.by_key.view);
        to - at
    }
}

/// How far a box with `room` scrolls to show what starts `start` from its own start and is `size` long.
fn shown_by(start: Pixels, size: Pixels, room: Pixels) -> Pixels {
    let (before, after) = (start, start + size - room);
    if before >= px(0.) && after <= px(0.) || before < px(0.) && after > px(0.) {
        // It shows whole, or fills the box.
        px(0.)
    } else if start + size <= px(0.) || start >= room {
        start + size / 2. - room / 2.
    } else if (before < px(0.)) == (size <= room) {
        before
    } else {
        after
    }
}

/// The boxes a window's keys may scroll, the innermost first.
#[derive(Default)]
pub(crate) struct ScrollsByKey {
    /// Those around the focus, as the key now dispatched meets them.
    around: SmallVec<[ScrolledByKey; 4]>,
    /// Those the pointer was last pressed in, and the focus's moves counted once it had been.
    pressed: SmallVec<[ScrolledByKey; 4]>,
    moves: u64,
    /// Whether the key presses what has the focus, as Space does a button.
    presses: bool,
}

impl ScrollsByKey {
    pub(crate) fn key_starts(&mut self) {
        self.around.clear();
        self.presses = false;
    }

    pub(crate) fn presses(&mut self) {
        self.presses = true;
    }

    pub(crate) fn press_starts(&mut self) {
        self.pressed.clear();
    }

    /// Those the pointer was last pressed in.
    pub(crate) fn pressed_in(&self) -> &[ScrolledByKey] {
        &self.pressed
    }

    pub(crate) fn pressed(&mut self, moves: u64) {
        self.moves = moves;
    }
}

impl Window {
    /// Scrolls by a key nothing has taken: the innermost box around the focus that can go that way, or around where the
    /// pointer was pressed, where the focus hasn't moved since. Whether any did.
    pub(crate) fn scroll_by_key(
        &mut self,
        event: &KeyDownEvent,
        types: bool,
        cx: &mut App,
    ) -> bool {
        let Some(key) = KeyScroll::of(&event.keystroke) else {
            return false;
        };
        let presses = self.scrolls_by_key.presses && event.keystroke.key == "space";
        // In what is typed in, the keys but Page Up and Page Down move its caret, or are typed.
        if presses || types && !matches!(event.keystroke.key.as_str(), "pageup" | "pagedown") {
            return false;
        }
        let scrolls = &self.scrolls_by_key;
        let pressed = (self.focus_generation == scrolls.moves).then_some(&scrolls.pressed);
        let boxes: SmallVec<[ScrolledByKey; 8]> = (pressed.into_iter().flatten())
            .chain(&scrolls.around)
            .cloned()
            .collect();
        boxes.iter().any(|it| it.scroll(key, self, cx))
    }
}

/// Whether a thumb dragged on Windows is so far off its track that its content goes back to where it was.
fn strayed(bar: &Bar, position: Point<Pixels>) -> bool {
    const THICK: Pixels = px(17.);
    if !cfg!(target_os = "windows") {
        return false;
    }
    let across = match bar.axis {
        Axis::Vertical => Edges {
            left: THICK * 8.,
            right: THICK * 8.,
            top: THICK * 3.,
            bottom: THICK * 3.,
        },
        Axis::Horizontal => Edges {
            left: THICK * 3.,
            right: THICK * 3.,
            top: THICK * 8.,
            bottom: THICK * 8.,
        },
    };
    !bar.bounds.extend(across).contains(&position)
}

/// The app's scrollbars over what scrolls its content itself, as an editor does its text.
pub struct ScrollbarsOver {
    scrolling: Scrolling,
    scroll_to: Rc<dyn Fn(Point<Pixels>)>,
}

/// The app's scrollbars, on the sides of `inside`, for content scrolled by `offset` (negative, as GPUI moves it) of
/// `max` at the most; a press or a drag asks for another by `scroll_to`. The room beside the content is the caller's
/// to leave, [`App::scrollbar_room`] wide.
pub fn scrollbars_over(
    inside: Bounds<Pixels>,
    offset: Point<Pixels>,
    max: Point<Pixels>,
    scroll_to: impl Fn(Point<Pixels>) + 'static,
) -> ScrollbarsOver {
    ScrollbarsOver {
        scrolling: Scrolling {
            inside,
            room: Size::default(),
            offset,
            max,
        },
        scroll_to: Rc::new(scroll_to),
    }
}

struct Asked {
    offset: Point<Pixels>,
    scroll_to: Rc<dyn Fn(Point<Pixels>)>,
}

impl Scrolls for Asked {
    fn offset(&self) -> Point<Pixels> {
        self.offset
    }

    fn scroll_to(&self, offset: Point<Pixels>, _: &mut Window, _: &mut App) {
        (self.scroll_to)(offset);
    }
}

impl Element for ScrollbarsOver {
    type RequestLayoutState = ();
    type PrepaintState = Option<DrawnScrollbars>;

    fn id(&self) -> Option<ElementId> {
        Some("scrollbars".into())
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
        let mut style = Style::default();
        style.size = size(
            self.scrolling.inside.size.width.into(),
            self.scrolling.inside.size.height.into(),
        );
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<DrawnScrollbars> {
        let mut style = Style::default();
        style.overflow = point(Overflow::Scroll, Overflow::Scroll);
        let kept = window.with_element_state(id?, |kept: Option<KeptScrollbars>, _| {
            let kept = kept.unwrap_or_default();
            (kept.clone(), kept)
        });
        prepaint(&style, &self.scrolling, || Some(kept), window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Option<DrawnScrollbars>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(drawn) = drawn.take() {
            let asked = Asked {
                offset: self.scrolling.offset,
                scroll_to: self.scroll_to.clone(),
            };
            let asked = Rc::new(asked);
            drawn.hear_keys(asked.clone(), None, window);
            drawn.paint(asked, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::{
        AnyElement, Context, InteractiveElement as _, IntoElement, ListAlignment, ListState,
        Modifiers, ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _,
        Styled as _, TestAppContext, VisualTestContext, canvas, div, hsla, list, rgb,
    };

    /// What each thing measured was laid out as, by its name.
    type Sizes = Rc<RefCell<std::collections::HashMap<&'static str, Size<Pixels>>>>;

    struct Shows(Box<dyn Fn() -> AnyElement>);

    impl Render for Shows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            (self.0)()
        }
    }

    fn measured(sizes: &Sizes, name: &'static str) -> impl IntoElement + use<> {
        let sizes = sizes.clone();
        canvas(
            move |bounds, _, _| {
                sizes.borrow_mut().insert(name, bounds.size);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn shown(
        look: ScrollbarLook,
        cx: &mut TestAppContext,
        draws: impl Fn() -> AnyElement + 'static,
    ) -> &mut VisualTestContext {
        cx.update(|cx| {
            cx.set_scrollbars(Some(Scrollbars {
                look: Some(look),
                size: ScrollbarSize::Thin,
                color: ScrollbarColor {
                    thumb: rgb(0xcc0000).into(),
                    track: hsla(0., 0., 0., 0.),
                },
            }));
            cx.set_reduce_motion(true);
        });
        let (_, cx) = cx.add_window_view(|_, _| Shows(Box::new(draws)));
        cx.run_until_parked();
        cx
    }

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    /// A scrollbar beside the content takes its room only where the content overflows; one over it takes none.
    #[crate::test]
    fn a_scrollbar_has_its_room_where_the_content_overflows(cx: &mut TestAppContext) {
        let sizes = Sizes::default();
        let boxes = {
            let sizes = sizes.clone();
            move || {
                let scroller = |name: &'static str, tall: f32| {
                    div()
                        .id(name)
                        .w(px(100.))
                        .h(px(100.))
                        .overflow_y_scroll()
                        .child(div().relative().h(px(tall)).child(measured(&sizes, name)))
                };
                div()
                    .child(scroller("fits", 100.))
                    .child(scroller("overflows", 400.))
                    // Scrolled across, a box as tall as its content grows by its scrollbar.
                    .child(
                        div()
                            .relative()
                            .w(px(100.))
                            .child(measured(&sizes, "grows"))
                            .child(
                                div()
                                    .id("across")
                                    .overflow_x_scroll()
                                    .child(div().w(px(300.)).h(px(20.))),
                            ),
                    )
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, boxes);
        let size_of = |name| sizes.borrow()[name];
        assert_eq!(size_of("fits").width, px(100.));
        assert_eq!(size_of("overflows").width, px(90.));
        assert_eq!(size_of("grows").height, px(30.));
        cx.update(|_, cx| {
            let (scrollbars, _) = cx.scrollbars.unwrap();
            cx.set_scrollbars(Some(Scrollbars {
                look: Some(ScrollbarLook::Overlay),
                ..scrollbars
            }));
        });
        cx.run_until_parked();
        assert_eq!(size_of("overflows").width, px(100.));
        assert_eq!(size_of("grows").height, px(20.));
    }

    /// What stands over a box's top and its left can't be scrolled to, so it makes no scrollbar; what stands past its
    /// right does.
    #[crate::test]
    fn what_cannot_be_reached_makes_no_scrollbar(cx: &mut TestAppContext) {
        let handles = [ScrollHandle::new(), ScrollHandle::new()];
        let boxes = {
            let handles = handles.clone();
            move || {
                let scroller = |at: usize, over: AnyElement| {
                    div()
                        .id(at)
                        .relative()
                        .w(px(100.))
                        .h(px(100.))
                        .overflow_scroll()
                        .track_scroll(&handles[at])
                        .child(over)
                };
                let wash = |left: f32| {
                    (div().absolute().left(px(left)).top(px(-30.)))
                        .w(px(130.))
                        .h(px(130.))
                        .into_any_element()
                };
                div()
                    .child(scroller(0, wash(-30.)))
                    .child(scroller(1, wash(0.)))
                    .into_any_element()
            }
        };
        shown(ScrollbarLook::Overlay, cx, boxes);
        let range = |at: usize| handles[at].max_offset();
        assert_eq!(range(0), point(px(0.), px(0.)));
        assert_eq!(range(1), point(px(30.), px(0.)));
    }

    /// What lies over a box and its padding makes nothing to scroll to; what reaches past it does, as far as it goes.
    #[crate::test]
    fn what_is_out_of_the_flow_adds_no_padding(cx: &mut TestAppContext) {
        let (fits, past) = (ScrollHandle::new(), ScrollHandle::new());
        let boxes = {
            let (fits, past) = (fits.clone(), past.clone());
            move || {
                let over = || div().absolute().top_0().left_0();
                let scroller = |handle: &ScrollHandle, name: &'static str, tall: f32| {
                    div()
                        .id(name)
                        .relative()
                        .size(px(100.))
                        .p(px(20.))
                        .overflow_scroll()
                        .track_scroll(handle)
                        .child(over().w_full().h(px(tall)))
                        .child(div().h(px(30.)))
                };
                div()
                    .child(scroller(&fits, "fits", 100.))
                    .child(scroller(&past, "past", 130.))
                    .into_any_element()
            }
        };
        shown(ScrollbarLook::Overlay, cx, boxes);
        assert_eq!(Point::from(fits.max_offset()), at(0., 0.));
        assert_eq!(Point::from(past.max_offset()), at(0., 30.));
    }

    /// `scrollbar-gutter: stable both-edges` keeps its room either side though nothing overflows, and though no
    /// scrollbar is drawn.
    #[crate::test]
    fn a_stable_gutter_keeps_its_room(cx: &mut TestAppContext) {
        let sizes = Sizes::default();
        let boxes = {
            let sizes = sizes.clone();
            move || {
                let mut scroller = div()
                    .id("scroller")
                    .w(px(100.))
                    .h(px(100.))
                    .overflow_y_scroll();
                scroller.style().scrollbar_gutter = Some(ScrollbarGutter::StableBothEdges);
                scroller
                    .child(div().relative().h(px(50.)).child(measured(&sizes, "held")))
                    .into_any_element()
            }
        };
        shown(ScrollbarLook::Hidden, cx, boxes);
        let room = if cfg!(target_os = "macos") { 0. } else { 20. };
        assert_eq!(sizes.borrow()["held"].width, px(100. - room));
    }

    /// An arrow goes a line, the track a page, the thumb where it is dragged, and what is under the bar hears nothing.
    #[crate::test]
    fn the_pointer_scrolls_by_the_scrollbar(cx: &mut TestAppContext) {
        let handle = ScrollHandle::new();
        let heard = Rc::new(Cell::new(0));
        let boxes = {
            let (handle, heard) = (handle.clone(), heard.clone());
            move || {
                let heard = heard.clone();
                div()
                    .id("scroller")
                    .w(px(100.))
                    .h(px(200.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .on_mouse_down(MouseButton::Left, move |_, _, _| heard.set(heard.get() + 1))
                    .child(div().h(px(800.)))
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, boxes);
        let offset = || f32::from(-handle.offset().y);
        cx.simulate_click(at(95., 195.), Modifiers::default());
        assert_eq!(offset(), 40.);
        cx.simulate_click(at(95., 5.), Modifiers::default());
        assert_eq!(offset(), 0.);
        cx.simulate_click(at(95., 180.), Modifiers::default());
        assert_eq!(offset(), 175.);
        cx.simulate_click(at(95., 15.), Modifiers::default());
        assert_eq!(offset(), 0.);
        // 600px of content for the 132px its 44px thumb goes.
        cx.simulate_mouse_down(at(95., 20.), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(40., 86.), MouseButton::Left, Modifiers::default());
        assert_eq!(offset(), 300.);
        cx.simulate_mouse_up(at(40., 86.), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(40., 120.), None, Modifiers::default());
        assert_eq!(offset(), 300.);
        assert_eq!(heard.get(), 0);
    }

    /// A press held on an arrow goes on, until it is let go.
    #[crate::test]
    fn a_press_held_goes_on(cx: &mut TestAppContext) {
        let handle = ScrollHandle::new();
        let boxes = {
            let handle = handle.clone();
            move || {
                div()
                    .id("scroller")
                    .w(px(100.))
                    .h(px(200.))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(div().h(px(800.)))
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, boxes);
        cx.simulate_mouse_down(at(95., 195.), MouseButton::Left, Modifiers::default());
        for _ in 0..3 {
            cx.executor().advance_clock(HELD.max(AGAIN));
            cx.run_until_parked();
        }
        let held = f32::from(-handle.offset().y);
        assert!(held >= 160., "{held}");
        cx.simulate_mouse_up(at(95., 195.), MouseButton::Left, Modifiers::default());
        cx.executor().advance_clock(HELD * 4);
        cx.run_until_parked();
        assert_eq!(f32::from(-handle.offset().y), held);
    }

    /// A long list has its scrollbar as a box does: its rows beside it, and the thumb to drag.
    #[crate::test]
    fn a_list_has_its_scrollbar(cx: &mut TestAppContext) {
        let sizes = Sizes::default();
        let state = ListState::new(40, ListAlignment::Top, px(10.));
        let boxes = {
            let (sizes, state) = (sizes.clone(), state.clone());
            move || {
                let sizes = sizes.clone();
                div()
                    .w(px(100.))
                    .h(px(200.))
                    .child(
                        list(state.clone(), move |_, _, _| {
                            div()
                                .relative()
                                .h(px(20.))
                                .w_full()
                                .child(measured(&sizes, "row"))
                                .into_any_element()
                        })
                        .size_full(),
                    )
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, boxes);
        assert_eq!(sizes.borrow()["row"].width, px(90.));
        cx.simulate_mouse_down(at(95., 20.), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(95., 86.), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at(95., 86.), MouseButton::Left, Modifiers::default());
        assert_eq!(state.logical_scroll_top().item_ix, 15);
        // Rows none has measured yet stand as tall as those that are, so the thumb is as long and goes as far.
        state.reset(40);
        state.remeasure();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.simulate_mouse_down(at(95., 20.), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(at(95., 86.), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at(95., 86.), MouseButton::Left, Modifiers::default());
        assert_eq!(state.logical_scroll_top().item_ix, 15);
        // Fewer rows than fill it give its room back.
        state.reset(3);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(sizes.borrow()["row"].width, px(100.));
    }

    fn bar(look: ScrollbarLook, thin: bool, offset: f32, content: f32) -> Bar {
        let inside = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(200.)));
        let thick = px(look.thickness(thin));
        let scrolling = Scrolling {
            inside,
            room: size(thick, px(0.)),
            offset: point(px(0.), px(-offset)),
            max: point(px(0.), px(content - 200.)),
        };
        let color = ScrollbarColor {
            thumb: rgb(0xcc0000).into(),
            track: hsla(0., 0., 0., 0.),
        };
        let bounds = Bounds::new(point(px(200.) - thick, px(0.)), size(thick, px(200.)));
        let kind = (look, thin, 1.);
        Bar::new(Axis::Vertical, kind, color, bounds, &scrolling, 1.)
    }

    /// Between two arrows, the thumb is the share of the content that shows, and leaves its end once scrolled at all.
    #[test]
    fn a_thumb_is_the_share_that_shows() {
        let top = bar(ScrollbarLook::Classic, true, 0., 800.);
        assert_eq!(top.track, (12., 176.));
        assert_eq!(top.thumb, Some((12., 44.)));
        let scrolled = bar(ScrollbarLook::Classic, true, 1., 800.);
        assert_eq!(scrolled.thumb, Some((13., 44.)));
        let end = bar(ScrollbarLook::Classic, true, 600., 800.);
        assert_eq!(end.thumb, Some((144., 44.)));
        let long = bar(ScrollbarLook::Classic, false, 0., 1_000_000.);
        assert_eq!(long.thumb, Some((18., 17.)));
    }

    /// How thick Chromium draws a thin scrollbar and its thumb on a display of each scale, in the display's pixels: read
    /// from headless Chromium.
    #[test]
    fn a_scrollbar_is_whole_pixels_thick_as_chromiums_is() {
        for (scale, thick, thumb) in [
            (1., 10., 6.),
            (1.1, 11., 7.),
            (1.25, 13., 7.),
            (1.5, 15., 9.),
            (1.75, 18., 10.),
            (2., 20., 12.),
            (3., 30., 18.),
        ] {
            let screen = Screen { scale, zoom: 1. };
            let room = screen.whole(ScrollbarLook::Classic.thickness(true));
            assert_eq!((f32::from(room) * scale).round(), thick, "at {scale}");
            let drawn =
                bar(ScrollbarLook::Classic, true, 0., 800.).painted_thumb((12., 44.), scale);
            assert_eq!(
                (f32::from(drawn.size.width) * scale).round(),
                thumb,
                "at {scale}"
            );
        }
        // Zoomed, a window's scrollbar stays as thick on the screen.
        let zoomed = Screen {
            scale: 2.5,
            zoom: 2.,
        };
        assert_eq!(zoomed.whole(10.) * 2.5, px(13.));
    }

    #[test]
    fn the_pointer_meets_the_part_under_it() {
        let bar = bar(ScrollbarLook::Classic, true, 300., 800.);
        let part = |y: f32| bar.part_at(point(px(195.), px(y)));
        assert_eq!(part(3.), Part::Back);
        assert_eq!(part(20.), Part::Track);
        assert_eq!(part(100.), Part::Thumb);
        assert_eq!(part(195.), Part::Forward);
    }

    /// As Electron paints a `#cc0000` thumb with the pointer over it.
    #[test]
    fn a_thumb_stands_out_under_the_pointer_as_chromium_has_it() {
        let lit = standing_out(ScrollbarColor {
            thumb: rgb(0xcc0000).into(),
            track: hsla(0., 0., 0., 0.),
        });
        assert_eq!(channels(lit), [225., 105., 105., 255.]);
    }

    /// An overlay stays for half a second, goes in a quarter, and stays under the pointer.
    #[test]
    fn an_overlay_goes_once_nothing_scrolls() {
        let now = Instant::now();
        let shown = Shown {
            kept: Some(now),
            over: None,
        };
        let at = |millis| shown.alpha(now + Duration::from_millis(millis), false);
        assert_eq!((at(0), at(500), at(750)), (1., 1., 0.));
        assert!(at(625) > 0.4 && at(625) < 0.6);
        assert_eq!(shown.alpha(now + Duration::from_secs(9), true), 1.);
        assert_eq!(Shown::default().alpha(now, true), 0.);
    }

    fn key(cx: &mut VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }

    /// The keys scroll the box the focus is in, as far as each goes in Chromium, and what is around it once it is at its
    /// end; what takes the key keeps it.
    #[crate::test]
    fn the_keys_scroll_the_box_the_focus_is_in(cx: &mut TestAppContext) {
        let (outer, inner) = (ScrollHandle::new(), ScrollHandle::new());
        let (part, taker) = cx.update(|cx| (cx.focus_handle(), cx.focus_handle()));
        let shows = {
            let (outer, inner) = (outer.clone(), inner.clone());
            let (part, taker) = (part.clone(), taker.clone());
            move || {
                let inside = div()
                    .id("inner")
                    .h(px(100.))
                    .overflow_y_scroll()
                    .track_scroll(&inner)
                    .child(div().track_focus(&part).h(px(300.)));
                let takes = div()
                    .track_focus(&taker)
                    .on_key_down(|_, _, cx| cx.stop_propagation());
                div()
                    .id("outer")
                    .size(px(200.))
                    .overflow_y_scroll()
                    .track_scroll(&outer)
                    .child(inside)
                    .child(takes)
                    .child(div().h(px(900.)))
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, shows);
        let at = |handle: &ScrollHandle| -f32::from(handle.offset().y);
        cx.update(|window, cx| part.focus(window, cx));
        cx.run_until_parked();
        for (keys, to) in [
            ("down", 40.),
            ("down", 80.),
            ("up", 40.),
            ("pagedown", 127.5),
            ("space", 200.),
            ("shift-space", 112.5),
            ("home", 0.),
            ("end", 200.),
        ] {
            key(cx, keys);
            assert_eq!((at(&inner), at(&outer)), (to, 0.), "{keys}");
        }
        // With a key of its own held, it is another key.
        key(cx, "shift-up");
        assert_eq!(at(&inner), 200.);
        key(cx, "down");
        assert_eq!((at(&inner), at(&outer)), (200., 40.));
        cx.update(|window, cx| taker.focus(window, cx));
        key(cx, "end");
        assert_eq!(at(&outer), 40.);
    }

    /// With the focus elsewhere, the keys scroll the box pressed last, until the focus moves; and Space presses a
    /// button before it scrolls.
    #[crate::test]
    fn the_keys_scroll_the_box_pressed_last(cx: &mut TestAppContext) {
        let (list, pressed) = (ScrollHandle::new(), Rc::new(Cell::new(0)));
        let (elsewhere, button) = cx.update(|cx| (cx.focus_handle(), cx.focus_handle()));
        let shows = {
            let (list, pressed) = (list.clone(), pressed.clone());
            let (elsewhere, button) = (elsewhere.clone(), button.clone());
            move || {
                let pressed = pressed.clone();
                let button = div()
                    .id("button")
                    .track_focus(&button)
                    .size(px(20.))
                    .on_click(move |_, _, _| pressed.set(pressed.get() + 1));
                div()
                    .child(div().track_focus(&elsewhere).size(px(20.)))
                    .child(
                        div()
                            .id("list")
                            .size(px(100.))
                            .overflow_y_scroll()
                            .track_scroll(&list)
                            .child(button)
                            .child(div().h(px(400.))),
                    )
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Hidden, cx, shows);
        let at_list = |list: &ScrollHandle| -f32::from(list.offset().y);
        cx.update(|window, cx| elsewhere.focus(window, cx));
        key(cx, "down");
        assert_eq!(at_list(&list), 0.);
        cx.simulate_click(at(50., 80.), Modifiers::default());
        key(cx, "down");
        assert_eq!(at_list(&list), 40.);
        key(cx, "home");
        cx.update(|window, cx| button.focus(window, cx));
        key(cx, "space");
        assert_eq!(at_list(&list), 0.);
        key(cx, "end");
        assert_eq!(at_list(&list), 320.);
        cx.update(|window, cx| elsewhere.focus(window, cx));
        key(cx, "home");
        assert_eq!(at_list(&list), 320.);
    }

    /// A press on nothing that takes the focus lets go of it, and the keys scroll what was pressed; one that says it leaves
    /// the focus alone does.
    #[crate::test]
    fn a_press_on_nothing_lets_the_focus_go(cx: &mut TestAppContext) {
        let list = ScrollHandle::new();
        let field = cx.update(|cx| cx.focus_handle());
        let shows = {
            let (list, field) = (list.clone(), field.clone());
            move || {
                let field = div()
                    .track_focus(&field)
                    .size(px(20.))
                    .on_key_down(|_, _, cx| cx.stop_propagation());
                let leaves = div()
                    .id("leaves")
                    .size(px(20.))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
                div()
                    .child(field)
                    .child(leaves)
                    .child(
                        div()
                            .id("list")
                            .size(px(100.))
                            .overflow_y_scroll()
                            .track_scroll(&list)
                            .child(div().h(px(400.))),
                    )
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, shows);
        let press = |cx: &mut VisualTestContext, y: f32| {
            cx.simulate_click(at(10., y), Modifiers::default());
            cx.update(|window, cx| window.focused(cx).is_some())
        };
        assert!(press(cx, 10.));
        assert!(press(cx, 30.));
        key(cx, "down");
        assert_eq!(f32::from(list.offset().y), 0.);
        assert!(!press(cx, 80.));
        key(cx, "down");
        assert_eq!(f32::from(list.offset().y), -40.);
    }

    /// A list goes to its end though it has guessed where that is.
    #[crate::test]
    fn the_end_key_takes_a_list_to_its_end(cx: &mut TestAppContext) {
        let state = ListState::new(100, ListAlignment::Top, px(0.));
        let part = cx.update(|cx| cx.focus_handle());
        let shows = {
            let (state, part) = (state.clone(), part.clone());
            move || {
                let rows = list(state.clone(), |at, _, _| {
                    let tall = if at < 5 { 20. } else { 60. };
                    div().h(px(tall)).w_full().into_any_element()
                });
                div()
                    .track_focus(&part)
                    .size(px(200.))
                    .child(rows.size_full())
                    .into_any_element()
            }
        };
        let cx = shown(ScrollbarLook::Classic, cx, shows);
        cx.update(|window, cx| part.focus(window, cx));
        key(cx, "end");
        for _ in 0..ENDS {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
        let top = state.logical_scroll_top();
        assert_eq!(top.item_ix, 96, "{top:?}");
        key(cx, "home");
        assert_eq!(state.logical_scroll_top().item_ix, 0);
    }
}
