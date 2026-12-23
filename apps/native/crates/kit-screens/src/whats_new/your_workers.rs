//! `screens/WhatsNew/YourWorkers`: 0.10.0's lead, drawn as an orrery in two acts: one worker, then a fleet.
//!
//! Close up, this computer hands a task to runner-1, a Linux worker of yours: the task flies out along the wire,
//! runner-1 runs its agent, the setup and the tests, and two commits fly back, the task finished. Then the view pulls
//! back: runner-1 is one machine on the first ring round this computer, two more rings draw in, and workers join them one
//! by one, each wired back and at work, until this computer counts dozens of agents working at once.
//!
//! The whole story is one number, its time `t` (0 to 1), and everything in it is worked out from that, as on the web:
//! there in its module's CSS, here where it is painted ([`Pen`]), since the engine draws no SVG of its own. The lights
//! under this computer (`radial-gradient`s) are pictures under and between what is painted. Given `at` (0 to 1), the
//! drawing is wherever the host puts it; without, it plays its own loop while on screen. With motion reduced it rests on
//! the fleet.

use std::{
    f32::consts::TAU,
    sync::LazyLock,
    time::{Duration, Instant},
};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    dom::on_screen::on_screen,
    fonts::{self, Family},
    foundations::{IconName, loops, picture::Picture},
    motion,
    observe::{Looped, ObservePart as _, READS},
    primitives::{Align, IconButton, IconButtonSize, Placement},
    text::{faded, unread},
    theme::colour,
};
use althar_tokens::{EASE_OUT, TERM_LIVE, TERM_T1, TERM_T3};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, ContentMask, ElementId, Font, FontStyle, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, LineCap, ParentElement as _, PathBuilder, PathStyle,
    Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StrokeOptions,
    StyleRefinement, Styled, TextAlign, TextRun, Window, canvas, div, linear_color_stop,
    linear_gradient, point, px, rgb, size,
};

use super::sub;

static STYLES: Module = Module::new("screens/WhatsNew/YourWorkers.module.css");

/// The made-up worker, and the task's branch: names, the same in every language.
const WORKER: &str = "runner-1";
const BRANCH: &str = "althar/partial-refunds";

/// The drawing's own units: what it shows, and where this computer stands.
const VIEW: (f32, f32, f32, f32) = (0., 34., 1000., 500.);
const HOME: (f32, f32) = (500., 284.);

/// How far through the story the fleet is whole: where a host's story ends. On its own loop it holds there, then clears.
const WHOLE: f32 = 0.86;
/// Where it rests with motion reduced, or before it has been seen.
const REST: f32 = 0.88;
/// How long the loop takes.
const LOOP: Duration = Duration::from_secs(17);
/// How long the work takes along a wire, and a worker's light to go out.
const RUN: f32 = 2.4;

/// Narrower than this the drawing reads larger, its sides cropped.
const NARROW: f32 = 560.;

struct Ring {
    rx: f32,
    ry: f32,
    n: usize,
    turn: f32,
    from: f32,
    to: f32,
}

/// The rings of workers round this computer: their size, how many, where the first stands, and when they join.
const RINGS: [Ring; 3] = [
    Ring {
        rx: 194.,
        ry: 96.,
        n: 8,
        turn: 0.,
        from: 0.5,
        to: 0.6,
    },
    Ring {
        rx: 318.,
        ry: 150.,
        n: 14,
        turn: 0.035,
        from: 0.55,
        to: 0.7,
    },
    Ring {
        rx: 444.,
        ry: 206.,
        n: 22,
        turn: 0.012,
        from: 0.6,
        to: 0.8,
    },
];

/// A worker on its ring.
struct Node {
    ring: usize,
    place: usize,
    x: f32,
    y: f32,
    /// When it joins, and when it is whole.
    a: f32,
    b: f32,
    /// How far into its own round it starts, in seconds, so no two run together.
    ahead: f32,
}

/// Every worker, runner-1 first: on its ring, joining in an order that skips round the ring, so the ring fills all over.
static NODES: LazyLock<Vec<Node>> = LazyLock::new(|| {
    let on = |(r, ring): (usize, &'static Ring)| {
        (0..ring.n).map(move |k| {
            let angle = TAU * (ring.turn + k as f32 / ring.n as f32);
            let order = match (r, k) {
                (0, 0) => None,
                (0, _) => Some(k),
                _ => Some((k * 5) % ring.n),
            };
            let joins = |order| ring.from + (order as f32 / ring.n as f32) * (ring.to - ring.from);
            let a = order.map_or(0., joins);
            Node {
                ring: r,
                place: k,
                x: (HOME.0 + ring.rx * angle.cos()).round(),
                y: (HOME.1 + ring.ry * angle.sin()).round(),
                a,
                b: a + 0.035,
                // The last of the eleven is a whole round, which is none.
                ahead: ((r * 7 + k * 3) % 11 % 10) as f32 * 0.24,
            }
        })
    };
    RINGS.iter().enumerate().flat_map(on).collect()
});

/// What some of the workers are doing, by ring and place: a label beside them.
fn doing(node: &Node) -> Option<&'static str> {
    let t = &words().kit.screens.your_workers_picture.doing;
    Some(match (node.ring, node.place) {
        (1, 2) => t.payouts,
        (1, 5) => t.webhooks,
        (1, 9) => t.search,
        (1, 12) => t.invoices,
        (2, 3) => t.dark_mode,
        (2, 8) => t.rate_limits,
        (2, 14) => t.csv,
        (2, 19) => t.audit,
        _ => return None,
    })
}

/// This computer, a MacBook, each as x, y, width, height: its lid, the screen inset in it, and the base under it.
const LID: (f32, f32, f32, f32) = (HOME.0 - 68., HOME.1 - 54., 136., 90.);
const SCREEN: (f32, f32, f32, f32) = (LID.0 + 3.5, LID.1 + 3.5, LID.2 - 7., LID.3 - 7.5);
const BASE: (f32, f32, f32, f32) = (HOME.0 - 84., LID.1 + LID.3 + 1.5, 168., 6.2);
/// The laptop's edge, where its wires leave it, and runner-1's place.
const EDGE: f32 = HOME.0 + 70.;
const ONE: f32 = HOME.0 + 194.;

/// How many workers are at work at `t`: runner-1 once its task reaches it, then each as it joins.
fn at_work(t: f32) -> usize {
    match t < 0.14 {
        true => 0,
        false => NODES.iter().filter(|node| node.a <= t).count(),
    }
}

/// How far `t` is from `a` to `b`, 0 to 1.
fn along(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0., 1.)
}

/// When a part shows: in from the first to the second, out from the third to the fourth where it goes.
#[derive(Clone, Copy)]
struct Win(f32, f32, Option<(f32, f32)>);

impl Win {
    fn at(self, t: f32) -> f32 {
        let gone = self.2.map_or(1., |(c, d)| 1. - along(t, c, d));
        along(t, self.0, self.1).min(gone)
    }
}

const fn win(a: f32, b: f32) -> Win {
    Win(a, b, None)
}

const fn until(a: f32, b: f32, c: f32, d: f32) -> Win {
    Win(a, b, Some((c, d)))
}

/// Shown from the start.
const fn gone(c: f32, d: f32) -> Win {
    until(-2., -1., c, d)
}

/// x, y, width and height.
type Rect = (f32, f32, f32, f32);

/// The drawing's inks.
#[derive(Clone, Copy)]
struct Inks {
    ground: Hsla,
    ink: Hsla,
    ink_2: Hsla,
    ink_3: Hsla,
    orbit: Hsla,
    live: Hsla,
    bezel: Hsla,
    alu: Hsla,
    alu_lo: Hsla,
    alu_hi: Hsla,
    screen: Hsla,
    term: Hsla,
    term_edge: Hsla,
    term_1: Hsla,
    term_3: Hsla,
    term_live: Hsla,
    ok: Hsla,
    del: Hsla,
}

impl Inks {
    fn of(cx: &App) -> Inks {
        let t = &cx.theme().tokens;
        Inks {
            ground: colour(t.n_2),
            ink: colour(t.t_1),
            ink_2: colour(t.t_2),
            ink_3: colour(t.t_3),
            orbit: colour(t.n_5),
            live: colour(t.live),
            bezel: rgb(0x151413).into(),
            alu: colour(t.n_4),
            alu_lo: colour(t.n_5),
            alu_hi: colour(t.n_1),
            screen: colour(t.paper),
            term: colour(t.term),
            term_edge: colour(t.term_raised),
            term_1: colour(TERM_T1),
            term_3: colour(TERM_T3),
            term_live: colour(TERM_LIVE),
            ok: colour(t.ok_ink),
            del: colour(t.del_ink_2),
        }
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Start,
    Middle,
    End,
}

/// How words are set, in the drawing's units.
#[derive(Clone, Copy)]
struct Set {
    family: Family,
    size: f32,
    weight: f32,
    /// In ems; none keeps the page's own, -0.065px.
    tracking: Option<f32>,
    ink: Hsla,
    tabular: bool,
}

fn mono(size: f32, ink: Hsla) -> Set {
    Set {
        family: Family::Mono,
        size,
        weight: 400.,
        tracking: None,
        ink,
        tabular: false,
    }
}

fn sans(size: f32, ink: Hsla) -> Set {
    Set {
        family: Family::Sans,
        ..mono(size, ink)
    }
}

/// What paints the drawing: where its units fall on the window, and how opaque what it paints is.
struct Pen<'a> {
    window: &'a mut Window,
    cx: &'a mut App,
    /// A unit's length in px, and where the units' origin falls.
    scale: f32,
    origin: (f32, f32),
    alpha: f32,
}

impl Pen<'_> {
    /// Paints what is `scale` times as large round `(x, y)`, moved by `dx`, and `alpha` as opaque; nothing where none of
    /// it would show.
    fn group(
        &mut self,
        alpha: f32,
        (scale, x, y, dx): (f32, f32, f32, f32),
        paint: impl FnOnce(&mut Pen),
    ) {
        if alpha <= 0. {
            return;
        }
        let to = self.scale * scale;
        let origin = (
            self.origin.0 + (x + dx) * self.scale - x * to,
            self.origin.1 + y * self.scale - y * to,
        );
        paint(&mut Pen {
            window: self.window,
            cx: self.cx,
            scale: to,
            origin,
            alpha: self.alpha * alpha,
        });
    }

    fn fade(&mut self, alpha: f32, paint: impl FnOnce(&mut Pen)) {
        self.group(alpha, (1., 0., 0., 0.), paint);
    }

    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            px(self.origin.0 + x * self.scale),
            px(self.origin.1 + y * self.scale),
        )
    }

    /// A rectangle, filled, with a line `line` wide along its edge. A path, not a quad, which GPUI sets on whole pixels:
    /// the drawing's parts are smaller than that and move by less.
    fn rect(&mut self, rect: Rect, radius: f32, ink: Hsla, line: Option<(f32, Hsla)>) {
        let fill = PathBuilder::fill();
        self.round(fill, rect, [radius; 2], ink);
        if let Some((wide, ink)) = line {
            self.edge(rect, radius, wide, ink);
        }
    }

    fn edge(&mut self, rect: Rect, radius: f32, wide: f32, ink: Hsla) {
        let edge = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: wide * self.scale,
            ..StrokeOptions::default()
        }));
        self.round(edge, rect, [radius; 2], ink);
    }

    /// A rectangle's path, its corners round at the top and at the foot by so much.
    fn round(
        &mut self,
        mut path: PathBuilder,
        (x, y, w, h): Rect,
        [top, foot]: [f32; 2],
        ink: Hsla,
    ) {
        // How far a quarter circle's handles reach.
        const REACH: f32 = 0.552_284_8;
        let (r, b) = (x + w, y + h);
        // Each corner: where its curve starts and ends, and the corner itself.
        let corners = [
            ((r - top, y), (r, y + top), (r, y)),
            ((r, b - foot), (r - foot, b), (r, b)),
            ((x + foot, b), (x, b - foot), (x, b)),
            ((x, y + top), (x + top, y), (x, y)),
        ];
        path.move_to(self.at(x + top, y));
        for (from, to, corner) in corners {
            let handle = |(px, py): (f32, f32)| {
                self.at(px + (corner.0 - px) * REACH, py + (corner.1 - py) * REACH)
            };
            path.line_to(self.at(from.0, from.1));
            if from != to {
                path.cubic_bezier_to(self.at(to.0, to.1), handle(from), handle(to));
            }
        }
        path.close();
        if let Ok(path) = path.build() {
            self.window.paint_path(path, ink.opacity(self.alpha));
        }
    }

    fn dot(&mut self, x: f32, y: f32, r: f32, ink: Hsla) {
        self.rect((x - r, y - r, r * 2., r * 2.), r, ink, None);
    }

    fn line(&mut self, points: &[(f32, f32)], wide: f32, cap: LineCap, dash: &[f32], ink: Hsla) {
        let k = self.scale;
        let mut path = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: wide * k,
            line_cap: cap,
            ..StrokeOptions::default()
        }));
        if !dash.is_empty() {
            let dash: Vec<Pixels> = dash.iter().map(|length| px(length * k)).collect();
            path = path.dash_array(&dash);
        }
        let Some(((x, y), rest)) = points.split_first() else {
            return;
        };
        path.move_to(self.at(*x, *y));
        for (x, y) in rest {
            path.line_to(self.at(*x, *y));
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, ink.opacity(self.alpha));
        }
    }

    /// Words with their baseline at `y`; `halo` lays the ground round them first.
    fn words(
        &mut self,
        x: f32,
        y: f32,
        anchor: Anchor,
        said: &[(SharedString, Hsla)],
        set: Set,
        halo: Option<Hsla>,
    ) {
        let k = self.scale;
        let tracking = set.tracking.map_or(-0.065, |em| em * set.size);
        let font = Font {
            family: set.family.name(),
            features: fonts::features(tracking != 0., set.tabular),
            fallbacks: Some(set.family.fallbacks()),
            weight: FontWeight(set.weight),
            style: FontStyle::Normal,
            letter_spacing: px(tracking * k),
        };
        let mut text = String::new();
        let mut runs = Vec::new();
        for (words, ink) in said {
            text.push_str(words);
            runs.push(TextRun {
                len: words.len(),
                font: font.clone(),
                color: ink.opacity(self.alpha),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
        let text = SharedString::from(text);
        let system = self.window.text_system().clone();
        let line = system.shape_line(text.clone(), px(set.size * k), &runs, None);
        let whole = f32::from(line.width);
        let start = match anchor {
            Anchor::Start => 0.,
            Anchor::Middle => whole / 2.,
            Anchor::End => whole,
        };
        let height = line.ascent + line.descent;
        let at = self.at(x, y) - point(px(start), line.ascent);
        if let Some(ground) = halo {
            for run in &mut runs {
                run.color = ground.opacity(self.alpha);
            }
            let under = system.shape_line(text, px(set.size * k), &runs, None);
            let cx = &mut *self.cx;
            unread(self.window, |window| {
                for (reach, parts) in [(1., 8), (2., 14)] {
                    for part in 0..parts {
                        let (dy, dx) = (TAU * part as f32 / parts as f32).sin_cos();
                        let by = point(px(dx * reach * k), px(dy * reach * k));
                        let _ = under.paint(at + by, height, TextAlign::Left, None, window, cx);
                    }
                }
            });
        }
        let cx = &mut *self.cx;
        faded(self.window, self.alpha, |window| {
            let _ = line.paint(at, height, TextAlign::Left, None, window, cx);
        });
    }

    fn word(&mut self, x: f32, y: f32, anchor: Anchor, said: impl Into<SharedString>, set: Set) {
        self.words(x, y, anchor, &[(said.into(), set.ink)], set, None);
    }
}

/// An ellipse as points from its right, clockwise, as far round as `share` of its length.
fn ellipse(ring: &Ring, share: f32) -> Vec<(f32, f32)> {
    const PARTS: usize = 180;
    let at = |i: usize| {
        let (sin, cos) = (TAU * i as f32 / PARTS as f32).sin_cos();
        (HOME.0 + ring.rx * cos, HOME.1 + ring.ry * sin)
    };
    let all: Vec<(f32, f32)> = (0..=PARTS).map(at).collect();
    let step = |pair: &[(f32, f32)]| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    let mut left = all.windows(2).map(step).sum::<f32>() * share;
    let mut points = vec![all[0]];
    for pair in all.windows(2) {
        let long = step(pair);
        if long > left {
            let part = left / long;
            points.push((
                pair[0].0 + (pair[1].0 - pair[0].0) * part,
                pair[0].1 + (pair[1].1 - pair[0].1) * part,
            ));
            break;
        }
        points.push(pair[1]);
        left -= long;
    }
    points
}

/// Where the drawing stands: the story's time, how long the wires' work has run, and how many are at work.
#[derive(Clone, Copy)]
struct Story {
    t: f32,
    ran: f32,
    count: usize,
    /// On its own loop it clears at the end of each round and comes back at the start.
    looping: bool,
    /// With motion reduced nothing runs along the wires.
    still: bool,
}

impl Story {
    fn alpha(&self) -> f32 {
        match self.looping {
            true => (self.t / 0.012)
                .clamp(0., 1.)
                .min(((0.99 - self.t) / 0.04).clamp(0., 1.)),
            false => 1.,
        }
    }

    /// The view on a drawing `width` px wide at `left`, `top`: close on this computer and runner-1 at first, then
    /// pulled back to the whole orrery, eased as the story goes from 0.4 to 0.6. A unit's length in px, and where the
    /// units' origin falls.
    fn view(&self, (left, top, width): (f32, f32, f32), narrow: bool) -> (f32, (f32, f32)) {
        let (near, near_x) = if narrow { (1.45, 631.) } else { (2.2, 634.) };
        let z = along(self.t, 0.4, 0.6);
        let e = z * z * (3. - 2. * z);
        let unit = width / VIEW.2;
        let scale = near - (near - 1.) * e;
        let middle = near_x - (near_x - HOME.0) * e;
        let origin = (
            left + (HOME.0 - middle * scale - VIEW.0) * unit,
            top + (HOME.1 - HOME.1 * scale - VIEW.1) * unit,
        );
        (unit * scale, origin)
    }

    /// Where the drawing falls in a figure's box, and whether that is narrow.
    fn placed(bounds: Bounds<Pixels>) -> ((f32, f32, f32), bool) {
        let width = f32::from(bounds.size.width);
        let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
        match width < NARROW {
            true => ((left - width * 0.25, top, width * 1.5), true),
            false => ((left, top, width), false),
        }
    }

    fn pen<'a>(&self, bounds: Bounds<Pixels>, window: &'a mut Window, cx: &'a mut App) -> Pen<'a> {
        let (placed, narrow) = Story::placed(bounds);
        let (scale, origin) = self.view(placed, narrow);
        Pen {
            window,
            cx,
            scale,
            origin,
            alpha: self.alpha(),
        }
    }

    /// The rings, the wires, the workers, what travels the first wire, and runner-1's terminal.
    fn fleet(&self, pen: &mut Pen, inks: &Inks, labels: bool) {
        let (t, s) = (self.t, &words().kit.screens.your_workers_picture);
        for ring in &RINGS {
            pen.fade(win(ring.from + 0.02, ring.from + 0.08).at(t), |pen| {
                let round = ellipse(ring, 1.);
                pen.line(&round, 3.5, LineCap::Butt, &[0.6, 13.], inks.orbit);
            });
        }
        for (r, ring) in RINGS.iter().enumerate() {
            let late = r as f32 * 0.02;
            let share = along(t, ring.from - 0.08 + late, ring.from + 0.02 + late);
            if share > 0. {
                pen.line(&ellipse(ring, share), 1., LineCap::Butt, &[], inks.orbit);
            }
        }
        // A wire from this computer to each worker, lit as it joins, the work running along it: only once the fleet
        // is coming, as close up the task's own pill is what travels.
        let work = if self.still { 0. } else { along(t, 0.5, 0.56) };
        for (i, node) in NODES.iter().enumerate() {
            let shows = if i == 0 {
                win(0.04, 0.08)
            } else {
                win(node.a, node.b)
            };
            pen.fade(shows.at(t), |pen| {
                let wire = [HOME, (node.x, node.y)];
                let faint = inks.live.opacity(0.3);
                pen.line(&wire, 0.9, LineCap::Butt, &[], faint);
                pen.fade(work, |pen| {
                    let mut gone = ((self.ran + node.ahead) / RUN).fract();
                    if i % 3 == 1 {
                        gone = 1. - gone;
                    }
                    // A twentieth of the wire long, going out from its start and off its end.
                    let (from, to) = (gone, (gone + 0.05).min(1.));
                    let on = |share: f32| {
                        (
                            HOME.0 + (node.x - HOME.0) * share,
                            HOME.1 + (node.y - HOME.1) * share,
                        )
                    };
                    pen.line(&[on(from), on(to)], 1.8, LineCap::Round, &[], inks.live);
                });
            });
        }
        for node in NODES.iter() {
            let came = win(node.a, node.b).at(t);
            pen.fade(came, |pen| {
                let grown = 0.3 + 0.7 * along(t, node.a, node.b);
                pen.group(1., (grown, node.x, node.y, 0.), |pen| {
                    pen.rect(
                        (node.x - 6.5, node.y - 6.5, 13., 13.),
                        3.5,
                        inks.term,
                        Some((0.8, inks.term_edge)),
                    );
                    pen.dot(node.x, node.y, 2.3, inks.term_live);
                });
                let Some(says) = doing(node).filter(|_| labels) else {
                    return;
                };
                let (x, anchor) = match node.x >= HOME.0 {
                    true => (node.x + 13., Anchor::Start),
                    false => (node.x - 13., Anchor::End),
                };
                let set = Set {
                    tracking: Some(0.1),
                    ..mono(9., inks.ink_3)
                };
                let said = [(says.to_uppercase().into(), inks.ink_3)];
                pen.words(x, node.y + 3.4, anchor, &said, set, Some(inks.ground));
            });
        }
        // The task, out along runner-1's wire; then its commits, back.
        let pill = |pen: &mut Pen, shows: Win, (from, to, w): (f32, f32, f32), gone: f32, said| {
            pen.group(shows.at(t), (1., 0., 0., (to - from) * gone), |pen| {
                pen.rect((from, HOME.1 - 5.5, w, 11.), 5.5, inks.live, None);
                let set = Set {
                    weight: 600.,
                    tracking: Some(0.06),
                    ..mono(4.3, gpui_kit::white())
                };
                pen.word(from + w / 2., HOME.1 + 1.6, Anchor::Middle, said, set);
            });
        };
        let out = (EDGE + 2., ONE - 9. - 54., 54.);
        let back = (ONE - 9. - 40., EDGE + 2., 40.);
        let sent = along(t, 0.05, 0.13);
        pill(pen, until(0.035, 0.05, 0.12, 0.14), out, sent, s.task_pill);
        let home = along(t, 0.31, 0.37);
        pill(
            pen,
            until(0.3, 0.315, 0.36, 0.38),
            back,
            home,
            s.commits_pill,
        );
        self.terminal(pen, inks);
    }

    /// runner-1, close up: its terminal beside it, folding into it as the view pulls back.
    fn terminal(&self, pen: &mut Pen, inks: &Inks) {
        let (t, s) = (self.t, &words().kit.screens.your_workers_picture);
        let folded = 1. - 0.75 * along(t, 0.4, 0.47);
        pen.group(gone(0.4, 0.47).at(t), (folded, ONE, HOME.1, 0.), |pen| {
            pen.rect((ONE + 12., HOME.1 - 50., 140., 104.), 7., inks.term, None);
            let top = HOME.1 - 35.;
            let start = Anchor::Start;
            pen.word(ONE + 22., top, start, ">_", mono(6., inks.term_3));
            let name = Set {
                weight: 600.,
                ..mono(6.5, inks.term_1)
            };
            pen.word(ONE + 34., top, start, WORKER, name);
            let state = sans(5.4, inks.term_3);
            let mut says = |shows: Win, said: &'static str, lit: bool| {
                pen.fade(shows.at(t), |pen| {
                    if lit {
                        pen.dot(ONE + 113., HOME.1 - 37., 2., inks.term_live);
                    }
                    pen.word(ONE + 143., top, Anchor::End, said, state);
                });
            };
            says(gone(0.13, 0.15), s.free, false);
            says(until(0.14, 0.16, 0.3, 0.315), s.running, true);
            says(win(0.315, 0.33), s.sent_back, false);
            pen.line(
                &[(ONE + 22., HOME.1 - 27.), (ONE + 142., HOME.1 - 27.)],
                0.6,
                LineCap::Butt,
                &[],
                inks.term_edge,
            );
            // What it runs for the task: commands typed, what comes back not, and when each comes.
            let ran = [
                (0.16, s.run.task, false),
                (0.19, "bun install", true),
                (0.215, s.run.setup_done, false),
                (0.24, "bun test src/refunds", true),
                (0.27, s.run.passed, false),
                (0.31, s.run.commits_back, false),
            ];
            for (i, (at, line, typed)) in ran.into_iter().enumerate() {
                pen.fade(win(at, at + 0.012).at(t), |pen| {
                    let y = HOME.1 - 15. + i as f32 * 10.;
                    let said: Vec<(SharedString, Hsla)> = match typed {
                        true => vec![("$ ".into(), inks.term_live), (line.into(), inks.term_1)],
                        false => vec![(line.into(), inks.term_3)],
                    };
                    let set = mono(5.4, inks.term_3);
                    pen.words(ONE + 22., y, Anchor::Start, &said, set, None);
                });
            }
        });
    }

    /// This computer, at the middle: a MacBook, the task open on it, then how many agents are at work.
    fn mac(&self, pen: &mut Pen, inks: &Inks) {
        let (t, s) = (self.t, &words().kit.screens.your_workers_picture);
        let (sx, sy, sw, _) = SCREEN;
        // The lid: black glass in a thin aluminium rim, the screen inset, the notch and its camera at the top.
        pen.rect(LID, 7.5, inks.bezel, Some((0.9, inks.alu_lo)));
        pen.rect(SCREEN, 4.5, inks.screen, None);
        let menu = PathBuilder::fill();
        pen.round(menu, (sx, sy, sw, 6.2), [4.5, 0.], inks.ground);
        let app = Set {
            weight: 650.,
            ..sans(3.1, inks.ink)
        };
        let items = sans(3.1, inks.ink_2);
        pen.word(sx + 4.5, sy + 4.3, Anchor::Start, "Althar", app);
        for (i, item) in s.menus.iter().enumerate() {
            let x = sx + 18. + i as f32 * 9.5;
            pen.word(x, sy + 4.3, Anchor::Start, *item, items);
        }
        pen.word(sx + sw - 4.5, sy + 4.3, Anchor::End, s.clock, items);
        pen.rect((HOME.0 - 9., LID.1 + 1., 18., 7.4), 2.2, inks.bezel, None);
        pen.dot(HOME.0, LID.1 + 5., 0.85, rgb(0x2c2f3d).into());
        // The hinge, and the base: an aluminium deck, lit along its top, its thumb cut in the middle.
        let hinge = (LID.0 + 9., LID.1 + LID.3, LID.2 - 18., 1.5);
        pen.rect(hinge, 0., inks.bezel.opacity(0.8), None);
        base(pen, inks);
        let lit = (BASE.0 + 4., BASE.1, BASE.2 - 8., 0.7);
        pen.rect(lit, 0., inks.alu_hi, None);
        pen.rect((HOME.0 - 13., BASE.1, 26., 1.9), 0.95, inks.alu_lo, None);

        pen.fade(gone(0.42, 0.48).at(t), |pen| {
            let start = Anchor::Start;
            let task = Set {
                weight: 620.,
                tracking: Some(-0.01),
                ..sans(8.5, inks.ink)
            };
            pen.word(sx + 8., sy + 20., start, s.task, task);
            pen.word(sx + 8., sy + 28., start, BRANCH, mono(4.6, inks.ink_3));
            pen.rect((sx + sw - 84., sy + 34., 76., 11.), 4., inks.ground, None);
            let asked = sans(5.2, inks.ink_2);
            pen.word(sx + sw - 80., sy + 41.3, start, s.asked, asked);
            let status = sans(5.8, inks.ink_2);
            pen.fade(gone(0.13, 0.15).at(t), |pen| {
                pen.word(sx + 8., sy + 66., start, s.starting, status);
            });
            pen.fade(until(0.14, 0.16, 0.36, 0.375).at(t), |pen| {
                pen.dot(sx + 10., sy + 64., 1.9, inks.live);
                pen.word(sx + 15., sy + 66., start, s.on, status);
            });
            pen.fade(win(0.375, 0.39).at(t), |pen| {
                let said = [
                    (s.finished.into(), inks.ok),
                    (" ".into(), inks.ink_2),
                    ("+31".into(), inks.ok),
                    (" ".into(), inks.ink_2),
                    ("−3".into(), inks.del),
                ];
                pen.words(sx + 8., sy + 66., start, &said, status, None);
            });
        });
        pen.fade(win(0.47, 0.53).at(t), |pen| {
            let count = Set {
                weight: 640.,
                tracking: Some(-0.03),
                tabular: true,
                ..sans(30., inks.live)
            };
            let said = self.count.to_string();
            pen.word(HOME.0, sy + 50., Anchor::Middle, said, count);
            let label = Set {
                tracking: Some(0.14),
                ..mono(5.6, inks.ink_3)
            };
            pen.word(HOME.0, sy + 63., Anchor::Middle, s.at_work, label);
        });
    }
}

/// The laptop's base: its corners barely cut at the top and round at the foot, lit from above.
fn base(pen: &mut Pen, inks: &Inks) {
    let (x, y, w, h) = BASE;
    let mut path = PathBuilder::fill();
    path.move_to(pen.at(x + 3., y));
    path.line_to(pen.at(x + w - 3., y));
    path.curve_to(pen.at(x + w, y + 2.2), pen.at(x + w, y));
    path.line_to(pen.at(x + w, y + h - 2.6));
    path.curve_to(pen.at(x + w - 4., y + h), pen.at(x + w, y + h));
    path.line_to(pen.at(x + 4., y + h));
    path.curve_to(pen.at(x, y + h - 2.6), pen.at(x, y + h));
    path.line_to(pen.at(x, y + 2.2));
    path.curve_to(pen.at(x + 3., y), pen.at(x, y));
    path.close();
    if let Ok(path) = path.build() {
        let metal = linear_gradient(
            180.,
            linear_color_stop(inks.alu.opacity(pen.alpha), 0.),
            linear_color_stop(inks.alu_lo.opacity(pen.alpha), 1.),
        );
        pen.window.paint_path(path, metal);
    }
}

/// What the loop keeps: where its story and the wires' work have got to, and whether the person stopped it.
#[derive(Default)]
struct Kept {
    /// How far its own loop has got; none until it has first played, so it starts from the beginning.
    clock: Option<Duration>,
    ran: Duration,
    last: Option<Instant>,
    paused: bool,
    /// It has been drawn once.
    drawn: bool,
    /// Its sides are cropped, by how wide it was last drawn.
    narrow: bool,
}

/// 0.10.0's flagship drawn: this computer and one worker of yours, then a fleet of them, the work going between them.
#[derive(IntoElement)]
pub struct YourWorkers {
    id: ElementId,
    at: Option<f32>,
    style: StyleRefinement,
}

impl YourWorkers {
    pub fn new(id: impl Into<ElementId>) -> YourWorkers {
        YourWorkers {
            id: id.into(),
            at: None,
            style: StyleRefinement::default(),
        }
    }

    /// Where the story is, 0 to 1, as the host plays it; without, it plays its own loop while on screen.
    pub fn at(mut self, at: f32) -> YourWorkers {
        self.at = Some(at);
        self
    }
}

impl Styled for YourWorkers {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A light under what is painted, `radial-gradient`: an ellipse round `(x, y)`, its stops an ink's opacity.
fn light(
    story: Story,
    (x, y, rx, ry): (f32, f32, f32, f32),
    alpha: f32,
    ink: Hsla,
    stops: &'static [(f32, f32)],
) -> impl IntoElement {
    let gpui_kit::Rgba { r, g, b, .. } = ink.to_rgb();
    let byte = |channel: f32| (channel * 255.).round() as u8;
    let ink = format!("rgb({},{},{})", byte(r), byte(g), byte(b));
    let stops: String = (stops.iter())
        .map(|(at, much)| {
            format!(r#"<stop offset="{at}" stop-color="{ink}" stop-opacity="{much}"/>"#)
        })
        .collect();
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 1 1" preserveAspectRatio="none">"#,
            r#"<defs><radialGradient id="g">{stops}</radialGradient></defs><rect width="1" height="1" fill="url(#g)"/></svg>"#
        ),
        stops = stops
    );
    // One picture stretched to where it falls, as it grows with the story.
    Lit {
        story,
        ellipse: (x, y, rx, ry),
        picture: div()
            .size_full()
            .opacity(alpha * story.alpha())
            .child(Picture::canvas(svg, 256, 256))
            .into_any_element(),
    }
}

/// A picture laid where an ellipse of the drawing falls.
struct Lit {
    story: Story,
    ellipse: (f32, f32, f32, f32),
    picture: gpui_kit::AnyElement,
}

impl IntoElement for Lit {
    type Element = gpui_kit::Canvas<gpui_kit::AnyElement>;

    fn into_element(self) -> Self::Element {
        let Lit {
            story,
            ellipse: (x, y, rx, ry),
            mut picture,
        } = self;
        canvas(
            move |bounds, window, cx| {
                let (placed, narrow) = Story::placed(bounds);
                let (k, (left, top)) = story.view(placed, narrow);
                let room = size(px(rx * 2. * k), px(ry * 2. * k));
                let at = point(px(left + (x - rx) * k), px(top + (y - ry) * k));
                picture.prepaint_as_root(at, room.map(Into::into), window, cx);
                picture
            },
            |bounds, mut picture, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    picture.paint(window, cx);
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

/// Each worker's light going out, over and over: an element each, faded as its keyframes have it, its ring painted round
/// it, so the motion capture reads them as it does the web's circles.
fn pings(story: Story, live: Hsla) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let (placed, narrow) = Story::placed(bounds);
            let (k, (left, top)) = story.view(placed, narrow);
            let ping = |node: &Node| {
                let gone = |ran: f32| EASE_OUT.sample((ran / RUN).fract());
                let e = gone(story.ran + node.ahead);
                let grown = 1. + 2.6 * e;
                let came = win(node.a, node.b).at(story.t);
                let r = 2.3 * grown * (0.3 + 0.7 * along(story.t, node.a, node.b));
                let ring = canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let mut pen = Pen {
                            window,
                            cx,
                            scale: k,
                            origin: (f32::from(bounds.left()), f32::from(bounds.top())),
                            alpha: 1.,
                        };
                        pen.edge((0., 0., r * 2., r * 2.), r, r / 2.3, live);
                    },
                )
                .size_full();
                div()
                    .absolute()
                    .left(px(left + (node.x - r) * k) - bounds.left())
                    .top(px(top + (node.y - r) * k) - bounds.top())
                    // To the nearest 64th of a pixel, which layout keeps and would else cut to.
                    .size(px((r * 2. * k * 64.).round() / 64.))
                    .opacity(came * 0.85 * (1. - e) * story.alpha())
                    .child(ring)
                    .looping_part(
                        "ping",
                        Looped {
                            // Against where its round starts for it, partway in, where it settles.
                            scale: Some(grown / (1. + 2.6 * gone(node.ahead))),
                            ..Looped::default()
                        },
                    )
            };
            // With none of them come and nothing reading them, there is nothing to draw.
            let shown = NODES
                .iter()
                .filter(|node| READS || win(node.a, node.b).at(story.t) > 0.);
            // Laid in one box, so each stands where it is to the fraction of a pixel.
            let mut pings = div()
                .relative()
                .size_full()
                .children(shown.map(ping))
                .into_any_element();
            pings.prepaint_as_root(bounds.origin, bounds.size.map(Into::into), window, cx);
            pings
        },
        |bounds, mut pings, window, cx| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                pings.paint(window, cx);
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl RenderOnce for YourWorkers {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.your_workers;
        let still = motion::reduced_motion(cx);
        let screen = on_screen(sub(&self.id, "screen"), window, cx);
        let kept = window.use_keyed_state(sub(&self.id, "story"), cx, |_, _| Kept::default());
        let now = motion::now(cx);
        let paused = kept.read(cx).paused;
        // Before it has been drawn once nothing says whether it shows: its time starts with its first frame.
        let shows = screen.shows || !kept.read(cx).drawn;
        let moving = shows && !still && !paused && !loops::held();
        let plays = moving && self.at.is_none();
        kept.update(cx, |kept, _| {
            let since = kept.last.filter(|_| moving);
            let passed = since.map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
            kept.last = moving.then_some(now);
            kept.ran += passed;
            kept.drawn = true;
            if plays {
                kept.clock = Some(kept.clock.unwrap_or_default() + passed);
            }
        });
        if moving && !loops::sampled() {
            window.request_animation_frame();
        }
        let (clock, ran) = (kept.read(cx).clock, kept.read(cx).ran);
        let time = match (self.at, clock) {
            (Some(at), _) => at * WHOLE,
            (None, Some(clock)) if !still => {
                (clock.as_secs_f64() / LOOP.as_secs_f64()).fract() as f32
            }
            _ => REST,
        };
        let story = Story {
            t: time,
            ran: ran.as_secs_f32() % (RUN * 1000.),
            count: at_work(time),
            looping: self.at.is_none(),
            still,
        };
        let inks = Inks::of(cx);
        let draws = move |act: fn(&Story, &mut Pen, &Inks, bool)| {
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        let narrow = Story::placed(bounds).1;
                        act(&story, &mut story.pen(bounds, window, cx), &inks, !narrow);
                    });
                },
            )
            .absolute()
            .inset_0()
            .size_full()
        };
        // The light of the work, under this computer, growing as the fleet does.
        let grown = 0.35 + 0.65 * along(time, 0.46, 0.8);
        let glow = light(
            story,
            (HOME.0, HOME.1, 470. * grown, 230. * grown),
            along(time, 0.46, 0.76),
            inks.live,
            &[(0., 0.16), (0.45, 0.06), (1., 0.)],
        );
        let shade = light(
            story,
            (HOME.0, BASE.1 + BASE.3 + 1.6, 96., 5.),
            1.,
            rgb(0x1c1a17).into(),
            &[(0., 0.32), (1., 0.)],
        );
        let pause = (!still).then(|| {
            let (icon, label) = match paused {
                true => (IconName::PlayPicture, t.play),
                false => (IconName::StillPicture, t.pause),
            };
            let kept = kept.clone();
            IconButton::new(sub(&self.id, "pause"), icon, label)
                .dressed(|button| button.class(&STYLES, "pause"))
                .size(IconButtonSize::Small)
                .tooltip(Some(Placement::Above))
                .tooltip_align(Align::End)
                .on_click(move |_, window, cx| {
                    kept.update(cx, |kept, _| kept.paused = !kept.paused);
                    window.refresh();
                })
        });
        let narrow = kept.read(cx).narrow;
        let measured = canvas(
            move |bounds, window, cx| {
                let now = Story::placed(bounds).1;
                if kept.read(cx).narrow != now {
                    kept.update(cx, |kept, _| kept.narrow = now);
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full();
        let figure = el(&STYLES, "figure")
            .tag("figure")
            .on(div()
                .id(self.id.clone())
                .role(Role::Figure)
                .aria_label(t.label))
            .observed()
            .refine(&self.style)
            // As tall as the drawing is: half as tall as it is wide, or three quarters where its sides are cropped.
            .element(
                div()
                    .w_full()
                    .aspect_ratio(if narrow { 4. / 3. } else { 2. }),
            )
            .element(measured)
            .element(glow)
            .element(draws(|story, pen, inks, labels| {
                story.fleet(pen, inks, labels)
            }))
            .when(!still && shows, |figure| {
                figure.element(pings(story, inks.live))
            })
            .element(shade)
            .element(draws(|story, pen, inks, _| story.mac(pen, inks)));
        let figure = pause.into_iter().fold(figure, El::element);
        El::new().element(screen.watch(0., figure))
    }
}
