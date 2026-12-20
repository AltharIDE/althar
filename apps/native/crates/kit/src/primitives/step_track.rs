//! `primitives/StepTrack`: a task's steps as a row of bars.

use std::{
    f32::consts::PI,
    time::{Duration, Instant},
};

use althar_tokens as tokens;
use gpui_kit::{
    App, Bounds, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, Pixels, Point, Refineable, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{eased_number_over, eased_over, edge},
    foundations::{TaskStatus, TrackStep, loops},
    motion::{self, Transform},
    observe::Observe as _,
    primitives::{VisuallyHidden, looping::keyframes},
    theme::colour,
};

/// `.track i { height: 5px }`.
const BAR: f32 = 5.;
/// `transition: background-color 400ms var(--ease), box-shadow 400ms var(--ease)`.
const CHANGE: Duration = Duration::from_millis(400);
/// `.done i { transition: background-size 620ms var(--ease-fold) }`: a finished step fills with ink from its start.
const FILL: Duration = Duration::from_millis(620);
/// `animation: sheen 3.2s cubic-bezier(0.45, 0, 0.35, 1) infinite`, over 70% of it, the rest still.
const SHEEN: Duration = Duration::from_millis(3200);
const SHEEN_EASE: tokens::Easing =
    tokens::Easing::CubicBezier(tokens::CubicBezier::new(0.45, 0., 0.35, 1.));
/// `.fresh li { animation-delay: calc(180ms + var(--i) * 70ms) }`.
const FRESH_DELAY: Duration = Duration::from_millis(180);
const FRESH_EACH: Duration = Duration::from_millis(70);

/// One step: its name and where the task stands with it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrackItem {
    pub label: SharedString,
    pub state: TrackStep,
}

/// Where step `i` stands, given the step the task is on and the furthest it had reached.
fn step_at(i: usize, at: usize, seen: usize, done: bool) -> TrackStep {
    if done || i < at {
        TrackStep::Done
    } else if i == at {
        TrackStep::Now
    } else if i <= seen {
        TrackStep::Seen
    } else {
        TrackStep::Next
    }
}

/// A track from step names and where the task is: the step it is on, and the furthest it had reached (`trackOf`).
pub fn track_of(names: &[&str], at: usize, seen: usize, done: bool) -> Vec<TrackItem> {
    names
        .iter()
        .enumerate()
        .map(|(i, label)| TrackItem {
            label: SharedString::from(label.to_string()),
            state: step_at(i, at, seen, done),
        })
        .collect()
}

/// A task's steps as a row of bars: done in ink, the one it is on in the task's colour, the rest to come. A step that
/// finishes fills with ink from its start. Where the task stands colours the step it is on: cobalt while it runs, a
/// still bar with a faint sheen gliding over it slowly; violet when it waits on you; empty while it waits for a free
/// agent; striped when it is paused; still when stopped. With labels the step names sit under the bars; without, they
/// are read out but not shown.
#[derive(IntoElement)]
pub struct StepTrack {
    id: ElementId,
    steps: Vec<TrackItem>,
    status: TaskStatus,
    labels: bool,
    fresh: bool,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl StepTrack {
    pub fn new(id: impl Into<ElementId>, steps: Vec<TrackItem>) -> StepTrack {
        StepTrack {
            id: id.into(),
            steps,
            status: TaskStatus::Running,
            labels: false,
            fresh: false,
            style: StyleRefinement::default(),
        }
    }

    /// Where the task stands: it colours the step it is on. Running unless told.
    pub fn status(mut self, status: TaskStatus) -> StepTrack {
        self.status = status;
        self
    }

    /// The step names under the bars.
    pub fn labels(mut self, labels: bool) -> StepTrack {
        self.labels = labels;
        self
    }

    /// Just started: the bars come in one by one.
    pub fn fresh(mut self, fresh: bool) -> StepTrack {
        self.fresh = fresh;
        self
    }
}

impl Styled for StepTrack {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How a bar is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    /// One colour, with an inset hairline of another.
    Plain { background: Hsla, edge: Hsla },
    /// Paused: stripes across it (`repeating-linear-gradient(-45deg, var(--n-5) 0 3px, var(--n-2) 3px 6px)`).
    Striped,
}

/// The kit's clock now.
fn now(cx: &App) -> Instant {
    motion::now(cx)
}

impl RenderOnce for StepTrack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let words = &althar_words::words().kit.primitives.step_track;
        let reduced = cx.reduce_motion();
        let status = self.status;
        let id = self.id.clone();

        // When the track was first drawn, for the bars that come in one by one.
        let started = *window
            .use_keyed_state((id.clone(), "fresh"), cx, |_, cx| now(cx))
            .read(cx);
        let since = now(cx).saturating_duration_since(started);

        let mut track = div()
            .id(self.id.clone())
            .role(Role::List)
            .aria_label(SharedString::from(words.label))
            .flex()
            .gap(px(4.));
        track.style().refine(&self.style);

        let steps = self.steps.into_iter().enumerate().map(|(i, step)| {
            let step_id = ElementId::from((id.clone(), format!("step-{i}")));
            let now_step = step.state == TrackStep::Now;
            let (fill, name_ink, name_weight) = look(step.state, status, theme);
            let done = step.state == TrackStep::Done;
            // A step that finishes fills with ink from its start, over its own colour, which goes once it's covered;
            // one drawn done is full at once.
            let covered = eased_number_over(
                (step_id.clone(), "fill"),
                if done { 1. } else { 0. },
                FILL,
                tokens::EASE_FOLD,
                window,
                cx,
            );
            let under = window
                .use_keyed_state((step_id.clone(), "under"), cx, |_, _| fill)
                .clone();
            if !done {
                under.update(cx, |under, _| *under = fill);
            }
            let shown = if done && covered < 1. {
                *under.read(cx)
            } else {
                fill
            };
            let (background, edge_ink) = match shown {
                Fill::Plain { background, edge } => (Some(background), edge),
                Fill::Striped => (None, colour(theme.line_2)),
            };
            let background = background.map(|background| {
                eased_over(
                    (step_id.clone(), "background"),
                    background,
                    CHANGE,
                    tokens::EASE,
                    window,
                    cx,
                )
            });
            let edge_ink = eased_over(
                (step_id.clone(), "edge"),
                edge_ink,
                CHANGE,
                tokens::EASE,
                window,
                cx,
            );
            let ink = colour(theme.ink_fill);
            let (n5, n2) = (colour(theme.n_5), colour(theme.n_2));

            // The sheen over the step it is on while the task runs: 45% of the bar, from past its start to past its
            // end over the first 70% of each round.
            let sheen = (now_step && status == TaskStatus::Running && !reduced).then(|| {
                let at = loops::phase((step_id.clone(), "sheen"), SHEEN, window, cx);
                keyframes(at, &[(0., -1.1), (0.7, 2.4), (1., 2.4)], |p| {
                    SHEEN_EASE.sample(p)
                })
            });

            let bar = div()
                .relative()
                .h(px(BAR))
                .rounded_full()
                .overflow_hidden()
                .when_some(background, |bar, background| bar.bg(background))
                .shadow(vec![edge(1., edge_ink)])
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            if shown == Fill::Striped {
                                stripes(bounds, n5, n2, window);
                            }
                            if covered > 0. {
                                pill_part(bounds, covered, ink, window);
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .when_some(sheen, |bar, shift| {
                    // `linear-gradient(90deg, transparent, rgb(255 255 255 / 0.5), transparent)`, in two halves.
                    let white = |alpha: f32| Hsla {
                        h: 0.,
                        s: 0.,
                        l: 1.,
                        a: alpha,
                    };
                    bar.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(0.45 * shift))
                            .w(relative(0.45))
                            .flex()
                            .child(div().flex_1().h_full().bg(linear_gradient(
                                90.,
                                linear_color_stop(white(0.), 0.),
                                linear_color_stop(white(0.5), 1.),
                            )))
                            .child(div().flex_1().h_full().bg(linear_gradient(
                                90.,
                                linear_color_stop(white(0.5), 0.),
                                linear_color_stop(white(0.), 1.),
                            ))),
                    )
                });

            let state_words = match step.state {
                TrackStep::Done => words.state.done,
                TrackStep::Now => words.state.now,
                TrackStep::Seen => words.state.seen,
                TrackStep::Next => words.state.next,
            };
            let said = if self.labels {
                div()
                    .pr(px(6.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(11.5))
                    .text_color(colour(name_ink))
                    .font_weight(name_weight)
                    .child(step.label.clone())
                    .child(VisuallyHidden::new(format!(", {state_words}")))
                    .into_any_element()
            } else {
                VisuallyHidden::new(format!("{}, {state_words}", step.label)).into_any_element()
            };

            // `.fresh li`: in from 4px below, faded, one after another.
            let arrived = match (self.fresh, reduced) {
                (true, false) => {
                    let delay = FRESH_DELAY + FRESH_EACH * i as u32;
                    let progress = motion::ENTER.after(delay, since);
                    if progress < 1. {
                        window.request_animation_frame();
                    }
                    progress
                }
                _ => 1.,
            };

            div()
                .id(step_id.clone())
                .role(Role::ListItem)
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .opacity(arrived)
                .child(motion::moved(
                    div().flex().flex_col().gap(px(6.)).child(bar).child(said),
                    Transform {
                        dy: 4. * (1. - arrived),
                        ..Transform::NONE
                    },
                ))
                .observe()
        });
        track.children(steps.collect::<Vec<_>>()).observe()
    }
}

/// A step's bar and name, for where it stands and where the task does.
fn look(
    state: TrackStep,
    status: TaskStatus,
    theme: &tokens::Theme,
) -> (Fill, tokens::Rgba, FontWeight) {
    let plain = |background: tokens::Rgba, edge: Option<tokens::Rgba>| Fill::Plain {
        background: colour(background),
        edge: edge.map_or(Hsla::transparent_black(), colour),
    };
    let strong = FontWeight(550.);
    match state {
        TrackStep::Next => (
            plain(theme.n_3, Some(theme.line)),
            theme.t_3,
            FontWeight::NORMAL,
        ),
        TrackStep::Done => (plain(theme.ink_fill, None), theme.t_2, FontWeight::NORMAL),
        TrackStep::Seen => (plain(theme.n_5, None), theme.t_3, FontWeight::NORMAL),
        TrackStep::Now => match status {
            TaskStatus::Yours => (plain(theme.signal, None), theme.signal, strong),
            TaskStatus::Queued => (
                Fill::Plain {
                    background: Hsla::transparent_black(),
                    edge: colour(theme.t_3),
                },
                theme.t_2,
                FontWeight::NORMAL,
            ),
            TaskStatus::Paused => (Fill::Striped, theme.t_2, strong),
            TaskStatus::Stopped => (
                Fill::Plain {
                    background: Hsla::transparent_black(),
                    edge: colour(theme.t_3),
                },
                theme.t_2,
                strong,
            ),
            _ => (plain(theme.live_step, None), theme.live, strong),
        },
    }
}

/// The bar's pill: a stadium round `bounds`, as a polygon, clockwise.
fn pill(bounds: Bounds<Pixels>) -> Vec<Point<f32>> {
    let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let radius = (height / 2.).min(width / 2.);
    let mut points = Vec::new();
    const ROUND: usize = 12;
    // The right end, from its top round to its bottom, then the left end, from its bottom round to its top.
    for k in 0..=ROUND {
        let angle = -PI / 2. + PI * k as f32 / ROUND as f32;
        points.push(point(
            left + width - radius + radius * angle.cos(),
            top + radius + radius * angle.sin(),
        ));
    }
    for k in 0..=ROUND {
        let angle = PI / 2. + PI * k as f32 / ROUND as f32;
        points.push(point(
            left + radius + radius * angle.cos(),
            top + radius + radius * angle.sin(),
        ));
    }
    points
}

/// `subject` cut to the convex `clip` (Sutherland–Hodgman): both clockwise.
fn clipped(subject: &[Point<f32>], clip: &[Point<f32>]) -> Vec<Point<f32>> {
    let mut out = subject.to_vec();
    for (k, &a) in clip.iter().enumerate() {
        let b = clip[(k + 1) % clip.len()];
        let inside = |p: Point<f32>| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) >= 0.;
        let cross = |p: Point<f32>, q: Point<f32>| {
            let (d1, d2) = (
                (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x),
                (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x),
            );
            let t = d1 / (d1 - d2);
            point(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t)
        };
        let input = std::mem::take(&mut out);
        for (j, &p) in input.iter().enumerate() {
            let q = input[(j + 1) % input.len()];
            match (inside(p), inside(q)) {
                (true, true) => out.push(q),
                (true, false) => out.push(cross(p, q)),
                (false, true) => {
                    out.push(cross(p, q));
                    out.push(q);
                }
                (false, false) => {}
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

/// Fills `points` in `ink`, where the paint scale puts them.
fn fill_polygon(points: &[Point<f32>], ink: Hsla, window: &mut Window) {
    if points.len() < 3 {
        return;
    }
    let scale = window.paint_scale();
    let mut path = PathBuilder::fill();
    for (k, p) in points.iter().enumerate() {
        let at = scale.map_point(point(px(p.x), px(p.y)));
        if k == 0 {
            path.move_to(at);
        } else {
            path.line_to(at);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// The ink filling the bar from its start, `share` of it, inside its pill.
fn pill_part(bounds: Bounds<Pixels>, share: f32, ink: Hsla, window: &mut Window) {
    let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let right = left + width * share.clamp(0., 1.);
    let part = [
        point(left, top),
        point(right, top),
        point(right, top + height),
        point(left, top + height),
    ];
    fill_polygon(&clipped(&part, &pill(bounds)), ink, window);
}

/// Paused: `repeating-linear-gradient(-45deg, var(--n-5) 0 3px, var(--n-2) 3px 6px)` inside the bar's pill.
fn stripes(bounds: Bounds<Pixels>, dark: Hsla, light: Hsla, window: &mut Window) {
    let outline = pill(bounds);
    fill_polygon(&outline, light, window);
    let (left, top) = (f32::from(bounds.left()), f32::from(bounds.top()));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    // The gradient runs up and to the left from the box's centre; its stripes lie across it, at 45° the other way.
    // Along the line, from the corner it starts at (the bottom right), each 6px holds 3px of the dark.
    let (ux, uy) = (-(0.5f32).sqrt(), -(0.5f32).sqrt());
    let (vx, vy) = (-uy, ux);
    let length = width * ux.abs() + height * uy.abs();
    let (cx, cy) = (left + width / 2., top + height / 2.);
    let start = (cx - ux * length / 2., cy - uy * length / 2.);
    let reach = width + height;
    let mut at = 0.;
    while at < length {
        let (a, b) = (at, (at + 3.).min(length + 3.));
        let band = [
            point(start.0 + ux * a - vx * reach, start.1 + uy * a - vy * reach),
            point(start.0 + ux * a + vx * reach, start.1 + uy * a + vy * reach),
            point(start.0 + ux * b + vx * reach, start.1 + uy * b + vy * reach),
            point(start.0 + ux * b - vx * reach, start.1 + uy * b - vy * reach),
        ];
        // Each band clockwise, as the clip wants it.
        let mut band = band.to_vec();
        if signed_area(&band) < 0. {
            band.reverse();
        }
        fill_polygon(&clipped(&band, &outline), dark, window);
        at += 6.;
    }
}

/// Twice a polygon's signed area, positive where it runs clockwise on the screen (y down).
fn signed_area(points: &[Point<f32>]) -> f32 {
    let mut area = 0.;
    for (k, p) in points.iter().enumerate() {
        let q = points[(k + 1) % points.len()];
        area += p.x * q.y - q.x * p.y;
    }
    area
}

#[cfg(test)]
mod tests {
    use super::track_of;
    use crate::foundations::TrackStep;

    #[test]
    fn a_track_stands_where_the_task_is_and_has_been() {
        let states = |at, seen, done| {
            track_of(&["Triage", "Implement", "Review", "Verify"], at, seen, done)
                .into_iter()
                .map(|step| step.state)
                .collect::<Vec<_>>()
        };
        use TrackStep::*;
        assert_eq!(states(1, 1, false), [Done, Now, Next, Next]);
        assert_eq!(states(1, 3, false), [Done, Now, Seen, Seen]);
        assert_eq!(states(3, 3, true), [Done, Done, Done, Done]);
    }
}
