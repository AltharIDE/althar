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

use std::{fmt, rc::Rc, time::Duration};

use smallvec::SmallVec;

use gpui_scheduler::Instant;

use crate::{
    Bounds, Point, Primitive, Radians, RoundedClip, Rounding, ScaledPixels, Size,
    TransformationMatrix, point,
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
    /// Whether nothing of it shows while it rests.
    hidden: bool,
}

/// A round's poses kept: where it is still and what it covers are read from them.
const STEPS: usize = 64;

impl LoopMotion {
    /// `pose` gives it at each share of a round, from 0 to 1, a round taking `round` from `since`.
    pub fn new(round: Duration, since: Instant, pose: impl Fn(f32) -> LoopPose + 'static) -> Self {
        let poses = (0..=STEPS).map(|step| pose(step as f32 / STEPS as f32));
        Self(Rc::new(Motion {
            round: round.max(Duration::from_millis(1)),
            since,
            every: Duration::ZERO,
            poses: poses.collect(),
            pose: Box::new(pose),
            hidden: false,
        }))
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
        let ran = now.saturating_duration_since(self.0.since).as_nanos() % self.0.round.as_nanos();
        (ran as f64 / self.0.round.as_nanos() as f64) as f32
    }

    /// How it stands at `now`.
    pub fn at(&self, now: Instant) -> LoopPose {
        (self.0.pose)(self.progress(now))
    }

    /// How long it needs no frame from `now`: to the end of a stretch it is still for, or what [`Self::every`] says.
    pub(crate) fn rests(&self, now: Instant) -> Duration {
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
            return self.0.every;
        }
        self.0
            .round
            .mul_f32((end - progress).max(0.))
            .max(self.0.every)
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
}

impl SceneLoop {
    pub(crate) fn at(&self, now: Instant) -> Placed {
        self.place.placed(&self.motion.at(now))
    }

    /// Whether the scene can move it.
    pub(crate) fn takes(&self, primitive: &Primitive) -> bool {
        match primitive {
            Primitive::MonochromeSprite(_) | Primitive::SubpixelSprite(_) => true,
            Primitive::Quad(_)
            | Primitive::Shadow(_)
            | Primitive::Underline(_)
            | Primitive::PolychromeSprite(_) => !self.motion.turns(),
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
        let mut poses = one.motion.0.poses.iter().map(|pose| {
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
            primitive = placed.pose(primitive);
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
        Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, Window, canvas, div, fill, px, rgb, size,
    };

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
