// todo("windows"): remove
#![cfg_attr(windows, allow(dead_code))]

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::stacking::{StackMark, stacked_operations};
use crate::{
    AtlasTextureId, AtlasTile, Background, Bounds, ContentMask, Corners, DevicePixels, Edges,
    HitboxId, Hsla, NativeViewId, Path, PathTiles, Pixels, Point, Radians, Rgba, ScaledPixels,
    Size, TimedTransformation,
    bounds_tree::BoundsTree,
    leaving::LeavingMark,
    looped::{Cut, LoopMotion, Looped, PaintedLoop, SceneLoop, covered, posed, shown},
    point, size,
};
use gpui_scheduler::Instant;
use smallvec::SmallVec;
use std::{
    collections::VecDeque, fmt::Debug, iter::Peekable, ops::Range, rc::Rc, slice, time::Duration,
};

#[expect(missing_docs)]
pub type DrawOrder = u32;

/// A boolean stored as a `u32` so that GPU-facing structs contain no
/// compiler-inserted padding bytes, which would be undefined behavior to
/// reinterpret as `&[u8]` when writing instance buffers. Guaranteed to be
/// `0` or `1` by construction; shaders read it as a `u32`/`uint`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct PaddedBool32(u32);

impl From<bool> for PaddedBool32 {
    fn from(value: bool) -> Self {
        PaddedBool32(value as u32)
    }
}

impl PaddedBool32 {
    /// The wrapped boolean.
    pub fn as_bool(self) -> bool {
        self.0 != 0
    }
}

struct Layer {
    primitives: SmallVec<[Range<usize>; 1]>,
    bounds: Bounds<ScaledPixels>,
    max_kind: PrimitiveKind,
    max_shared_kind: PrimitiveKind,
    /// Whether a native view was painted in the layer, which then can't be
    /// drawn as one: what was painted after the view has to cover it.
    has_native_view: bool,
}

thread_local! {
    /// The room of the last scene that was put together again, for the next: one for every window.
    static ROOM: std::cell::Cell<Scene> = std::cell::Cell::default();
}

#[derive(Default)]
#[expect(missing_docs)]
pub struct Scene {
    pub(crate) paint_operations: Vec<PaintOperation>,
    /// What in them leaves a copy of itself as it goes ([`crate::leaving`]), and where it is.
    leaving: Vec<(Rc<LeavingMark>, Range<usize>)>,
    /// Where each that is being painted starts.
    leaving_from: Vec<usize>,
    primitive_bounds: BoundsTree,
    layer_stack: Vec<usize>,
    layers: VecDeque<Layer>,
    pub shadows: Vec<Shadow>,
    pub quads: Vec<Quad>,
    pub paths: Vec<PaintedPath>,
    pub underlines: Vec<Underline>,
    pub monochrome_sprites: Vec<MonochromeSprite>,
    pub subpixel_sprites: Vec<SubpixelSprite>,
    pub polychrome_sprites: Vec<PolychromeSprite>,
    pub surfaces: Vec<PaintSurface>,
    /// What blurs what is painted under it ([`crate::Window::paint_backdrop`]). Empty but where one shows, and then a
    /// frame costs what it always did.
    pub backdrops: Vec<Backdrop>,
    pub native_views: Vec<PaintNativeView>,
    animations: Vec<SpriteAnimation>,
    /// What [`Self::advance_loops`] keeps moving ([`crate::Window::paint_looped`]), as it was painted.
    loops: Vec<SceneLoop>,
    /// What each of them painted.
    looped: Vec<Looped>,
    /// Those still being painted, the outermost first.
    loop_stack: Vec<usize>,
    /// Quarter turns about a point, in device pixels, that each primitive inserted now is
    /// drawn through ([`crate::Window::with_paint_turn`]).
    pub(crate) turn: Option<TransformationMatrix>,
    /// What each primitive inserted now fades through ([`crate::Window::with_paint_fade`]), the outermost first.
    pub(crate) fades: Vec<Fade>,
    /// What each glyph and underline inserted now is coloured by ([`crate::Window::with_paint_ink`]).
    pub(crate) ink: Option<Ink>,
    /// How much of the colour of what is inserted now is gone ([`crate::Window::with_paint_saturation`]).
    pub(crate) drained: f32,
    /// The round corners each primitive inserted now is clipped to ([`crate::Window::with_rounded_mask`]).
    pub(crate) clip: Option<RoundedClip>,
    /// What all that is inserted now shows in, where it is kept for what is past that too: a part that can be drawn from
    /// this scene elsewhere ([`Self::replay_moved`]).
    pub(crate) cut: Option<Bounds<ScaledPixels>>,
    /// The round corners that cut some of that, where any do.
    corners: Option<Rc<Rounding>>,
    /// The groups being painted that fade as one ([`Self::start_group`]), the outermost first.
    groups: Vec<Group>,
    /// Whether in some group one thing is over another, so the scene is put together again as it is finished.
    overlaps: bool,
    /// Whether it is being put together again: a group in which one thing is over another is then drawn as one.
    regrouping: bool,
    /// Whether it is put together only as it is finished, as [`Self::was_put_together_again`] says the last one was: until
    /// then only its operations are kept, and nothing is drawn twice.
    pub(crate) put_together_once: bool,
    /// Whether what it holds is drawn in another order than it was painted in, or in groups.
    again: bool,
    /// What is drawn so far, as it is.
    drawn: Vec<Drawn>,
    /// How many groups are drawn as one, and so how many copies of what is under one a renderer keeps.
    pub kept: usize,
    /// What the backdrops that lay such a copy back draw ([`BackdropKind::LayBack`]).
    pub strips: Vec<BackdropStrip>,
    /// Those of them of a group that something fades as it is shown, and what.
    fading_strips: Vec<(usize, LoopMotion)>,
}

/// See [`Scene::paints_through`].
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PaintedThrough {
    turn: Option<TransformationMatrix>,
    fades: Vec<Fade>,
    ink: Option<Ink>,
    drained: f32,
    clip: Option<RoundedClip>,
    corners: Option<Rc<Rounding>>,
    loops: PaintedLoops,
}

/// What moves what is painted, the outermost first: as many are the same, as what is painted in one is kept as that moves it.
#[derive(Clone, Debug, Default)]
struct PaintedLoops(Vec<LoopMotion>);

impl PartialEq for PaintedLoops {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
    }
}

impl PaintedLoops {
    /// Whether what was painted in them is painted the same in `now`: in as many, or in none where all of them end where
    /// it was painted ([`Scene::replay_operations`]).
    fn same_in(&self, now: &Self) -> bool {
        self == now || (now.0.is_empty() && self.0.iter().all(LoopMotion::ends_at_rest))
    }
}

impl PaintedThrough {
    /// What is in `bounds` was moved to where `now` is what it is painted through, with round corners elsewhere: where neither
    /// comes near it, those are its own by then ([`Scene::replay_moved`]).
    pub(crate) fn goes_along(&mut self, now: &Self, bounds: Bounds<ScaledPixels>) {
        let near = |corners: &Option<Rc<Rounding>>| corners_near(corners, bounds);
        if self.corners != now.corners
            && near(&self.corners) == [None; 4]
            && near(&now.corners) == [None; 4]
        {
            self.corners.clone_from(&now.corners);
        }
    }

    /// What was cut by nothing was given the corners that cut it where it goes ([`Scene::replay_moved`]).
    pub(crate) fn starts_in(&mut self, now: &Self) {
        self.clip = now.clip;
        self.corners.clone_from(&now.corners);
    }

    /// Whether what is in `bounds` is painted the same through both: one's round corners can be elsewhere far from it.
    pub(crate) fn same_in(&self, other: &Self, bounds: Bounds<ScaledPixels>) -> bool {
        self.turn == other.turn
            && self.fades == other.fades
            && self.ink == other.ink
            && self.loops.same_in(&other.loops)
            && self.drained == other.drained
            && (self.corners == other.corners
                || corners_near(&self.corners, bounds) == corners_near(&other.corners, bounds))
            && (self.clip == other.clip
                || self.turn.is_none() && {
                    let near = |clip: &Option<RoundedClip>| {
                        clip.map_or([None; 4], |clip| clip.rounding.corners_in(bounds))
                    };
                    // Far from it, they cut it nowhere, whatever moves them.
                    let depth = |clip: &Option<RoundedClip>| clip.map(|clip| clip.depth);
                    let (one, other) = (&self.clip, &other.clip);
                    let clear = near(one).iter().all(Option::is_none);
                    near(one) == near(other) && (clear || depth(one) == depth(other))
                })
    }
}

/// Those of `corners` that come into `bounds`, if any do.
fn corners_near(
    corners: &Option<Rc<Rounding>>,
    bounds: Bounds<ScaledPixels>,
) -> [Option<(Point<ScaledPixels>, ScaledPixels)>; 4] {
    (corners.as_ref()).map_or([None; 4], |corners| corners.corners_in(bounds))
}

/// What fades as one, as CSS's `opacity` and `mask-image` have it: as opaque as `opacity`, and along `fade`.
#[derive(Clone, Debug)]
pub(crate) struct FadedGroup {
    opacity: f32,
    fade: Option<Fade>,
    /// What fades it once it is painted ([`Scene::start_moving`]): the loop in it, or the group where it fades as one.
    motion: Option<LoopMotion>,
    /// What it covers, where one thing in it is over another: known once it is painted.
    overlap: Option<Bounds<ScaledPixels>>,
}

/// A group being painted.
struct Group {
    faded: FadedGroup,
    /// Where it starts among the operations.
    at: usize,
    /// What is laid back over it, where it is drawn as one: what is in it is then drawn whole.
    under: Option<Under>,
}

/// What is under a group that fades as one.
#[derive(Clone, Copy)]
enum Under {
    /// One colour, all over it.
    Flat(Hsla),
    /// The copy a renderer keeps of it.
    Copy(u32),
}

/// Something drawn, as a scene is put together again.
struct Drawn {
    bounds: Bounds<ScaledPixels>,
    order: DrawOrder,
    kind: PrimitiveKind,
    /// Where it is one opaque colour, and which.
    plain: Option<(Bounds<ScaledPixels>, Hsla)>,
}

/// The colour of what is painted across the window, in device pixels: a gradient text is filled with.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ink {
    /// Where each stop is, in order, and its colour, the channels times the alpha.
    pub(crate) stops: SmallVec<[(f32, [f32; 4]); 5]>,
}

impl Ink {
    fn at(&self, place: f32) -> [f32; 4] {
        let next = self.stops.partition_point(|(at, _)| *at <= place);
        let before = next.checked_sub(1).map(|at| self.stops[at]);
        match (before, self.stops.get(next)) {
            (Some((from, one)), Some((to, two))) => {
                let part = (place - from) / (to - from);
                std::array::from_fn(|channel| one[channel] + (two[channel] - one[channel]) * part)
            }
            (Some((_, only)), None) => only,
            (None, Some((_, only))) => *only,
            (None, None) => [0.; 4],
        }
    }

    /// `bounds` cut in strips a whole number of device pixels wide, each with the colour at its middle.
    fn strips(&self, bounds: Bounds<ScaledPixels>) -> Vec<(Bounds<ScaledPixels>, Hsla)> {
        let (mut from, end) = (bounds.left().0, bounds.right().0);
        let mut strips = Vec::new();
        while from < end {
            let first = self.at(from.floor() + 0.5);
            let mut to = (from.floor() + 1.).min(end);
            let near = |shade: [f32; 4]| {
                let mut channels = shade.iter().zip(&first);
                channels.all(|(one, two)| (one - two).abs() < Fade::STEP)
            };
            while to < end && near(self.at(to + 0.5)) {
                to = (to + 1.).min(end);
            }
            let [r, g, b, a] = self.at((from + to) / 2.);
            if a > 0. {
                let mut strip = bounds;
                strip.origin.x = ScaledPixels(from);
                strip.size.width = ScaledPixels(to - from);
                let color = Rgba {
                    r: r / a,
                    g: g / a,
                    b: b / a,
                    a,
                };
                strips.push((strip, color.into()));
            }
            from = to;
        }
        strips
    }
}

/// How opaque what is painted is along one axis of the window, in device pixels: a linear mask.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fade {
    /// Down the window, else across it.
    pub(crate) down: bool,
    /// Where each stop is, in order, and how opaque what is painted there is, from 0 to 1.
    pub(crate) stops: SmallVec<[(f32, f32); 4]>,
    /// How many loops it is in ([`crate::Window::paint_looped`]), which move it.
    pub(crate) depth: usize,
}

impl Fade {
    /// How far opacity runs in one strip before the next starts: too little to see a step in.
    const STEP: f32 = 1. / 64.;
    /// And in what a loop moves, whose strips are written again each frame.
    const LOOPED_STEP: f32 = 1. / 16.;

    fn at(&self, place: f32) -> f32 {
        let next = self.stops.partition_point(|(at, _)| *at <= place);
        match (
            next.checked_sub(1).map(|at| self.stops[at]),
            self.stops.get(next),
        ) {
            (Some((from, one)), Some((to, two))) => {
                one + (two - one) * (place - from) / (to - from)
            }
            (Some((_, last)), None) => last,
            (None, Some((_, first))) => *first,
            (None, None) => 1.,
        }
    }

    /// `bounds` cut in strips a whole number of device pixels wide, each with the opacity at its middle. A strip none
    /// of which shows is left out.
    fn strips(&self, bounds: Bounds<ScaledPixels>, step: f32) -> Vec<(Bounds<ScaledPixels>, f32)> {
        let mut strips = self.all_strips(bounds, step);
        strips.retain(|(_, opacity)| *opacity > 0.);
        strips
    }

    /// [`Self::strips`], and those none of which shows.
    fn all_strips(
        &self,
        bounds: Bounds<ScaledPixels>,
        step: f32,
    ) -> Vec<(Bounds<ScaledPixels>, f32)> {
        let (start, end) = match self.down {
            true => (bounds.top().0, bounds.bottom().0),
            false => (bounds.left().0, bounds.right().0),
        };
        let mut strips = Vec::new();
        let mut from = start;
        while from < end {
            // `to` is a pixel's edge until the end, so its middle is half a pixel on.
            let first = self.at(from.floor() + 0.5);
            let mut to = (from.floor() + 1.).min(end);
            while to < end && (self.at(to + 0.5) - first).abs() < step {
                to = (to + 1.).min(end);
            }
            let opacity = self.at((from + to) / 2.);
            let mut strip = bounds;
            match self.down {
                true => {
                    strip.origin.y = ScaledPixels(from);
                    strip.size.height = ScaledPixels(to - from);
                }
                false => {
                    strip.origin.x = ScaledPixels(from);
                    strip.size.width = ScaledPixels(to - from);
                }
            }
            strips.push((strip, opacity));
            from = to;
        }
        strips
    }
}

/// `bounds` cut in the strips `fades` have it in together, each with how opaque it is.
fn strips_of(fades: &[&Fade], bounds: Bounds<ScaledPixels>) -> Vec<(Bounds<ScaledPixels>, f32)> {
    let mut strips = vec![(bounds, 1.)];
    for fade in fades {
        strips = strips
            .into_iter()
            .flat_map(|(bounds, around)| {
                let inside = fade.strips(bounds, Fade::STEP).into_iter();
                inside.map(move |(bounds, opacity)| (bounds, opacity * around))
            })
            .collect();
    }
    strips
}

/// The least box of whole pixels that holds `bounds`.
fn outset_to_pixels(bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    let (left, top) = (bounds.left().0.floor(), bounds.top().0.floor());
    let (right, bottom) = (bounds.right().0.ceil(), bounds.bottom().0.ceil());
    Bounds::new(
        point(ScaledPixels(left), ScaledPixels(top)),
        size(ScaledPixels(right - left), ScaledPixels(bottom - top)),
    )
}

#[expect(missing_docs)]
impl Scene {
    /// Whether what is drawn now is moved as it is drawn, or turned by quarters.
    pub(crate) fn moves_or_turns(&self) -> bool {
        !self.loop_stack.is_empty() || self.turn.is_some()
    }

    pub fn clear(&mut self) {
        self.paint_operations.clear();
        self.leaving.clear();
        self.leaving_from.clear();
        self.primitive_bounds.clear();
        self.layer_stack.clear();
        self.layers.clear();
        self.paths.clear();
        self.shadows.clear();
        self.quads.clear();
        self.underlines.clear();
        self.monochrome_sprites.clear();
        self.subpixel_sprites.clear();
        self.polychrome_sprites.clear();
        self.surfaces.clear();
        self.backdrops.clear();
        self.native_views.clear();
        self.animations.clear();
        self.loops.clear();
        self.looped.clear();
        self.loop_stack.clear();
        self.turn = None;
        self.fades.clear();
        self.ink = None;
        self.drained = 0.;
        self.clip = None;
        self.cut = None;
        self.corners = None;
        self.groups.clear();
        self.overlaps = false;
        self.regrouping = false;
        self.put_together_once = false;
        self.again = false;
        self.kept = 0;
        self.strips.clear();
        self.fading_strips.clear();
    }

    /// Whether it had to be put together again as it was finished: most often the next one has to be too.
    pub(crate) fn was_put_together_again(&self) -> bool {
        self.again
    }

    /// Whether what is painted now can fade as one: not in a loop, whose place isn't known, nor in a layer, which has one
    /// place in the drawing order, nor turned.
    pub(crate) fn takes_groups(&self) -> bool {
        self.loop_stack.is_empty() && self.layer_stack.is_empty() && self.turn.is_none()
    }

    /// Whether what is painted now can be as opaque as something says as one: in what moves once too, which is always
    /// somewhere on its way.
    pub(crate) fn takes_opacity(&self) -> bool {
        (self.loop_stack.iter()).all(|one| self.loops[*one].motion.is_once())
            && self.layer_stack.is_empty()
            && self.turn.is_none()
    }

    /// Starts what `painted` moves once, until [`Self::end_moving`]: it fades as one, by its pose.
    pub(crate) fn start_moving(&mut self, painted: PaintedLoop) {
        self.group(FadedGroup {
            opacity: 1.,
            fade: None,
            motion: Some(painted.motion.clone()),
            overlap: None,
        });
        self.start_loop(painted);
    }

    /// Ends it, and whether the scene can move all of it.
    pub(crate) fn end_moving(&mut self) -> bool {
        let moves = self.end_loop();
        self.end_group();
        moves
    }

    /// What moves once in what was painted, and isn't over.
    pub(crate) fn moving_once(&self) -> impl Iterator<Item = &LoopMotion> {
        (self.loops.iter())
            .map(|one| &one.motion)
            .filter(|motion| motion.goes())
    }

    /// Starts what fades as one, until [`Self::end_group`]: where nothing in it is over another, each thing is drawn as
    /// opaque as it is there. Else what is under it is kept, it is drawn whole, and what was under it is laid back over it,
    /// as opaque as it isn't; where that is one colour, by that colour, and nothing is kept.
    pub(crate) fn start_group(&mut self, opacity: f32, fade: Option<Fade>) {
        self.group(FadedGroup {
            opacity,
            fade,
            motion: None,
            overlap: None,
        });
    }

    fn group(&mut self, faded: FadedGroup) {
        self.groups.push(Group {
            faded: faded.clone(),
            at: self.paint_operations.len(),
            under: None,
        });
        self.paint_operations
            .push(PaintOperation::StartGroup(faded));
    }

    pub(crate) fn end_group(&mut self) {
        let Some(group) = self.groups.pop() else {
            return;
        };
        let (covered, overlaps) = self.covered_since(group.at);
        // What the scene can't move once stands as it rests: the group alone fades it.
        let moves = group.faded.motion.is_none()
            || !(self.paint_operations[group.at..].iter())
                .any(|operation| matches!(operation, PaintOperation::EndLoop { moves: false }));
        let overlap = covered.filter(|_| overlaps || !moves);
        if let Some(PaintOperation::StartGroup(faded)) = self.paint_operations.get_mut(group.at) {
            faded.overlap = overlap;
        }
        self.overlaps |= overlap.is_some();
        self.paint_operations.push(PaintOperation::EndGroup);
    }

    /// What was painted since the operation `at` covers, and whether one thing of it is over another. Glyphs side by side,
    /// which overlap by a hair, aren't.
    fn covered_since(&self, at: usize) -> (Option<Bounds<ScaledPixels>>, bool) {
        /// Past so many boxes, one is taken to be over another.
        const MANY: usize = 128;
        let mut boxes: Vec<Bounds<ScaledPixels>> = Vec::new();
        let mut glyphs: Vec<Bounds<ScaledPixels>> = Vec::new();
        let mut covered_by_all: Option<Bounds<ScaledPixels>> = None;
        let mut overlaps = false;
        for operation in &self.paint_operations[at..] {
            let (bounds, kind) = match operation {
                PaintOperation::Primitive(primitive) => {
                    (primitive.clipped_bounds(), primitive.kind())
                }
                PaintOperation::Looped(looped) => {
                    (covered(&self.loops, looped, 0), looped.primitive.kind())
                }
                PaintOperation::Cut(primitive, to, _) => {
                    let shown = primitive.clipped_bounds().intersect(to);
                    if shown.is_empty() {
                        continue;
                    }
                    (shown, primitive.kind())
                }
                _ => continue,
            };
            // It shows through all that is drawn before it.
            if kind == PrimitiveKind::NativeView {
                return (None, false);
            }
            covered_by_all = Some(covered_by_all.map_or(bounds, |all| all.union(&bounds)));
            if overlaps {
                continue;
            }
            let over = |others: &[Bounds<ScaledPixels>]| {
                others
                    .iter()
                    .any(|other| !other.intersect(&bounds).is_empty())
            };
            let glyph = matches!(
                kind,
                PrimitiveKind::MonochromeSprite
                    | PrimitiveKind::SubpixelSprite
                    | PrimitiveKind::Underline
            );
            overlaps = over(&boxes) || !glyph && over(&glyphs) || boxes.len() > MANY;
            match glyph {
                true => glyphs.push(bounds),
                false => boxes.push(bounds),
            }
        }
        (covered_by_all, overlaps)
    }

    /// Starts a group as the scene is put together again.
    fn regroup(&mut self, faded: &FadedGroup) {
        let under = faded.overlap.map(|bounds| {
            if faded.motion.is_none()
                && let Some(colour) = self.flat_under(outset_to_pixels(bounds))
            {
                return Under::Flat(colour);
            }
            let kept = self.kept as u32;
            self.kept += 1;
            self.insert_backdrop(BackdropKind::Keep(kept), bounds);
            Under::Copy(kept)
        });
        self.groups.push(Group {
            faded: faded.clone(),
            at: 0,
            under,
        });
    }

    fn end_regrouped(&mut self) {
        let Some(Group { faded, under, .. }) = self.groups.pop() else {
            return;
        };
        let Some((under, bounds)) = under.zip(faded.overlap) else {
            return;
        };
        let bounds = outset_to_pixels(bounds);
        if let (Some(motion), Under::Copy(group)) = (&faded.motion, under) {
            let from = self.strips.len();
            let opacity = 1. - motion.shown().opacity;
            self.strips.push(BackdropStrip { bounds, opacity });
            self.fading_strips.push((from, motion.clone()));
            let (from, to) = (from as u32, from as u32 + 1);
            return self.insert_backdrop(BackdropKind::LayBack { group, from, to }, bounds);
        }
        let strips = match &faded.fade {
            None => vec![(bounds, faded.opacity)],
            Some(fade) => fade.all_strips(bounds, Fade::STEP),
        };
        let strips = strips.into_iter().filter_map(|(bounds, opacity)| {
            let opacity = match faded.fade {
                None => 1. - opacity,
                Some(_) => 1. - opacity * faded.opacity,
            };
            (opacity > 0.).then_some(BackdropStrip { bounds, opacity })
        });
        match under {
            Under::Flat(colour) => {
                for BackdropStrip { bounds, opacity } in strips {
                    let laid = Quad {
                        bounds,
                        content_mask: ContentMask { bounds },
                        background: colour.opacity(opacity).into(),
                        ..Quad::default()
                    };
                    if let Some(order) = self.order_of(bounds, PrimitiveKind::Quad) {
                        self.push_primitive(laid.into(), order);
                    }
                }
            }
            Under::Copy(group) => {
                let from = self.strips.len() as u32;
                self.strips.extend(strips);
                let to = self.strips.len() as u32;
                self.insert_backdrop(BackdropKind::LayBack { group, from, to }, bounds);
            }
        }
    }

    /// The colour of all that shows in `bounds` so far, where it is one: a plain box over all else there.
    fn flat_under(&self, bounds: Bounds<ScaledPixels>) -> Option<Hsla> {
        // Of those with one place in the drawing order, the kind drawn last is on top, and of a kind the last painted.
        let (whole, colour) = (self.drawn.iter())
            .filter(|it| !it.bounds.intersect(&bounds).is_empty())
            .max_by_key(|it| (it.order, it.kind))?
            .plain?;
        (whole.intersect(&bounds) == bounds).then_some(colour)
    }

    fn insert_backdrop(&mut self, kind: BackdropKind, bounds: Bounds<ScaledPixels>) {
        let bounds = outset_to_pixels(bounds);
        let backdrop = Backdrop {
            kind,
            bounds,
            content_mask: ContentMask { bounds },
            saturation: 1.,
            opacity: 1.,
            ..Backdrop::default()
        };
        if let Some(order) = self.order_of(bounds, PrimitiveKind::Backdrop) {
            self.push_primitive(backdrop.into(), order);
        }
    }

    /// The groups being painted that aren't drawn as one: how opaque all in them is, and what else fades it.
    fn fading(&self) -> Option<(f32, SmallVec<[&Fade; 2]>)> {
        let mut each = (self.groups.iter()).filter(|group| group.under.is_none());
        let first = each.next()?;
        let mut opacity = first.faded.opacity;
        let mut fades: SmallVec<[&Fade; 2]> = first.faded.fade.iter().collect();
        for group in each {
            opacity *= group.faded.opacity;
            fades.extend(&group.faded.fade);
        }
        Some((opacity, fades))
    }

    /// Keeps `operation`, and draws it in the scene, as the groups it is in fade it. Whether any of it shows.
    fn keep(&mut self, operation: PaintOperation) -> bool {
        let (bounds, kind) = match &operation {
            PaintOperation::Primitive(primitive) => (primitive.clipped_bounds(), primitive.kind()),
            PaintOperation::Looped(looped) => {
                (covered(&self.loops, looped, 0), looped.primitive.kind())
            }
            PaintOperation::Cut(primitive, to, _) => {
                let covered = primitive.clipped_bounds();
                let shown = covered.intersect(to);
                if shown.is_empty() && !covered.is_empty() {
                    // Out of sight where it is.
                    self.paint_operations.push(operation);
                    return false;
                }
                (shown, primitive.kind())
            }
            _ => return false,
        };
        if bounds.is_empty() {
            // Out of sight where it is, what a loop moves can come into it with that.
            if let PaintOperation::Looped(looped) = &operation {
                let place = &self.loops[self.loops[looped.within].root].place;
                if place.loose != place.mask {
                    self.paint_operations.push(operation);
                }
            }
            return false;
        }
        if self.put_together_once {
            self.paint_operations.push(operation);
            return true;
        }
        if !self.layer_stack.is_empty() || self.fading().is_none() {
            if let Some(order) = self.order_of(bounds, kind) {
                match operation.clone() {
                    PaintOperation::Looped(looped) => self.push_looped(looped, order),
                    PaintOperation::Primitive(primitive) => self.push_primitive(primitive, order),
                    PaintOperation::Cut(primitive, to, corners) => {
                        for shown in primitive.shown_in(to, corners.as_deref()) {
                            self.push_primitive(shown, order);
                        }
                    }
                    _ => {}
                }
            }
        } else {
            for shown in self.faded(&operation) {
                match shown {
                    PaintOperation::Primitive(primitive) => {
                        if let Some(order) = self.order_of(primitive.clipped_bounds(), kind) {
                            self.push_primitive(primitive, order);
                        }
                    }
                    PaintOperation::Looped(looped) => {
                        if let Some(order) = self.order_of(covered(&self.loops, &looped, 0), kind) {
                            self.push_looped(looped, order);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.paint_operations.push(operation);
        true
    }

    /// `operation` as the groups being painted fade it, where they aren't drawn as one: in parts, each as opaque as it is.
    fn faded(&self, operation: &PaintOperation) -> Vec<PaintOperation> {
        if let PaintOperation::Cut(primitive, to, corners) = operation {
            let shown = primitive.clone().shown_in(*to, corners.as_deref());
            let shown = shown.into_iter();
            return shown
                .flat_map(|primitive| self.faded(&PaintOperation::Primitive(primitive)))
                .collect();
        }
        let Some((opacity, fades)) = self.fading() else {
            return vec![operation.clone()];
        };
        match operation {
            PaintOperation::Primitive(primitive) => {
                let primitive = primitive.clone().dimmed(opacity);
                if fades.is_empty() || primitive.kind() == PrimitiveKind::Backdrop {
                    return vec![PaintOperation::Primitive(primitive)];
                }
                strips_of(&fades, primitive.clipped_bounds())
                    .into_iter()
                    .map(|(bounds, opacity)| {
                        PaintOperation::Primitive(primitive.clone().faded(bounds, opacity))
                    })
                    .collect()
            }
            PaintOperation::Looped(looped) => {
                let looped = Looped {
                    primitive: looped.primitive.clone().dimmed(opacity),
                    ..looped.clone()
                };
                (self.cut_by(looped, &fades).into_iter())
                    .map(PaintOperation::Looped)
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// `looped` as `fades` fade it: cut to each strip of them it comes to.
    fn cut_by(&self, looped: Looped, fades: &[&Fade]) -> Vec<Looped> {
        let mut parts = vec![(looped.cuts.clone(), 1.)];
        let mut looped = looped;
        for fade in fades {
            let mut cut = Vec::new();
            for (cuts, around) in parts {
                looped.cuts = cuts;
                let covered = covered(&self.loops, &looped, fade.depth);
                for (bounds, opacity) in fade.strips(covered, Fade::LOOPED_STEP) {
                    let mut cuts = looped.cuts.clone();
                    if bounds != covered {
                        let depth = fade.depth;
                        cuts.push(Cut { depth, bounds });
                    }
                    cut.push((cuts, opacity * around));
                }
            }
            parts = cut;
        }
        parts
            .into_iter()
            .map(|(cuts, opacity)| Looped {
                primitive: looped.primitive.clone().dimmed(opacity),
                cuts,
                ..looped.clone()
            })
            .collect()
    }

    /// Inserts a sprite that [`Self::advance_animations`] keeps moving. The
    /// sprite's color is taken as its color before the animation's alpha.
    pub(crate) fn insert_animated_sprite(
        &mut self,
        mut sprite: MonochromeSprite,
        mut animation: SpriteAnimation,
    ) {
        sprite.animation = sprite.animation.with(self.animations.len() as u32);
        let opacity = self.fading().map_or(1., |(opacity, _)| opacity);
        animation.base_color = sprite.color.opacity(opacity);
        // Out of sight where it is painted, it can come into it ([`Self::cut`]).
        if self.try_insert_primitive(sprite.into()) || self.cut.is_some() {
            self.animations.push(animation);
        }
    }

    /// How long the window may wait between presents of this scene while only
    /// its animations need a frame: `None` when nothing in it animates, and
    /// zero when an animation wants every frame.
    pub(crate) fn animation_frame_interval(&self, now: Instant) -> Option<Duration> {
        let shown = |animation: &&SpriteAnimation| animation.sprite_index != usize::MAX;
        let sprites = self.animations.iter().filter(shown).map(|animation| {
            animation
                .transformation
                .min_frame_interval()
                .unwrap_or_default()
        });
        let loops = (self.loops.iter())
            .filter(|one| one.painted > 0 && self.loops[one.root].moves)
            .filter_map(|one| one.motion.rests(now));
        sprites.chain(loops).min()
    }

    /// How many loops are being painted.
    pub(crate) fn loop_depth(&self) -> usize {
        self.loop_stack.len()
    }

    /// Starts what `painted` moves: what is painted until [`Self::end_loop`].
    pub(crate) fn start_loop(&mut self, painted: PaintedLoop) {
        self.paint_operations
            .push(PaintOperation::StartLoop(painted.clone()));
        let index = self.loops.len();
        let as_one = (self.groups.last()).is_some_and(|group| {
            group.faded.overlap.is_some() && group.faded.motion.as_ref() == Some(&painted.motion)
        });
        self.loops.push(SceneLoop {
            as_one,
            motion: painted.motion.clone(),
            place: painted,
            parent: self.loop_stack.last().copied(),
            root: self.loop_stack.first().copied().unwrap_or(index),
            // What is turned as it is painted isn't followed.
            moves: self.turn.is_none(),
            painted: 0,
        });
        self.loop_stack.push(index);
    }

    /// Ends it, and whether the scene can move all that was painted.
    pub(crate) fn end_loop(&mut self) -> bool {
        let moves =
            (self.loop_stack.pop()).is_some_and(|one| self.loops[self.loops[one].root].moves);
        self.paint_operations
            .push(PaintOperation::EndLoop { moves });
        moves
    }

    /// Leaves the loops being painted as they rest.
    fn hold_loops(&mut self) {
        if let Some(root) = self.loop_stack.first() {
            self.loops[*root].moves = false;
        }
    }

    /// Moves every animated sprite to its pose at `elapsed` time on the app's
    /// synced animation clock, without the scene being rebuilt.
    pub(crate) fn advance_animations(&mut self, elapsed: Duration) {
        for animation in &self.animations {
            let Some(sprite) = self.monochrome_sprites.get_mut(animation.sprite_index) else {
                continue;
            };
            let pose = animation.transformation.at(elapsed);
            sprite.transformation = pose.into_matrix(animation.center, animation.scale_factor);
            sprite.color = animation.base_color.opacity(pose.alpha_factor());
        }
    }

    /// Whether something in it moves once, and is on its way at `now`, whether the window shows it or not.
    pub(crate) fn moves_once(&self, now: Instant) -> bool {
        let moves = |motion: &LoopMotion| motion.goes() && !motion.is_over(now);
        self.loops.iter().any(|one| moves(&one.motion))
            || self.fading_strips.iter().any(|(_, motion)| moves(motion))
    }

    /// How long until all that moves once in it is over, where something does.
    pub(crate) fn moves_for(&self, now: Instant) -> Option<Duration> {
        let loops = self.loops.iter().map(|one| &one.motion);
        let strips = self.fading_strips.iter().map(|(_, motion)| motion);
        loops
            .chain(strips)
            .filter_map(|motion| motion.goes_for(now))
            .max()
    }

    /// Moves all that loops to where it has it at `now`, without the scene being rebuilt.
    pub(crate) fn advance_loops(&mut self, now: Instant) {
        fn put<T>(all: &mut [T], at: usize, mut one: T, order: fn(&mut T) -> &mut DrawOrder) {
            if let Some(place) = all.get_mut(at) {
                *order(&mut one) = *order(place);
                *place = one;
            }
        }
        for (at, motion) in &self.fading_strips {
            self.strips[*at].opacity = 1. - motion.at(now).opacity;
        }
        if self.looped.is_empty() {
            return;
        }
        let poses: Vec<_> = self.loops.iter().map(|one| one.at(now)).collect();
        for looped in &self.looped {
            if !self.loops[self.loops[looped.within].root].moves {
                continue;
            }
            let at = looped.index;
            match shown(&self.loops, &poses, looped) {
                Primitive::Shadow(one) => put(&mut self.shadows, at, one, |it| &mut it.order),
                Primitive::Quad(one) => put(&mut self.quads, at, one, |it| &mut it.order),
                Primitive::Underline(one) => put(&mut self.underlines, at, one, |it| &mut it.order),
                Primitive::MonochromeSprite(one) => {
                    put(&mut self.monochrome_sprites, at, one, |it| &mut it.order)
                }
                Primitive::SubpixelSprite(one) => {
                    put(&mut self.subpixel_sprites, at, one, |it| &mut it.order)
                }
                Primitive::PolychromeSprite(one) => {
                    put(&mut self.polychrome_sprites, at, one, |it| &mut it.order)
                }
                Primitive::Path(one) => put(&mut self.paths, at, one, |it| &mut it.order),
                Primitive::Backdrop(_) | Primitive::Surface(_) | Primitive::NativeView(_) => {}
            }
        }
    }

    pub fn len(&self) -> usize {
        self.paint_operations.len()
    }

    /// What leaves a copy of itself is painted from here to [`Self::end_leaving`].
    pub(crate) fn start_leaving(&mut self) {
        self.leaving_from.push(self.paint_operations.len());
        self.paint_operations.push(PaintOperation::StartLeaving);
    }

    pub(crate) fn end_leaving(&mut self, mark: Rc<LeavingMark>) {
        self.paint_operations
            .push(PaintOperation::EndLeaving(mark.clone()));
        if let Some(from) = self.leaving_from.pop() {
            self.leaving
                .push((mark, from + 1..self.paint_operations.len() - 1));
        }
    }

    /// What was painted that leaves a copy of itself, and where in what was painted.
    pub(crate) fn leaving(&self) -> &[(Rc<LeavingMark>, Range<usize>)] {
        &self.leaving
    }

    /// What was painted in `range`, as it stands: nothing in it moves, or shows more of itself, any more.
    pub(crate) fn still(&self, range: Range<usize>) -> Scene {
        let of = |primitive: &Primitive| {
            let mut primitive = primitive.clone();
            if let Primitive::MonochromeSprite(sprite) = &mut primitive {
                sprite.animation = sprite.animation.with(SpriteAnimationId::NONE.0);
            }
            PaintOperation::Primitive(primitive)
        };
        let operations = self.paint_operations[range].iter();
        let still = operations.filter_map(|operation| match operation {
            // The system draws it, and has let go of it.
            PaintOperation::Primitive(Primitive::NativeView(_)) => None,
            PaintOperation::Primitive(primitive) => Some(of(primitive)),
            PaintOperation::Cut(primitive, to, corners) => {
                let shown = primitive.clone().within(*to);
                Some(of(&shown.within_corners(corners.as_deref())))
            }
            PaintOperation::Looped(looped) => Some(of(&shown(&self.loops, &[], looped))),
            PaintOperation::StartLoop(_)
            | PaintOperation::EndLoop { .. }
            | PaintOperation::StartLeaving
            | PaintOperation::EndLeaving(_) => None,
            PaintOperation::StartGroup(faded) => Some(PaintOperation::StartGroup(FadedGroup {
                motion: None,
                ..faded.clone()
            })),
            PaintOperation::StartLayer
            | PaintOperation::EndLayer
            | PaintOperation::Stack(_)
            | PaintOperation::EndGroup => Some(operation.clone()),
        });
        Scene {
            paint_operations: still.collect(),
            ..Scene::default()
        }
    }

    /// Paints `still` ([`Self::still`]) as one, as opaque as `opacity` and through `turn`, over what is painted so far.
    pub(crate) fn paint_still(
        &mut self,
        still: &Scene,
        opacity: f32,
        turn: Option<TransformationMatrix>,
    ) {
        self.start_group(opacity, None);
        let around = std::mem::replace(&mut self.turn, turn);
        self.replay_operations(0..still.len(), still);
        self.turn = around;
        self.end_group();
    }

    /// Paints `still` as one, moved and faded by `painted` from then on: whether the scene can.
    pub(crate) fn move_still(&mut self, still: &Scene, painted: PaintedLoop) -> bool {
        self.start_moving(painted);
        self.replay_operations(0..still.len(), still);
        self.end_moving()
    }

    pub(crate) fn mark_stack(&mut self, mark: StackMark) {
        self.paint_operations.push(PaintOperation::Stack(mark));
    }

    pub fn push_layer(&mut self) {
        self.layer_stack.push(self.layers.len());
        self.layers.push_back(Layer {
            primitives: SmallVec::new(),
            bounds: Bounds::default(),
            max_kind: PrimitiveKind::Shadow,
            max_shared_kind: PrimitiveKind::NativeView,
            has_native_view: false,
        });
        self.paint_operations.push(PaintOperation::StartLayer);
    }

    pub fn pop_layer(&mut self) {
        self.layer_stack.pop();
        if self.layer_stack.is_empty() {
            while let Some(layer) = self.layers.pop_front() {
                self.insert_layer(layer);
            }
        }
        self.paint_operations.push(PaintOperation::EndLayer);
    }

    fn insert_layer(&mut self, layer: Layer) {
        if layer.primitives.is_empty() {
            return;
        }
        if layer.has_native_view {
            self.insert_layer_around_native_views(layer);
            return;
        }
        let order =
            self.primitive_bounds
                .insert(layer.bounds, layer.max_kind, layer.max_shared_kind);
        // Most are in no group that fades: as they are, without a list for each.
        let plain = self.fading().is_none();
        for index in layer.primitives.into_iter().flatten() {
            if plain && let PaintOperation::Primitive(primitive) = &self.paint_operations[index] {
                self.push_primitive(primitive.clone(), order);
                continue;
            }
            for shown in self.faded(&self.paint_operations[index]) {
                match shown {
                    PaintOperation::Primitive(primitive) => self.push_primitive(primitive, order),
                    PaintOperation::Looped(looped) => self.push_looped(looped, order),
                    _ => {}
                }
            }
        }
    }

    /// Inserts a layer that a native view was painted in.
    ///
    /// A layer's primitives share one place in the drawing order, where they
    /// are drawn by kind and not in the order they were painted. A native
    /// view erases what is drawn before it, so the layer is inserted in parts:
    /// what was painted before each view, the view, and what was painted after.
    fn insert_layer_around_native_views(&mut self, layer: Layer) {
        let mut part = Vec::new();
        for index in layer.primitives.into_iter().flatten() {
            let primitive = match &self.paint_operations[index] {
                PaintOperation::Primitive(primitive) => primitive.clone(),
                PaintOperation::Cut(primitive, to, corners) => {
                    let shown = primitive.clone().within(*to);
                    shown.within_corners(corners.as_deref())
                }
                // Drawn in parts, it isn't followed: it stands as it rests.
                PaintOperation::Looped(looped) => {
                    let looped = looped.clone();
                    let root = self.loops[looped.within].root;
                    self.loops[root].moves = false;
                    shown(&self.loops, &[], &looped)
                }
                _ => continue,
            };
            let primitive = match self.fading() {
                Some((opacity, _)) => primitive.dimmed(opacity),
                None => primitive,
            };
            if primitive.kind().reads_what_is_under() {
                self.insert_layer_part(std::mem::take(&mut part));
                self.insert_layer_part(vec![primitive]);
            } else {
                part.push(primitive);
            }
        }
        self.insert_layer_part(part);
    }

    fn insert_layer_part(&mut self, primitives: Vec<Primitive>) {
        let Some(first) = primitives.first() else {
            return;
        };
        let mut bounds = first.clipped_bounds();
        let mut max_kind = PrimitiveKind::Shadow;
        let mut max_shared_kind = PrimitiveKind::NativeView;
        for primitive in &primitives {
            let kind = primitive.kind();
            bounds = bounds.join(&primitive.clipped_bounds());
            max_kind = max_kind.max(kind);
            max_shared_kind = max_shared_kind.min(kind.max_shared_kind());
        }
        let order = self
            .primitive_bounds
            .insert(bounds, max_kind, max_shared_kind);
        for primitive in primitives {
            self.push_primitive(primitive, order);
        }
    }

    pub fn insert_primitive(&mut self, primitive: impl Into<Primitive>) {
        self.try_insert_primitive(primitive.into());
    }

    /// Returns whether the primitive was kept, rather than clipped away.
    fn try_insert_primitive(&mut self, primitive: Primitive) -> bool {
        let primitive = match &self.turn {
            Some(turn) => primitive.turned(turn),
            None => primitive,
        };
        if let Some(ink) = &self.ink
            && matches!(
                primitive,
                Primitive::MonochromeSprite(_)
                    | Primitive::SubpixelSprite(_)
                    | Primitive::Underline(_)
            )
        {
            let mut kept = false;
            for (bounds, color) in ink.strips(primitive.clipped_bounds()) {
                kept |= self.insert_faded(primitive.clone().inked(bounds, color));
            }
            return kept;
        }
        self.insert_faded(primitive)
    }

    fn insert_faded(&mut self, primitive: Primitive) -> bool {
        let primitive = match self.drained {
            0. => primitive,
            by => primitive.drained(by),
        };
        if let Some(within) = self.loop_stack.last() {
            return self.insert_in_loop(primitive, *within);
        }
        // A backdrop is drawn from all that is under it: cut in strips, it would be blurred for each.
        if self.fades.is_empty() || primitive.kind() == PrimitiveKind::Backdrop {
            return self.insert_drawn(primitive);
        }
        // Each strip of it as opaque as it is there: the same primitive, cut to the strip.
        let fades: Vec<&Fade> = self.fades.iter().collect();
        let mut kept = false;
        for (bounds, opacity) in strips_of(&fades, primitive.clipped_bounds()) {
            kept |= self.insert_drawn(primitive.clone().faded(bounds, opacity));
        }
        kept
    }

    /// Inserts what the loop `within` moves. What fades it is where the loops that fade is in have it, and it is cut to
    /// every strip of that it comes to.
    fn insert_in_loop(&mut self, primitive: Primitive, within: usize) -> bool {
        // Cut to what shows of the loop where it is drawn past that ([`Self::cut`]), as that is.
        let looped = Looped {
            primitive,
            within,
            cuts: SmallVec::new(),
            clip: self.clip,
            index: 0,
        };
        // A round clip that turns isn't followed.
        let turns = (self.clip.iter()).any(|clip| {
            let inside = self.loop_stack.iter().take(clip.depth);
            inside
                .into_iter()
                .any(|one| self.loops[*one].motion.turns())
        });
        if turns || !(self.loop_stack.iter()).all(|one| self.loops[*one].takes(&looped.primitive)) {
            self.hold_loops();
            return self.insert_drawn(posed(&self.loops, &[], &looped));
        }
        let fades: Vec<&Fade> = self.fades.iter().collect();
        let mut kept = false;
        for looped in self.cut_by(looped, &fades) {
            kept |= self.insert_looped(looped);
        }
        kept
    }

    fn insert_looped(&mut self, mut looped: Looped) -> bool {
        let covered = covered(&self.loops, &looped, 0);
        // One around them all that nothing of it comes to the corners of cuts nothing.
        looped.clip = (looped.clip).filter(|clip| clip.depth > 0 || clip.rounding.cuts(covered));
        self.keep(PaintOperation::Looped(looped))
    }

    fn insert_drawn(&mut self, mut primitive: Primitive) -> bool {
        let covered = primitive.clipped_bounds();
        if let Some(clip) = &self.clip
            && clip.rounding.cuts(covered)
        {
            if let Some(to) = self.cut.filter(|_| primitive.is_moved_by_the_scene()) {
                // By what of it shows, once that is known.
                primitive.round(clip.rounding);
                return self.keep(PaintOperation::Cut(primitive, to, self.corners.clone()));
            }
            if primitive.is_plain()
                && let Some(parts) = clip.rounding.beside_the_corners(covered)
            {
                let mut kept = false;
                for bounds in parts {
                    let mut part = primitive.clone();
                    part.mask_to(bounds);
                    kept |= self.insert_drawn(part);
                }
                return kept;
            }
            primitive.round(clip.rounding);
        }
        self.keep(match (self.cut, &primitive) {
            (None, _) => PaintOperation::Primitive(primitive),
            (Some(to), one) if one.is_moved_by_the_scene() => {
                PaintOperation::Cut(primitive, to, self.corners.clone())
            }
            (Some(to), _) => {
                let shown = primitive.within(to).within_corners(self.corners.as_deref());
                PaintOperation::Primitive(shown)
            }
        })
    }

    /// Where what covers `clipped_bounds` is drawn among the rest: `None` for what nothing shows of, and for what is in
    /// a layer, which the next operation is then noted in and which finds its place as a whole.
    fn order_of(
        &mut self,
        clipped_bounds: Bounds<ScaledPixels>,
        kind: PrimitiveKind,
    ) -> Option<DrawOrder> {
        if clipped_bounds.is_empty() {
            return None;
        }

        if let Some(&layer) = self.layer_stack.last()
            && let Some(layer) = self.layers.get_mut(layer)
        {
            layer.bounds = layer.bounds.join(&clipped_bounds);
            layer.max_kind = layer.max_kind.max(kind);
            layer.max_shared_kind = layer.max_shared_kind.min(kind.max_shared_kind());
            layer.has_native_view |= kind.reads_what_is_under();
            let index = self.paint_operations.len();
            match layer.primitives.last_mut() {
                Some(range) if range.end == index => range.end += 1,
                _ => layer.primitives.push(index..index + 1),
            }
            None
        } else {
            Some(
                self.primitive_bounds
                    .insert(clipped_bounds, kind, kind.max_shared_kind()),
            )
        }
    }

    fn push_looped(&mut self, mut looped: Looped, order: DrawOrder) {
        looped.index = match &looped.primitive {
            Primitive::Shadow(_) => self.shadows.len(),
            Primitive::Quad(_) => self.quads.len(),
            Primitive::Path(_) => self.paths.len(),
            Primitive::Underline(_) => self.underlines.len(),
            Primitive::MonochromeSprite(_) => self.monochrome_sprites.len(),
            Primitive::SubpixelSprite(_) => self.subpixel_sprites.len(),
            Primitive::PolychromeSprite(_) => self.polychrome_sprites.len(),
            Primitive::Backdrop(_) | Primitive::Surface(_) | Primitive::NativeView(_) => return,
        };
        self.push_primitive(shown(&self.loops, &[], &looped), order);
        // What a loop moves is anywhere on its way.
        if let Some(drawn) = self.drawn.last_mut() {
            (drawn.bounds, drawn.plain) = (covered(&self.loops, &looped, 0), None);
        }
        let mut within = Some(looped.within);
        while let Some(one) = within {
            self.loops[one].painted += 1;
            within = self.loops[one].parent;
        }
        self.looped.push(looped);
    }

    fn push_primitive(&mut self, primitive: Primitive, order: DrawOrder) {
        if self.regrouping {
            self.drawn.push(Drawn {
                bounds: primitive.clipped_bounds(),
                order,
                kind: primitive.kind(),
                plain: match &primitive {
                    Primitive::Quad(quad) => quad.plain(),
                    _ => None,
                },
            });
        }
        match primitive {
            Primitive::Backdrop(backdrop) => self.backdrops.push(Backdrop { order, ..backdrop }),
            Primitive::Shadow(shadow) => self.shadows.push(Shadow { order, ..shadow }),
            Primitive::Quad(quad) => self.quads.push(Quad { order, ..quad }),
            Primitive::Path(mut path) => {
                path.order = order;
                self.paths.push(path);
            }
            Primitive::Underline(underline) => {
                self.underlines.push(Underline { order, ..underline })
            }
            Primitive::MonochromeSprite(sprite) => self
                .monochrome_sprites
                .push(MonochromeSprite { order, ..sprite }),
            Primitive::SubpixelSprite(sprite) => self
                .subpixel_sprites
                .push(SubpixelSprite { order, ..sprite }),
            Primitive::PolychromeSprite(sprite) => self
                .polychrome_sprites
                .push(PolychromeSprite { order, ..sprite }),
            Primitive::Surface(mut surface) => {
                surface.order = order;
                self.surfaces.push(surface);
            }
            Primitive::NativeView(native_view) => self.native_views.push(PaintNativeView {
                order,
                ..native_view
            }),
        }
    }

    /// What turns, fades, tints and cuts what is inserted now, as it is inserted: what is replayed keeps what did as it was
    /// drawn.
    fn painted_loops(&self) -> PaintedLoops {
        let motion = |one: &usize| self.loops[*one].motion.clone();
        PaintedLoops(self.loop_stack.iter().map(motion).collect())
    }

    pub(crate) fn paints_through(&self) -> PaintedThrough {
        PaintedThrough {
            turn: self.turn,
            fades: self.fades.clone(),
            ink: self.ink.clone(),
            drained: self.drained,
            clip: self.clip,
            corners: self.corners.clone(),
            loops: self.painted_loops(),
        }
    }

    /// Has what is inserted from now on turned, faded, tinted and cut by `through`; what did before.
    pub(crate) fn paint_through(&mut self, through: PaintedThrough) -> PaintedThrough {
        PaintedThrough {
            turn: std::mem::replace(&mut self.turn, through.turn),
            fades: std::mem::replace(&mut self.fades, through.fades),
            ink: std::mem::replace(&mut self.ink, through.ink),
            drained: std::mem::replace(&mut self.drained, through.drained),
            clip: std::mem::replace(&mut self.clip, through.clip),
            corners: std::mem::replace(&mut self.corners, through.corners),
            loops: self.painted_loops(),
        }
    }

    /// Whether it draws all of the picture in `tile`, and no part of it alone.
    pub(crate) fn draws_whole(&self, tile: &AtlasTile) -> bool {
        let of_it = |sprite: &&PolychromeSprite| {
            (sprite.tile.texture_id, sprite.tile.tile_id) == (tile.texture_id, tile.tile_id)
        };
        // What a loop moves is drawn from the loop, which keeps its own.
        let looped = self.looped.iter().any(|looped| match &looped.primitive {
            Primitive::PolychromeSprite(sprite) => of_it(&sprite),
            _ => false,
        });
        let mut drawn = self.polychrome_sprites.iter().filter(of_it).peekable();
        !looped && drawn.peek().is_some() && drawn.all(|sprite| sprite.tile == *tile)
    }

    /// Draws what is in `to` wherever it drew what is in `from`, on show and where a later frame copies it from.
    pub(crate) fn swap_tile(&mut self, from: &AtlasTile, to: &AtlasTile) {
        let kept = self.paint_operations.iter_mut();
        let kept = kept.filter_map(|operation| match operation {
            PaintOperation::Primitive(Primitive::PolychromeSprite(sprite))
            | PaintOperation::Cut(Primitive::PolychromeSprite(sprite), ..) => Some(sprite),
            _ => None,
        });
        for sprite in self.polychrome_sprites.iter_mut().chain(kept) {
            if sprite.tile == *from {
                sprite.tile = *to;
            }
        }
    }

    pub fn replay(&mut self, range: Range<usize>, prev_scene: &Scene) {
        // What is replayed was kept as it was drawn: already turned, faded and clipped, where it was.
        let turn = self.turn.take();
        let fades = std::mem::take(&mut self.fades);
        let ink = self.ink.take();
        let drained = std::mem::take(&mut self.drained);
        let clip = self.clip.take();
        let cut = self.cut.take();
        let corners = self.corners.take();
        self.replay_operations(range, prev_scene);
        self.turn = turn;
        self.fades = fades;
        self.ink = ink;
        self.drained = drained;
        self.clip = clip;
        self.cut = cut;
        self.corners = corners;
    }

    /// Whether what is painted now can be cut to `to` only as it is drawn, for [`Self::replay_moved`]: nothing around it says
    /// how it looks by where it is.
    pub(crate) fn takes_cut(&self) -> bool {
        self.cut.is_none()
            && self.takes_groups()
            && self.fades.is_empty()
            && self.ink.is_none()
            && self.groups.is_empty()
    }

    /// Cuts what is inserted from now on to `to` as it is drawn, and by the round corners around it where they cut some of
    /// that; what they were, for [`Self::end_cut`].
    pub(crate) fn start_cut(&mut self, to: Bounds<ScaledPixels>) -> Option<RoundedClip> {
        let clip = self.clip.take();
        let corners = (clip.map(|clip| clip.rounding)).filter(|corners| corners.cuts(to));
        (self.cut, self.corners) = (Some(to), corners.map(Rc::new));
        clip
    }

    /// The round corners that cut what [`Self::start_cut`] cuts.
    pub(crate) fn corners(&self) -> Option<Rc<Rounding>> {
        self.corners.clone()
    }

    pub(crate) fn end_cut(&mut self, clip: Option<RoundedClip>) {
        (self.cut, self.corners) = (None, None);
        self.clip = clip;
    }

    /// Whether what is in `range`, all of which shows, can be replayed as what is painted past its cut is
    /// ([`Self::replay_moved`]), to go on from there.
    pub(crate) fn can_start_to_move(&self, range: Range<usize>) -> bool {
        (self.paint_operations[range].iter()).all(|operation| match operation {
            PaintOperation::Primitive(primitive) => primitive.is_moved_by_the_scene(),
            PaintOperation::StartLayer | PaintOperation::EndLayer | PaintOperation::Stack(_) => {
                true
            }
            _ => false,
        })
    }

    /// Whether what is in `range` can be replayed elsewhere: all of it painted past its cut, and none of it where it is for
    /// a reason of its own, as what is moved by the scene or by the system.
    pub(crate) fn can_move(&self, range: Range<usize>) -> bool {
        self.paint_operations[range].iter().all(|operation| {
            let primitive = match operation {
                PaintOperation::Cut(primitive, ..) => primitive,
                PaintOperation::StartLayer
                | PaintOperation::EndLayer
                | PaintOperation::Stack(_)
                | PaintOperation::StartLoop(_)
                | PaintOperation::Looped(_)
                | PaintOperation::EndLoop { .. }
                | PaintOperation::EndGroup => return true,
                // Faded along a stretch of the window, it isn't followed.
                PaintOperation::StartGroup(faded) => return faded.fade.is_none(),
                _ => return false,
            };
            match primitive {
                Primitive::MonochromeSprite(_)
                | Primitive::Shadow(_)
                | Primitive::Path(_)
                | Primitive::Quad(_)
                | Primitive::Underline(_)
                | Primitive::SubpixelSprite(_)
                | Primitive::PolychromeSprite(_) => true,
                Primitive::Backdrop(_) | Primitive::Surface(_) | Primitive::NativeView(_) => false,
            }
        })
    }

    /// Replays what is in `range`, which [can move](Self::can_move), `by` from where it was and cut to `cut`.
    pub(crate) fn replay_moved(
        &mut self,
        range: Range<usize>,
        prev_scene: &Scene,
        by: Point<ScaledPixels>,
        cut: Bounds<ScaledPixels>,
    ) {
        for operation in &prev_scene.paint_operations[range] {
            let none = &None;
            match operation {
                PaintOperation::Cut(primitive, ..) | PaintOperation::Primitive(primitive) => {
                    let corners = match operation {
                        PaintOperation::Cut(_, _, corners) => corners,
                        _ => none,
                    };
                    // The round corners are those of the box it is in now, which may have moved otherwise.
                    let corners = match self.cut {
                        Some(_) => self.corners.clone(),
                        None => corners.clone(),
                    };
                    let moved = primitive.clone().moved(by);
                    if let Primitive::MonochromeSprite(sprite) = &moved
                        && let Some(animation) = prev_scene.animations.get(sprite.animation.index())
                    {
                        let to = |by: ScaledPixels| Pixels(by.0 / animation.scale_factor);
                        let mut sprite = *sprite;
                        sprite.animation = sprite.animation.with(self.animations.len() as u32);
                        self.animations.push(SpriteAnimation {
                            center: animation.center + by.map(to),
                            sprite_index: usize::MAX,
                            ..*animation
                        });
                        self.keep(PaintOperation::Cut(sprite.into(), cut, corners));
                    } else {
                        self.keep(PaintOperation::Cut(moved, cut, corners));
                    }
                }
                PaintOperation::StartLayer => self.push_layer(),
                PaintOperation::EndLayer => self.pop_layer(),
                PaintOperation::Stack(mark) => self.mark_stack(*mark),
                PaintOperation::StartLoop(painted) => self.start_loop(painted.moved(by, cut)),
                PaintOperation::Looped(looped) => {
                    if let Some(within) = self.loop_stack.last() {
                        let within = *within;
                        let mut looped = Looped {
                            primitive: looped.primitive.clone().moved(by),
                            within,
                            ..looped.clone()
                        };
                        for one in &mut looped.cuts {
                            one.bounds = one.bounds + by;
                        }
                        if let Some(clip) = &mut looped.clip {
                            clip.rounding.bounds = clip.rounding.bounds + by;
                        }
                        self.insert_looped(looped);
                    }
                }
                PaintOperation::EndLoop { moves } => {
                    if !moves {
                        self.hold_loops();
                    }
                    self.end_loop();
                }
                PaintOperation::StartGroup(faded) => self.group(FadedGroup {
                    overlap: None,
                    ..faded.clone()
                }),
                PaintOperation::EndGroup => self.end_group(),
                _ => debug_assert!(false, "it can't be moved"),
            }
        }
    }

    fn replay_operations(&mut self, range: Range<usize>, prev_scene: &Scene) {
        // Nothing around it says how a primitive looks, so it is kept as it is; but for a loop, which may start as it goes.
        let plain = self.drained == 0.
            && self.fades.is_empty()
            && self.turn.is_none()
            && self.ink.is_none()
            && self.clip.is_none()
            && self.cut.is_none();
        for operation in &prev_scene.paint_operations[range] {
            match operation {
                PaintOperation::Primitive(primitive) => {
                    // Animation ids index the scene they were inserted into.
                    if let Primitive::MonochromeSprite(sprite) = primitive
                        && let Some(animation) = prev_scene.animations.get(sprite.animation.index())
                    {
                        self.insert_animated_sprite(*sprite, *animation);
                    } else if plain && self.loop_stack.is_empty() {
                        self.keep(operation.clone());
                    } else {
                        self.insert_primitive(primitive.clone());
                    }
                }
                PaintOperation::Cut(primitive, to, corners) => {
                    if let Primitive::MonochromeSprite(sprite) = primitive
                        && let Some(animation) = prev_scene.animations.get(sprite.animation.index())
                    {
                        (self.cut, self.corners) = (Some(*to), corners.clone());
                        self.insert_animated_sprite(*sprite, *animation);
                        (self.cut, self.corners) = (None, None);
                    } else {
                        self.keep(operation.clone());
                    }
                }
                PaintOperation::StartGroup(faded) => match self.regrouping {
                    true => self.regroup(faded),
                    false => self.group(FadedGroup {
                        overlap: None,
                        ..faded.clone()
                    }),
                },
                PaintOperation::EndGroup => match self.regrouping {
                    true => self.end_regrouped(),
                    false => self.end_group(),
                },
                PaintOperation::StartLayer => self.push_layer(),
                PaintOperation::EndLayer => self.pop_layer(),
                PaintOperation::Stack(mark) => self.mark_stack(*mark),
                PaintOperation::StartLeaving => self.start_leaving(),
                PaintOperation::EndLeaving(mark) => self.end_leaving(mark.clone()),
                PaintOperation::Looped(looped) => {
                    if let Some(within) = self.loop_stack.last() {
                        let within = *within;
                        self.insert_looped(Looped {
                            within,
                            ..looped.clone()
                        });
                    } else {
                        // What moved it has ended, and it stays where that had it come to.
                        self.insert_primitive(shown(&prev_scene.loops, &[], looped));
                    }
                }
                PaintOperation::StartLoop(painted) => self.start_loop(painted.clone()),
                PaintOperation::EndLoop { moves } => {
                    if !moves {
                        self.hold_loops();
                    }
                    self.end_loop();
                }
            }
        }
    }

    pub fn finish(&mut self) {
        debug_assert!(self.layer_stack.is_empty(), "unbalanced scene layers");
        debug_assert!(self.loop_stack.is_empty(), "a loop still being painted");
        debug_assert!(self.groups.is_empty(), "a group still being painted");
        // What stacks out of the order it was painted in is painted again, in its own; the operations stay as they
        // were made, as a cached view's are found by their place. So is a scene with a group that fades as one, as what is
        // under it is kept before it is drawn.
        let order = stacked_operations(&self.paint_operations);
        let again = order.is_some() || self.overlaps;
        let as_painted =
            || (again || self.put_together_once).then(|| vec![0..self.paint_operations.len()]);
        if let Some(order) = order.or_else(as_painted) {
            // In the room the last one put together left: frame after frame it takes as much.
            let mut stacked = ROOM.take();
            stacked.regrouping = true;
            for range in order {
                stacked.replay(range, self);
            }
            stacked.drawn.clear();
            std::mem::swap(&mut stacked.paint_operations, &mut self.paint_operations);
            std::mem::swap(&mut stacked.leaving, &mut self.leaving);
            std::mem::swap(self, &mut stacked);
            stacked.clear();
            ROOM.set(stacked);
        }
        self.again = again;
        self.follow_loops();
        let keys = &mut Vec::new();
        sort_in_place(&mut self.shadows, keys, |shadow| (shadow.order, 0));
        sort_in_place(&mut self.quads, keys, |quad| (quad.order, 0));
        self.paths.sort_by_key(|path| path.order);
        sort_in_place(&mut self.underlines, keys, |underline| (underline.order, 0));
        sort_in_place(&mut self.monochrome_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        sort_in_place(&mut self.subpixel_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        sort_in_place(&mut self.polychrome_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        self.surfaces.sort_by_key(|surface| surface.order);
        self.backdrops.sort_by_key(|backdrop| backdrop.order);
        self.native_views
            .sort_by_key(|native_view| native_view.order);
        self.keep_first_painted_native_views();

        // Sorting moved the sprites, so animations learn where theirs ended up.
        if !self.animations.is_empty() {
            for (index, sprite) in self.monochrome_sprites.iter().enumerate() {
                if let Some(animation) = self.animations.get_mut(sprite.animation.index()) {
                    animation.sprite_index = index;
                }
            }
        }
    }

    /// Sorting is about to move the primitives: finds where each that loops ends up, as [`sort_in_place`] sorts.
    fn follow_loops(&mut self) {
        if self.looped.is_empty() {
            return;
        }
        fn places<T>(all: &[T], key: impl Fn(&T) -> (u32, u32)) -> Vec<usize> {
            let mut sorted: Vec<usize> = (0..all.len()).collect();
            sorted.sort_by_key(|at| key(&all[*at]));
            let mut places = vec![0; all.len()];
            for (place, at) in sorted.into_iter().enumerate() {
                places[at] = place;
            }
            places
        }
        let shadows = places(&self.shadows, |it| (it.order, 0));
        let quads = places(&self.quads, |it| (it.order, 0));
        let paths = places(&self.paths, |it| (it.order, 0));
        let underlines = places(&self.underlines, |it| (it.order, 0));
        let mono = places(&self.monochrome_sprites, |it| {
            (it.order, it.tile.texture_id.index)
        });
        let subpixel = places(&self.subpixel_sprites, |it| {
            (it.order, it.tile.texture_id.index)
        });
        let poly = places(&self.polychrome_sprites, |it| {
            (it.order, it.tile.texture_id.index)
        });
        for looped in &mut self.looped {
            let places = match looped.primitive {
                Primitive::Shadow(_) => &shadows,
                Primitive::Quad(_) => &quads,
                Primitive::Path(_) => &paths,
                Primitive::Underline(_) => &underlines,
                Primitive::MonochromeSprite(_) => &mono,
                Primitive::SubpixelSprite(_) => &subpixel,
                Primitive::PolychromeSprite(_) => &poly,
                _ => continue,
            };
            looped.index = places[looped.index];
        }
    }

    /// Drops every occurrence of a native view but the one painted first,
    /// because a platform view can only be in one place.
    ///
    /// That is the occurrence whose hitbox takes the view's mouse input. It
    /// isn't always the first in the drawing order, which depends on what each
    /// occurrence overlaps.
    fn keep_first_painted_native_views(&mut self) {
        let native_views = &self.native_views;
        let is_repeated = native_views.iter().enumerate().any(|(index, native_view)| {
            native_views[..index]
                .iter()
                .any(|earlier| earlier.id == native_view.id)
        });
        if !is_repeated {
            return;
        }
        let mut first_painted: Vec<(NativeViewId, HitboxId)> = Vec::new();
        for operation in &self.paint_operations {
            if let PaintOperation::Primitive(Primitive::NativeView(native_view)) = operation
                && !first_painted.iter().any(|(id, _)| *id == native_view.id)
            {
                first_painted.push((native_view.id, native_view.hitbox_id));
            }
        }
        self.native_views
            .retain(|native_view| first_painted.contains(&(native_view.id, native_view.hitbox_id)));
    }

    #[cfg_attr(
        all(
            any(target_os = "linux", target_os = "freebsd"),
            not(any(feature = "x11", feature = "wayland"))
        ),
        allow(dead_code)
    )]
    /// The strips a copy is laid back in ([`BackdropKind::LayBack`]).
    pub fn strips_of(&self, backdrop: &Backdrop) -> &[BackdropStrip] {
        match backdrop.kind {
            BackdropKind::LayBack { from, to, .. } => (self.strips)
                .get(from as usize..to as usize)
                .unwrap_or_default(),
            _ => &[],
        }
    }

    /// How many quads are drawn before each backdrop, in order: a renderer that draws opaque quads ahead of the rest draws
    /// those of each stretch alone, as a backdrop shows what is drawn before it.
    pub fn quads_before_backdrops(&self) -> Vec<usize> {
        let mut quads = 0;
        let mut before = Vec::new();
        if self.backdrops.is_empty() {
            return before;
        }
        for batch in self.batches() {
            match batch {
                PrimitiveBatch::Quads(range) => quads = range.end,
                PrimitiveBatch::Backdrop(_) => before.push(quads),
                _ => {}
            }
        }
        before
    }

    pub fn batches(&self) -> impl Iterator<Item = PrimitiveBatch> + '_ {
        BatchIterator {
            backdrops_start: 0,
            backdrops_iter: self.backdrops.iter().peekable(),
            shadows_start: 0,
            shadows_iter: self.shadows.iter().peekable(),
            quads_start: 0,
            quads_iter: self.quads.iter().peekable(),
            paths_start: 0,
            paths_iter: self.paths.iter().peekable(),
            underlines_start: 0,
            underlines_iter: self.underlines.iter().peekable(),
            monochrome_sprites_start: 0,
            monochrome_sprites_iter: self.monochrome_sprites.iter().peekable(),
            subpixel_sprites_start: 0,
            subpixel_sprites_iter: self.subpixel_sprites.iter().peekable(),
            polychrome_sprites_start: 0,
            polychrome_sprites_iter: self.polychrome_sprites.iter().peekable(),
            surfaces_start: 0,
            surfaces_iter: self.surfaces.iter().peekable(),
            native_views_start: 0,
            native_views_iter: self.native_views.iter().peekable(),
        }
    }
}

/// Sorts small `(key, index)` pairs instead of the primitives themselves, then moves each
/// primitive into place once. Primitives are large, so a comparison sort that shuffles them
/// directly spends most of its time copying. Ties keep insertion order, as `sort_by_key`
/// does, because the index is part of what is sorted.
fn sort_in_place<T: Copy>(
    primitives: &mut [T],
    keys: &mut Vec<(u64, u32)>,
    key: impl Fn(&T) -> (u32, u32),
) {
    if primitives.is_sorted_by_key(&key) {
        return;
    }
    keys.clear();
    keys.extend(primitives.iter().enumerate().map(|(index, primitive)| {
        let (major, minor) = key(primitive);
        ((major as u64) << 32 | minor as u64, index as u32)
    }));
    keys.sort_unstable();

    // `keys[target].1` is the source index for `target`. Follow each cycle of that
    // permutation, marking visited slots by pointing them at themselves.
    for start in 0..primitives.len() {
        if keys[start].1 as usize == start {
            continue;
        }
        let displaced = primitives[start];
        let mut target = start;
        loop {
            let source = keys[target].1 as usize;
            keys[target].1 = target as u32;
            if source == start {
                primitives[target] = displaced;
                break;
            }
            primitives[target] = primitives[source];
            target = source;
        }
    }
}

/// The depth step between consecutive quads in a frame with `quad_count` quads.
pub fn quad_depth_scale(quad_count: usize) -> f32 {
    let denominator = (quad_count.min((1 << 24) - 1) + 1).next_power_of_two();
    1.0 / denominator as f32
}

/// Maps a quad's index in [`Scene::quads`] to depth, with greater values closer.
pub fn quad_depth(quad_id: u32, scale: f32) -> f32 {
    ((quad_id + 1) as f32 * scale).min(1.0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Default)]
#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
pub(crate) enum PrimitiveKind {
    /// Below every other, so what is painted over it in its own place in the order is drawn after it.
    Backdrop,
    Shadow,
    #[default]
    Quad,
    Path,
    Underline,
    MonochromeSprite,
    SubpixelSprite,
    PolychromeSprite,
    Surface,
    NativeView,
}

impl PrimitiveKind {
    /// Whether it is drawn from what is drawn before it, or erases it: in a layer, whose primitives share a place in the
    /// order, what is painted before it and after are placed apart.
    fn reads_what_is_under(self) -> bool {
        matches!(self, Self::Backdrop | Self::NativeView)
    }

    /// We guarantee that overlapping primitives are drawn in paint order.
    /// But, to improve GPU draw batching, the renderer sorts primitives that
    /// share a draw order by kind, then by atlas texture, and only then in
    /// paint order. So, a primitive can only share the draw order of the
    /// topmost primitive it overlaps if that primitive's kind is at most the
    /// one returned here. Otherwise, it needs a new draw order.
    fn max_shared_kind(self) -> Self {
        match self {
            Self::MonochromeSprite => Self::Underline,
            Self::SubpixelSprite => Self::MonochromeSprite,
            Self::PolychromeSprite => Self::SubpixelSprite,
            kind => kind,
        }
    }
}

#[derive(Clone)]
pub(crate) enum PaintOperation {
    Primitive(Primitive),
    /// What a part that may be moved painted, past where it is cut to, and what that is ([`Scene::cut`]): cut as it is
    /// drawn, so that more of it shows once it has moved.
    /// By the round corners around it too, if they cut any of that: they stay where they are as it moves.
    Cut(Primitive, Bounds<ScaledPixels>, Option<Rc<Rounding>>),
    StartLayer,
    EndLayer,
    /// What a loop moves, as it rests.
    Looped(Looped),
    StartLoop(PaintedLoop),
    /// Where a stack starts or ends ([`crate::Window::with_stacking`]).
    Stack(StackMark),
    /// What fades as one starts: what is in it is kept as it is, before it fades.
    StartGroup(FadedGroup),
    EndGroup,
    /// What leaves a copy of itself as it goes ([`crate::leaving`]) starts.
    StartLeaving,
    EndLeaving(Rc<LeavingMark>),
    /// Whether the scene can move it.
    EndLoop {
        moves: bool,
    },
}

#[derive(Clone)]
#[expect(missing_docs)]
pub enum Primitive {
    Backdrop(Backdrop),
    Shadow(Shadow),
    Quad(Quad),
    Path(PaintedPath),
    Underline(Underline),
    MonochromeSprite(MonochromeSprite),
    SubpixelSprite(SubpixelSprite),
    PolychromeSprite(PolychromeSprite),
    Surface(PaintSurface),
    NativeView(PaintNativeView),
}

#[expect(missing_docs)]
impl Primitive {
    pub(crate) fn kind(&self) -> PrimitiveKind {
        match self {
            Primitive::Backdrop(_) => PrimitiveKind::Backdrop,
            Primitive::Shadow(_) => PrimitiveKind::Shadow,
            Primitive::Quad(_) => PrimitiveKind::Quad,
            Primitive::Path(_) => PrimitiveKind::Path,
            Primitive::Underline(_) => PrimitiveKind::Underline,
            Primitive::MonochromeSprite(_) => PrimitiveKind::MonochromeSprite,
            Primitive::SubpixelSprite(_) => PrimitiveKind::SubpixelSprite,
            Primitive::PolychromeSprite(_) => PrimitiveKind::PolychromeSprite,
            Primitive::Surface(_) => PrimitiveKind::Surface,
            Primitive::NativeView(_) => PrimitiveKind::NativeView,
        }
    }

    pub fn bounds(&self) -> &Bounds<ScaledPixels> {
        match self {
            Primitive::Backdrop(backdrop) => &backdrop.bounds,
            Primitive::Shadow(shadow) => &shadow.bounds,
            Primitive::Quad(quad) => &quad.bounds,
            Primitive::Path(path) => &path.bounds,
            Primitive::Underline(underline) => &underline.bounds,
            Primitive::MonochromeSprite(sprite) => &sprite.bounds,
            Primitive::SubpixelSprite(sprite) => &sprite.bounds,
            Primitive::PolychromeSprite(sprite) => &sprite.bounds,
            Primitive::Surface(surface) => &surface.bounds,
            Primitive::NativeView(native_view) => &native_view.bounds,
        }
    }

    fn transformation(&self) -> TransformationMatrix {
        match self {
            Primitive::MonochromeSprite(sprite) => sprite.transformation,
            Primitive::SubpixelSprite(sprite) => sprite.transformation,
            _ => TransformationMatrix::unit(),
        }
    }

    pub(crate) fn clipped_bounds(&self) -> Bounds<ScaledPixels> {
        self.placed_bounds().intersect(&self.content_mask().bounds)
    }

    /// Where it is, clipped or not.
    pub(crate) fn placed_bounds(&self) -> Bounds<ScaledPixels> {
        self.transformation().transform_bounds(*self.bounds())
    }

    /// The primitive as `turn`, quarter turns about a point, draws it: a box where the turn
    /// puts it, its corners and borders turned with it, and its clip; a glyph or an SVG turned
    /// by the renderer; an underline as the bar it becomes. An emoji and an image keep their
    /// own way up in their turned box, and a path, a surface and a native view aren't turned.
    fn turned(self, turn: &TransformationMatrix) -> Primitive {
        let quarters = turn.quarter_turns();
        let bounds = |bounds: Bounds<ScaledPixels>| turn.transform_bounds(bounds);
        let mask = |mask: ContentMask<ScaledPixels>| ContentMask {
            bounds: turn.transform_bounds(mask.bounds),
        };
        let corners = |corners: Corners<ScaledPixels>| turned_corners(corners, quarters);
        match self {
            Primitive::Quad(mut quad) => {
                quad.bounds = bounds(quad.bounds);
                quad.content_mask = mask(quad.content_mask);
                quad.corner_radii = corners(quad.corner_radii);
                for _ in 0..quarters {
                    quad.border_widths = Edges {
                        top: quad.border_widths.left,
                        right: quad.border_widths.top,
                        bottom: quad.border_widths.right,
                        left: quad.border_widths.bottom,
                    };
                }
                quad.background = quad.background.turned(quarters);
                Primitive::Quad(quad)
            }
            Primitive::Shadow(mut shadow) => {
                shadow.bounds = bounds(shadow.bounds);
                shadow.shape_bounds = bounds(shadow.shape_bounds);
                shadow.content_mask = mask(shadow.content_mask);
                shadow.corner_radii = corners(shadow.corner_radii);
                shadow.shape_corner_radii = corners(shadow.shape_corner_radii);
                Primitive::Shadow(shadow)
            }
            Primitive::Underline(underline) => {
                // A wavy one's box is several strokes tall: the bar is its middle one.
                let mut bar = underline.bounds;
                if underline.wavy.as_bool() {
                    bar.origin.y.0 += (bar.size.height.0 - underline.thickness.0) / 2.;
                    bar.size.height = underline.thickness;
                }
                Primitive::Quad(Quad {
                    bounds: bounds(bar),
                    content_mask: mask(underline.content_mask),
                    background: underline.color.into(),
                    ..Quad::default()
                })
            }
            Primitive::MonochromeSprite(mut sprite) => {
                sprite.transformation = turn.compose(sprite.transformation);
                sprite.content_mask = mask(sprite.content_mask);
                Primitive::MonochromeSprite(sprite)
            }
            Primitive::SubpixelSprite(mut sprite) => {
                sprite.transformation = turn.compose(sprite.transformation);
                sprite.content_mask = mask(sprite.content_mask);
                Primitive::SubpixelSprite(sprite)
            }
            Primitive::PolychromeSprite(mut sprite) => {
                sprite.bounds = bounds(sprite.bounds);
                sprite.content_mask = mask(sprite.content_mask);
                sprite.corner_radii = corners(sprite.corner_radii);
                Primitive::PolychromeSprite(sprite)
            }
            other => other,
        }
    }

    /// A glyph or an underline cut to `bounds` and in `color`, as opaque of it as its own colour was.
    fn inked(mut self, bounds: Bounds<ScaledPixels>, color: Hsla) -> Primitive {
        let mask = ContentMask { bounds };
        let (content_mask, own) = match &mut self {
            Primitive::Underline(line) => (&mut line.content_mask, &mut line.color),
            Primitive::MonochromeSprite(glyph) => (&mut glyph.content_mask, &mut glyph.color),
            Primitive::SubpixelSprite(glyph) => (&mut glyph.content_mask, &mut glyph.color),
            _ => return self,
        };
        *content_mask = mask;
        *own = color.opacity(own.a);
        self
    }

    /// The primitive with `by` of its colour gone. A surface, a native view and a backdrop keep theirs.
    fn drained(mut self, by: f32) -> Primitive {
        match &mut self {
            Primitive::Shadow(shadow) => shadow.color = shadow.color.drained(by),
            Primitive::Quad(quad) => {
                quad.background = quad.background.drained(by);
                quad.border_color = quad.border_color.drained(by);
            }
            Primitive::Path(path) => path.paint.color = path.paint.color.drained(by),
            Primitive::Underline(line) => line.color = line.color.drained(by),
            Primitive::MonochromeSprite(glyph) => glyph.color = glyph.color.drained(by),
            Primitive::SubpixelSprite(glyph) => glyph.color = glyph.color.drained(by),
            Primitive::PolychromeSprite(sprite) => {
                sprite.grayscale += (1. - sprite.grayscale) * by;
            }
            Primitive::Backdrop(_) | Primitive::Surface(_) | Primitive::NativeView(_) => {}
        }
        self
    }

    /// The primitive cut to `bounds`, `opacity` as opaque. A surface and a native view are cut alone.
    fn faded(self, bounds: Bounds<ScaledPixels>, opacity: f32) -> Primitive {
        self.dimmed(opacity).cut(bounds)
    }

    /// Cut to `bounds`, whatever it was cut to.
    pub(crate) fn cut(mut self, bounds: Bounds<ScaledPixels>) -> Primitive {
        let mask = match &mut self {
            Primitive::Backdrop(backdrop) => &mut backdrop.content_mask,
            Primitive::Shadow(shadow) => &mut shadow.content_mask,
            Primitive::Quad(quad) => &mut quad.content_mask,
            Primitive::Path(path) => &mut path.paint.content_mask,
            Primitive::Underline(underline) => &mut underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &mut sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::Surface(surface) => &mut surface.content_mask,
            Primitive::NativeView(native_view) => &mut native_view.content_mask,
        };
        *mask = ContentMask { bounds };
        self
    }

    /// Whether nothing but the scene knows where it is.
    fn is_moved_by_the_scene(&self) -> bool {
        !matches!(
            self,
            Primitive::Backdrop(_) | Primitive::Surface(_) | Primitive::NativeView(_)
        )
    }

    /// What of it shows in `to`: whole, or beside the round corners that cut it, as [`Scene::insert_drawn`] has it.
    fn shown_in(
        self,
        to: Bounds<ScaledPixels>,
        corners: Option<&Rounding>,
    ) -> SmallVec<[Primitive; 1]> {
        let mut shown = self.within(to).within_corners(corners);
        let rounding = shown.rounding();
        if rounding == Rounding::default() {
            return SmallVec::from_buf([shown]);
        }
        let covered = shown.clipped_bounds();
        if !rounding.cuts(covered) {
            shown.round(Rounding::default());
        } else if shown.is_plain()
            && let Some(parts) = rounding.beside_the_corners(covered)
        {
            shown.round(Rounding::default());
            let part = |bounds| {
                let mut part = shown.clone();
                part.mask_to(bounds);
                part
            };
            return parts.into_iter().map(part).collect();
        }
        SmallVec::from_buf([shown])
    }

    fn rounding(&self) -> Rounding {
        match self {
            Primitive::Backdrop(it) => it.rounding,
            Primitive::Shadow(it) => it.rounding,
            Primitive::Quad(it) => it.rounding,
            Primitive::Path(it) => it.paint.rounding,
            Primitive::Underline(it) => it.rounding,
            Primitive::MonochromeSprite(it) => it.rounding,
            Primitive::SubpixelSprite(it) => it.rounding,
            Primitive::PolychromeSprite(it) => it.rounding,
            Primitive::Surface(it) => it.rounding,
            Primitive::NativeView(_) => Rounding::default(),
        }
    }

    /// Cut by `corners` too, round what its own cut it in: by both where they share one, as
    /// [`Window::with_rounded_mask`](crate::Window::with_rounded_mask) has one box in another.
    pub(crate) fn within_corners(mut self, corners: Option<&Rounding>) -> Primitive {
        let covered = self.clipped_bounds();
        if let Some(corners) = corners.filter(|corners| corners.cuts(covered)) {
            let own = self.rounding();
            self.round(match own.cuts(covered) {
                true => own.within(corners),
                false => *corners,
            });
        }
        self
    }

    /// Cut to `bounds` too.
    fn within(self, bounds: Bounds<ScaledPixels>) -> Primitive {
        let shown = self.content_mask().bounds.intersect(&bounds);
        self.cut(shown)
    }

    /// The primitive `by` from where it is, with all that cuts it.
    fn moved(mut self, by: Point<ScaledPixels>) -> Primitive {
        let turned = |matrix: &mut TransformationMatrix| {
            // It turns about where it was: it is taken back there, turned, and brought here.
            let [[xx, xy], [yx, yy]] = matrix.rotation_scale;
            matrix.translation[0] += by.x.0 - (xx * by.x.0 + xy * by.y.0);
            matrix.translation[1] += by.y.0 - (yx * by.x.0 + yy * by.y.0);
        };
        let (bounds, mask, rounding) = match &mut self {
            Primitive::Backdrop(it) => (&mut it.bounds, &mut it.content_mask, &mut it.rounding),
            Primitive::Shadow(it) => {
                it.shape_bounds.origin += by;
                it.element_bounds.origin += by;
                (&mut it.bounds, &mut it.content_mask, &mut it.rounding)
            }
            Primitive::Quad(it) => (&mut it.bounds, &mut it.content_mask, &mut it.rounding),
            Primitive::Underline(it) => (&mut it.bounds, &mut it.content_mask, &mut it.rounding),
            Primitive::MonochromeSprite(it) => {
                turned(&mut it.transformation);
                (&mut it.bounds, &mut it.content_mask, &mut it.rounding)
            }
            Primitive::SubpixelSprite(it) => {
                turned(&mut it.transformation);
                (&mut it.bounds, &mut it.content_mask, &mut it.rounding)
            }
            Primitive::PolychromeSprite(it) => {
                (&mut it.bounds, &mut it.content_mask, &mut it.rounding)
            }
            Primitive::Path(it) => {
                it.tiles = Rc::new(it.tiles.moved(by));
                it.paint.bounds.origin += by;
                (
                    &mut it.bounds,
                    &mut it.paint.content_mask,
                    &mut it.paint.rounding,
                )
            }
            Primitive::Surface(_) | Primitive::NativeView(_) => return self,
        };
        bounds.origin += by;
        mask.bounds.origin += by;
        // None is the box of nothing, wherever that is.
        if *rounding != Rounding::default() {
            rounding.bounds.origin += by;
        }
        self
    }

    /// Clipped to a box's round corners. A native view isn't.
    pub fn rounded(mut self, rounding: Rounding) -> Primitive {
        self.round(rounding);
        self
    }

    /// Whether the renderers draw it a cheaper way where no round corner cuts it: a rectangle of one colour, or a
    /// picture as it is.
    fn is_plain(&self) -> bool {
        match self {
            Primitive::Quad(quad) => {
                quad.background.as_solid().is_some()
                    && quad.corner_radii == Corners::default()
                    && quad.border_widths == Edges::default()
            }
            Primitive::PolychromeSprite(sprite) => {
                sprite.grayscale == 0. && sprite.corner_radii == Corners::default()
            }
            _ => false,
        }
    }

    /// Cuts a plain one ([`Self::is_plain`]) to `bounds`, which is in what shows of it.
    fn mask_to(&mut self, bounds: Bounds<ScaledPixels>) {
        match self {
            Primitive::Quad(quad) => quad.content_mask.bounds = bounds,
            Primitive::PolychromeSprite(sprite) => sprite.content_mask.bounds = bounds,
            _ => {}
        }
    }

    pub(crate) fn round(&mut self, rounding: Rounding) {
        match self {
            Primitive::Backdrop(backdrop) => backdrop.rounding = rounding,
            Primitive::Shadow(shadow) => shadow.rounding = rounding,
            Primitive::Quad(quad) => quad.rounding = rounding,
            Primitive::Path(path) => path.paint.rounding = rounding,
            Primitive::Underline(underline) => underline.rounding = rounding,
            Primitive::MonochromeSprite(sprite) => sprite.rounding = rounding,
            Primitive::SubpixelSprite(sprite) => sprite.rounding = rounding,
            Primitive::PolychromeSprite(sprite) => sprite.rounding = rounding,
            Primitive::Surface(surface) => surface.rounding = rounding,
            Primitive::NativeView(_) => {}
        }
    }

    /// `opacity` as opaque as it was: not a surface or a native view.
    pub(crate) fn dimmed(mut self, opacity: f32) -> Primitive {
        match &mut self {
            Primitive::Backdrop(backdrop) => backdrop.opacity *= opacity,
            Primitive::Shadow(shadow) => shadow.color = shadow.color.opacity(opacity),
            Primitive::Quad(quad) => {
                quad.background = quad.background.opacity(opacity);
                quad.border_color = quad.border_color.opacity(opacity);
            }
            Primitive::Path(path) => path.paint.color = path.paint.color.opacity(opacity),
            Primitive::Underline(underline) => underline.color = underline.color.opacity(opacity),
            Primitive::MonochromeSprite(sprite) => sprite.color = sprite.color.opacity(opacity),
            Primitive::SubpixelSprite(sprite) => sprite.color = sprite.color.opacity(opacity),
            Primitive::PolychromeSprite(sprite) => sprite.opacity *= opacity,
            Primitive::Surface(_) | Primitive::NativeView(_) => {}
        }
        self
    }

    pub fn content_mask(&self) -> &ContentMask<ScaledPixels> {
        match self {
            Primitive::Backdrop(backdrop) => &backdrop.content_mask,
            Primitive::Shadow(shadow) => &shadow.content_mask,
            Primitive::Quad(quad) => &quad.content_mask,
            Primitive::Path(path) => &path.paint.content_mask,
            Primitive::Underline(underline) => &underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &sprite.content_mask,
            Primitive::Surface(surface) => &surface.content_mask,
            Primitive::NativeView(native_view) => &native_view.content_mask,
        }
    }
}

#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
struct BatchIterator<'a> {
    backdrops_start: usize,
    backdrops_iter: Peekable<slice::Iter<'a, Backdrop>>,
    shadows_start: usize,
    shadows_iter: Peekable<slice::Iter<'a, Shadow>>,
    quads_start: usize,
    quads_iter: Peekable<slice::Iter<'a, Quad>>,
    paths_start: usize,
    paths_iter: Peekable<slice::Iter<'a, PaintedPath>>,
    underlines_start: usize,
    underlines_iter: Peekable<slice::Iter<'a, Underline>>,
    monochrome_sprites_start: usize,
    monochrome_sprites_iter: Peekable<slice::Iter<'a, MonochromeSprite>>,
    subpixel_sprites_start: usize,
    subpixel_sprites_iter: Peekable<slice::Iter<'a, SubpixelSprite>>,
    polychrome_sprites_start: usize,
    polychrome_sprites_iter: Peekable<slice::Iter<'a, PolychromeSprite>>,
    surfaces_start: usize,
    surfaces_iter: Peekable<slice::Iter<'a, PaintSurface>>,
    native_views_start: usize,
    native_views_iter: Peekable<slice::Iter<'a, PaintNativeView>>,
}

impl<'a> Iterator for BatchIterator<'a> {
    type Item = PrimitiveBatch;

    fn next(&mut self) -> Option<Self::Item> {
        let mut orders_and_kinds = [
            (
                self.backdrops_iter.peek().map(|backdrop| backdrop.order),
                PrimitiveKind::Backdrop,
            ),
            (
                self.shadows_iter.peek().map(|s| s.order),
                PrimitiveKind::Shadow,
            ),
            (self.quads_iter.peek().map(|q| q.order), PrimitiveKind::Quad),
            (
                self.paths_iter.peek().map(|path| path.order),
                PrimitiveKind::Path,
            ),
            (
                self.underlines_iter.peek().map(|u| u.order),
                PrimitiveKind::Underline,
            ),
            (
                self.monochrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::MonochromeSprite,
            ),
            (
                self.subpixel_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::SubpixelSprite,
            ),
            (
                self.polychrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::PolychromeSprite,
            ),
            (
                self.surfaces_iter.peek().map(|s| s.order),
                PrimitiveKind::Surface,
            ),
            (
                self.native_views_iter
                    .peek()
                    .map(|native_view| native_view.order),
                PrimitiveKind::NativeView,
            ),
        ];
        orders_and_kinds.sort_by_key(|(order, kind)| (order.unwrap_or(u32::MAX), *kind));

        let first = orders_and_kinds[0];
        let second = orders_and_kinds[1];
        let (batch_kind, max_order_and_kind) = if first.0.is_some() {
            (first.1, (second.0.unwrap_or(u32::MAX), second.1))
        } else {
            return None;
        };

        match batch_kind {
            // Each on its own: one may be under another.
            PrimitiveKind::Backdrop => {
                let backdrop = self.backdrops_start;
                self.backdrops_iter.next();
                self.backdrops_start += 1;
                Some(PrimitiveBatch::Backdrop(backdrop))
            }
            PrimitiveKind::Shadow => {
                let shadows_start = self.shadows_start;
                let mut shadows_end = shadows_start + 1;
                self.shadows_iter.next();
                while self
                    .shadows_iter
                    .next_if(|shadow| (shadow.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    shadows_end += 1;
                }
                self.shadows_start = shadows_end;
                Some(PrimitiveBatch::Shadows(shadows_start..shadows_end))
            }
            PrimitiveKind::Quad => {
                let quads_start = self.quads_start;
                let mut quads_end = quads_start + 1;
                self.quads_iter.next();
                while self
                    .quads_iter
                    .next_if(|quad| (quad.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    quads_end += 1;
                }
                self.quads_start = quads_end;
                Some(PrimitiveBatch::Quads(quads_start..quads_end))
            }
            PrimitiveKind::Path => {
                let paths_start = self.paths_start;
                let mut paths_end = paths_start + 1;
                self.paths_iter.next();
                while self
                    .paths_iter
                    .next_if(|path| (path.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    paths_end += 1;
                }
                self.paths_start = paths_end;
                Some(PrimitiveBatch::Paths(paths_start..paths_end))
            }
            PrimitiveKind::Underline => {
                let underlines_start = self.underlines_start;
                let mut underlines_end = underlines_start + 1;
                self.underlines_iter.next();
                while self
                    .underlines_iter
                    .next_if(|underline| (underline.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    underlines_end += 1;
                }
                self.underlines_start = underlines_end;
                Some(PrimitiveBatch::Underlines(underlines_start..underlines_end))
            }
            PrimitiveKind::MonochromeSprite => {
                let texture_id = self.monochrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.monochrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.monochrome_sprites_iter.next();
                while self
                    .monochrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.monochrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::MonochromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::SubpixelSprite => {
                let texture_id = self.subpixel_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.subpixel_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.subpixel_sprites_iter.next();
                while self
                    .subpixel_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.subpixel_sprites_start = sprites_end;
                Some(PrimitiveBatch::SubpixelSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::PolychromeSprite => {
                let texture_id = self.polychrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.polychrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.polychrome_sprites_iter.next();
                while self
                    .polychrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.polychrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::PolychromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::Surface => {
                let surfaces_start = self.surfaces_start;
                let mut surfaces_end = surfaces_start + 1;
                self.surfaces_iter.next();
                while self
                    .surfaces_iter
                    .next_if(|surface| (surface.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    surfaces_end += 1;
                }
                self.surfaces_start = surfaces_end;
                Some(PrimitiveBatch::Surfaces(surfaces_start..surfaces_end))
            }
            PrimitiveKind::NativeView => {
                let native_views_start = self.native_views_start;
                let mut native_views_end = native_views_start + 1;
                self.native_views_iter.next();
                while self
                    .native_views_iter
                    .next_if(|native_view| (native_view.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    native_views_end += 1;
                }
                self.native_views_start = native_views_end;
                Some(PrimitiveBatch::NativeViews(
                    native_views_start..native_views_end,
                ))
            }
        }
    }
}

#[derive(Debug)]
#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
#[allow(missing_docs)]
#[derive(Clone)]
pub enum PrimitiveBatch {
    /// The backdrop at this index of the scene's.
    Backdrop(usize),
    Shadows(Range<usize>),
    Quads(Range<usize>),
    Paths(Range<usize>),
    Underlines(Range<usize>),
    MonochromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    SubpixelSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    PolychromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    Surfaces(Range<usize>),
    NativeViews(Range<usize>),
}

impl PrimitiveBatch {
    #[expect(missing_docs)]
    pub fn label(&self) -> String {
        match self {
            Self::Backdrop(_) => "backdrop".to_owned(),
            Self::Shadows(range) => format!("shadows ({})", range.len()),
            Self::Quads(range) => format!("quads ({})", range.len()),
            Self::Paths(range) => format!("paths ({})", range.len()),
            Self::Underlines(range) => format!("underlines ({})", range.len()),
            Self::MonochromeSprites { texture_id, range } => {
                format!(
                    "monochrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::SubpixelSprites { texture_id, range } => {
                format!(
                    "subpixel sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::PolychromeSprites { texture_id, range } => {
                format!(
                    "polychrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::Surfaces(range) => format!("surfaces ({})", range.len()),
            Self::NativeViews(range) => format!("native views ({})", range.len()),
        }
    }
}

/// The round corners of a box that clips what is painted in it, as CSS's `overflow: hidden` does under a
/// `border-radius`: none of it shows past them. Beside its content mask, which cuts it to a rectangle. With no radii,
/// it cuts nothing, and the renderers pay nothing for it.
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
#[repr(C)]
pub struct Rounding {
    /// The box, in device pixels.
    pub bounds: Bounds<ScaledPixels>,
    /// How round each of its corners is.
    pub corner_radii: Corners<ScaledPixels>,
}

impl Rounding {
    /// Its round corners that come into `bounds`: another with the same ones there cuts what is in it the same.
    pub(crate) fn corners_in(
        &self,
        bounds: Bounds<ScaledPixels>,
    ) -> [Option<(Point<ScaledPixels>, ScaledPixels)>; 4] {
        let radii = &self.corner_radii;
        [
            (self.bounds.origin, radii.top_left, (0., 0.)),
            (self.bounds.top_right(), radii.top_right, (1., 0.)),
            (self.bounds.bottom_right(), radii.bottom_right, (1., 1.)),
            (self.bounds.bottom_left(), radii.bottom_left, (0., 1.)),
        ]
        .map(|(corner, radius, (left, up))| {
            let from = point(corner.x - radius * left, corner.y - radius * up);
            let square = Bounds::new(from, size(radius, radius));
            (radius.0 > 0. && !square.intersect(&bounds).is_empty()).then_some((corner, radius))
        })
    }

    /// Whether some of `bounds` is past one of the corners, or on its edge: what isn't is drawn as if there were none.
    pub(crate) fn cuts(&self, bounds: Bounds<ScaledPixels>) -> bool {
        let (left, top) = (self.bounds.left().0, self.bounds.top().0);
        let (right, bottom) = (self.bounds.right().0, self.bounds.bottom().0);
        // How far into the box, from the corner each way, `bounds` begins.
        let within = [
            (
                self.corner_radii.top_left,
                bounds.left().0 - left,
                bounds.top().0 - top,
            ),
            (
                self.corner_radii.top_right,
                right - bounds.right().0,
                bounds.top().0 - top,
            ),
            (
                self.corner_radii.bottom_right,
                right - bounds.right().0,
                bottom - bounds.bottom().0,
            ),
            (
                self.corner_radii.bottom_left,
                bounds.left().0 - left,
                bottom - bounds.bottom().0,
            ),
        ];
        !bounds.is_empty()
            && within.into_iter().any(|(radius, x, y)| {
                let (x, y) = (radius.0 - x.max(0.), radius.0 - y.max(0.));
                // The outermost half pixel of the arc is drawn part way through.
                x > 0. && y > 0. && x.hypot(y) > radius.0 - 0.5
            })
    }

    /// `bounds`, some of which is past a corner, as what is over the corners, what is beside them, which nothing cuts, and
    /// what is under: `None` where what is beside them is too little to be worth it. They meet between two rows of pixels.
    fn beside_the_corners(
        &self,
        bounds: Bounds<ScaledPixels>,
    ) -> Option<impl Iterator<Item = Bounds<ScaledPixels>> + use<>> {
        const WORTH_IT: f32 = 128. * 128.;
        let radii = &self.corner_radii;
        let over = self.bounds.top().0 + radii.top_left.0.max(radii.top_right.0);
        let under = self.bounds.bottom().0 - radii.bottom_left.0.max(radii.bottom_right.0);
        let (top, bottom) = (bounds.top().0, bounds.bottom().0);
        let from = if over > top { over.ceil() } else { top };
        let to = if under < bottom {
            under.floor()
        } else {
            bottom
        };
        // Nothing of it over a corner, by this reckoning, though [`Self::cuts`] says some is, by the last bit of a float.
        let whole = from <= top && to >= bottom;
        if whole || (to - from).max(0.) * bounds.size.width.0 < WORTH_IT {
            return None;
        }
        let part = move |(from, to): (f32, f32)| {
            Bounds::new(
                point(bounds.left(), ScaledPixels(from)),
                size(bounds.size.width, ScaledPixels(to - from)),
            )
        };
        let parts = [(top, from), (from, to), (to, bottom)];
        Some(parts.into_iter().filter(|(from, to)| from < to).map(part))
    }

    /// This within `outer`, which clips it. A primitive carries one: this, and where the two share a corner, the rounder
    /// of theirs. Another corner of `outer` that this box reaches isn't cut.
    pub(crate) fn within(mut self, outer: &Rounding) -> Rounding {
        let near = |one: ScaledPixels, two: ScaledPixels| (one.0 - two.0).abs() < 1.;
        let (left, right) = (
            near(self.bounds.left(), outer.bounds.left()),
            near(self.bounds.right(), outer.bounds.right()),
        );
        let (top, bottom) = (
            near(self.bounds.top(), outer.bounds.top()),
            near(self.bounds.bottom(), outer.bounds.bottom()),
        );
        let (radii, around) = (&mut self.corner_radii, &outer.corner_radii);
        for (shared, radius, around) in [
            (left && top, &mut radii.top_left, around.top_left),
            (right && top, &mut radii.top_right, around.top_right),
            (
                right && bottom,
                &mut radii.bottom_right,
                around.bottom_right,
            ),
            (left && bottom, &mut radii.bottom_left, around.bottom_left),
        ] {
            if shared {
                *radius = (*radius).max(around);
            }
        }
        self
    }

    /// As `turn`, quarter turns about a point, draws it.
    pub(crate) fn turned(self, turn: &TransformationMatrix) -> Rounding {
        Rounding {
            bounds: turn.transform_bounds(self.bounds),
            corner_radii: turned_corners(self.corner_radii, turn.quarter_turns()),
        }
    }
}

/// The corners of a box turned `quarters` quarter turns clockwise.
fn turned_corners(mut corners: Corners<ScaledPixels>, quarters: usize) -> Corners<ScaledPixels> {
    for _ in 0..quarters {
        corners = Corners {
            top_left: corners.bottom_left,
            top_right: corners.top_left,
            bottom_right: corners.top_right,
            bottom_left: corners.bottom_right,
        };
    }
    corners
}

/// What a [`Backdrop`] does with what is drawn under it.
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub enum BackdropKind {
    /// Shows it blurred.
    #[default]
    Blur,
    /// Keeps a copy of it, the frame's so many-th, and draws nothing.
    Keep(u32),
    /// Lays the copy that `group` kept back over what was drawn since, in the strips `from` to `to` of [`Scene::strips`].
    LayBack {
        /// Which copy.
        group: u32,
        /// The first of its strips.
        from: u32,
        /// The one after the last.
        to: u32,
    },
}

/// A part of the window that a copy of what was under it is laid back in, as opaque as `opacity`: what was drawn there
/// since is as opaque as the rest.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct BackdropStrip {
    /// Where it is, in whole pixels.
    pub bounds: Bounds<ScaledPixels>,
    /// How opaque the copy is.
    pub opacity: f32,
}

/// A box that shows what is drawn under it blurred, as CSS's `backdrop-filter: blur() saturate()` does: what is painted
/// in it after shows over that. Or what keeps that, for a group that fades as one ([`BackdropKind`]).
#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Backdrop {
    pub order: DrawOrder,
    pub kind: BackdropKind,
    /// The standard deviation of its blur, as CSS gives a `blur()`.
    pub blur_radius: ScaledPixels,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub rounding: Rounding,
    /// How saturated what shows is: 1 as it was.
    pub saturation: f32,
    pub opacity: f32,
}

impl Backdrop {
    /// The part of a window this large it reads, in whole pixels: where it starts, and its size. `None` where none of it
    /// is in the window.
    pub fn region(&self, viewport: Size<DevicePixels>) -> Option<[f32; 4]> {
        let (left, top) = (self.bounds.origin.x.0, self.bounds.origin.y.0);
        let right = (left + self.bounds.size.width.0).min(viewport.width.0 as f32);
        let bottom = (top + self.bounds.size.height.0).min(viewport.height.0 as f32);
        let (left, top) = (left.max(0.).floor(), top.max(0.).floor());
        let size = [right.ceil() - left, bottom.ceil() - top];
        (size.iter().all(|side| *side > 0.)).then_some([left, top, size[0], size[1]])
    }

    /// The draw that lays a copy of its region back in `strip`, among the frame's own.
    pub fn lay_back(
        &self,
        strip: &BackdropStrip,
        viewport: Size<DevicePixels>,
    ) -> Option<BackdropParams> {
        let region = self.region(viewport)?;
        let bounds = [
            strip.bounds.origin.x.0,
            strip.bounds.origin.y.0,
            strip.bounds.size.width.0,
            strip.bounds.size.height.0,
        ];
        Some(BackdropParams {
            source: region,
            size: [region[2], region[3]],
            bounds,
            content_mask: bounds,
            viewport_size: [viewport.width.0 as f32, viewport.height.0 as f32],
            saturation: 1.,
            opacity: strip.opacity,
            ..BackdropParams::default()
        })
    }

    /// How a renderer draws it in a window this large: `None` where none of it is in the window.
    pub fn plan(&self, viewport: Size<DevicePixels>) -> Option<BackdropPlan> {
        let region = self.region(viewport)?;
        let size = [region[2], region[3]];
        let mut plan = BackdropPlan {
            backdrop: *self,
            viewport: [viewport.width.0 as f32, viewport.height.0 as f32],
            region,
            halves: Vec::new(),
            sigma: self.blur_radius.0,
        };
        // Halved once at least, so there is something of its own to blur.
        let mut half = size;
        while plan.halves.is_empty() || plan.sigma > BackdropPlan::WIDEST {
            half = half.map(|side| (side / 2.).ceil());
            plan.halves.push(half);
            plan.sigma /= 2.;
        }
        Some(plan)
    }
}

/// The passes a [`Backdrop`] is drawn in: what is under it halved until its blur is a few pixels wide, so a wide one costs
/// as little as a narrow one, then blurred across and down, and laid back in the box at its own size.
#[derive(Debug)]
pub struct BackdropPlan {
    backdrop: Backdrop,
    viewport: [f32; 2],
    /// What of the frame it reads, in its pixels: where that starts, then its size.
    pub region: [f32; 4],
    /// How large each halving is; the last is what is blurred.
    pub halves: Vec<[f32; 2]>,
    sigma: f32,
}

impl BackdropPlan {
    /// The widest a blur is drawn, in the pixels it is drawn in: what is wider is drawn smaller.
    const WIDEST: f32 = 4.;

    /// Textures are made this many pixels larger than they need be at most, so a box that grows as it opens keeps them.
    const GRAIN: u32 = 64;

    /// How large a texture to draw `size` pixels in.
    pub fn texture_size(size: [f32; 2]) -> (u32, u32) {
        let [width, height] = size.map(|side| (side as u32).max(1).next_multiple_of(Self::GRAIN));
        (width, height)
    }

    /// What is blurred, in its pixels.
    pub fn blurred(&self) -> [f32; 2] {
        self.halves.last().copied().unwrap_or_default()
    }

    /// The pass that halves for the `level`th time. The first reads the frame, or, where that can't be, a `copy` of the
    /// region alone.
    pub fn halve(&self, level: usize, copy: bool) -> BackdropParams {
        let [_, _, width, height] = self.region;
        let source = match level
            .checked_sub(1)
            .and_then(|before| self.halves.get(before))
        {
            Some([width, height]) => [0., 0., *width, *height],
            None if copy => [0., 0., width, height],
            None => self.region,
        };
        BackdropParams {
            source,
            size: self.halves.get(level).copied().unwrap_or_default(),
            ..BackdropParams::default()
        }
    }

    /// The pass that blurs across, or down.
    pub fn blur(&self, down: bool) -> BackdropParams {
        BackdropParams {
            size: self.blurred(),
            direction: if down { [0., 1.] } else { [1., 0.] },
            sigma: self.sigma.max(0.1),
            ..BackdropParams::default()
        }
    }

    /// The draw that lays the blur in the box, among the frame's own.
    pub fn draw(&self) -> BackdropParams {
        let rectangle = |bounds: Bounds<ScaledPixels>| {
            [
                bounds.origin.x.0,
                bounds.origin.y.0,
                bounds.size.width.0,
                bounds.size.height.0,
            ]
        };
        let corners = |radii: Corners<ScaledPixels>| {
            [
                radii.top_left.0,
                radii.top_right.0,
                radii.bottom_right.0,
                radii.bottom_left.0,
            ]
        };
        let backdrop = &self.backdrop;
        let size = self.blurred();
        // A half of an odd side covers half a pixel more than the side has.
        let covers = (1_u32 << self.halves.len()) as f32;
        BackdropParams {
            source: [
                self.region[0],
                self.region[1],
                size[0] * covers,
                size[1] * covers,
            ],
            size,
            bounds: rectangle(backdrop.bounds),
            content_mask: rectangle(backdrop.content_mask.bounds),
            rounding: rectangle(backdrop.rounding.bounds),
            corner_radii: corners(backdrop.corner_radii),
            rounding_radii: corners(backdrop.rounding.corner_radii),
            viewport_size: self.viewport,
            saturation: backdrop.saturation,
            opacity: backdrop.opacity,
            ..BackdropParams::default()
        }
    }
}

/// What a pass of a [`BackdropPlan`] is told, laid out as each renderer's shaders read it (`BackdropParams`).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
#[expect(missing_docs)]
pub struct BackdropParams {
    /// The part of the source read, in its texels.
    pub source: [f32; 4],
    /// The size of what is drawn, in its texels.
    pub size: [f32; 2],
    pub direction: [f32; 2],
    pub bounds: [f32; 4],
    pub content_mask: [f32; 4],
    pub rounding: [f32; 4],
    pub corner_radii: [f32; 4],
    pub rounding_radii: [f32; 4],
    pub viewport_size: [f32; 2],
    /// The blur's standard deviation, in the texels it is drawn in.
    pub sigma: f32,
    pub saturation: f32,
    pub opacity: f32,
    pad: [f32; 3],
}

impl BackdropParams {
    /// Its bytes, to write to a buffer.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: It is `f32`s alone, with no padding between them, and lives as long as what is given.
        unsafe { std::slice::from_raw_parts(std::ptr::from_ref(self).cast(), size_of::<Self>()) }
    }
}

impl From<Backdrop> for Primitive {
    fn from(backdrop: Backdrop) -> Self {
        Primitive::Backdrop(backdrop)
    }
}

/// A [`Rounding`] over what is painted, in the innermost of the outermost `depth` loops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RoundedClip {
    pub(crate) rounding: Rounding,
    pub(crate) depth: usize,
}

#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Quad {
    pub order: DrawOrder,
    pub border_style: BorderStyle,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub background: Background,
    pub border_color: Hsla,
    pub corner_radii: Corners<ScaledPixels>,
    pub border_widths: Edges<ScaledPixels>,
    pub rounding: Rounding,
}

impl Quad {
    /// Where it is one opaque colour, inside its borders and its corners, and which.
    pub(crate) fn plain(&self) -> Option<(Bounds<ScaledPixels>, Hsla)> {
        let colour = self.background.as_solid().filter(|colour| colour.a >= 1.)?;
        let (corners, borders) = (&self.corner_radii, &self.border_widths);
        let round = (corners.top_left.max(corners.top_right))
            .max(corners.bottom_right.max(corners.bottom_left));
        let edge = (borders.top.max(borders.right)).max(borders.bottom.max(borders.left));
        // Its rows between the corners: a round box is hardly ever wider in what it holds than these.
        let (origin, size) = (self.bounds.origin, self.bounds.size);
        let inner = Bounds {
            origin: point(origin.x + edge, origin.y + round.max(edge)),
            size: crate::size(size.width - edge * 2., size.height - round.max(edge) * 2.),
        };
        let clip = (self.rounding == Rounding::default()).then_some(self.content_mask.bounds)?;
        Some((inner.intersect(&clip), colour))
    }
}

impl From<Quad> for Primitive {
    fn from(quad: Quad) -> Self {
        Primitive::Quad(quad)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Underline {
    pub order: DrawOrder,
    /// 1 where it is the mark of a wrong word, whose wave is Chromium's.
    pub mark: u32,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub thickness: ScaledPixels,
    pub wavy: PaddedBool32,
    pub rounding: Rounding,
}

impl From<Underline> for Primitive {
    fn from(underline: Underline) -> Self {
        Primitive::Underline(underline)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Shadow {
    pub order: DrawOrder,
    pub blur_radius: ScaledPixels,
    pub bounds: Bounds<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub shape_bounds: Bounds<ScaledPixels>,
    pub shape_corner_radii: Corners<ScaledPixels>,
    /// The box a drop shadow stands out of, cut out of it with `corner_radii`: CSS paints none of it there.
    pub element_bounds: Bounds<ScaledPixels>,
    pub inset: PaddedBool32,
    pub pad: u32, // align to 8 bytes
    pub rounding: Rounding,
}

impl From<Shadow> for Primitive {
    fn from(shadow: Shadow) -> Self {
        Primitive::Shadow(shadow)
    }
}

/// The style of a border.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[repr(C)]
pub enum BorderStyle {
    /// A solid border.
    #[default]
    Solid = 0,
    /// A dashed border.
    Dashed = 1,
    /// A dotted border: square dots, as thick as the border and as far apart.
    Dotted = 2,
}

/// A data type representing a 2 dimensional transformation that can be applied to an element.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct TransformationMatrix {
    /// 2x2 matrix containing rotation and scale,
    /// stored row-major
    pub rotation_scale: [[f32; 2]; 2],
    /// translation vector
    pub translation: [f32; 2],
}

impl Eq for TransformationMatrix {}

impl TransformationMatrix {
    /// The unit matrix, has no effect.
    pub fn unit() -> Self {
        Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [0.0, 0.0],
        }
    }

    /// Move the origin by a given point
    pub fn translate(self, point: Point<ScaledPixels>) -> Self {
        self.compose(Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [point.x.0, point.y.0],
        })
    }

    /// Clockwise rotation in radians around the origin
    pub fn rotate(self, angle: Radians) -> Self {
        self.compose(Self {
            rotation_scale: [
                [angle.0.cos(), -angle.0.sin()],
                [angle.0.sin(), angle.0.cos()],
            ],
            translation: [0.0, 0.0],
        })
    }

    /// Leaning along the horizontal by `angle` around the origin, as CSS's `skewX()`.
    pub fn skew_x(self, angle: Radians) -> Self {
        self.compose(Self {
            rotation_scale: [[1.0, angle.0.tan()], [0.0, 1.0]],
            translation: [0.0, 0.0],
        })
    }

    /// Scale around the origin
    pub fn scale(self, size: Size<f32>) -> Self {
        self.compose(Self {
            rotation_scale: [[size.width, 0.0], [0.0, size.height]],
            translation: [0.0, 0.0],
        })
    }

    /// Perform matrix multiplication with another transformation
    /// to produce a new transformation that is the result of
    /// applying both transformations: first, `other`, then `self`.
    #[inline]
    pub fn compose(self, other: TransformationMatrix) -> TransformationMatrix {
        if other == Self::unit() {
            return self;
        }
        // Perform matrix multiplication
        TransformationMatrix {
            rotation_scale: [
                [
                    self.rotation_scale[0][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][0],
                    self.rotation_scale[0][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][1],
                ],
                [
                    self.rotation_scale[1][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][0],
                    self.rotation_scale[1][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][1],
                ],
            ],
            translation: [
                self.translation[0]
                    + self.rotation_scale[0][0] * other.translation[0]
                    + self.rotation_scale[0][1] * other.translation[1],
                self.translation[1]
                    + self.rotation_scale[1][0] * other.translation[0]
                    + self.rotation_scale[1][1] * other.translation[1],
            ],
        }
    }

    /// A quarter turn clockwise about `pivot`: what is at `(x, y)` goes to
    /// `(pivot.x + pivot.y - y, pivot.y - pivot.x + x)`, so what read rightwards reads downwards.
    pub(crate) fn quarter_turn(pivot: Point<ScaledPixels>) -> Self {
        Self {
            rotation_scale: [[0.0, -1.0], [1.0, 0.0]],
            translation: [pivot.x.0 + pivot.y.0, pivot.y.0 - pivot.x.0],
        }
    }

    /// How many quarter turns clockwise a matrix made of [`Self::quarter_turn`]s turns by.
    pub(crate) fn quarter_turns(&self) -> usize {
        match self.rotation_scale {
            [[xx, _], _] if xx > 0.5 => 0,
            [_, [yx, _]] if yx > 0.5 => 1,
            [[xx, _], _] if xx < -0.5 => 2,
            _ => 3,
        }
    }

    /// The smallest bounds that contain `bounds` once it is transformed.
    pub(crate) fn transform_bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        if *self == Self::unit() {
            return bounds;
        }
        let [[xx, xy], [yx, yy]] = self.rotation_scale;
        let [translate_x, translate_y] = self.translation;
        let corners = [
            bounds.origin,
            bounds.top_right(),
            bounds.bottom_left(),
            bounds.bottom_right(),
        ]
        .map(|corner| {
            Point::new(
                ScaledPixels(xx * corner.x.0 + xy * corner.y.0 + translate_x),
                ScaledPixels(yx * corner.x.0 + yy * corner.y.0 + translate_y),
            )
        });
        let [first, rest @ ..] = corners;
        let top_left = rest.iter().fold(first, |min, corner| min.min(corner));
        let bottom_right = rest.iter().fold(first, |max, corner| max.max(corner));
        Bounds::from_corners(top_left, bottom_right)
    }

    /// Apply transformation to a point, mainly useful for debugging
    pub fn apply(&self, point: Point<Pixels>) -> Point<Pixels> {
        let input = [point.x.0, point.y.0];
        let mut output = self.translation;
        for (i, output_cell) in output.iter_mut().enumerate() {
            for (k, input_cell) in input.iter().enumerate() {
                *output_cell += self.rotation_scale[i][k] * *input_cell;
            }
        }
        Point::new(output[0].into(), output[1].into())
    }
}

impl Default for TransformationMatrix {
    fn default() -> Self {
        Self::unit()
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct MonochromeSprite {
    pub order: DrawOrder,
    pub animation: SpriteAnimationId,
    pub tile: AtlasTile,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub transformation: TransformationMatrix,
    pub rounding: Rounding,
}

/// Refers to an animation of the scene a sprite is inserted into.
///
/// A single `u32` so it fits the sprite's existing padding and leaves the
/// instance layout unchanged on every backend. Its highest bit says what the
/// sprite is of ([`Self::of_a_shape`]), which is all of it a renderer reads.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct SpriteAnimationId(u32);

impl SpriteAnimationId {
    /// No animation, of a glyph.
    pub const NONE: Self = Self(u32::MAX >> 1);

    const SHAPE: u32 = 1 << 31;

    /// The same, of an icon's shape: its coverage is drawn as it is, where a renderer corrects a glyph's for its
    /// colour.
    pub const fn of_a_shape(self) -> Self {
        Self(self.0 | Self::SHAPE)
    }

    /// Whether the sprite has an animation.
    pub fn is_some(self) -> bool {
        self.index() != Self::NONE.index()
    }

    /// Where its animation is among the scene's: past the last for none.
    fn index(self) -> usize {
        (self.0 & !Self::SHAPE) as usize
    }

    fn with(self, index: u32) -> Self {
        Self(index | (self.0 & Self::SHAPE))
    }

    /// What the sprite is of alone, as a renderer reads it.
    pub(crate) fn unmoved(self) -> Self {
        self.with(Self::NONE.0)
    }
}

impl Default for SpriteAnimationId {
    fn default() -> Self {
        Self::NONE
    }
}

/// A [`TimedTransformation`] the window applies to a sprite right before
/// every present, so the scene can be presented again without being redrawn.
#[derive(Copy, Clone, Debug)]
pub(crate) struct SpriteAnimation {
    transformation: TimedTransformation,
    center: Point<Pixels>,
    scale_factor: f32,
    base_color: Hsla,
    sprite_index: usize,
}

impl SpriteAnimation {
    pub(crate) fn new(
        transformation: TimedTransformation,
        center: Point<Pixels>,
        scale_factor: f32,
    ) -> Self {
        Self {
            transformation,
            center,
            scale_factor,
            base_color: Hsla::default(),
            sprite_index: usize::MAX,
        }
    }
}

impl From<MonochromeSprite> for Primitive {
    fn from(sprite: MonochromeSprite) -> Self {
        Primitive::MonochromeSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct SubpixelSprite {
    pub order: DrawOrder,
    pub pad: u32, // align to 8 bytes
    pub tile: AtlasTile,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub transformation: TransformationMatrix,
    pub rounding: Rounding,
}

impl From<SubpixelSprite> for Primitive {
    fn from(sprite: SubpixelSprite) -> Self {
        Primitive::SubpixelSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PolychromeSprite {
    pub order: DrawOrder,
    pub pad: u32,
    pub tile: AtlasTile,
    /// How much of its colour is gone: 1 is grey.
    pub grayscale: f32,
    pub opacity: f32,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub rounding: Rounding,
}

impl From<PolychromeSprite> for Primitive {
    fn from(sprite: PolychromeSprite) -> Self {
        Primitive::PolychromeSprite(sprite)
    }
}

#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct PaintSurface {
    pub order: DrawOrder,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub rounding: Rounding,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub image_buffer: objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>,
}

impl From<PaintSurface> for Primitive {
    fn from(surface: PaintSurface) -> Self {
        Primitive::Surface(surface)
    }
}

/// Where a platform view shows through the scene.
///
/// The view sits beneath the window's rendered content, so the renderer
/// erases everything painted earlier within these bounds, and everything
/// painted later covers the view. The view is therefore treated as opaque.
#[derive(Clone, Copy, Debug)]
pub struct PaintNativeView {
    /// The view's position among the scene's other primitives.
    pub order: DrawOrder,
    /// The view these bounds belong to.
    pub id: NativeViewId,
    /// The hitbox that decides whether a mouse position reaches the view.
    pub hitbox_id: HitboxId,
    /// Where the view is laid out, before clipping.
    pub bounds: Bounds<ScaledPixels>,
    /// The clip applied to the view.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The color to show where the view has not caught up with these bounds,
    /// or a transparent color for none.
    pub background: Hsla,
}

impl From<PaintNativeView> for Primitive {
    fn from(native_view: PaintNativeView) -> Self {
        Primitive::NativeView(native_view)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathCurve {
    pub p0: Point<f32>,
    pub p1: Point<f32>,
    pub a: Point<f32>,
    pub b: Point<f32>,
    pub sign: f32,
    pub pad: u32, // align to 8 bytes
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathPaint {
    /// The path's bounds, in device pixels.
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Background,
    pub even_odd: PaddedBool32,
    pub pad: u32, // align to 8 bytes
    pub rounding: Rounding,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathTile {
    pub paint: u32,
    pub curve_start: u32,
    pub curve_count: u32,
    pub backdrop: i32,
    pub top_left: Point<f32>,
    pub bottom_right: Point<f32>,
    pub reference: Point<f32>,
    pub curves_top_left: Point<f32>,
    pub curves_bottom_right: Point<f32>,
}

#[derive(Clone, Debug)]
#[expect(missing_docs)]
pub struct PaintedPath {
    order: DrawOrder,
    bounds: Bounds<ScaledPixels>,
    tiles: Rc<PathTiles>,
    pub(crate) paint: PathPaint,
}

#[expect(missing_docs)]
impl PaintedPath {
    /// Bins `path` into tiles, to be filled with `color` within `content_mask`.
    pub fn new(
        path: Path,
        scale_factor: f32,
        content_mask: ContentMask<Pixels>,
        color: Background,
    ) -> Self {
        let content_mask = content_mask.scale(scale_factor);
        let mut tiles = path.bin(scale_factor);
        tiles.retain_visible(content_mask.bounds);
        let paint = PathPaint {
            bounds: tiles.bounds(),
            content_mask,
            color,
            even_odd: path.even_odd().into(),
            pad: 0,
            rounding: Rounding::default(),
        };
        Self {
            order: 0,
            bounds: tiles.painted_bounds(),
            tiles: Rc::new(tiles),
            paint,
        }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.tiles().len()
    }

    /// What it is drawn from, and where.
    pub(crate) fn shape(&self) -> (&[PathTile], &[PathCurve]) {
        (self.tiles.tiles(), self.tiles.curves())
    }

    /// What its shape comes to as a number, which `read` says of it, once.
    pub(crate) fn shape_number(
        &self,
        read: impl FnOnce((&[PathTile], &[PathCurve])) -> u64,
    ) -> u64 {
        self.tiles.number(|| read(self.shape()))
    }

    pub(crate) fn painted(&self) -> Bounds<ScaledPixels> {
        self.bounds
    }

    pub fn append_to(
        &self,
        paints: &mut Vec<PathPaint>,
        curves: &mut Vec<PathCurve>,
        tiles: &mut Vec<PathTile>,
    ) {
        let paint_index = paints.len() as u32;
        let curve_start = curves.len() as u32;
        paints.push(self.paint);
        curves.extend_from_slice(self.tiles.curves());
        tiles.extend(self.tiles.tiles().iter().map(|tile| PathTile {
            paint: paint_index,
            curve_start: curve_start + tile.curve_start,
            ..*tile
        }));
    }
}

impl From<PaintedPath> for Primitive {
    fn from(path: PaintedPath) -> Self {
        Primitive::Path(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{point, size};

    fn square(x: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(0.)),
            size: size(ScaledPixels(10.), ScaledPixels(10.)),
        }
    }

    fn quad(x: f32) -> Quad {
        Quad {
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            ..Default::default()
        }
    }

    fn underline(x: f32) -> Underline {
        Underline {
            order: 0,
            mark: 0,
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            color: Hsla::default(),
            thickness: ScaledPixels(1.),
            wavy: false.into(),
            rounding: Rounding::default(),
        }
    }

    fn batch_labels(scene: &mut Scene) -> Vec<String> {
        scene.finish();
        scene.batches().map(|batch| batch.label()).collect()
    }

    fn rounding(side: f32, radius: f32) -> Rounding {
        Rounding {
            bounds: Bounds::new(
                point(ScaledPixels(0.), ScaledPixels(0.)),
                size(ScaledPixels(side), ScaledPixels(side)),
            ),
            corner_radii: Corners::all(ScaledPixels(radius)),
        }
    }

    /// A box that starts where a corner ends, but for the last bit of a float, isn't over the corner by one reckoning and
    /// is by another: it is cut as a whole, not split for ever into what it was.
    #[test]
    fn a_box_that_starts_where_a_round_corner_ends_is_drawn() {
        let (top, radius) = (374.561_95_f32, 8.4_f32);
        let clip = Rounding {
            bounds: Bounds::new(
                point(ScaledPixels(0.), ScaledPixels(top)),
                size(ScaledPixels(900.), ScaledPixels(900.)),
            ),
            corner_radii: Corners::all(ScaledPixels(radius)),
        };
        let bounds = Bounds::new(
            point(ScaledPixels(0.), ScaledPixels(top + radius)),
            size(ScaledPixels(900.), ScaledPixels(400.)),
        );
        assert!(clip.cuts(bounds));
        assert!(clip.beside_the_corners(bounds).is_none());
    }

    /// Only what comes to a round corner is cut by it: the rest is drawn as it was, a rectangle among the opaque ones.
    #[test]
    fn a_round_clip_marks_what_comes_to_its_corners() {
        let clip = rounding(40., 10.);
        let at = |x: f32, y: f32, w: f32, h: f32| {
            Bounds::new(
                point(ScaledPixels(x), ScaledPixels(y)),
                size(ScaledPixels(w), ScaledPixels(h)),
            )
        };
        assert!(clip.cuts(at(0., 0., 40., 40.)));
        assert!(clip.cuts(at(30., 36., 10., 4.)));
        assert!(!clip.cuts(at(0., 10., 40., 20.)));
        assert!(!clip.cuts(at(10., 0., 20., 40.)));
        // In a corner's square, inside its arc.
        assert!(!clip.cuts(at(6., 6., 28., 28.)));

        let mut scene = Scene::default();
        scene.clip = Some(RoundedClip {
            rounding: clip,
            depth: 0,
        });
        scene.insert_primitive(quad(0.));
        scene.clip = None;
        scene.insert_primitive(quad(0.));
        let kept: Vec<_> = scene.quads.iter().map(|quad| quad.rounding).collect();
        assert_eq!(kept, [clip, Rounding::default()]);
    }

    /// A large rectangle of one colour is drawn the cheaper way beside a round clip's corners, and cut in the rows they
    /// are in; one with corners of its own is cut whole.
    #[test]
    fn a_large_plain_rectangle_is_cut_only_in_the_rows_of_the_corners() {
        let clip = rounding(400., 10.5);
        let all = clip.bounds;
        let plain = Quad {
            bounds: all,
            content_mask: ContentMask { bounds: all },
            background: crate::red().into(),
            ..Quad::default()
        };
        let round = Quad {
            corner_radii: Corners::all(ScaledPixels(4.)),
            ..plain.clone()
        };
        let mut scene = Scene::default();
        scene.clip = Some(RoundedClip {
            rounding: clip,
            depth: 0,
        });
        scene.insert_primitive(plain);
        let rows: Vec<_> = (scene.quads.iter())
            .map(|quad| {
                let shown = quad.content_mask.bounds;
                (shown.top().0, shown.bottom().0, quad.rounding == clip)
            })
            .collect();
        assert_eq!(
            rows,
            [(0., 11., true), (11., 389., false), (389., 400., true)]
        );
        scene.insert_primitive(round);
        assert_eq!(scene.quads.len(), 4);
        assert_eq!(scene.quads[3].rounding, clip);
    }

    /// What a finished scene draws, in order: `keep` and `back` for the copies of what is under a group, else each quad's
    /// opacity.
    fn drawn(scene: &mut Scene) -> Vec<String> {
        scene.finish();
        let mut drawn = Vec::new();
        for batch in scene.batches() {
            match batch {
                PrimitiveBatch::Quads(range) => drawn.extend(
                    scene.quads[range]
                        .iter()
                        .filter_map(|quad| Some(format!("{:.2}", quad.background.as_solid()?.a))),
                ),
                PrimitiveBatch::Backdrop(at) => {
                    let backdrop = &scene.backdrops[at];
                    drawn.push(match backdrop.kind {
                        BackdropKind::Blur => "blur".into(),
                        BackdropKind::Keep(group) => format!("keep {group}"),
                        BackdropKind::LayBack { group, .. } => {
                            let strips = scene.strips_of(backdrop).iter();
                            let strips: Vec<_> = strips.map(|it| it.opacity).collect();
                            format!("back {group} {strips:?}")
                        }
                    });
                }
                _ => {}
            }
        }
        drawn
    }

    fn solid(x: f32, y: f32, side: f32) -> Quad {
        let bounds = Bounds::new(
            point(ScaledPixels(x), ScaledPixels(y)),
            size(ScaledPixels(side), ScaledPixels(side)),
        );
        Quad {
            bounds,
            content_mask: ContentMask { bounds },
            background: crate::red().into(),
            ..Quad::default()
        }
    }

    /// Things over one another in a group are drawn whole, and what was under them laid back over them; apart, each is as
    /// opaque as the group.
    #[test]
    fn a_group_fades_as_one_where_things_in_it_overlap() {
        let mut scene = Scene::default();
        scene.insert_primitive(solid(0., 0., 100.));
        scene.start_group(0.75, None);
        scene.insert_primitive(solid(10., 10., 20.));
        scene.insert_primitive(solid(50., 10., 20.));
        scene.end_group();
        assert_eq!(drawn(&mut scene), ["1.00", "0.75", "0.75"]);

        // Over one colour, that colour is laid over it, and nothing is kept.
        let mut scene = Scene::default();
        scene.insert_primitive(solid(0., 0., 100.));
        scene.start_group(0.75, None);
        scene.insert_primitive(solid(10., 10., 20.));
        scene.insert_primitive(solid(15., 15., 5.));
        scene.end_group();
        assert_eq!(drawn(&mut scene), ["1.00", "1.00", "1.00", "0.25"]);
        let laid = scene.quads[3].bounds;
        assert_eq!((laid.left().0, laid.right().0), (10., 30.));

        // The last box painted there is the one that shows, though boxes share a place in the drawing order.
        let mut scene = Scene::default();
        scene.insert_primitive(solid(0., 0., 100.));
        scene.insert_primitive(Quad {
            background: crate::blue().into(),
            ..solid(0., 5., 90.)
        });
        scene.start_group(0.75, None);
        scene.insert_primitive(solid(10., 10., 20.));
        scene.insert_primitive(solid(15., 15., 5.));
        scene.end_group();
        assert_eq!(drawn(&mut scene).last().map(String::as_str), Some("0.25"));
        let laid = scene
            .quads
            .last()
            .and_then(|quad| quad.background.as_solid());
        assert_eq!(laid, Some(crate::blue().opacity(0.25)));

        // Not where something else shows there, or it is seen through, or its corner is there.
        let seen_through = Quad {
            background: crate::red().opacity(0.5).into(),
            ..solid(0., 0., 100.)
        };
        let round = Quad {
            corner_radii: Corners::all(ScaledPixels(15.)),
            ..solid(0., 0., 100.)
        };
        for (ground, on_it) in [
            (seen_through, solid(90., 90., 5.)),
            (round, solid(90., 90., 5.)),
            (solid(0., 0., 100.), solid(28., 10., 20.)),
        ] {
            let mut scene = Scene::default();
            scene.insert_primitive(ground);
            scene.insert_primitive(on_it);
            scene.start_group(0.75, None);
            scene.insert_primitive(solid(10., 10., 20.));
            scene.insert_primitive(solid(15., 15., 5.));
            scene.end_group();
            assert!(drawn(&mut scene).contains(&"keep 0".to_owned()));
        }

        let mut scene = Scene::default();
        scene.insert_primitive(solid(0., 0., 100.));
        scene.insert_primitive(solid(28., 10., 20.));
        scene.start_group(0.75, None);
        scene.insert_primitive(solid(10., 10., 20.));
        scene.insert_primitive(solid(15., 15., 5.));
        scene.end_group();
        scene.insert_primitive(solid(0., 0., 5.));
        let last = drawn(&mut scene).split_off(2);
        assert_eq!(last, ["1.00", "keep 0", "1.00", "1.00", "back 0 [0.25]"]);
        let kept = scene.backdrops[0].bounds;
        assert_eq!((kept.left().0, kept.right().0), (10., 30.));

        // Kept as it was painted, for the next frame to take it from: there it is drawn the same.
        let mut again = Scene::default();
        again.replay(0..scene.len(), &scene);
        assert_eq!(drawn(&mut again), drawn(&mut scene));
    }

    /// Put together only as it is finished, a scene is what it is put together as it is painted too: whether or not what is in
    /// it has to be drawn in another order, and in the room the last one left.
    #[test]
    fn a_scene_put_together_once_is_the_same() {
        let looks = |scene: &Scene| {
            let all: Vec<_> = (scene.quads.iter())
                .map(|quad| (quad.order, quad.bounds, quad.background.as_solid()))
                .collect();
            let lines: Vec<_> = (scene.underlines.iter())
                .map(|line| (line.order, line.bounds))
                .collect();
            (all, lines, scene.kept, scene.len())
        };
        type Paint = fn(&mut Scene);
        let paints: [(&str, bool, Paint); 5] = [
            ("in order", false, |scene| {
                scene.insert_primitive(solid(0., 0., 100.));
                scene.insert_primitive(solid(10., 10., 20.));
                scene.insert_primitive(underline(30.));
            }),
            ("in a layer", false, |scene| {
                scene.insert_primitive(solid(0., 0., 100.));
                scene.push_layer();
                scene.insert_primitive(underline(30.));
                scene.insert_primitive(solid(10., 10., 20.));
                scene.pop_layer();
            }),
            ("in a group with nothing over another", false, |scene| {
                scene.insert_primitive(solid(0., 0., 100.));
                scene.start_group(0.75, None);
                scene.insert_primitive(solid(10., 10., 20.));
                scene.insert_primitive(solid(50., 10., 20.));
                scene.end_group();
            }),
            ("in a group", true, |scene| {
                scene.insert_primitive(solid(0., 0., 100.));
                scene.start_group(0.75, None);
                scene.insert_primitive(solid(10., 10., 20.));
                scene.insert_primitive(solid(15., 15., 5.));
                scene.end_group();
            }),
            ("stacked", true, |scene| {
                scene.mark_stack(StackMark::Start(2));
                scene.insert_primitive(solid(10., 10., 20.));
                scene.mark_stack(StackMark::End);
                scene.insert_primitive(solid(0., 0., 100.));
            }),
        ];
        for (what, again, paint) in paints {
            let mut scene = Scene::default();
            paint(&mut scene);
            scene.finish();
            assert_eq!(scene.was_put_together_again(), again, "{what}");
            for _ in 0..2 {
                let mut once = Scene {
                    put_together_once: true,
                    ..Scene::default()
                };
                paint(&mut once);
                assert!(
                    once.quads.is_empty(),
                    "{what} isn't drawn before it is finished"
                );
                once.finish();
                assert_eq!(looks(&once), looks(&scene), "{what}");
                assert_eq!(once.was_put_together_again(), again, "{what}");
            }
        }
    }

    /// What a group holds that stacks over the rest of it is still in it, and fades with it.
    #[test]
    fn what_stacks_in_a_group_fades_with_it() {
        let mut scene = Scene::default();
        scene.insert_primitive(solid(0., 0., 100.));
        scene.start_group(0.75, None);
        scene.mark_stack(StackMark::Start(2));
        scene.insert_primitive(solid(10., 10., 20.));
        scene.mark_stack(StackMark::End);
        scene.insert_primitive(solid(50., 10., 20.));
        scene.end_group();
        scene.insert_primitive(solid(80., 10., 10.));
        scene.finish();
        let mut opacities: Vec<_> = (scene.quads.iter())
            .map(|quad| {
                (
                    quad.bounds.left().0,
                    quad.background.as_solid().map(|one| one.a),
                )
            })
            .collect();
        opacities.sort_by(|one, other| one.0.total_cmp(&other.0));
        let expected = [(0., 1.), (10., 0.75), (50., 0.75), (80., 1.)];
        assert_eq!(
            opacities,
            expected.map(|(left, opacity)| (left, Some(opacity)))
        );
    }

    /// A group in a group is laid back in it, and one that fades along its box is laid back as much as it is faded there.
    #[test]
    fn a_group_in_a_group_and_one_faded_along_its_box() {
        let mut scene = Scene::default();
        scene.start_group(0.5, None);
        scene.start_group(0.75, None);
        scene.insert_primitive(solid(10., 10., 20.));
        scene.insert_primitive(solid(15., 15., 5.));
        scene.end_group();
        scene.end_group();
        assert_eq!(
            drawn(&mut scene),
            [
                "keep 0",
                "keep 1",
                "1.00",
                "1.00",
                "back 1 [0.25]",
                "back 0 [0.5]"
            ]
        );

        let fade = Fade {
            down: true,
            stops: smallvec::smallvec![(10., 0.), (10.5, 0.), (10.6, 1.)],
            depth: 0,
        };
        let mut scene = Scene::default();
        scene.start_group(1., Some(fade));
        scene.insert_primitive(solid(8., 8., 8.));
        scene.insert_primitive(solid(8., 8., 4.));
        scene.end_group();
        assert_eq!(
            drawn(&mut scene),
            ["keep 0", "1.00", "1.00", "back 0 [1.0]"]
        );
        let strip = scene.strips[0].bounds;
        assert_eq!((strip.top().0, strip.bottom().0), (8., 11.));
    }

    /// A box in another with round corners is cut by its own, and by the other's where they share a corner.
    #[test]
    fn a_round_clip_in_another_keeps_the_rounder_corner_they_share() {
        let mut inner = rounding(40., 4.);
        inner.bounds.size.height = ScaledPixels(20.);
        let both = inner.within(&rounding(40., 10.));
        let (four, ten) = (ScaledPixels(4.), ScaledPixels(10.));
        assert_eq!(both.bounds, inner.bounds);
        assert_eq!(
            both.corner_radii,
            Corners {
                top_left: ten,
                top_right: ten,
                bottom_right: four,
                bottom_left: four,
            }
        );
    }

    #[test]
    fn a_native_view_in_a_layer_is_covered_by_what_the_layer_paints_after_it() {
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(PaintNativeView {
            order: 0,
            id: NativeViewId::for_test(1),
            hitbox_id: HitboxId::placeholder(),
            bounds: square(0.),
            content_mask: ContentMask { bounds: square(0.) },
            background: Hsla::default(),
        });
        scene.insert_primitive(quad(0.));
        // A quad beside the view shares nothing with it, so it isn't held back.
        scene.insert_primitive(quad(20.));
        scene.pop_layer();
        assert_eq!(
            batch_labels(&mut scene),
            ["quads (1)", "native views (1)", "quads (2)"]
        );
    }

    /// A backdrop is drawn after all that is painted under it and before all that is painted on it, in a layer and across
    /// two, and a renderer is told which quads are under each.
    #[test]
    fn a_backdrop_is_drawn_between_what_is_under_it_and_what_is_on_it() {
        let backdrop = |x: f32| Backdrop {
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            ..Backdrop::default()
        };
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(backdrop(0.));
        scene.insert_primitive(quad(0.));
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(backdrop(0.));
        scene.insert_primitive(quad(0.));
        scene.pop_layer();
        assert_eq!(
            batch_labels(&mut scene),
            [
                "quads (2)",
                "backdrop",
                "quads (1)",
                "backdrop",
                "quads (1)"
            ]
        );
        assert_eq!(scene.quads_before_backdrops(), [2, 3]);
        assert!(Scene::default().quads_before_backdrops().is_empty());
    }

    /// A wide blur is drawn small, one partly out of the window reads what is in it, and one outside isn't drawn.
    #[test]
    fn a_backdrop_is_planned_by_how_wide_its_blur_is() {
        let window = size(DevicePixels(200), DevicePixels(100));
        let plan = |x: f32, blur: f32| {
            Backdrop {
                blur_radius: ScaledPixels(blur),
                bounds: Bounds {
                    origin: point(ScaledPixels(x), ScaledPixels(10.)),
                    size: size(ScaledPixels(101.), ScaledPixels(50.)),
                },
                ..Backdrop::default()
            }
            .plan(window)
        };
        let narrow = plan(0., 2.).unwrap();
        assert_eq!(narrow.halves, [[51., 25.]]);
        assert_eq!(narrow.blur(false).sigma, 1.);
        let wide = plan(0., 28.).unwrap();
        assert_eq!(wide.halves, [[51., 25.], [26., 13.], [13., 7.]]);
        assert_eq!(wide.blur(true).sigma, 3.5);
        assert_eq!(wide.halve(0, false).source, [0., 10., 101., 50.]);
        assert_eq!(wide.halve(0, true).source, [0., 0., 101., 50.]);
        assert_eq!(wide.halve(2, false).source, [0., 0., 26., 13.]);
        assert_eq!(wide.draw().source, [0., 10., 104., 56.]);
        assert_eq!(plan(-60.5, 2.).unwrap().region, [0., 10., 41., 50.]);
        assert_eq!(plan(150.5, 2.).unwrap().region, [150., 10., 50., 50.]);
        assert!(plan(200., 2.).is_none() && plan(-101., 2.).is_none());
        assert_eq!(BackdropPlan::texture_size([13., 65.]), (64, 128));
    }

    #[test]
    fn a_native_view_painted_twice_is_kept_where_it_was_painted_first() {
        let native_view = |hitbox_id: HitboxId, x: f32| PaintNativeView {
            order: 0,
            id: NativeViewId::for_test(1),
            hitbox_id,
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            background: Hsla::default(),
        };
        let first_hitbox = HitboxId::placeholder();
        let second_hitbox = first_hitbox.next();
        let mut scene = Scene::default();
        // The quad can't be drawn with the underline it covers, so the first
        // occurrence, painted over both, is drawn after the second, which
        // overlaps nothing.
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(native_view(first_hitbox, 0.));
        scene.insert_primitive(native_view(second_hitbox, 20.));
        scene.finish();

        let shown = scene
            .native_views
            .iter()
            .map(|native_view| native_view.bounds)
            .collect::<Vec<_>>();
        assert_eq!(shown, [square(0.)]);
    }

    #[test]
    fn layers_are_drawn_in_paint_order() {
        // A quad painted after a layer goes above it.
        let mut scene = Scene::default();
        scene.insert_primitive(quad(0.));
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        scene.insert_primitive(quad(5.));
        assert_eq!(
            batch_labels(&mut scene),
            ["quads (1)", "underlines (2)", "quads (1)"]
        );

        // A layer goes above the layer painted before it.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (1)", "quads (1)"]);
    }

    #[test]
    fn nested_layers_are_drawn_above_their_parents() {
        // A layer has one draw order, so what it paints after a nested layer
        // still goes below that layer.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (2)", "quads (1)"]);

        // The same holds when the nested layer shares its parent's order.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        scene.insert_primitive(quad(8.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["quads (3)"]);
        assert_eq!(
            scene
                .quads
                .iter()
                .map(|quad| quad.bounds)
                .collect::<Vec<_>>(),
            [square(0.), square(8.), square(5.)]
        );

        // A layer goes above the layers nested in the layer before it.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.pop_layer();
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (1)", "quads (1)"]);
    }

    /// `filter: saturate(0.5)`: half of each colour is its grey, and what is kept from the frame before isn't drained again.
    #[test]
    fn what_is_drained_of_its_colour_is_so_once() {
        let rgb = |scene: &Scene| {
            let Rgba { r, g, b, a } = scene.quads[0].background.as_solid().unwrap().into();
            [r, g, b, a].map(|channel| (channel * 1000.).round() / 1000.)
        };
        let half = [0.606, 0.106, 0.106, 0.5];
        let mut scene = Scene {
            drained: 0.5,
            ..Scene::default()
        };
        scene.insert_primitive(Quad {
            background: crate::red().opacity(0.5).into(),
            ..quad(0.)
        });
        assert_eq!(rgb(&scene), half);
        let mut next = Scene {
            drained: 0.5,
            ..Scene::default()
        };
        next.replay(0..1, &scene);
        assert_eq!(rgb(&next), half);
        assert_eq!(next.drained, 0.5);
    }

    #[test]
    fn an_underline_takes_the_ink_across_it() {
        let mut scene = Scene {
            ink: Some(Ink {
                stops: smallvec::smallvec![(0., [1., 0., 0., 1.]), (2., [0., 0., 1., 1.])],
            }),
            ..Scene::default()
        };
        scene.insert_primitive(Underline {
            color: crate::black().opacity(0.5),
            ..underline(0.)
        });
        // A box under the text keeps its own colour.
        scene.insert_primitive(quad(0.));
        let strips: Vec<_> = scene
            .underlines
            .iter()
            .map(|line| {
                let mask = line.content_mask.bounds;
                let color = Rgba::from(line.color);
                // To a thousandth: its hue and lightness lose the last digits.
                let near = |channel: f32| (channel * 1000.).round() / 1000.;
                let (red, blue) = (near(color.r), near(color.b));
                (mask.left().0, mask.right().0, red, blue, color.a)
            })
            .collect();
        assert_eq!(
            strips,
            [
                (0., 1., 0.75, 0.25, 0.5),
                (1., 2., 0.25, 0.75, 0.5),
                (2., 10., 0., 1., 0.5)
            ]
        );
        assert_eq!(scene.quads.len(), 1);
    }

    #[test]
    fn what_is_painted_fades_in_strips() {
        let mut scene = Scene::default();
        // Nothing at its left edge, all of it from 4 on: `linear-gradient(to right, transparent, #000 4px)`.
        scene.fades.push(Fade {
            down: false,
            stops: smallvec::smallvec![(0., 0.), (4., 1.)],
            depth: 0,
        });
        scene.insert_primitive(Quad {
            background: crate::black().into(),
            ..quad(0.)
        });
        let strips: Vec<_> = scene
            .quads
            .iter()
            .map(|quad| {
                let mask = quad.content_mask.bounds;
                (
                    mask.left().0,
                    mask.right().0,
                    quad.background.as_solid().unwrap().a,
                )
            })
            .collect();
        assert_eq!(
            strips,
            [
                (0., 1., 0.125),
                (1., 2., 0.375),
                (2., 3., 0.625),
                (3., 4., 0.875),
                (4., 10., 1.)
            ]
        );
        assert!(scene.quads.iter().all(|quad| quad.bounds == square(0.)));
    }
}
