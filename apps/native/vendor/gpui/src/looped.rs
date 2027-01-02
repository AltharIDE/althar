//! What moves for ever, painted once and moved by the scene: a CSS animation with `infinite`, a sheen, a pulse. Drawing
//! it anew each frame would lay out and paint every view around it as well; a browser's compositor doesn't, and nor does
//! this. [`Window::paint_looped`](crate::Window::paint_looped) paints it as it rests, and right before each present the
//! scene writes what it painted where [`LoopMotion`] has it by then, faded as that says. The window lays out and paints
//! nothing.
//!
//! Boxes, shadows, underlines, glyphs, SVGs and images are moved, scaled and faded so; glyphs and SVGs are turned as well.
//! A loop may be in another, and a fade between them ([`Window::with_paint_fade`](crate::Window::with_paint_fade)): a
//! light passing over words is their copy, seen through a window that moves while the copy moves back as far. What a scene
//! can't pose (a path, a surface, a native view, a box turned) is said, and stays as it rests: its caller then draws it anew itself.
//!
//! What moves once and rests ([`LoopMotion::once`]), a menu that opens, is moved so too
//! ([`Window::paint_moving`](crate::Window::paint_moving)): it fades as one, whatever in it is over another, and what is
//! pressed in it is pressed where it is by then. As it ends the view that painted it is drawn again, for what comes after.

use std::{
    cell::{Cell, OnceCell},
    fmt,
    rc::Rc,
    time::Duration,
};

use smallvec::SmallVec;

use gpui_scheduler::Instant;

use crate::{
    Bounds, EntityId, Hsla, Pixels, Point, Primitive, Radians, RoundedClip, Rounding, ScaledPixels,
    Size, TransformationMatrix, point,
};

/// How what loops stands at a moment, against how it rests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopPose {
    /// How far it is moved, in px.
    pub shift: Point<f32>,
    /// And in shares of its own box.
    pub share: Point<f32>,
    /// Scaled about its origin, across and down: a box's corners and borders by the lesser.
    pub scale: Point<f32>,
    /// Turned about its origin, clockwise: glyphs and SVGs alone can be.
    pub turn: Radians,
    /// How opaque it is.
    pub opacity: f32,
}

impl Default for LoopPose {
    fn default() -> Self {
        Self {
            shift: point(0., 0.),
            share: point(0., 0.),
            scale: point(1., 1.),
            turn: Radians(0.),
            opacity: 1.,
        }
    }
}

/// How something moves for ever. Clones are the same.
#[derive(Clone)]
pub struct LoopMotion(Rc<Motion>);

struct Motion {
    round: Duration,
    since: Instant,
    every: Duration,
    pose: Box<dyn Fn(f32) -> LoopPose>,
    /// Its pose at each of a round's [`STEPS`], what it covers read from them.
    poses: Vec<LoopPose>,
    /// Those of them what it covers is read from.
    reaches: Vec<LoopPose>,
    /// Of one that moves once and rests.
    once: Option<Once>,
    /// Whether nothing of it shows while it rests.
    hidden: bool,
    /// What the ink of the letters in it is at each share of it, from what it is at rest.
    ink: Option<Box<dyn Fn(Hsla, f32) -> Hsla>>,
}

/// How far one that moves once has come.
struct Once {
    /// Where the window last showed it.
    shown: Cell<LoopPose>,
    /// Whether it is drawn anew from now on, for something was pressed in it.
    settled: Cell<bool>,
    /// The view that painted it, and whether that was told that it has ended.
    view: OnceCell<EntityId>,
    told: Cell<bool>,
}

/// What is moved so by `poses` reaches no further than by these. Turned by none, each corner of it goes as the poses do: where
/// those are all on one line, as of what one curve eases, the two at its ends have it furthest every way.
fn reaches(poses: &[LoopPose]) -> Vec<LoopPose> {
    let along = |pose: &LoopPose| {
        let (shift, share, scale) = (pose.shift, pose.share, pose.scale);
        [shift.x, shift.y, share.x, share.y, scale.x, scale.y]
    };
    let Some(first) = poses.first() else {
        return Vec::new();
    };
    if poses.iter().any(|pose| pose.turn.0 != 0.) {
        return poses.to_vec();
    }
    let from = |pose: &LoopPose| {
        let (to, from) = (along(pose), along(first));
        std::array::from_fn::<f32, 6, _>(|at| to[at] - from[at])
    };
    let dot = |one: [f32; 6], other: [f32; 6]| -> f32 {
        (one.iter().zip(other))
            .map(|(one, other)| one * other)
            .sum()
    };
    let far = |pose: &LoopPose| dot(from(pose), from(pose));
    let furthest = poses
        .iter()
        .max_by(|one, other| far(one).total_cmp(&far(other)));
    let line = furthest.map(from).unwrap_or_default();
    let long = dot(line, line);
    if long == 0. {
        return vec![*first];
    }
    let how_far = |pose: &LoopPose| dot(from(pose), line) / long;
    let on_it = |pose: &LoopPose| {
        let (at, by) = (from(pose), how_far(pose));
        (at.iter().zip(line)).all(|(at, along)| (at - along * by).abs() < 1. / 4096.)
    };
    if !poses.iter().all(on_it) {
        return poses.to_vec();
    }
    let by = |one: &&LoopPose, other: &&LoopPose| how_far(one).total_cmp(&how_far(other));
    let ends = [poses.iter().min_by(by), poses.iter().max_by(by)];
    ends.into_iter().flatten().copied().collect()
}

/// A round's poses kept: where it is still and what it covers are read from them.
const STEPS: usize = 64;

impl LoopMotion {
    /// `pose` gives it at each share of a round, from 0 to 1, a round taking `round` from `since`.
    pub fn new(round: Duration, since: Instant, pose: impl Fn(f32) -> LoopPose + 'static) -> Self {
        let poses: Vec<_> = (0..=STEPS)
            .map(|step| pose(step as f32 / STEPS as f32))
            .collect();
        Self(Rc::new(Motion {
            round: round.max(Duration::from_millis(1)),
            since,
            every: Duration::ZERO,
            reaches: reaches(&poses),
            poses,
            pose: Box::new(pose),
            once: None,
            hidden: false,
            ink: None,
        }))
    }

    /// What moves once, over `length` from `since`, and rests where that ends: `pose` gives it at each share of it, from 0
    /// to 1. For [`Window::paint_moving`](crate::Window::paint_moving).
    pub fn once(
        length: Duration,
        since: Instant,
        pose: impl Fn(f32) -> LoopPose + 'static,
    ) -> Self {
        let once = Once {
            shown: Cell::new(pose(0.)),
            settled: Cell::default(),
            view: OnceCell::new(),
            told: Cell::default(),
        };
        let motion = Rc::try_unwrap(Self::new(length, since, pose).0)
            .unwrap_or_else(|_| unreachable!("not shared yet"));
        Self(Rc::new(Motion {
            once: Some(once),
            ..motion
        }))
    }

    /// The same, with the letters painted in it, and the lines under them, in the ink `ink` gives for theirs, as if it were
    /// opaque, at each share of it: as CSS eases a `color` that all of them have from the same one.
    pub fn inked(self, ink: impl Fn(Hsla, f32) -> Hsla + 'static) -> Self {
        let motion =
            Rc::try_unwrap(self.0).unwrap_or_else(|_| unreachable!("not shared as it is made"));
        Self(Rc::new(Motion {
            ink: Some(Box::new(ink)),
            ..motion
        }))
    }

    /// `primitive` in the ink it has so far on its way.
    fn ink(&self, mut primitive: Primitive, passed: f32) -> Primitive {
        let color = match &mut primitive {
            Primitive::MonochromeSprite(sprite) => &mut sprite.color,
            Primitive::SubpixelSprite(sprite) => &mut sprite.color,
            Primitive::Underline(line) => &mut line.color,
            _ => return primitive,
        };
        if let Some(ink) = &self.0.ink {
            *color = ink(Hsla { a: 1., ..*color }, passed).opacity(color.a);
        }
        primitive
    }

    /// Whether what moves once is where it ends by `now`.
    pub fn is_over(&self, now: Instant) -> bool {
        self.0.once.is_some() && now.saturating_duration_since(self.0.since) >= self.0.round
    }

    /// Whether whoever paints what moves once is to draw it anew for each frame from now on: something was pressed in it.
    pub fn is_settled(&self) -> bool {
        self.0.once.as_ref().is_some_and(|once| once.settled.get())
    }

    /// Whether the window has shown what moves once where it ends.
    pub fn has_ended(&self) -> bool {
        self.0.once.as_ref().is_some_and(|once| once.told.get())
    }

    /// Where the window last showed what moves once.
    pub fn shown(&self) -> LoopPose {
        (self.0.once.as_ref()).map_or(LoopPose::default(), |once| once.shown.get())
    }

    /// Whether it is one that moves once ([`Self::once`]).
    pub fn is_once(&self) -> bool {
        self.0.once.is_some()
    }

    /// Whether the scene moves what moves once still.
    pub(crate) fn goes(&self) -> bool {
        (self.0.once.as_ref()).is_some_and(|once| !once.told.get() && !once.settled.get())
    }

    /// Whether it moves once, and ends where what it moves is with nothing to move it.
    pub(crate) fn ends_at_rest(&self) -> bool {
        self.is_once() && self.0.poses.last() == Some(&LoopPose::default())
    }

    /// Whether it is the ink of letters that it moves ([`Self::inked`]).
    pub(crate) fn inks(&self) -> bool {
        self.0.ink.is_some()
    }

    /// How long the scene moves what moves once yet.
    pub(crate) fn goes_for(&self, now: Instant) -> Option<Duration> {
        let ran = now.saturating_duration_since(self.0.since);
        (self.goes() && ran < self.0.round).then(|| self.0.round - ran)
    }

    /// `view` painted it, and is told once it is over.
    pub(crate) fn painted_by(&self, view: EntityId) {
        if let Some(once) = &self.0.once {
            let _ = once.view.set(view);
        }
    }

    /// The view that paints it is to do so anew from now on.
    pub(crate) fn settle(&self) -> Option<EntityId> {
        let once = self.0.once.as_ref()?;
        (!once.settled.replace(true))
            .then(|| once.view.get().copied())
            .flatten()
    }

    /// The window shows it at `now`.
    pub(crate) fn shows(&self, now: Instant) {
        if let Some(once) = &self.0.once {
            once.shown.set(self.at(now));
        }
    }

    /// The first time one that moves once is over, the view to tell, which what no view paints has none of. Of several of a
    /// view's as long as each other, which start one after another, the last is waited for, `last` being when that ends:
    /// told of each, a view of two hundred squares that come in by their columns was drawn again for each frame of it.
    pub(crate) fn tells(&self, now: Instant, last: Option<Instant>) -> Option<Option<EntityId>> {
        /// For no longer than this.
        const WAITS: Duration = Duration::from_millis(250);
        let once = self.0.once.as_ref()?;
        let waits = last.is_some_and(|last| last > now) && now < self.ends() + WAITS;
        (self.is_over(now) && !waits && !once.told.replace(true)).then(|| once.view.get().copied())
    }

    pub(crate) fn ends(&self) -> Instant {
        self.0.since + self.0.round
    }

    /// Whose it is, and how long: one that moves once is alike those of the same ([`Self::tells`]).
    pub(crate) fn alike(&self) -> Option<(EntityId, Duration)> {
        let once = self.0.once.as_ref()?;
        Some((*once.view.get()?, self.0.round))
    }

    /// Nothing of it shows as it rests, where the scene has yet to move it or can't: one of several that show in turn,
    /// but the first.
    pub fn hidden_at_rest(self) -> Self {
        let motion = Rc::try_unwrap(self.0).unwrap_or_else(|_| unreachable!("not shared yet"));
        Self(Rc::new(Motion {
            hidden: true,
            ..motion
        }))
    }

    /// At most a frame `every` so long: with none said, one each time the display shows one.
    pub fn every(self, every: Duration) -> Self {
        let motion = Rc::try_unwrap(self.0).unwrap_or_else(|_| unreachable!("not shared yet"));
        Self(Rc::new(Motion { every, ..motion }))
    }

    fn progress(&self, now: Instant) -> f32 {
        let ran = now.saturating_duration_since(self.0.since).as_nanos();
        let ran = match self.0.once {
            Some(_) => ran.min(self.0.round.as_nanos()),
            None => ran % self.0.round.as_nanos(),
        };
        (ran as f64 / self.0.round.as_nanos() as f64) as f32
    }

    /// How it stands at `now`.
    pub fn at(&self, now: Instant) -> LoopPose {
        (self.0.pose)(self.progress(now))
    }

    /// How long it needs no frame from `now`: to the end of a stretch it is still for, or what [`Self::every`] says. None
    /// ever, for one that is over.
    pub(crate) fn rests(&self, now: Instant) -> Option<Duration> {
        if let Some(once) = &self.0.once {
            // Still until it starts.
            let starts = self.0.since.saturating_duration_since(now);
            return (!once.told.get()).then_some(self.0.every.max(starts));
        }
        let progress = self.progress(now);
        let step = (progress * STEPS as f32) as usize;
        let still = |pose: &&LoopPose| **pose == self.0.poses[step.min(STEPS)];
        let same = self.0.poses[(step + 1).min(STEPS)..]
            .iter()
            .take_while(still)
            .count();
        let end = (step + same) as f32 / STEPS as f32;
        // Moving within the step it is in: it is still only once the pose there is the step's.
        let moving = same == 0 || (self.0.pose)(progress) != self.0.poses[step.min(STEPS)];
        if moving {
            return Some(self.0.every);
        }
        let still = self.0.round.mul_f32((end - progress).max(0.));
        Some(still.max(self.0.every))
    }

    pub(crate) fn fades(&self) -> bool {
        self.0.poses.iter().any(|pose| pose.opacity != 1.)
    }

    /// Whether it only fades: all of it is where it rests.
    fn stands(&self) -> bool {
        let rest = LoopPose::default();
        self.0.poses.iter().all(|pose| {
            LoopPose {
                opacity: rest.opacity,
                ..*pose
            } == rest
        })
    }

    pub(crate) fn turns(&self) -> bool {
        self.0.poses.iter().any(|pose| pose.turn.0 != 0.)
    }
}

impl fmt::Debug for LoopMotion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoopMotion")
            .field("round", &self.0.round)
            .finish_non_exhaustive()
    }
}

impl PartialEq for LoopMotion {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What moves the hitboxes that are prepainted now ([`Window::prepaint_moving`](crate::Window::prepaint_moving)).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Carried {
    pub(crate) motion: LoopMotion,
    /// What it is scaled about, in the window, and how large it is there.
    pub(crate) origin: Point<Pixels>,
    pub(crate) size: Size<Pixels>,
    /// What moves that.
    pub(crate) around: Option<Rc<Carried>>,
}

impl Carried {
    /// How much it is scaled now, across and down, and how far it is from there: where a point of it is, is `scale` times it
    /// and that.
    fn stands(&self) -> (Point<f32>, Point<Pixels>) {
        let pose = self.motion.shown();
        let along = |origin: Pixels, side: Pixels, shift: f32, share: f32, scale: f32| {
            origin - origin * scale + Pixels(shift) + side * share
        };
        let (origin, size) = (self.origin, self.size);
        let by = point(
            along(
                origin.x,
                size.width,
                pose.shift.x,
                pose.share.x,
                pose.scale.x,
            ),
            along(
                origin.y,
                size.height,
                pose.shift.y,
                pose.share.y,
                pose.scale.y,
            ),
        );
        (pose.scale, by)
    }

    /// The point that is shown at `at`.
    pub(crate) fn unmap(&self, at: Point<Pixels>) -> Point<Pixels> {
        let at = (self.around.as_ref()).map_or(at, |around| around.unmap(at));
        let (scale, by) = self.stands();
        let back = |at: Pixels, by: Pixels, scale: f32| match scale {
            0. => at,
            scale => (at - by) / scale,
        };
        point(back(at.x, by.x, scale.x), back(at.y, by.y, scale.y))
    }

    /// Where the window shows what fills `bounds` as it rests.
    #[cfg(any(test, feature = "test-support"))]
    fn map(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let (scale, by) = self.stands();
        let Bounds { origin, size } = bounds;
        let shown = Bounds {
            origin: by + point(origin.x * scale.x, origin.y * scale.y),
            size: crate::size(size.width * scale.x, size.height * scale.y),
        };
        (self.around.as_ref()).map_or(shown, |around| around.map(shown))
    }

    /// Whether what it moves ends, and what moves that, where it would be with nothing to move it.
    pub(crate) fn ends_at_rest(&self) -> bool {
        std::iter::successors(Some(self), |one| one.around.as_deref())
            .all(|one| one.motion.ends_at_rest())
    }

    /// What is moved by `carried` once `ended` moves nothing any more.
    pub(crate) fn without(carried: Option<&Rc<Self>>, ended: &Rc<Self>) -> Option<Rc<Self>> {
        let one = carried?;
        if Rc::ptr_eq(one, ended) {
            return None;
        }
        let around = Self::without(one.around.as_ref(), ended);
        match around == one.around {
            true => Some(one.clone()),
            false => Some(Rc::new(Self {
                around,
                ..Self::clone(one)
            })),
        }
    }

    /// Each that moves it still, the innermost first.
    pub(crate) fn going(&self) -> impl Iterator<Item = &LoopMotion> {
        std::iter::successors(Some(self), |one| one.around.as_deref())
            .map(|one| &one.motion)
            .filter(|motion| motion.goes())
    }
}

/// What the scene moves once, for who reads a window as a person sees it ([`Window::carrying`](crate::Window::carrying)).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct Carrying(pub(crate) Rc<Carried>);

#[cfg(any(test, feature = "test-support"))]
impl Carrying {
    /// Where the window shows what fills `bounds` as it rests: that, once it is over.
    pub fn shows(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        self.0.map(bounds)
    }

    /// How opaque the window shows it, of what it is painted at.
    pub fn opacity(&self) -> f32 {
        std::iter::successors(Some(&*self.0), |one| one.around.as_deref())
            .map(|one| one.motion.shown().opacity)
            .product()
    }
}

/// A loop as it was painted: its box and what clips it, in device pixels.
#[derive(Clone, Debug)]
pub(crate) struct PaintedLoop {
    pub(crate) motion: LoopMotion,
    pub(crate) bounds: Bounds<ScaledPixels>,
    pub(crate) origin: Point<ScaledPixels>,
    /// Device pixels to a px.
    pub(crate) scale: f32,
    /// What it paints says only what clips within it, which moves with it: this is added where it has been moved to.
    pub(crate) mask: Bounds<ScaledPixels>,
    /// The same but for what of it shows where it is drawn past that, to be put elsewhere
    /// ([`Scene::replay_moved`](crate::Scene::replay_moved)).
    pub(crate) loose: Bounds<ScaledPixels>,
    /// The round corners around what shows of it there, which stay where they are as it is put elsewhere.
    pub(crate) corners: Option<Rc<Rounding>>,
}

impl PaintedLoop {
    /// The same `by` from where it was, cut to `cut`.
    pub(crate) fn moved(&self, by: Point<ScaledPixels>, cut: Bounds<ScaledPixels>) -> Self {
        let loose = self.loose + by;
        PaintedLoop {
            motion: self.motion.clone(),
            bounds: self.bounds + by,
            origin: self.origin + by,
            scale: self.scale,
            mask: loose.intersect(&cut),
            loose,
            corners: self.corners.clone(),
        }
    }
}

/// One in a scene.
pub(crate) struct SceneLoop {
    pub(crate) place: PaintedLoop,
    pub(crate) motion: LoopMotion,
    /// The loop it is in, and the outermost.
    pub(crate) parent: Option<usize>,
    pub(crate) root: usize,
    /// Of the outermost: whether the scene can move all that is in it.
    pub(crate) moves: bool,
    /// How many primitives are in it.
    pub(crate) painted: usize,
    /// Whether the group it is in fades it, as one ([`Scene::start_moving`](crate::Scene::start_moving)).
    pub(crate) as_one: bool,
}

/// What a loop painted, as it rests, and where it is among the scene's own of its kind.
#[derive(Clone)]
pub(crate) struct Looped {
    pub(crate) primitive: Primitive,
    /// The innermost loop it is in.
    pub(crate) within: usize,
    /// The strip of each fade it is seen through.
    pub(crate) cuts: SmallVec<[Cut; 1]>,
    /// The round corners it is clipped to.
    pub(crate) clip: Option<RoundedClip>,
    pub(crate) index: usize,
}

/// A box that cuts what is painted, in the innermost of the outermost `depth` loops.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cut {
    pub(crate) depth: usize,
    pub(crate) bounds: Bounds<ScaledPixels>,
}

/// Where a pose puts what was painted.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    scale: Point<f32>,
    shift: Point<f32>,
    matrix: TransformationMatrix,
    opacity: f32,
    /// How far on its way that is.
    passed: f32,
}

impl SceneLoop {
    pub(crate) fn at(&self, now: Instant) -> Placed {
        let mut pose = self.motion.at(now);
        if self.as_one && pose.opacity > 0. {
            pose.opacity = 1.;
        }
        Placed {
            passed: self.motion.progress(now),
            ..self.place.placed(&pose)
        }
    }

    /// Whether the scene can move it.
    pub(crate) fn takes(&self, primitive: &Primitive) -> bool {
        match primitive {
            Primitive::MonochromeSprite(_) | Primitive::SubpixelSprite(_) => true,
            Primitive::Quad(_)
            | Primitive::Shadow(_)
            | Primitive::Underline(_)
            | Primitive::PolychromeSprite(_) => !self.motion.turns(),
            // As opaque as it is by then, where it stands.
            Primitive::Path(_) => self.motion.stands(),
            _ => false,
        }
    }
}

impl PaintedLoop {
    fn placed(&self, pose: &LoopPose) -> Placed {
        let along =
            |shift: f32, share: f32, side: ScaledPixels| shift * self.scale + share * side.0;
        let moved = point(
            along(pose.shift.x, pose.share.x, self.bounds.size.width),
            along(pose.shift.y, pose.share.y, self.bounds.size.height),
        );
        let (x, y) = (self.origin.x.0, self.origin.y.0);
        let shift = point(
            moved.x + x * (1. - pose.scale.x),
            moved.y + y * (1. - pose.scale.y),
        );
        let (sin, cos) = pose.turn.0.sin_cos();
        let (across, down) = (pose.scale.x, pose.scale.y);
        let [xx, xy, yx, yy] = [cos * across, -sin * down, sin * across, cos * down];
        Placed {
            scale: pose.scale,
            shift,
            matrix: TransformationMatrix {
                rotation_scale: [[xx, xy], [yx, yy]],
                translation: [moved.x + x - xx * x - xy * y, moved.y + y - yx * x - yy * y],
            },
            opacity: pose.opacity,
            passed: 1.,
        }
    }
}

/// The loops `looped` is in, the innermost first.
fn around<'a>(
    loops: &'a [SceneLoop],
    looped: &Looped,
) -> impl Iterator<Item = (usize, &'a SceneLoop)> {
    std::iter::successors(Some(looped.within), |one| loops[*one].parent)
        .map(|one| (one, &loops[one]))
}

/// `bounds` within the strips of the fades at `depth`.
fn within(looped: &Looped, depth: usize, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    let cuts = looped.cuts.iter().filter(|cut| cut.depth == depth);
    cuts.fold(bounds, |bounds, cut| bounds.intersect(&cut.bounds))
}

/// All that `looped` covers over its loops' rounds, in the outermost `down_to` of them, within what clips them: what its
/// place among what is drawn is found by, so nothing it passes over is drawn as if it weren't there, and what is out of
/// sight now can come in.
pub(crate) fn covered(
    loops: &[SceneLoop],
    looped: &Looped,
    down_to: usize,
) -> Bounds<ScaledPixels> {
    let mut depth = around(loops, looped).count();
    let mut bounds = within(looped, depth, looped.primitive.clipped_bounds());
    for (_, one) in around(loops, looped) {
        if depth <= down_to || bounds.is_empty() {
            break;
        }
        let mut poses = one.motion.0.reaches.iter().map(|pose| {
            let placed = one.place.placed(pose);
            placed.matrix.transform_bounds(bounds)
        });
        let first = poses.next().unwrap_or(bounds);
        let all = poses.fold(first, |all, bounds| all.union(&bounds));
        depth -= 1;
        bounds = within(looped, depth, all.intersect(&one.place.mask));
    }
    bounds
}

/// `looped` where `poses` have it, one for each of `loops`; as it rests with none.
pub(crate) fn posed(loops: &[SceneLoop], poses: &[Placed], looped: &Looped) -> Primitive {
    // One that doesn't show costs nothing to draw.
    let hidden = |(index, one): (usize, &SceneLoop)| match poses.get(index) {
        Some(placed) => placed.opacity <= 0.,
        None => one.motion.0.hidden,
    };
    if around(loops, looped).any(hidden) {
        return looped.primitive.clone().cut(Bounds::default());
    }
    let mut depth = around(loops, looped).count();
    let mut primitive = looped.primitive.clone();
    let mut mask = within(looped, depth, primitive.content_mask().bounds);
    let mut clip = looped.clip;
    for (index, one) in around(loops, looped) {
        if let Some(placed) = poses.get(index) {
            primitive = one.motion.ink(placed.pose(primitive), placed.passed);
            mask = placed.matrix.transform_bounds(mask);
            // A round clip painted in this loop goes with it.
            if let Some(clip) = clip.as_mut().filter(|clip| clip.depth >= depth) {
                clip.rounding = placed.rounding(clip.rounding);
            }
        }
        depth -= 1;
        mask = within(looped, depth, mask.intersect(&one.place.mask));
    }
    if let Some(clip) = clip {
        primitive.round(clip.rounding);
    }
    primitive.cut(mask)
}

/// [`posed`], cut by the round corners around what shows of the loop too.
pub(crate) fn shown(loops: &[SceneLoop], poses: &[Placed], looped: &Looped) -> Primitive {
    let corners = loops[looped.within].place.corners.as_deref();
    posed(loops, poses, looped).within_corners(corners)
}

impl Placed {
    fn rounding(&self, rounding: Rounding) -> Rounding {
        let scale = self.scale.x.min(self.scale.y);
        Rounding {
            bounds: self.bounds(rounding.bounds),
            corner_radii: rounding.corner_radii.map(|radius| *radius * scale),
        }
    }

    fn bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(
                ScaledPixels(bounds.origin.x.0 * self.scale.x + self.shift.x),
                ScaledPixels(bounds.origin.y.0 * self.scale.y + self.shift.y),
            ),
            size: Size {
                width: bounds.size.width * self.scale.x,
                height: bounds.size.height * self.scale.y,
            },
        }
    }

    /// `primitive` moved and faded; its clip is the caller's.
    fn pose(&self, primitive: Primitive) -> Primitive {
        let scale = self.scale.x.min(self.scale.y);
        let primitive = match primitive {
            Primitive::Quad(mut quad) => {
                quad.bounds = self.bounds(quad.bounds);
                quad.corner_radii = quad.corner_radii.map(|radius| *radius * scale);
                quad.border_widths = quad.border_widths.map(|width| *width * scale);
                Primitive::Quad(quad)
            }
            Primitive::Shadow(mut shadow) => {
                shadow.bounds = self.bounds(shadow.bounds);
                shadow.shape_bounds = self.bounds(shadow.shape_bounds);
                shadow.element_bounds = self.bounds(shadow.element_bounds);
                shadow.corner_radii = shadow.corner_radii.map(|radius| *radius * scale);
                shadow.shape_corner_radii = shadow.shape_corner_radii.map(|radius| *radius * scale);
                shadow.blur_radius = shadow.blur_radius * scale;
                Primitive::Shadow(shadow)
            }
            Primitive::Underline(mut underline) => {
                underline.bounds = self.bounds(underline.bounds);
                underline.thickness = underline.thickness * scale;
                Primitive::Underline(underline)
            }
            Primitive::MonochromeSprite(mut sprite) => {
                sprite.transformation = self.matrix.compose(sprite.transformation);
                Primitive::MonochromeSprite(sprite)
            }
            Primitive::SubpixelSprite(mut sprite) => {
                sprite.transformation = self.matrix.compose(sprite.transformation);
                Primitive::SubpixelSprite(sprite)
            }
            Primitive::PolychromeSprite(mut sprite) => {
                sprite.bounds = self.bounds(sprite.bounds);
                sprite.corner_radii = sprite.corner_radii.map(|radius| *radius * scale);
                Primitive::PolychromeSprite(sprite)
            }
            other => other,
        };
        primitive.dimmed(self.opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, Window, canvas, div, fill, px, rgb, size,
    };

    /// What something reaches by a few of its poses is what it does by all of them, and as many are left as that takes.
    #[test]
    fn what_moves_reaches_no_further_than_by_the_poses_kept() {
        type Pose = fn(f32) -> LoopPose;
        let pose = |shift: Point<f32>, scale: f32, turn: f32| LoopPose {
            shift,
            scale: point(scale, scale),
            turn: Radians(turn),
            ..LoopPose::default()
        };
        let rises: Pose = |at| LoopPose {
            shift: point(0., 12. * (1. - at * at)),
            opacity: at,
            ..LoopPose::default()
        };
        let pops: Pose = |at| LoopPose {
            shift: point(0., -4. * (1. - at * (2. - at))),
            scale: point(0.96 + 0.04 * at * (2. - at), 0.96 + 0.04 * at * (2. - at)),
            ..LoopPose::default()
        };
        let goes_past: Pose = |at| LoopPose {
            share: point((at * 5.).sin(), 0.),
            ..LoopPose::default()
        };
        let pulses: Pose = |at| LoopPose {
            opacity: at,
            ..LoopPose::default()
        };
        let goes_round: Pose = |at| LoopPose {
            shift: point((at * 6.28).sin() * 9., (at * 6.28).cos() * 9.),
            ..LoopPose::default()
        };
        assert_eq!(reaches(&[pose(point(3., 0.), 1., 1.); 9]).len(), 9);
        for (moves, kept) in [
            (rises, 2),
            (pops, 2),
            (goes_past, 2),
            (pulses, 1),
            (goes_round, STEPS + 1),
        ] {
            let poses: Vec<_> = (0..=STEPS)
                .map(|at| moves(at as f32 / STEPS as f32))
                .collect();
            let few = reaches(&poses);
            assert_eq!(few.len(), kept);
            let place = PaintedLoop {
                motion: LoopMotion::new(Duration::from_secs(1), Instant::now(), moves),
                bounds: Bounds::new(point(px(10.), px(20.)), size(px(80.), px(30.))).scale(1.),
                origin: point(ScaledPixels(50.), ScaledPixels(35.)),
                scale: 2.,
                mask: Bounds::default(),
                loose: Bounds::default(),
                corners: None,
            };
            let box_in_it = Bounds::new(point(px(14.), px(22.)), size(px(8.), px(9.))).scale(1.);
            let covers = |poses: &[LoopPose]| {
                let each = poses
                    .iter()
                    .map(|pose| place.placed(pose).matrix.transform_bounds(box_in_it));
                each.reduce(|one, other| one.union(&other)).unwrap()
            };
            let (all, by_few) = (covers(&poses), covers(&few));
            for (one, other) in [
                (all.left(), by_few.left()),
                (all.top(), by_few.top()),
                (all.right(), by_few.right()),
                (all.bottom(), by_few.bottom()),
            ] {
                assert!((one.0 - other.0).abs() < 0.01, "{all:?} {by_few:?}");
            }
        }
    }

    /// A box that moves right by its own width over half a round and rests there for the other half, in a wider box that
    /// clips it; and how many times its view was drawn.
    struct Moving {
        motion: LoopMotion,
        drawn: usize,
        took: Rc<std::cell::Cell<bool>>,
        path: bool,
    }

    impl Render for Moving {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let (motion, took, path) = (self.motion.clone(), self.took.clone(), self.path);
            div().size_full().child(
                div()
                    .id("clip")
                    .w(px(100.))
                    .h(px(10.))
                    .overflow_hidden()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                let origin = bounds.center();
                                let took = &took;
                                took.set(window.paint_looped(&motion, bounds, origin, |window| {
                                    window.paint_quad(fill(bounds, rgb(0xff0000)));
                                    if path {
                                        let mut path = crate::PathBuilder::fill();
                                        path.move_to(bounds.origin);
                                        path.line_to(bounds.top_right());
                                        path.line_to(bounds.bottom_right());
                                        window.paint_path(path.build().unwrap(), rgb(0x00ff00));
                                    }
                                }));
                            },
                        )
                        .w(px(40.))
                        .h(px(10.)),
                    ),
            )
        }
    }

    fn halves(at: f32) -> LoopPose {
        LoopPose {
            share: point((at * 2.).min(1.) * 2., 0.),
            opacity: 1. - (at * 2.).min(1.) / 2.,
            ..LoopPose::default()
        }
    }

    /// Held at rest by the path in it.
    #[crate::test]
    fn at_rest_only_the_first_in_turn_shows(cx: &mut TestAppContext) {
        let start = cx.executor().now();
        for (hidden, shows) in [(false, true), (true, false)] {
            let motion = LoopMotion::new(Duration::from_secs(1), start, halves);
            let motion = match hidden {
                true => motion.hidden_at_rest(),
                false => motion,
            };
            let window = cx.add_window(|_, _| Moving {
                motion,
                drawn: 0,
                took: Rc::default(),
                path: true,
            });
            cx.run_until_parked();
            let red: Hsla = rgb(0xff0000).into();
            let shown = window.update(cx, |_, window, _| {
                let mut quads = window.rendered_frame.scene.quads.iter();
                quads.any(|quad| {
                    let ink = quad.background.as_solid();
                    ink.is_some_and(|it| it.h == red.h && it.s > 0.9)
                        && !quad.bounds.intersect(&quad.content_mask.bounds).is_empty()
                })
            });
            assert_eq!(shown.unwrap(), shows);
        }
    }

    #[crate::test]
    fn moves_without_its_view_drawn_again(cx: &mut TestAppContext) {
        let start = cx.executor().now();
        let took = Rc::new(std::cell::Cell::new(false));
        let motion = LoopMotion::new(Duration::from_secs(1), start, halves);
        let window = {
            let took = took.clone();
            cx.add_window(|_, _| Moving {
                motion,
                drawn: 0,
                took,
                path: false,
            })
        };
        cx.run_until_parked();
        assert!(took.get());
        let quad = |cx: &mut TestAppContext| {
            window
                .update(cx, |moving, window, cx| {
                    let interval = window.advance_scene(cx);
                    let quads = &window.rendered_frame.scene.quads;
                    let red: Hsla = rgb(0xff0000).into();
                    let quad = quads
                        .iter()
                        .find(|quad| {
                            quad.background
                                .as_solid()
                                .is_some_and(|it| it.h == red.h && it.s > 0.9)
                        })
                        .expect("the box is painted");
                    let scale = window.scale_factor();
                    (
                        quad.bounds.origin.x.0 / scale,
                        quad.background.as_solid().unwrap().a,
                        interval,
                        moving.drawn,
                    )
                })
                .unwrap()
        };
        let (x, opacity, interval, drawn) = quad(cx);
        assert_eq!((x, opacity, interval), (0., 1., Some(Duration::ZERO)));
        cx.executor().advance_clock(Duration::from_millis(250));
        let (x, opacity, _, now) = quad(cx);
        assert_eq!((x, opacity, now), (40., 0.75, drawn));
        // Past its clip, it is still there to come back, and at rest it needs no frame until its round ends.
        cx.executor().advance_clock(Duration::from_millis(350));
        let (x, opacity, interval, now) = quad(cx);
        assert_eq!((x, opacity, now), (80., 0.5, drawn));
        let rests = interval.unwrap().as_millis();
        assert!((380..=400).contains(&rests), "{rests}");
        cx.executor().advance_clock(Duration::from_millis(500));
        assert!((quad(cx).0 - 16.).abs() < 0.1);
    }

    /// The test's window has no renderer, and gives no picture; its scene is what one would be drawn from.
    #[crate::test]
    fn a_picture_has_it_where_it_is_and_not_at_rest(cx: &mut TestAppContext) {
        let start = cx.executor().now();
        let motion = LoopMotion::new(Duration::from_secs(1), start, halves);
        let window = cx.add_window(|_, _| Moving {
            motion,
            drawn: 0,
            took: Rc::default(),
            path: false,
        });
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(250));
        use crate::AppContext as _;
        let opacity = cx.update_window(window.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let _ = window.render_to_image();
            let red: Hsla = rgb(0xff0000).into();
            let quads = window.rendered_frame.scene.quads.iter();
            let mut inks = quads.filter_map(|quad| quad.background.as_solid());
            inks.find(|ink| ink.h == red.h && ink.s > 0.9)
                .map(|ink| ink.a)
        });
        assert_eq!(opacity.unwrap(), Some(0.75));
    }

    #[crate::test]
    fn says_what_the_scene_cant_move(cx: &mut TestAppContext) {
        let start = cx.executor().now();
        let took = Rc::new(std::cell::Cell::new(true));
        let motion = LoopMotion::new(Duration::from_secs(1), start, halves);
        let window = {
            let took = took.clone();
            cx.add_window(|_, _| Moving {
                motion,
                drawn: 0,
                took,
                path: true,
            })
        };
        cx.run_until_parked();
        assert!(!took.get());
        window
            .update(cx, |_, window, cx| {
                assert_eq!(window.advance_scene(cx), None);
            })
            .unwrap();
    }

    /// Several that start one after another: their view is drawn again once the last is over, not for each.
    #[crate::test]
    fn a_view_is_told_once_of_those_that_end_one_after_another(cx: &mut TestAppContext) {
        struct Rows(Vec<LoopMotion>, Rc<std::cell::Cell<usize>>);
        impl Render for Rows {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.1.set(self.1.get() + 1);
                let motions = self.0.clone();
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        for (at, motion) in motions.iter().enumerate() {
                            let corner = point(px(at as f32 * 30.), px(0.));
                            let bounds = Bounds::new(corner, size(px(20.), px(20.)));
                            window.paint_moving(motion, bounds, bounds.center(), |window| {
                                window.paint_quad(fill(bounds, rgb(0x00ff00)));
                            });
                        }
                    },
                )
                .size_full()
            }
        }
        let start = cx.executor().now();
        let ms = Duration::from_millis;
        let fades = |at: f32| LoopPose {
            opacity: at,
            ..LoopPose::default()
        };
        // Ten, one each 10 ms, of 100 ms; and one of another length, told of by itself.
        let mut motions: Vec<_> = (0..10)
            .map(|at| LoopMotion::once(ms(100), start + ms(at * 10), fades))
            .collect();
        motions.push(LoopMotion::once(ms(50), start, fades));
        let drawn = Rc::<std::cell::Cell<usize>>::default();
        let told = drawn.clone();
        let (_, cx) = cx.add_window_view(|_, _| Rows(motions, told));
        cx.run_until_parked();
        let mut on = |by: u64| {
            drawn.set(0);
            for _ in 0..by / 10 {
                cx.executor().advance_clock(ms(10));
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
            }
            drawn.get()
        };
        assert_eq!(on(90), 1, "the short one has ended");
        assert_eq!(on(90), 0, "the last of the rest hasn't");
        assert_eq!(on(60), 1, "it has");
    }

    /// Views whose letters have all come to their ink in one frame are drawn again at rest in as many.
    #[crate::test]
    fn views_whose_inks_are_over_at_once_are_told_one_in_a_frame(cx: &mut TestAppContext) {
        use crate::{AppContext as _, Entity};
        struct Line(LoopMotion, Rc<std::cell::Cell<usize>>);
        impl Render for Line {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.1.set(self.1.get() + 1);
                let motion = self.0.clone();
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        window.paint_moving(&motion, bounds, bounds.center(), |window| {
                            window.paint_quad(fill(bounds, rgb(0x00ff00)));
                        });
                    },
                )
                .size(px(20.))
            }
        }
        struct Lines(Vec<Entity<Line>>);
        impl Render for Lines {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().children(self.0.iter().map(|line| line.clone().kept()))
            }
        }
        let start = cx.executor().now();
        let drawn = Rc::<std::cell::Cell<usize>>::default();
        let told = drawn.clone();
        let (_, cx) = cx.add_window_view(|_, cx| {
            let line = |_| {
                let motion =
                    LoopMotion::once(Duration::from_millis(100), start, |_| LoopPose::default());
                cx.new(|_| Line(motion.inked(|own, _| own), told.clone()))
            };
            Lines((0..3).map(line).collect())
        });
        cx.run_until_parked();
        let each: Vec<_> = (0..16)
            .map(|_| {
                drawn.set(0);
                cx.executor().advance_clock(Duration::from_millis(10));
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
                drawn.get()
            })
            .collect();
        assert_eq!(each.iter().sum::<usize>(), 3, "{each:?}");
        assert_eq!(each.iter().max(), Some(&1), "{each:?}");
    }

    /// A small box with round corners is one thing painted, so nothing of what is under it is kept as it fades and grows:
    /// a grid of them, each with a copy of its own, had the graphics card start a frame over hundreds of times.
    #[crate::test]
    fn small_round_boxes_fade_as_they_grow_with_no_copy_of_what_is_under_them(
        cx: &mut TestAppContext,
    ) {
        struct Grid(LoopMotion, Rc<std::cell::Cell<bool>>);
        impl Render for Grid {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (motion, took) = (self.0.clone(), self.1.clone());
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        window.paint_quad(fill(
                            Bounds::new(point(px(0.), px(0.)), size(px(100.), px(100.))),
                            rgb(0xeeeeee),
                        ));
                        for at in [0., 13., 26.] {
                            let bounds = Bounds::new(point(px(at), px(0.)), size(px(10.), px(10.)));
                            let moved =
                                window.paint_moving(&motion, bounds, bounds.center(), |window| {
                                    window.paint_quad(
                                        fill(bounds, rgb(0x00ff00)).corner_radii(px(3.)),
                                    );
                                });
                            took.set(took.get() && moved);
                        }
                    },
                )
                .size_full()
            }
        }
        let start = cx.executor().now();
        let took = Rc::new(std::cell::Cell::new(true));
        let motion = LoopMotion::once(Duration::from_secs(1), start, |at| LoopPose {
            opacity: at,
            scale: point(0.4 + 0.6 * at, 0.4 + 0.6 * at),
            ..LoopPose::default()
        });
        let window = cx.add_window(|_, _| Grid(motion, took.clone()));
        cx.run_until_parked();
        assert!(took.get());
        cx.executor().advance_clock(Duration::from_millis(500));
        window
            .update(cx, |_, window, cx| {
                window.advance_scene(cx);
                let scene = &window.rendered_frame.scene;
                assert_eq!(scene.backdrops.len(), 0);
                let green: Hsla = rgb(0x00ff00).into();
                let boxes: Vec<_> = (scene.quads.iter())
                    .filter_map(|quad| quad.background.as_solid())
                    .filter(|ink| ink.h == green.h)
                    .map(|ink| ink.a)
                    .collect();
                assert_eq!(boxes, [0.5; 3]);
            })
            .unwrap();
    }

    /// What only fades can hold a shape, as a scrollbar's arrow, which is as opaque as the rest of it by then; and another
    /// shape, drawn over more and so after it, though painted before, is left as it is.
    #[crate::test]
    fn the_scene_fades_a_shape(cx: &mut TestAppContext) {
        struct Shapes(LoopMotion, Rc<std::cell::Cell<bool>>);
        impl Render for Shapes {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (motion, took) = (self.0.clone(), self.1.clone());
                let shape = |bounds: Bounds<Pixels>, ink: u32, window: &mut Window| {
                    let mut path = crate::PathBuilder::fill();
                    path.move_to(bounds.origin);
                    path.line_to(bounds.top_right());
                    path.line_to(bounds.bottom_right());
                    window.paint_path(path.build().unwrap(), rgb(ink));
                };
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let at = |y| Bounds::new(point(px(0.), px(y)), size(px(20.), px(20.)));
                        // One over a box over one: it is drawn after both, and after the one that fades.
                        shape(at(0.), 0xff0000, window);
                        window.paint_quad(fill(at(0.), rgb(0x111111)));
                        shape(at(0.), 0xff0000, window);
                        took.set(window.paint_looped(
                            &motion,
                            at(50.),
                            at(50.).center(),
                            |window| {
                                shape(at(50.), 0x00ff00, window);
                            },
                        ));
                    },
                )
                .size_full()
            }
        }
        let start = cx.executor().now();
        let took = Rc::new(std::cell::Cell::new(false));
        let motion = LoopMotion::new(Duration::from_secs(1), start, |at| LoopPose {
            opacity: at,
            ..LoopPose::default()
        });
        let window = cx.add_window(|_, _| Shapes(motion, took.clone()));
        cx.run_until_parked();
        assert!(took.get());
        cx.executor().advance_clock(Duration::from_millis(250));
        window
            .update(cx, |_, window, cx| {
                window.advance_scene(cx);
                let paths = window.rendered_frame.scene.paths.iter();
                let mut drawn: Vec<_> = paths
                    .map(|path| {
                        (
                            path.paint.bounds.origin.y.0,
                            path.paint.color.as_solid().unwrap().a,
                        )
                    })
                    .collect();
                drawn.sort_by(|one, other| one.0.total_cmp(&other.0));
                assert_eq!(
                    drawn.iter().map(|it| it.1).collect::<Vec<_>>(),
                    [1., 1., 0.25]
                );
                assert!(drawn[1].0 < drawn[2].0, "each where it was");
            })
            .unwrap();
    }

    /// The ink of what is painted in it eases from another to its own with nothing drawn, and stands there.
    #[crate::test]
    fn the_scene_eases_an_ink(cx: &mut TestAppContext) {
        struct Inks(LoopMotion, Rc<std::cell::Cell<usize>>);
        impl Render for Inks {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.1.set(self.1.get() + 1);
                let motion = self.0.clone();
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        window.paint_moving(&motion, bounds, bounds.origin, |window| {
                            window.paint_quad(fill(bounds, rgb(0x0000ff)));
                            let style = crate::UnderlineStyle {
                                thickness: px(1.),
                                color: Some(Hsla::from(rgb(0xffffff)).opacity(0.5)),
                                ..Default::default()
                            };
                            window.paint_underline(bounds.origin, px(20.), &style);
                        });
                    },
                )
                .size(px(20.))
            }
        }
        let start = cx.executor().now();
        let motion =
            LoopMotion::once(LASTS, start, |_| LoopPose::default()).inked(|own, passed| Hsla {
                l: own.l * passed,
                ..own
            });
        let drawn = Rc::<std::cell::Cell<usize>>::default();
        let window = cx.add_window(|_, _| Inks(motion, drawn.clone()));
        cx.run_until_parked();
        let ink = |cx: &mut TestAppContext| {
            window
                .update(cx, |_, window, cx| {
                    window.advance_scene(cx);
                    let scene = &window.rendered_frame.scene;
                    let blue = scene
                        .quads
                        .iter()
                        .filter_map(|quad| quad.background.as_solid());
                    assert!(blue.into_iter().any(|ink| ink == rgb(0x0000ff).into()));
                    let line = scene.underlines[0].color;
                    (line.l, line.a)
                })
                .unwrap()
        };
        let before = drawn.get();
        assert_eq!(ink(cx), (0., 0.5));
        for (at, light) in [(50, 0.25), (100, 0.5), (150, 0.75)] {
            cx.executor().advance_clock(Duration::from_millis(50));
            let (now, opaque) = ink(cx);
            assert!((now - light).abs() < 0.01 && opaque == 0.5, "{now} at {at}");
        }
        assert_eq!(drawn.get(), before, "nothing is drawn for it");
        cx.executor().advance_clock(Duration::from_millis(60));
        assert_eq!(ink(cx), (1., 0.5));
    }

    /// A panel that opens over a page, by the scene or drawn anew for each frame: what it is on, a box in it that is over it,
    /// and what is pressed. `path`: with something in it the scene can't move.
    struct Opens {
        motion: LoopMotion,
        by_scene: bool,
        path: bool,
        drawn: usize,
        pressed: Rc<std::cell::RefCell<Vec<Point<Pixels>>>>,
    }

    const LASTS: Duration = Duration::from_millis(200);

    fn grows(at: f32) -> LoopPose {
        LoopPose {
            scale: point(0.5 + at / 2., 0.5 + at / 2.),
            opacity: at,
            ..LoopPose::default()
        }
    }

    impl Render for Opens {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let now = cx.background_executor().now();
            let by_scene = self.by_scene && !self.motion.is_settled() && !self.motion.is_over(now);
            if !by_scene && !self.motion.is_over(now) {
                window.request_animation_frame();
            }
            let (motion, path, pressed) = (self.motion.clone(), self.path, self.pressed.clone());
            let before = motion.clone();
            let panel = canvas(
                move |bounds, window, _| {
                    let hit = |window: &mut Window| {
                        window.insert_hitbox(bounds, crate::HitboxBehavior::Normal)
                    };
                    let origin = bounds.origin;
                    match by_scene {
                        true => window.prepaint_moving(&before, bounds, origin, hit),
                        false => window.with_paint_scale(before.at(now).scale.x, origin, hit),
                    }
                },
                move |bounds, hitbox, window, _| {
                    let origin = bounds.origin;
                    let paint = |window: &mut Window| {
                        window.paint_quad(fill(bounds, rgb(0xff0000)));
                        let inner =
                            Bounds::new(origin + point(px(10.), px(10.)), size(px(40.), px(20.)));
                        window.paint_quad(fill(inner, rgb(0x0000ff)));
                        if path {
                            let mut path = crate::PathBuilder::fill();
                            path.move_to(bounds.origin);
                            path.line_to(bounds.top_right());
                            path.line_to(bounds.bottom_right());
                            window.paint_path(path.build().unwrap(), rgb(0x00ff00));
                        }
                    };
                    if by_scene {
                        window.paint_moving(&motion, bounds, origin, paint);
                    } else {
                        let pose = motion.at(now);
                        window.with_paint_scale(pose.scale.x, origin, |window| {
                            window.with_element_opacity(Some(pose.opacity), paint)
                        });
                    }
                    window.on_mouse_event(
                        move |event: &crate::MouseDownEvent, phase, window, _| {
                            if phase == crate::DispatchPhase::Bubble && hitbox.is_hovered(window) {
                                pressed.borrow_mut().push(event.position);
                            }
                        },
                    );
                },
            );
            div()
                .size_full()
                .bg(rgb(0xffffff))
                .child(div().w(px(30.)).h(px(200.)).absolute().bg(rgb(0x00ffff)))
                .child(panel.absolute().top_0().left_0().w(px(100.)).h(px(100.)))
        }
    }

    fn opens(by_scene: bool, path: bool, cx: &mut TestAppContext) -> crate::WindowHandle<Opens> {
        let motion = LoopMotion::once(LASTS, cx.executor().now(), grows);
        let window = cx.add_window(|_, _| Opens {
            motion,
            by_scene,
            path,
            drawn: 0,
            pressed: Rc::default(),
        });
        cx.run_until_parked();
        window
    }

    /// Each colour's boxes as they show, taken together, for drawn anew one between pixels is drawn in parts; and how opaque
    /// what is under the panel is laid back over it.
    fn shown(window: crate::WindowHandle<Opens>, cx: &mut TestAppContext) -> Vec<[f32; 5]> {
        let update = |_: &mut Opens, window: &mut Window, cx: &mut Context<Opens>| {
            window.advance_scene(cx);
            let scene = &window.rendered_frame.scene;
            let mut all: Vec<(Hsla, Bounds<ScaledPixels>)> = Vec::new();
            for quad in &scene.quads {
                let ink = quad.background.as_solid().unwrap_or_default();
                let at = quad.bounds.intersect(&quad.content_mask.bounds);
                match all.iter_mut().find(|(of, _)| *of == ink) {
                    Some((_, whole)) => *whole = whole.union(&at),
                    None => all.push((ink, at)),
                }
            }
            // Drawn at nothing, a panel isn't there at all.
            let boxes = all.into_iter().filter(|(ink, _)| ink.a > 0.);
            let boxes = boxes
                .map(|(ink, at)| [at.left().0, at.top().0, at.right().0, at.bottom().0, ink.a]);
            let strips = scene.strips.iter();
            boxes
                .chain(strips.map(|strip| [0., 0., 0., 0., strip.opacity]))
                .collect()
        };
        window.update(cx, update).unwrap()
    }

    fn frame(window: crate::WindowHandle<Opens>, cx: &mut TestAppContext) {
        window
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
    }

    /// Drawn once, it shows what drawing it anew does, in each frame of its way, and is drawn again only as that is over.
    #[crate::test]
    fn what_moves_once_shows_what_drawing_it_anew_does(cx: &mut TestAppContext) {
        let all = [true, false].map(|by_scene| {
            let window = opens(by_scene, false, cx);
            let before = window.update(cx, |opens, _, _| opens.drawn).unwrap();
            let frames: Vec<_> = (0..20)
                .map(|_| {
                    cx.executor().advance_clock(Duration::from_millis(9));
                    frame(window, cx);
                    shown(window, cx)
                })
                .collect();
            let drawn = window.update(cx, |opens, _, _| opens.drawn).unwrap() - before;
            assert_eq!(drawn, if by_scene { 0 } else { 20 });
            // Shown where it ends, it is drawn once more, and then nothing is.
            for _ in 0..5 {
                cx.executor().advance_clock(Duration::from_millis(9));
                frame(window, cx);
                shown(window, cx);
            }
            let after = window.update(cx, |opens, window, cx| {
                assert_eq!(window.advance_scene(cx), None);
                opens.drawn - before - drawn
            });
            assert!(!by_scene || after.unwrap() == 1);
            assert!(
                window
                    .update(cx, |_, window, _| window
                        .rendered_frame
                        .scene
                        .strips
                        .is_empty())
                    .unwrap()
            );
            frames
        });
        let [moved, anew] = all;
        for (at, (moved, anew)) in moved.iter().zip(&anew).enumerate() {
            assert_eq!(moved.len(), anew.len(), "frame {at}: {moved:?}\n{anew:?}");
            for (moved, anew) in moved.iter().zip(anew) {
                let apart = |side: usize| (moved[side] - anew[side]).abs();
                // A box drawn anew says the whole pixels it comes to.
                let same = (0..4).all(|side| apart(side) <= 1.) && apart(4) < 0.01;
                assert!(same, "frame {at}: {moved:?}\n{anew:?}");
            }
        }
    }

    /// What is moved by shares of its box, as `translate(-50%, 0)` does while it grows, is pressed where it shows too.
    #[test]
    fn what_a_share_of_its_box_moves_is_pressed_where_it_shows() {
        let start = Instant::now();
        let motion = LoopMotion::once(LASTS, start, |at| LoopPose {
            share: point(-0.5, 0.),
            shift: point(0., 6.),
            ..grows(at)
        });
        let carried = Carried {
            motion: motion.clone(),
            origin: point(px(200.), px(50.)),
            size: size(px(100.), px(40.)),
            around: None,
        };
        // Half way, three quarters as large about there, half its width to the left and 6 px down.
        motion.shows(start + LASTS / 2);
        let rests = Bounds::new(point(px(200.), px(50.)), size(px(100.), px(40.)));
        let shows = Bounds::new(point(px(150.), px(56.)), size(px(75.), px(30.)));
        assert_eq!(carried.map(rests), shows);
        assert_eq!(carried.unmap(shows.origin), rests.origin);
        assert_eq!(carried.unmap(shows.bottom_right()), rests.bottom_right());
    }

    /// Pressed on its way, it is where it shows that counts, and it goes on from there drawn anew.
    #[crate::test]
    fn what_moves_once_is_pressed_where_it_shows(cx: &mut TestAppContext) {
        use crate::AppContext as _;
        let press = |window: crate::WindowHandle<Opens>, at: f32, cx: &mut TestAppContext| {
            let down = crate::MouseDownEvent {
                button: crate::MouseButton::Left,
                position: point(px(at), px(at)),
                click_count: 1,
                ..Default::default()
            };
            let sent = cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(crate::PlatformInput::MouseDown(down), cx);
            });
            sent.unwrap();
            let read = |opens: &mut Opens, _: &mut Window, _: &mut Context<Opens>| {
                (opens.pressed.borrow().len(), opens.motion.is_settled())
            };
            window.update(cx, read).unwrap()
        };
        // Half way it is 75 px wide.
        for (at, hit, settled) in [(70., 1, true), (80., 0, true), (120., 0, false)] {
            let window = opens(true, false, cx);
            cx.executor().advance_clock(LASTS / 2);
            frame(window, cx);
            shown(window, cx);
            assert_eq!(press(window, at, cx), (hit, settled), "pressed at {at}");
            let before = shown(window, cx);
            assert!(before.iter().any(|quad| quad[2] == 150.), "{before:?}");
        }
        // Over, nothing has to be settled.
        let window = opens(true, false, cx);
        cx.executor().advance_clock(LASTS);
        frame(window, cx);
        shown(window, cx);
        assert_eq!(press(window, 95., cx), (1, false));
    }

    /// What the scene can't move is said to be, and doesn't show whole as it starts.
    #[crate::test]
    fn what_cant_be_moved_once_is_only_faded(cx: &mut TestAppContext) {
        let window = opens(true, true, cx);
        let strips: Vec<_> = (shown(window, cx).into_iter())
            .filter(|quad| quad[2] == 0.)
            .collect();
        assert_eq!(strips, [[0., 0., 0., 0., 1.]]);
    }

    #[test]
    fn a_turned_pose_turns_about_its_origin() {
        let painted = PaintedLoop {
            motion: LoopMotion::new(Duration::from_secs(1), Instant::now(), |at| LoopPose {
                turn: Radians(at * std::f32::consts::TAU),
                ..LoopPose::default()
            }),
            bounds: Bounds::new(
                point(ScaledPixels(10.), ScaledPixels(10.)),
                size(ScaledPixels(20.), ScaledPixels(20.)),
            ),
            origin: point(ScaledPixels(20.), ScaledPixels(20.)),
            scale: 1.,
            mask: Bounds::default(),
            loose: Bounds::default(),
            corners: None,
        };
        let quarter = painted.placed(&LoopPose {
            turn: Radians(std::f32::consts::FRAC_PI_2),
            ..LoopPose::default()
        });
        // The top left corner goes to the top right.
        let at = quarter.matrix.apply(point(px(10.), px(10.)));
        assert!((at.x - px(30.)).abs() < px(0.01) && (at.y - px(10.)).abs() < px(0.01));
        assert!(painted.motion.turns());
    }
}
