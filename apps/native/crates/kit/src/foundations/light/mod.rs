//! `foundations/Light`: Althar's light, standing at the foot of what holds it: the columns the window opens in
//! (screens/Launch), kept lower, for a screen at rest. It rises once, the middle first, on a spring. Then it drifts:
//! each column rises and settles on a rhythm of its own and brightens and dims on another, leaning a little as it
//! goes, and the whole light sways slowly, as an aurora's curtains do. Told to sink, it lies down from the edges in,
//! from wherever it stood.
//!
//! Each column is drawn once, soft already, and only stretched, moved and faded after, as the web moves only its
//! transform and opacity. The drift rests while the window is behind others, and with motion reduced the light just
//! stands. Decoration: hidden from assistive technology.
//!
//! It fills what holds it, a little wider so its edges are never seen to end; what holds it clips it.

mod columns;

use std::{
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use althar_tokens::{CubicBezier, motion::spring_easing};
use gpui_kit::{
    App, Bounds, Corners, Element, ElementId, Global, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, LoopPose, ParentElement, Pixels, Refineable, RenderImage, RenderOnce,
    Rgba, SharedString, Style, StyleRefinement, Styled, Window, div, point,
    prelude::FluentBuilder as _, px, relative, size,
};

pub use columns::{
    COLUMN_COUNT, COLUMNS, Column, GRAIN, column_svg, grain, jitter, picture, tone_of,
};

use super::{
    kept::{Pictures, most},
    looped::Moving,
    loops,
    picture::Picture,
};
use crate::observe::{Looped, ObservePart as _};
use crate::theme::{ActiveTheme, Appearance, colour};

/// How the light moves once it stands. With motion reduced it is still whatever this says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LightMotion {
    #[default]
    Drift,
    Still,
}

/// How the light moves (`LIGHT`), in ms and shares of a column's height.
pub mod timing {
    /// The middle starts rising at `START`, the edges up to `SPREAD` later, each on a spring of `RESPONSE` and
    /// `DAMPING`.
    pub mod rise {
        pub const START: f64 = 120.;
        pub const SPREAD: f64 = 340.;
        pub const RESPONSE: f64 = 0.9;
        pub const DAMPING: f64 = 0.86;
    }
    /// It lies down over `LENGTH`, the edges first, the middle up to `SPREAD` later.
    pub mod sink {
        pub const LENGTH: f64 = 520.;
        pub const SPREAD: f64 = 160.;
    }
    /// A column rises by `UP` of its height, plus up to `MORE`, over `LENGTH` plus up to `SLOWER`, leaning up to
    /// half of `LEAN` px either way.
    pub mod breathe {
        pub const UP: f64 = 0.22;
        pub const MORE: f64 = 0.25;
        pub const LENGTH: f64 = 4600.;
        pub const SLOWER: f64 = 3600.;
        pub const LEAN: f64 = 70.;
    }
    /// A column dims to `LOW`, plus up to `LOWER`, and back, over `LENGTH` plus up to `SLOWER`.
    pub mod glow {
        pub const LOW: f64 = 0.62;
        pub const LOWER: f64 = 0.14;
        pub const LENGTH: f64 = 5200.;
        pub const SLOWER: f64 = 4000.;
    }
    /// The whole light sways `REACH` % of its width either way over `LENGTH`, from `AFTER` on.
    pub mod sway {
        pub const LENGTH: f64 = 17000.;
        pub const REACH: f64 = 1.6;
        pub const AFTER: f64 = 900.;
    }
}

/// The same small unevenness every time, 0 to 1, for column `i` and a stream `n`.
pub fn vary(i: usize, n: u32) -> f64 {
    let v = (i as f64 * 12.9898 + f64::from(n) * 78.233 + 1.7).sin() * 43758.5453;
    v - v.floor()
}

/// How a column breathes once it stands (`driftOf`'s first): from rest to leaning `lean` px and standing `peak` times
/// as tall at `at` of the way, and back, over `length` ms, from `after` ms after it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breathe {
    pub lean: f64,
    pub peak: f64,
    pub at: f64,
    pub length: f64,
    pub after: f64,
}

/// How a column glows once it stands (`driftOf`'s second): dimming to `low` halfway and back, over `length` ms, from
/// `after` ms after it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub low: f64,
    pub length: f64,
    pub after: f64,
}

/// How a column drifts once it stands: each from rest, on its own beat.
pub fn drift_of(column: &Column) -> (Breathe, Glow) {
    use timing::{breathe, glow};
    let length = breathe::LENGTH + vary(column.i, 4) * breathe::SLOWER;
    // The web writes the lean to a tenth of a px.
    let lean = ((vary(column.i, 2) - 0.5) * breathe::LEAN * 10.).round() / 10.;
    (
        Breathe {
            lean,
            peak: 1. + breathe::UP + vary(column.i, 1) * breathe::MORE,
            at: 0.42 + vary(column.i, 3) * 0.16,
            length,
            after: vary(column.i, 5) * length * 0.6,
        },
        Glow {
            low: glow::LOW + vary(column.i, 6) * glow::LOWER,
            length: glow::LENGTH + vary(column.i, 7) * glow::SLOWER,
            after: vary(column.i, 8) * 3000.,
        },
    )
}

/// What the light gives a story, as `LightProps` names it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightProps {
    #[serde(default = "Light::default_height")]
    pub height: f32,
    #[serde(default)]
    pub motion: LightMotion,
    #[serde(default)]
    pub sink: bool,
}

type Sunk = Rc<dyn Fn(&mut Window, &mut App)>;

/// Althar's light at the foot of what holds it.
#[derive(IntoElement)]
pub struct Light {
    id: ElementId,
    height: f32,
    motion: LightMotion,
    sink: bool,
    stretch: f32,
    on_sunk: Option<Sunk>,
    style: StyleRefinement,
}

impl Light {
    /// `id` keeps where it stands from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Light {
        Light {
            id: id.into(),
            height: Light::default_height(),
            motion: LightMotion::default(),
            sink: false,
            stretch: 1.,
            on_sunk: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn from_props(id: impl Into<ElementId>, props: LightProps) -> Light {
        Light::new(id)
            .height(props.height)
            .motion(props.motion)
            .sink(props.sink)
    }

    fn default_height() -> f32 {
        0.62
    }

    /// How tall it stands against the launch's light, 0 to 1.
    pub fn height(mut self, height: f32) -> Light {
        self.height = height;
        self
    }

    pub fn motion(mut self, motion: LightMotion) -> Light {
        self.motion = motion;
        self
    }

    /// Lie down, from the edges in.
    pub fn sink(mut self, sink: bool) -> Light {
        self.sink = sink;
        self
    }

    /// What holds it is stretched to `stretch` times its own height, as `scaleY` stretches it: its grain, which is
    /// drawn to its height, is stretched with it.
    pub fn stretch(mut self, stretch: f32) -> Light {
        self.stretch = stretch;
        self
    }

    /// It has lain down.
    pub fn on_sunk(mut self, on_sunk: impl Fn(&mut Window, &mut App) + 'static) -> Light {
        self.on_sunk = Some(Rc::new(on_sunk));
        self
    }
}

impl Styled for Light {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How a column stands at a moment: its height as a share of the light's, how far it leans in px, and how bright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub scale: f64,
    pub lean: f64,
    pub opacity: f64,
}

/// What it was told, so a change starts it again, as the web's effect runs again.
#[derive(Clone, Copy, PartialEq)]
struct Told {
    height: f32,
    motion: LightMotion,
    sink: bool,
}

/// Where the light is: when it began to rise, how long its drift has rested, and, told to sink, when and from where.
struct Lit {
    told: Told,
    rose: Instant,
    rested: Duration,
    resting: Option<Instant>,
    sank: Option<Sank>,
    sunk: bool,
}

#[derive(Clone)]
struct Sank {
    at: Instant,
    from: Vec<Pose>,
    swayed: f64,
}

/// The light's motion, worked out from its clocks: `rose` ms since it began to rise, `drifted` ms of drift (the same,
/// less what it rested), with motion reduced (`quick`) or told to stand (`still`).
#[derive(Clone, Copy)]
struct Moment {
    height: f64,
    rose: f64,
    drifted: f64,
    quick: bool,
    still: bool,
}

fn ease_in_out(t: f64) -> f64 {
    f64::from(CubicBezier::new(0.42, 0., 0.58, 1.).sample(t as f32))
}

/// Where an infinite animation of `length` ms, starting `after` ms in, is through its round, eased in and out, or none
/// before it starts.
fn round(t: f64, after: f64, length: f64) -> Option<f64> {
    (t >= after).then(|| ease_in_out(((t - after) % length) / length))
}

/// How far the whole light has swayed `e` of the way through a round, in % of its width.
fn swaying(e: f64) -> f64 {
    use timing::sway::REACH;
    let stops = [0., REACH, -REACH * 0.9, 0.];
    let at = (e * 3.).clamp(0., 3.);
    let from = (at.floor() as usize).min(2);
    stops[from] + (stops[from + 1] - stops[from]) * (at - from as f64)
}

impl Breathe {
    /// How far to its peak it is, `e` of the way through a round: its keyframes run straight between rest and the peak;
    /// only the round as a whole is eased.
    fn along(&self, e: f64) -> f64 {
        match e < self.at {
            true => e / self.at,
            false => 1. - (e - self.at) / (1. - self.at),
        }
    }
}

impl Glow {
    fn opacity(&self, e: f64) -> f64 {
        let along = if e < 0.5 { e * 2. } else { 2. - e * 2. };
        1. + (self.low - 1.) * along
    }
}

impl Moment {
    fn rise_delay(&self, column: &Column) -> f64 {
        match self.quick {
            true => 0.,
            false => timing::rise::START + column.d * timing::rise::SPREAD,
        }
    }

    /// How a column stands, risen (and drifting) and not told to sink.
    fn pose(&self, column: &Column, spring: &Spring) -> Pose {
        let to = column.height * self.height;
        let delay = self.rise_delay(column);
        let length = if self.quick { 1. } else { spring.length };
        let rise = ((self.rose - delay) / length).clamp(0., 1.);
        let mut pose = Pose {
            scale: to * f64::from(spring.easing.sample(rise as f32)),
            lean: 0.,
            opacity: 1.,
        };
        if self.still {
            return pose;
        }
        let stands = delay + spring.length;
        let (breathe, glow) = drift_of(column);
        if let Some(e) = round(self.drifted, stands + breathe.after, breathe.length) {
            let along = breathe.along(e);
            pose.scale = to * (1. + (breathe.peak - 1.) * along);
            pose.lean = breathe.lean * along;
        }
        if let Some(e) = round(self.drifted, stands + glow.after, glow.length) {
            pose.opacity = glow.opacity(e);
        }
        pose
    }

    /// How far the whole light has swayed, in % of its width.
    fn swayed(&self) -> f64 {
        use timing::sway::{AFTER, LENGTH};
        if self.still {
            return 0.;
        }
        let Some(e) = round(self.drifted, AFTER, LENGTH) else {
            return 0.;
        };
        swaying(e)
    }

    /// How a column stands, risen, before it drifts.
    fn at_rest(&self, column: &Column) -> Pose {
        Pose {
            scale: column.height * self.height,
            lean: 0.,
            opacity: 1.,
        }
    }

    /// Whether it has come up.
    fn risen(&self, spring: &Spring) -> bool {
        let length = if self.quick { 1. } else { spring.length };
        COLUMNS
            .iter()
            .all(|column| self.rose >= self.rise_delay(column) + length)
    }
}

/// How each column, and the light, stand while it sinks, `t` ms after it was told to; and whether it has lain down.
fn sinking(sank: &Sank, t: f64, quick: bool) -> (Vec<Pose>, bool) {
    use timing::sink::{LENGTH, SPREAD};
    let easing = CubicBezier::new(0.5, 0., 0.75, 0.);
    let mut down = true;
    let poses = COLUMNS
        .iter()
        .zip(&sank.from)
        .map(|(column, from)| {
            let (delay, length) = match quick {
                true => (0., 1.),
                false => ((1. - column.d) * SPREAD, LENGTH),
            };
            let p = ((t - delay) / length).clamp(0., 1.);
            down &= p >= 1.;
            let e = f64::from(easing.sample(p as f32));
            Pose {
                scale: from.scale * (1. - e),
                lean: from.lean * (1. - e),
                opacity: from.opacity,
            }
        })
        .collect();
    (poses, down)
}

/// The rise's spring, as the web's `springEasing` makes it, and its length in ms.
struct Spring {
    easing: althar_tokens::motion::SpringEasing,
    length: f64,
}

impl Spring {
    fn new() -> Spring {
        let easing = spring_easing(timing::rise::RESPONSE, timing::rise::DAMPING, 48);
        let length = easing.duration.as_secs_f64() * 1000.;
        Spring { easing, length }
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

impl RenderOnce for Light {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now: Instant = cx.background_executor().now();
        let quick = cx.reduce_motion();
        let still = self.motion == LightMotion::Still || quick;
        let told = Told {
            height: self.height,
            motion: self.motion,
            sink: self.sink,
        };
        let spring = Spring::new();
        let lit = window.use_keyed_state((self.id.clone(), "light"), cx, |_, _| Lit {
            told,
            rose: now,
            rested: Duration::ZERO,
            resting: None,
            sank: None,
            sunk: false,
        });
        // The drift rests while the window is behind others, and loops are held at their start while the gallery
        // captures, as the web's capture leaves an infinite animation at its start.
        let active = window.is_window_active();
        let held = loops::held();
        let (moment, sank, sunk_now) = lit.update(cx, |lit, _| {
            match (active, lit.resting) {
                (false, None) => lit.resting = Some(now),
                (true, Some(since)) => {
                    lit.rested += now.saturating_duration_since(since);
                    lit.resting = None;
                }
                _ => {}
            }
            let moment = |lit: &Lit| {
                let rose = ms(now.saturating_duration_since(lit.rose));
                let rested = lit.rested
                    + lit
                        .resting
                        .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
                Moment {
                    height: f64::from(lit.told.height),
                    rose,
                    drifted: if held {
                        0.
                    } else {
                        (rose - ms(rested)).max(0.)
                    },
                    quick,
                    still: lit.told.motion == LightMotion::Still || quick,
                }
            };
            let first = lit.sank.is_none() && told.sink && lit.told == told;
            if lit.told != told || first {
                if told.sink {
                    // From wherever it stood: risen, drifting, or already lying down.
                    let was = moment(lit);
                    let (from, swayed) = match &lit.sank {
                        Some(sank) => (
                            sinking(sank, ms(now.saturating_duration_since(sank.at)), quick).0,
                            sank.swayed,
                        ),
                        None => (
                            COLUMNS
                                .iter()
                                .map(|column| was.pose(column, &spring))
                                .collect(),
                            was.swayed(),
                        ),
                    };
                    lit.sank = Some(Sank {
                        at: now,
                        from,
                        swayed,
                    });
                    lit.sunk = false;
                } else {
                    lit.rose = now;
                    lit.rested = Duration::ZERO;
                    lit.resting = (!active).then_some(now);
                    lit.sank = None;
                }
                lit.told = told;
            }
            let sank = lit.sank.clone();
            let mut sunk_now = false;
            if let Some(sank) = &sank {
                let (_, down) = sinking(sank, ms(now.saturating_duration_since(sank.at)), quick);
                if down && !lit.sunk {
                    lit.sunk = true;
                    sunk_now = true;
                }
            }
            (moment(lit), sank, sunk_now)
        });

        let (poses, swayed, moving) = match &sank {
            Some(sank) => {
                let (poses, down) =
                    sinking(sank, ms(now.saturating_duration_since(sank.at)), quick);
                (poses, sank.swayed, !down)
            }
            None => (
                COLUMNS
                    .iter()
                    .map(|column| moment.pose(column, &spring))
                    .collect(),
                moment.swayed(),
                !moment.risen(&spring) || (!still && !held && active),
            ),
        };
        // Once it stands, all that moves of it is its drift, which the scene moves: nothing round it is drawn again. Rising,
        // sinking, resting and while the gallery captures it, it is drawn as it is.
        let drifting = moving && sank.is_none() && moment.risen(&spring);
        let drift = match drifting {
            true => Drift::of(&self.id, &moment, &spring, now, window, cx),
            false => None,
        };
        if moving && drift.is_none() {
            if drifting {
                crate::observe::never_ends();
                let view = window.current_view();
                crate::observe::on_endless_frame(window, move |_, cx| cx.notify(view));
            } else {
                window.request_animation_frame();
            }
        }
        let (poses, swayed) = match &drift {
            Some(_) => (COLUMNS.iter().map(|one| moment.at_rest(one)).collect(), 0.),
            None => (poses, swayed),
        };
        let (sways, columns) = drift.map_or((None, Vec::new()), |drift| {
            (Some(drift.sways), drift.columns)
        });
        let mut columns = columns.into_iter();
        if sunk_now && let Some(on_sunk) = self.on_sunk.clone() {
            window.defer(cx, move |window, cx| on_sunk(window, cx));
        }

        let theme = cx.theme();
        let dark = theme.appearance == Appearance::Dark;
        let live = hex(colour(theme.tokens.live));
        let strength = 0.9 * theme.tokens.grain_scale();

        let mut light = div()
            .absolute()
            .left(relative(-0.08))
            .right(relative(-0.08))
            .bottom(relative(-0.04))
            .h_full();
        light.style().refine(&self.style);
        let whole = div()
            .relative()
            .size_full()
            .left(relative((swayed / 100.) as f32))
            .children(COLUMNS.iter().zip(poses).map(|(column, pose)| {
                // The picture is wider than the column, by the blur's reach either side.
                let width = column.width * f64::from(picture::WIDTH) / f64::from(picture::COLUMN);
                let column = div()
                    .absolute()
                    .bottom_0()
                    .left(relative(((column.left - width / 2.) / 100.) as f32))
                    .w(relative((width / 100.) as f32))
                    .h(relative(pose.scale as f32))
                    .opacity(pose.opacity as f32)
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .left(px(pose.lean as f32))
                            .child(Picture::canvas(
                                column_svg(column, Some(&live), dark),
                                picture::WIDTH,
                                picture::HEIGHT,
                            ))
                            // `canvas.column`, which the web's motion capture samples rising and leaning: its size is
                            // its own move, whatever holds it.
                            .sized_part("column"),
                    );
                match columns.next() {
                    Some((breathes, glows)) => breathes
                        .draw(glows.draw(column))
                        .origin(point(0.5, 1.))
                        .into_any_element(),
                    None => column.into_any_element(),
                }
            }))
            // Grain only where the light is.
            .child(div().absolute().inset_0().child(Grain {
                strength,
                stretch: self.stretch,
                tall: 0.40,
            }))
            // `.light`, which the web's motion capture samples swaying: it moves of itself, though it is laid out where
            // it has swayed to.
            .looping_part(
                "light",
                Looped {
                    shift: (swayed != 0.).then_some(((swayed / 100.) as f32, 0.)),
                    ..Looped::default()
                },
            );
        light.child(match sways {
            Some(sways) => sways.draw(whole).into_any_element(),
            None => whole.into_any_element(),
        })
    }
}

/// How the scene moves a light that stands: the whole as it sways, and each column as it breathes and as it glows.
struct Drift {
    sways: Moving,
    columns: Vec<(Moving, Moving)>,
}

impl Drift {
    /// From where `moment` has it at `now`; `None` where the scene doesn't move it.
    fn of(
        id: &ElementId,
        moment: &Moment,
        spring: &Spring,
        now: Instant,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Drift> {
        use timing::sway;
        let span = |ms: f64| Duration::from_secs_f64(ms / 1000.);
        let began = now.checked_sub(span(moment.drifted))?;
        // It fills much of the window, soft pictures over each other: where the processor draws them, it drifts in nine steps a
        // second, as all that moves does.
        let every = loops::pace(window);
        let sways = Moving::since(
            (id.clone(), "sways"),
            began + span(sway::AFTER),
            span(sway::LENGTH),
            |at| LoopPose {
                share: point((swaying(ease_in_out(f64::from(at))) / 100.) as f32, 0.),
                ..LoopPose::default()
            },
            window,
            cx,
        )?;
        let mut columns = Vec::new();
        for column in COLUMNS.iter() {
            let stands = moment.rise_delay(column) + spring.length;
            let (breathe, glow) = drift_of(column);
            let of = |what: &str| -> ElementId {
                (
                    id.clone(),
                    SharedString::from(format!("{what}-{}", column.i)),
                )
                    .into()
            };
            let breathes = Moving::since(
                of("breathes"),
                began + span(stands + breathe.after),
                span(breathe.length),
                move |at| {
                    let along = breathe.along(ease_in_out(f64::from(at)));
                    LoopPose {
                        shift: point((breathe.lean * along) as f32, 0.),
                        scale: point(1., (1. + (breathe.peak - 1.) * along) as f32),
                        ..LoopPose::default()
                    }
                },
                window,
                cx,
            )?;
            let glows = Moving::since(
                of("glows"),
                began + span(stands + glow.after),
                span(glow.length),
                move |at| LoopPose {
                    opacity: glow.opacity(ease_in_out(f64::from(at))) as f32,
                    ..LoopPose::default()
                },
                window,
                cx,
            )?;
            columns.push((breathes.every(every), glows.every(every)));
        }
        Some(Drift {
            sways: sways.every(every),
            columns,
        })
    }
}

/// A colour as `#rrggbb`.
fn hex(colour: Hsla) -> String {
    let Rgba { r, g, b, .. } = colour.to_rgb();
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// One frame of a light that something else moves, as the opening does (screens/Launch): how tall each column stands, as
/// a share of its own box, and how far it leans, in px, and how strongly the light and its grain show.
#[derive(IntoElement)]
pub struct LightFrame {
    pub columns: Vec<(f64, f64)>,
    pub strength: f32,
    pub grain: f32,
}

/// How far up its grain reaches, as a share of its box.
const LAUNCH_TALL: f32 = 0.62;

impl LightFrame {
    /// Lets its pictures go, once the opening is over: some megabytes, for what a window shows once. The columns are
    /// [`Light`]'s too, which draws them again where it still stands.
    pub fn let_go(cx: &mut App) {
        let theme = cx.theme();
        let dark = theme.appearance == Appearance::Dark;
        let live = hex(colour(theme.tokens.live));
        let columns = COLUMNS.iter();
        let columns: Vec<String> = columns
            .map(|column| column_svg(column, Some(&live), dark))
            .collect();
        Picture::let_go(columns.iter().map(String::as_str), cx);
        let grains = cx.default_global::<Grains>();
        let its = LAUNCH_TALL.to_bits();
        grains.drawn.let_go(|(.., tall)| *tall == its);
    }
}

impl RenderOnce for LightFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.appearance == Appearance::Dark;
        let live = hex(colour(theme.tokens.live));
        // The grain is drawn once at its own strength, and shown at the frame's.
        let grain = theme.tokens.grain_scale();
        div()
            .absolute()
            .left(relative(-0.08))
            .right(relative(-0.08))
            .bottom(relative(-0.04))
            .h_full()
            .opacity(self.strength)
            .children(
                COLUMNS
                    .iter()
                    .zip(self.columns)
                    .map(|(column, (height, lean))| {
                        let width =
                            column.width * f64::from(picture::WIDTH) / f64::from(picture::COLUMN);
                        div()
                            .absolute()
                            .bottom_0()
                            .left(relative(((column.left - width / 2.) / 100.) as f32))
                            .w(relative((width / 100.) as f32))
                            .h(relative(height as f32))
                            .child(
                                div()
                                    .relative()
                                    .size_full()
                                    .left(px(lean as f32))
                                    .child(Picture::canvas(
                                        column_svg(column, Some(&live), dark),
                                        picture::WIDTH,
                                        picture::HEIGHT,
                                    ))
                                    .sized_part("column"),
                            )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(self.grain)
                    // It takes some milliseconds to make, which the first frame, where none of it shows, doesn't wait for.
                    .when(self.grain > 0., |held| {
                        held.child(Grain {
                            strength: grain,
                            stretch: 1.,
                            tall: LAUNCH_TALL,
                        })
                    })
                    .part("grain"),
            )
            .part("light")
    }
}

/// The grain over the light: the tile repeated over the box, at `strength`, and only where the light is, fading out
/// from its foot as `mask-image: radial-gradient(ellipse 52% 40% at 50% 100%, #000 25%, transparent 78%)` does.
struct Grain {
    strength: f32,
    stretch: f32,
    /// How far up it reaches, as a share of the box: the mask's height.
    tall: f32,
}

/// The grain drawn so far, by its box's size in px, its first row and its strength.
#[derive(Default)]
struct Grains {
    tile: Option<Vec<(u8, u8)>>,
    drawn: Pictures<(u32, u32, u32, u32, u32)>,
}

impl Global for Grains {}

/// Where the grain shows over a box `width` by `height` px: its columns and rows. The rest, three quarters of it, is
/// clear, and neither made nor kept. Each starts at a multiple of four px, a whole pixel at any scale of a screen's.
fn grain_seen(width: u32, height: u32, tall: f32) -> (Range<u32>, Range<u32>) {
    let (w, h) = (f64::from(width), f64::from(height));
    let across = GRAIN_ENDS * 0.52 * w;
    let up = GRAIN_ENDS * f64::from(tall) * h;
    let start = |at: f64| (at.max(0.) as u32) & !3;
    (
        start(w / 2. - across)
            ..((w / 2. + across).ceil() as u32)
                .next_multiple_of(4)
                .min(width),
        start(h - up)..height,
    )
}

/// How far out the grain goes, as a share of its mask's ellipse.
const GRAIN_ENDS: f64 = 0.78;

/// The grain over a box `width` by `height` px, as straight BGRA pixels, one per px: those of `columns` and `rows`.
fn grain_pixels(
    tile: &[(u8, u8)],
    (width, height): (u32, u32),
    (columns, rows): (Range<u32>, Range<u32>),
    strength: f32,
    tall: f32,
) -> Vec<u8> {
    let (w, h) = (f64::from(width), f64::from(height));
    let (rx, ry) = (0.52 * w, f64::from(tall) * h);
    let mut pixels = Vec::with_capacity(4 * columns.len() * rows.len());
    for y in rows {
        for x in columns.clone() {
            let (v, a) = tile[(y as usize % GRAIN) * GRAIN + x as usize % GRAIN];
            let dx = (f64::from(x) + 0.5 - w / 2.) / rx;
            let dy = (f64::from(y) + 0.5 - h) / ry;
            let r = (dx * dx + dy * dy).sqrt();
            let mask = ((GRAIN_ENDS - r) / (GRAIN_ENDS - 0.25)).clamp(0., 1.);
            let alpha = f64::from(a) * f64::from(strength) * mask;
            pixels.extend_from_slice(&[v, v, v, alpha.round() as u8]);
        }
    }
    pixels
}

impl Element for Grain {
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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let width = f32::from(bounds.size.width).ceil() as u32;
        // To a hundredth, so a stretch under way finds the same one.
        let height = f32::from(bounds.size.height) / self.stretch;
        let height = ((height * 100.).round() / 100.).ceil() as u32;
        if width == 0 || height == 0 || self.strength <= 0. {
            return;
        }
        let (columns, mut rows) = grain_seen(width, height, self.tall);
        // Stretched, its rows are on no whole pixels but the first's.
        if self.stretch != 1. {
            rows.start = 0;
        }
        let (left, top) = (columns.start, rows.start);
        let (across, down) = (columns.len() as u32, rows.len() as u32);
        let key = (
            width,
            height,
            top,
            self.strength.to_bits(),
            self.tall.to_bits(),
        );
        let grains = cx.default_global::<Grains>();
        let image = match grains.drawn.drawn(&key) {
            Some(image) => image,
            None => {
                let tile = grains.tile.get_or_insert_with(grain);
                let (over, seen) = ((width, height), (columns, rows));
                let pixels = grain_pixels(tile, over, seen, self.strength, self.tall);
                let Some(buffer) = image::RgbaImage::from_raw(across, down, pixels) else {
                    return;
                };
                let image = std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
                grains.drawn.keep(key, image.clone(), most(window));
                image
            }
        };
        // On the device's pixels, so each speck is one and not smeared between two.
        let scale = window.scale_factor();
        let snap = |logical: Pixels| px((f32::from(logical) * scale + 0.5).floor() / scale);
        let at = Bounds::new(
            point(
                snap(bounds.origin.x) + px(left as f32),
                snap(bounds.origin.y) + px(top as f32),
            ),
            size(px(across as f32), px(down as f32 * self.stretch)),
        );
        let _ = window.paint_image(at, at, Corners::default(), image, 0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COLUMNS, LightMotion, LightProps, Moment, Spring, drift_of, grain, grain_pixels,
        grain_seen, vary,
    };

    #[test]
    fn varies_as_the_web_does() {
        assert!((vary(3, 4) - 0.16583540321153123).abs() < 1e-9);
        assert!((vary(0, 1) - 0.8513556646284997).abs() < 1e-9);
        let (breathe, glow) = drift_of(&COLUMNS[3]);
        assert_eq!(breathe.lean, 13.8);
        assert!((breathe.peak * 0.4 - 0.5067781142903987).abs() < 1e-9);
        assert!((breathe.at - 0.4309695858310442).abs() < 1e-9);
        assert!((breathe.length - 5197.007451561512).abs() < 1e-6);
        assert!((breathe.after - 584.3463825633949).abs() < 1e-6);
        assert!((glow.low - 0.6715064457590052).abs() < 1e-9);
        assert!((glow.length - 6772.43004324846).abs() < 1e-6);
        assert!((glow.after - 1343.0156716058264).abs() < 1e-6);
    }

    #[test]
    fn rises_the_middle_first_and_stands_at_rest() {
        let spring = Spring::new();
        let at = |rose: f64| Moment {
            height: 0.62,
            rose,
            drifted: 0.,
            quick: false,
            still: false,
        };
        assert_eq!(at(0.).pose(&COLUMNS[11], &spring).scale, 0.);
        let early = at(400.);
        assert!(early.pose(&COLUMNS[11], &spring).scale > 0.);
        assert_eq!(early.pose(&COLUMNS[0], &spring).scale, 0.);
        let stood = at(5000.);
        assert!(stood.risen(&spring));
        for column in COLUMNS.iter() {
            let pose = stood.pose(column, &spring);
            assert!((pose.scale - column.height * 0.62).abs() < 1e-6);
            assert_eq!((pose.lean, pose.opacity), (0., 1.));
        }
        assert_eq!(stood.swayed(), 0.);
    }

    #[test]
    fn grain_is_only_where_the_light_is() {
        let (box_, tile) = ((200, 100), grain());
        let whole = grain_pixels(&tile, box_, (0..200, 0..100), 0.9, 0.40);
        let alpha = |x: usize, y: usize| whole[(y * 200 + x) * 4 + 3];
        assert!((0..200).all(|x| alpha(x, 0) == 0));
        assert!((0..200).any(|x| alpha(x, 99) > 0));
        // What is made is all that shows, as it stands in the whole.
        let (columns, rows) = grain_seen(200, 100, 0.40);
        assert_eq!((columns.clone(), rows.clone()), (16..184, 68..100));
        let made = grain_pixels(&tile, box_, (columns.clone(), rows.clone()), 0.9, 0.40);
        let mut made = made.as_chunks::<4>().0.iter();
        for (at, pixel) in whole.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (at as u32 % 200, at as u32 / 200);
            if columns.contains(&x) && rows.contains(&y) {
                assert_eq!(made.next(), Some(pixel));
            } else {
                assert_eq!(pixel[3], 0);
            }
        }
    }

    #[test]
    fn reads_a_story_s_props() {
        let props: LightProps = serde_json::from_str(r#"{"motion":"still"}"#).unwrap();
        assert_eq!(
            (props.height, props.motion, props.sink),
            (0.62, LightMotion::Still, false)
        );
    }
}
