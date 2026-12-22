//! `primitives/StepTrack`: a task's steps as a row of bars.

use std::{f32::consts::PI, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    App, Bounds, ElementId, Hsla, InteractiveElement, IntoElement, LoopPose, ParentElement,
    PathBuilder, Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, canvas, div, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::eased_number_over,
    css::{El, Module, el},
    foundations::{Moving, TaskStatus, TrackStep, loops},
    observe::{Looped, Observe as _, ObservePart as _},
    primitives::{VisuallyHidden, looping::keyframes},
    theme::colour,
};

static STYLES: Module = Module::new("primitives/StepTrack/StepTrack.module.css");

/// `.done i { transition: background-size 620ms var(--ease-fold) }`: a finished step fills with ink from its start.
const FILL: Duration = Duration::from_millis(620);
/// `animation: sheen 3.2s cubic-bezier(0.45, 0, 0.35, 1) infinite`, over 70% of it, the rest still.
const SHEEN: Duration = Duration::from_millis(3200);
const SHEEN_EASE: tokens::Easing =
    tokens::Easing::CubicBezier(tokens::CubicBezier::new(0.45, 0., 0.35, 1.));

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
    /// What the track is, in place of the kit's own.
    label: Option<SharedString>,
    /// The classes a part made of it gives its root, as `className` does (TaskHeader's `.track`).
    classes: Vec<(&'static Module, &'static str)>,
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
            label: None,
            classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// Where the task stands: it colours the step it is on. Running unless told.
    /// A class of the module of a part made of it, as a `className` it is given: its rules reach the track's own
    /// parts (`.track i`).
    pub fn class(mut self, module: &'static Module, class: &'static str) -> StepTrack {
        self.classes.push((module, class));
        self
    }

    pub fn status(mut self, status: TaskStatus) -> StepTrack {
        self.status = status;
        self
    }

    /// What the track is (`text.label`), in place of the kit's Steps.
    pub fn label(mut self, label: impl Into<SharedString>) -> StepTrack {
        self.label = Some(label.into());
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

impl RenderOnce for StepTrack {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let words = &althar_words::words().kit.primitives.step_track;
        let reduced = cx.reduce_motion();
        let status = self.status;
        let id = self.id.clone();
        let count = self.steps.len();

        let steps = self.steps.into_iter().enumerate().map(|(i, step)| {
            let step_id = ElementId::from((id.clone(), format!("step-{i}")));
            let now_step = step.state == TrackStep::Now;
            let done = step.state == TrackStep::Done;
            // The module draws the bar's colours, their changes and its edge. A step that finishes fills with ink
            // from its start (`background-size`, which the engine doesn't draw): `covered` is how far; its own
            // colour goes under it once it's covered, as `.done i` times it.
            let covered = eased_number_over(
                (step_id.clone(), "fill"),
                if done { 1. } else { 0. },
                FILL,
                tokens::EASE_FOLD,
                window,
                cx,
            );
            let ink = colour(theme.ink_fill);
            let (n5, n2) = (colour(theme.n_5), colour(theme.n_2));
            // Paused: `repeating-linear-gradient(...)`, which the engine doesn't draw either.
            let striped = now_step && status == TaskStatus::Paused;

            // The sheen over the step it is on while the task runs (`i::after`'s `linear-gradient` and an
            // animation of a share of its own width, neither of which the engine draws): 45% of the bar, from past
            // its start to past its end over the first 70% of each round.
            let gliding = now_step && status == TaskStatus::Running && !reduced;
            let glide = |at| {
                keyframes(at, &[(0., -1.1), (0.7, 2.4), (1., 2.4)], |p| {
                    SHEEN_EASE.sample(p)
                })
            };
            let sheen_id = ElementId::from((step_id.clone(), "sheen"));
            // The scene moves it, but while the gallery captures.
            let pose = move |at| LoopPose {
                share: point(glide(at), 0.),
                ..LoopPose::default()
            };
            let by_scene = match gliding {
                true => Moving::of(sheen_id.clone(), SHEEN, pose, window, cx),
                false => None,
            };
            let sheen = gliding.then(|| match &by_scene {
                Some(_) => 0.,
                None => glide(loops::phase(sheen_id.clone(), SHEEN, window, cx)),
            });

            let bar = El::new()
                .tag("i")
                .when(step.state == TrackStep::Next, |bar| {
                    // `.track i`'s `background: var(--n-3) linear-gradient(…)`, whose colour the engine can't read
                    // out of it.
                    bar.style("background-color", "var(--n-3)")
                })
                .element(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            if striped {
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
                    let light = div()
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
                        )))
                        // Sampled as the web samples `::after`, which has no box: by its own move, from
                        // `translateX(-110%)`, where its round starts.
                        .looping_part(
                            "now i::after",
                            Looped {
                                pseudo: true,
                                opacity: Some(1.),
                                shift: Some((shift + 1.1, 0.)),
                                from: (-1.1, 0.),
                                ..Looped::default()
                            },
                        );
                    match by_scene.clone() {
                        Some(moving) => bar.element(moving.draw(light)),
                        None => bar.element(light),
                    }
                });

            let state_words = match step.state {
                TrackStep::Done => words.state.done,
                TrackStep::Now => words.state.now,
                TrackStep::Seen => words.state.seen,
                TrackStep::Next => words.state.next,
            };
            // A step still to come has a class of its own only where the module gives it one.
            let name = step.state.as_str();
            let name = if STYLES.sheet().has_class(name) {
                name
            } else {
                ""
            };
            let item = el(&STYLES, name)
                .tag("li")
                .id(step_id.clone())
                .style("--i", i.to_string())
                .when(self.fresh, |item| {
                    // `.fresh li`'s `animation-delay: calc(180ms + var(--i) * 70ms)`, worked out.
                    item.style("animation-delay", format!("{}ms", 180 + 70 * i))
                })
                .on(div().id(step_id).role(Role::ListItem))
                .finish(|item| item.observe().into_any_element())
                .child(bar);
            if self.labels {
                item.child(
                    el(&STYLES, "name")
                        .tag("span")
                        .text(step.label.clone())
                        // Placed absolutely, so out of the name's line: it stays where the name is cut short.
                        .element(VisuallyHidden::new(format!(", {state_words}"))),
                )
            } else {
                item.element(VisuallyHidden::new(format!(
                    "{}, {state_words}",
                    step.label
                )))
            }
        });
        let classes = std::mem::take(&mut self.classes);
        el(&STYLES, "track")
            .tag("ol")
            .when(self.fresh, |track| track.class(&STYLES, "fresh"))
            .map(|track| {
                classes
                    .into_iter()
                    .fold(track, |track, (module, class)| track.class(module, class))
            })
            .attr("data-status", status.as_str())
            // `grid-template-columns: repeat(var(--n), minmax(0, 1fr))`, which the engine can't read a `var()` count
            // of: the count written out.
            .style(
                "grid-template-columns",
                format!("repeat({count}, minmax(0, 1fr))"),
            )
            .id(id.clone())
            .on(div()
                .id(self.id.clone())
                .role(Role::List)
                .aria_label(self.label.unwrap_or(words.label.into())))
            .finish(|track| track.observe().into_any_element())
            .refine(&self.style)
            .children(steps.collect::<Vec<_>>())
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

    /// `FinishingAStep`'s play: once Implement is finished its step reads "Implement, done" and Review's "Review,
    /// now". Where it stands is said in words hidden from the eye, and whole, though the name they follow is cut
    /// with "…" where it is too long for its step.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_step_says_where_it_stands_in_hidden_words() {
        use gpui_kit::{IntoElement, ParentElement, Styled, div, px};

        use super::StepTrack;
        use crate::primitives::harness::{app, frame, open};

        const STEPS: [&str; 5] = ["Triage", "Implement", "Review", "Verify", "Draft PR"];
        let read = |labels: bool, width: f32| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                div()
                    .w(px(width))
                    .child(StepTrack::new("track", track_of(&STEPS, 2, 2, false)).labels(labels))
                    .into_any_element()
            });
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            cx.update(|window, _| {
                crate::observe::painted_text(window)
                    .into_iter()
                    .map(|line| line.text.to_string())
                    .collect::<Vec<_>>()
            })
        };
        let state = &althar_words::words().kit.primitives.step_track.state;
        let said = [state.done, state.now, state.next].map(|state| format!(", {state}"));
        let labelled = read(true, 400.);
        for words in ["Implement", "Review", "Verify"].map(String::from) {
            assert!(labelled.contains(&words), "{labelled:?}");
        }
        for words in &said {
            assert!(labelled.contains(words), "{labelled:?}");
        }
        // Too narrow for its names: they are cut, and what is hidden after them isn't.
        let narrow = read(true, 120.);
        assert!(narrow.iter().any(|line| line.ends_with('…')), "{narrow:?}");
        for words in &said {
            assert!(narrow.contains(words), "{narrow:?}");
        }
        // Without labels the names are read out with it, not shown.
        let bare = read(false, 400.);
        for (name, state) in [
            ("Implement", state.done),
            ("Review", state.now),
            ("Verify", state.next),
        ] {
            assert!(bare.contains(&format!("{name}, {state}")), "{bare:?}");
        }
    }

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
