//! `chrome/LoadMeter/LoadPeek`: what the load meter opens to, how hard this computer works at more length, and the
//! readings alone (`LoadReadings`), which Settings › Computers lays along a row for the workspace.
//!
//! Up to the last two minutes of CPU as a line, with Althar's work's part under it, beginning where the readings do;
//! CPU and memory as figures, each with Althar's part, and swap under memory where the computer has any; its agents
//! beside them, how many are at work of the number it runs at once, fewer for now and why while it is under load, and
//! what waits; the workspace's workers, where it has any, each where it stands; each piece of Althar's work here, most
//! first, and what the rest of the computer's apps use; and a switch that takes the meter out of the bar. Cobalt is
//! always Althar's work, as it is wherever work in motion shows; the rest is ink.
//!
//! Both live in the kit's primitives rather than the chrome area's crate, beside `load.rs`, since the setup area's
//! Computers reads them too and areas never import each other.

use std::{cell::Cell, rc::Rc};

use althar_tokens as tokens;
use althar_words::types::LoadPeekText;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, FontFeatures, FontWeight, Hsla, InteractiveElement,
    IntoElement, LineCap, LineJoin, ParentElement, PathBuilder, PathStyle, Pixels, Point,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StrokeOptions,
    StyleRefinement, Styled, Window, canvas, div, point, prelude::FluentBuilder as _, px, relative,
};

use crate::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, eased_number_over, focus_ring},
    fonts::{self, Family},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName, device::device},
    observe::Observe as _,
    primitives::{
        Heading, HeadingLevel, Switch,
        load::{
            LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadWorker, WorkerState, fewer_of,
            fewer_words, percent, worker_standing,
        },
        pressable::Pressable,
    },
    text::{Case, Tracking, Typed as _},
    theme::colour,
};

/// The root's `line-height: 1.45`, which every line here inherits.
const LINE: f32 = 1.45;
/// The trace's height, as the peek draws it.
const TRACE_HEIGHT: f32 = 40.;
/// Laid along, the narrowest the readings keep four columns at (`@container (width < 720px)`).
const ALONG_BELOW: f32 = 720.;

type OnId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnHide = Rc<dyn Fn(&mut Window, &mut App)>;

fn clamp(share: f32) -> f32 {
    share.clamp(0., 1.)
}

/// `font-variant-numeric: tabular-nums`, on the root's features.
pub(crate) fn tabular() -> FontFeatures {
    fonts::features(true, true)
}

/// Words at a size, on the root's line.
fn words(size: f32, ink: Hsla, text: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .text_size(px(size))
        .line_height(relative(LINE))
        .text_color(ink)
        .child(text.into())
}

/// `.figure`: a number in its column, its digits all one width.
fn figure(ink: Hsla, text: impl Into<SharedString>) -> gpui_kit::Div {
    words(12., ink, text)
        .font_features(tabular())
        .whitespace_nowrap()
}

/// A share of the whole as a bar: Althar's part in cobalt, the rest in ink, each eased to its width
/// (`transition: width var(--slow) var(--ease)`). Decoration: the words beside it say the numbers.
fn split_bar(
    id: ElementId,
    total: f32,
    ours: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme().tokens;
    let all = clamp(total);
    let mine = all.min(clamp(ours));
    let ease = |part: &'static str, to: f32, window: &mut Window, cx: &mut App| {
        eased_number_over(
            (id.clone(), part),
            to,
            tokens::SLOW,
            tokens::EASE,
            window,
            cx,
        )
    };
    let (mine, rest) = (
        ease("ours", mine, window, cx),
        ease("rest", all - mine, window, cx),
    );
    div()
        .flex()
        .gap(px(1.))
        .h(px(4.))
        .rounded(px(99.))
        .bg(colour(theme.chip))
        .overflow_hidden()
        .child(div().h_full().w(relative(mine)).bg(colour(theme.live)))
        .child(div().h_full().w(relative(rest)).bg(colour(theme.t_3)))
        .into_any_element()
}

/// The CPU over the last readings, right to left from now: all of it as a line, Althar's part as cobalt under it.
/// Fewer readings than there is room for begin part way along, at a dot, the room before them left empty. Drawn
/// `width` by `height` on a `view` wide view box, as an SVG drawn at another size than its own scales.
fn trace(points: Vec<LoadPoint>, slots: usize, view: f32, cx: &App) -> gpui_kit::Canvas<()> {
    let theme = cx.theme().tokens;
    let (line, ours) = (colour(theme.t_3), colour(theme.live).opacity(0.22));
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let scale = f32::from(bounds.size.width) / view;
            let height = f32::from(bounds.size.height) / scale;
            let pad = 1.5;
            // The readings fill the room from the right, at now; fewer than it has room for start part way.
            let from = slots.saturating_sub(points.len());
            let x = |i: usize| (from + i) as f32 / (slots.max(2) - 1) as f32 * view;
            let y = |share: f32| pad + (1. - clamp(share)) * (height - pad * 2.);
            let paint = window.paint_scale();
            let at = |(x, y): (f32, f32)| -> Point<Pixels> {
                paint.map_point(point(
                    bounds.origin.x + px(x * scale),
                    bounds.origin.y + px(y * scale),
                ))
            };
            if points.len() > 1 {
                let mut area = PathBuilder::fill();
                area.move_to(at((x(0), y(0.))));
                for (i, reading) in points.iter().enumerate() {
                    area.line_to(at((x(i), y(reading.work))));
                }
                area.line_to(at((x(points.len() - 1), y(0.))));
                area.close();
                if let Ok(area) = area.build() {
                    window.paint_path(area, ours);
                }
                let mut stroke = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: 1.25 * scale,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..StrokeOptions::default()
                }));
                for (i, reading) in points.iter().enumerate() {
                    match i {
                        0 => stroke.move_to(at((x(i), y(reading.cpu)))),
                        _ => stroke.line_to(at((x(i), y(reading.cpu)))),
                    }
                }
                if let Ok(stroke) = stroke.build() {
                    window.paint_path(stroke, line);
                }
            }
            // Where the trace begins, when it has fewer readings than room: nothing is drawn before it.
            if let Some(first) = points.first().filter(|_| from > 0) {
                let centre = at((x(0), y(first.cpu)));
                let dot = super::ring::disc(centre, 2. * scale);
                let mut path = PathBuilder::fill();
                path.add_polygon(&dot, true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, line);
                }
            }
        },
    )
}

/// A figure, with its bar, and Althar's part under it where it has one.
#[allow(
    clippy::too_many_arguments,
    reason = "a row's parts, each a different thing the web's row takes"
)]
fn figure_row(
    id: ElementId,
    name: &str,
    shown: String,
    total: f32,
    ours: Option<f32>,
    work: Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Div {
    let theme = cx.theme().tokens;
    let row = name_and_figure(name, shown, cx).child(split_bar(
        id,
        total,
        ours.unwrap_or(0.),
        window,
        cx,
    ));
    match (ours, work) {
        (Some(ours), Some(work)) if ours > 0. => row.child(
            work_line(cx)
                .gap(px(6.))
                .child(div().size(px(6.)).rounded(px(2.)).bg(colour(theme.live)))
                .child(work),
        ),
        _ => row,
    }
}

/// `.row`: its name and its figure on one line, and under it what spans the row, 5px apart.
fn name_and_figure(name: &str, shown: String, cx: &App) -> gpui_kit::Div {
    let theme = cx.theme().tokens;
    div().flex().flex_col().gap(px(5.)).child(
        div()
            .flex()
            .items_baseline()
            // The web's only laid along; one under another, a name and its figure are never this near.
            .gap(px(10.))
            .child(
                words(12., colour(theme.t_2), name.to_owned())
                    .flex_1()
                    .min_w_0(),
            )
            .child(figure(colour(theme.t_1), shown)),
    )
}

/// `.work`: a line under a bar.
fn work_line(cx: &App) -> gpui_kit::Div {
    let theme = cx.theme().tokens;
    div()
        .flex()
        .items_center()
        .text_size(px(11.))
        .line_height(relative(LINE))
        .font_features(tabular())
        .text_color(colour(theme.t_3))
}

/// The agents beside CPU and memory, in their form: how many work of the number, all of them Althar's; under it, how
/// many more run on the workspace's workers (the number counts only this computer's), fewer for now and why, and what
/// waits.
fn agents_row(
    id: ElementId,
    agents: &LoadAgents,
    t: &LoadPeekText,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Div {
    let share = agents.busy as f32 / agents.configured.max(1) as f32;
    let away = agents.on_workers.unwrap_or(0);
    name_and_figure(
        t.agents,
        t.agents_figure(f64::from(agents.busy), f64::from(agents.configured)),
        cx,
    )
    .child(split_bar(id, share, share, window, cx))
    .when(away > 0, |row| {
        row.child(work_line(cx).child(t.on_workers(f64::from(away))))
    })
    .when_some(fewer_of(agents), |row, (at_once, why)| {
        row.child(work_line(cx).child(fewer_words(at_once, why)))
    })
    .when(agents.waiting > 0, |row| {
        row.child(work_line(cx).child(t.waiting(f64::from(agents.waiting))))
    })
}

/// How hard a computer works, as the peek reads it: the trace, then CPU, memory and its agents. Laid along a row
/// ([`LoadReadings::along`]), the trace and then a column a figure, as Settings › Computers has the workspace; else
/// one under another.
#[derive(IntoElement)]
pub struct LoadReadings {
    id: ElementId,
    load: LoadGlance,
    agents: Option<LoadAgents>,
    slots: Option<usize>,
    width: f32,
    along: bool,
    text: LoadPeekText,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl LoadReadings {
    pub fn new(id: impl Into<ElementId>, load: LoadGlance) -> LoadReadings {
        LoadReadings {
            id: id.into(),
            load,
            agents: None,
            slots: None,
            width: 276.,
            along: false,
            text: althar_words::words().kit.chrome.load_peek,
            style: StyleRefinement::default(),
        }
    }

    /// Its agents, as they stand; without them, CPU and memory alone.
    pub fn agents(mut self, agents: Option<LoadAgents>) -> LoadReadings {
        self.agents = agents;
        self
    }

    /// How many readings the trace has room for; as many as there are, unless given.
    pub fn slots(mut self, slots: Option<usize>) -> LoadReadings {
        self.slots = slots;
        self
    }

    /// The trace's width, where it is drawn at a size; laid along, it takes its column's.
    pub fn width(mut self, width: f32) -> LoadReadings {
        self.width = width;
        self
    }

    /// Laid along a row: the trace, then a column a figure; two columns, the trace over them, where it is narrower
    /// than 720px, as its own width says (GPUI has no container queries, so it reads the width it was last laid out
    /// at, as `FormRow` does).
    pub fn along(mut self, along: bool) -> LoadReadings {
        self.along = along;
        self
    }

    /// Its words, in place of the kit's.
    pub fn text(mut self, text: LoadPeekText) -> LoadReadings {
        self.text = text;
        self
    }
}

impl Styled for LoadReadings {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for LoadReadings {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let (id, t, load) = (self.id.clone(), self.text, self.load);
        let slots = self.slots.unwrap_or(load.history.len());
        let kept = window
            .use_keyed_state((id.clone(), "width"), cx, |_, _| {
                Rc::new(Cell::new(None::<f32>))
            })
            .read(cx)
            .clone();
        let narrow = |width: Option<f32>| width.is_some_and(|width| width < ALONG_BELOW);
        let two = self.along && narrow(kept.get());
        let view = self.width;

        let axis = div()
            .flex()
            .justify_between()
            .text_size(px(10.5))
            .line_height(relative(LINE))
            .text_color(colour(theme.t_3))
            .child(t.ago)
            .child(t.now);
        // Laid along, the trace is as wide as its column, and as tall as its view box says at that width.
        let drawn = trace(load.history.clone(), slots, view, cx);
        let trace = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .min_w_0()
            .child(match self.along {
                true => div()
                    .w_full()
                    .relative()
                    .child(
                        // `height: auto`: the view box's shape, at the column's width.
                        div().w_full().pt(relative(TRACE_HEIGHT / view)),
                    )
                    .child(drawn.absolute().top_0().left_0().size_full())
                    .into_any_element(),
                false => drawn.w(px(view)).h(px(TRACE_HEIGHT)).into_any_element(),
            })
            .child(axis);

        let cpu = figure_row(
            (id.clone(), "cpu").into(),
            t.cpu,
            t.percent(f64::from(percent(load.cpu))),
            load.cpu,
            load.work,
            Some(t.work(f64::from(percent(load.work.unwrap_or(0.))))),
            window,
            cx,
        );
        // Swap goes with memory, under it, so laid along they share a column.
        let memory = div()
            .flex()
            .flex_col()
            .gap(px(if self.along { 18. } else { 10. }))
            .child(figure_row(
                (id.clone(), "memory").into(),
                t.memory,
                t.memory_figure(&load.memory_used, &load.memory_total),
                load.memory,
                load.work_memory,
                Some(t.work(f64::from(percent(load.work_memory.unwrap_or(0.))))),
                window,
                cx,
            ))
            .when_some(load.swap.clone(), |memory, swap| {
                memory.child(figure_row(
                    (id.clone(), "swap").into(),
                    t.swap,
                    t.memory_figure(&swap.used, &swap.total),
                    swap.share,
                    None,
                    None,
                    window,
                    cx,
                ))
            });
        // Laid along, as wide as the wider of memory's figure and its column (`width: max-content; min-width: 100%`), so
        // its bar and swap's under it are one length.
        let memory = match self.along {
            true => div().flex().child(memory.flex_none().min_w_full()),
            false => memory,
        };
        let agents = self
            .agents
            .as_ref()
            .map(|agents| agents_row((id.clone(), "agents").into(), agents, &t, window, cx));

        let mut readings = div()
            .id(id)
            .relative()
            .flex()
            .flex_col()
            .gap(px(14.))
            .min_w_0();
        readings.style().refine(&self.style);
        let readings = match self.along {
            false => readings.child(trace).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(cpu)
                    .child(memory)
                    .children(agents),
            ),
            true => {
                // A column of the row's grid: an equal share of what the trace leaves.
                let column = |part: Option<gpui_kit::Div>| {
                    div().flex_1().flex_basis(px(0.)).min_w_0().children(part)
                };
                let readings = readings.gap(px(18.));
                match two {
                    // `grid-template-columns: repeat(2, minmax(0, 1fr))`, the trace over both.
                    true => readings
                        .child(trace)
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(30.))
                                .child(column(Some(cpu)))
                                .child(column(Some(memory))),
                        )
                        .when_some(agents, |readings, agents| {
                            readings.child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(30.))
                                    .child(column(Some(agents)))
                                    .child(column(None)),
                            )
                        }),
                    // `minmax(180px, 240px) repeat(3, minmax(0, 1fr))`: at 720px and over, the trace has its 240.
                    false => readings
                        .flex_row()
                        .items_start()
                        .gap(px(30.))
                        .child(trace.w(px(240.)).flex_none())
                        .child(column(Some(cpu)))
                        .child(column(Some(memory)))
                        .child(column(agents)),
                }
                .child(
                    // Where it is now: laid out again on the next frame where it crossed the width it goes to two
                    // columns at.
                    canvas(
                        move |bounds, window, _| {
                            let now = f32::from(bounds.size.width);
                            if narrow(kept.replace(Some(now))) != narrow(Some(now)) {
                                window.refresh();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            }
        };
        readings.observe()
    }
}

/// `.eyebrow`: `font: 500 10.5px/1 var(--font-label)`, spaced and in capitals.
fn eyebrow(cx: &App) -> gpui_kit::Div {
    div()
        .family(Family::Mono)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(10.5))
        .line_height(px(10.5))
        .tracking(Tracking::Em(0.06))
        .text_color(colour(cx.theme().tokens.t_3))
}

/// `.rowsHead`: a section's eyebrow heading, and what is beside it.
fn rows_head(
    id: ElementId,
    level: HeadingLevel,
    title: &str,
    beside: Option<&str>,
    cx: &App,
) -> gpui_kit::Div {
    let theme = cx.theme().tokens;
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .px(px(6.))
        .child(
            // Chromium names a heading by the words it draws, capitals and all.
            Heading::new(id, level, Case::Upper.of(title))
                .my(px(0.))
                .family(Family::Mono)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(10.5))
                .line_height(px(10.5))
                .tracking(Tracking::Em(0.06))
                .text_color(colour(theme.t_3)),
        )
        .when_some(beside, |head, beside| {
            head.child(eyebrow(cx).child(Case::Upper.of(beside)))
        })
}

/// `.share`: a row of the peek's lists, `13px 1fr auto`, which opens what it is where it can (`.way`).
#[allow(clippy::too_many_arguments)]
fn share(
    id: ElementId,
    name: SharedString,
    mark: Option<AnyElement>,
    centre_mark: bool,
    words: AnyElement,
    end: AnyElement,
    open: Option<super::handlers::Then>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme().tokens;
    let row = |root: gpui_kit::Stateful<gpui_kit::Div>| {
        root.flex()
            .items_start()
            .gap(px(8.))
            .w_full()
            .p(px(6.))
            .rounded(px(6.))
            .child(
                div()
                    .w(px(13.))
                    .flex_none()
                    .when(centre_mark, |mark| mark.self_center())
                    .when(!centre_mark, |mark| mark.mt(px(2.)))
                    .text_color(colour(theme.t_3))
                    .children(mark),
            )
            .child(div().flex_1().min_w_0().child(words))
            .child(end)
    };
    let item = div().id((id.clone(), "item")).role(Role::ListItem);
    match open {
        None => item.child(row(div().id(id))).into_any_element(),
        Some(open) => {
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(move |_, window, cx| open(window, cx))),
                ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
            }
            .build(window, cx);
            let paper = match pointer.hovered {
                true => colour(theme.hover_paper),
                false => colour(theme.hover_paper).opacity(0.),
            };
            let paper = eased((id, "paper"), paper, window, cx);
            let ink = window.text_style().color;
            item.child({
                let row = row(root.relative().bg(paper)).when(pointer.focus_visible, |row| {
                    row.child(focus_ring(6., FOCUS_OFFSET, cx))
                });
                crate::observe::say_colours(Some(paper), ink);
                row.observe()
            })
            .into_any_element()
        }
    }
}

/// A small meter, its share filled: a worker's CPU or memory, its number in its label.
fn meter(id: ElementId, name: String, short: &str, share: f32, cx: &App) -> impl IntoElement {
    let theme = cx.theme().tokens;
    let fill = match share >= 0.9 {
        true => theme.danger,
        false => theme.t_3,
    };
    div()
        .id(id)
        .role(Role::Image)
        .aria_label(name)
        .flex()
        .items_center()
        .gap(px(4.))
        .child(words(10., colour(theme.t_3), short.to_owned()))
        .child(
            div()
                .flex()
                .w(px(28.))
                .h(px(4.))
                .rounded(px(99.))
                .bg(colour(theme.chip))
                .overflow_hidden()
                .child(
                    div()
                        .w(relative(clamp(share)))
                        .rounded(px(99.))
                        .bg(colour(fill)),
                ),
        )
        .observe()
}

/// How hard this computer works, at length: the trace, the figures and its agents, the workspace's workers, each
/// piece of Althar's work, and the switch that takes the meter out of the bar.
#[derive(IntoElement)]
pub struct LoadPeek {
    id: ElementId,
    load: LoadGlance,
    agents: Option<LoadAgents>,
    workers: Vec<LoadWorker>,
    on_worker: Option<OnId>,
    on_open: Option<OnId>,
    on_hide: Option<OnHide>,
    slots: Option<usize>,
    heading_level: HeadingLevel,
    text: LoadPeekText,
    machine: SharedString,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl LoadPeek {
    pub fn new(id: impl Into<ElementId>, load: LoadGlance) -> LoadPeek {
        LoadPeek {
            id: id.into(),
            load,
            agents: None,
            workers: Vec::new(),
            on_worker: None,
            on_open: None,
            on_hide: None,
            slots: None,
            heading_level: HeadingLevel::H2,
            text: althar_words::words().kit.chrome.load_peek,
            machine: device().This.into(),
            style: StyleRefinement::default(),
        }
    }

    /// Its agents, as they stand; without them, CPU and memory alone.
    pub fn agents(mut self, agents: Option<LoadAgents>) -> LoadPeek {
        self.agents = agents;
        self
    }

    /// The workspace's workers, each where it stands; none listed where it has none.
    pub fn workers(mut self, workers: Vec<LoadWorker>) -> LoadPeek {
        self.workers = workers;
        self
    }

    /// Opens a worker from its row, by its id, where it is in Settings. Without it, the rows say, but aren't ways in.
    pub fn on_worker(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> LoadPeek {
        self.on_worker = Some(Rc::new(on));
        self
    }

    /// Opens a piece of work from its row, by its id. Without it, the rows say, but aren't ways in.
    pub fn on_open(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> LoadPeek {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Takes the meter out of the bar. Without it, there is no switch.
    pub fn on_hide(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LoadPeek {
        self.on_hide = Some(Rc::new(on));
        self
    }

    /// How many readings the trace has room for; it fills from the right, at now. As many as there are, unless given.
    pub fn slots(mut self, slots: Option<usize>) -> LoadPeek {
        self.slots = slots;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> LoadPeek {
        self.heading_level = level;
        self
    }

    /// Its words, in place of the kit's.
    pub fn text(mut self, text: LoadPeekText) -> LoadPeek {
        self.text = text;
        self
    }

    /// The computer, as the peek titles it: This Mac, unless told.
    pub fn machine(mut self, machine: impl Into<SharedString>) -> LoadPeek {
        self.machine = machine.into();
        self
    }
}

impl Styled for LoadPeek {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for LoadPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let (id, t, level) = (self.id.clone(), self.text, self.heading_level);
        let load = self.load;
        let cpu_left = load.cpu - load.work.unwrap_or(0.);
        let rows = load.rows.clone();

        let head = div()
            .flex()
            .items_baseline()
            .justify_between()
            .gap(px(12.))
            .mb(px(-4.))
            .child(
                Heading::new((id.clone(), "heading"), level, self.machine.clone())
                    .my(px(0.))
                    .text_size(px(13.))
                    .line_height(relative(LINE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_1)),
            );
        let readings = LoadReadings::new((id.clone(), "readings"), load)
            .agents(self.agents.clone())
            .slots(self.slots)
            .text(t);

        let list = |part: &'static str| {
            div()
                .id((id.clone(), part))
                .role(Role::List)
                .flex()
                .flex_col()
                .gap(px(1.))
        };
        let section = || div().flex().flex_col().gap(px(4.)).mx(px(-6.));

        let workers = (!self.workers.is_empty()).then(|| {
            let items: Vec<AnyElement> = self
                .workers
                .iter()
                .map(|worker| {
                    let open = self.on_worker.clone().map(|on| {
                        let at = worker.id.clone();
                        Rc::new(move |window: &mut Window, cx: &mut App| on(&at, window, cx))
                            as Rc<dyn Fn(&mut Window, &mut App)>
                    });
                    let (row, name) = worker_row(&id, worker, &t, cx);
                    share(
                        (id.clone(), format!("worker-{}", worker.id)).into(),
                        name,
                        Some(Icon::new(IconName::Worker).size(13.).into_any_element()),
                        true,
                        row.0,
                        row.1,
                        open,
                        window,
                        cx,
                    )
                })
                .collect();
            section()
                .child(rows_head(
                    (id.clone(), "workers").into(),
                    level.below(),
                    t.workers,
                    None,
                    cx,
                ))
                .child(list("workers-list").children(items).observe())
        });

        let running = rows.map(|rows| {
            let title = match self.workers.is_empty() {
                true => t.running.to_owned(),
                false => t.running_on(&self.machine),
            };
            let head = rows_head(
                (id.clone(), "running").into(),
                level.below(),
                &title,
                Some(t.cpu),
                cx,
            );
            let body = match rows.is_empty() {
                true => div()
                    .px(px(6.))
                    .py(px(4.))
                    .child(words(12., colour(theme.t_3), t.nothing_runs))
                    .into_any_element(),
                false => list("running-list")
                    .children(rows.iter().map(|row| {
                        let open = self
                            .on_open
                            .clone()
                            .filter(|_| row.opens != Some(false))
                            .map(|on| {
                                let at = row.id.clone();
                                Rc::new(move |window: &mut Window, cx: &mut App| {
                                    on(&at, window, cx)
                                })
                                    as Rc<dyn Fn(&mut Window, &mut App)>
                            });
                        let (words, end, name) = work_row(row, &t, cx);
                        share(
                            (id.clone(), format!("row-{}", row.id)).into(),
                            name,
                            row.mark
                                .map(|brand| BrandMark::new(brand).size(13.).into_any_element()),
                            false,
                            words,
                            end,
                            open,
                            window,
                            cx,
                        )
                    }))
                    .observe()
                    .into_any_element(),
            };
            section().child(head).child(body).child(
                div()
                    .flex()
                    .justify_between()
                    .pt(px(6.))
                    .px(px(6.))
                    .border_t_1()
                    .border_color(colour(theme.line))
                    .child(words(12., colour(theme.t_3), t.other_apps))
                    .child(figure(
                        colour(theme.t_3),
                        t.percent(f64::from(percent(cpu_left))),
                    )),
            )
        });

        let foot = self.on_hide.map(|on_hide| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .mt(px(-4.))
                .pt(px(10.))
                .pb(px(8.))
                .border_t_1()
                .border_color(colour(theme.line))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(words(12.5, colour(theme.t_1), t.show))
                        .child(words(11., colour(theme.t_3), t.show_note)),
                )
                .child(
                    Switch::new((id.clone(), "show"), true)
                        .label(t.show)
                        .described_by(t.show_note)
                        .on_change(move |on, window, cx| {
                            if !on {
                                on_hide(window, cx);
                            }
                        }),
                )
        });

        let mut peek = div()
            .id(id)
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt(px(12.))
            .px(px(12.))
            .pb(px(4.));
        peek.style().refine(&self.style);
        peek.child(head)
            .child(readings)
            .children(workers)
            .children(running)
            .children(foot)
            .observe()
    }
}

/// A piece of Althar's work: its title and what it is in, and its CPU with the memory it holds under it; and the
/// row's name, as Chromium reads it from what it holds.
fn work_row(row: &LoadRow, t: &LoadPeekText, cx: &App) -> (AnyElement, AnyElement, SharedString) {
    let theme = cx.theme().tokens;
    let processes = t.processes(f64::from(row.processes));
    let meta = [row.project.clone(), row.agent.clone(), Some(processes)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let cpu = t.percent(f64::from(percent(row.cpu)));
    let name = format!("{} {meta} {cpu} {}", row.title, row.memory).into();
    let ellipsed = |line: gpui_kit::Div| line.overflow_hidden().whitespace_nowrap().text_ellipsis();
    let lines = div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .min_w_0()
        .child(ellipsed(
            words(12.5, colour(theme.t_1), row.title.clone()).font_weight(FontWeight(520.)),
        ))
        .child(ellipsed(words(11., colour(theme.t_3), meta)))
        .into_any_element();
    let end = div()
        .flex()
        .flex_col()
        .items_end()
        .gap(px(1.))
        .flex_none()
        .child(figure(colour(theme.t_1), cpu))
        .child(
            words(11., colour(theme.t_3), row.memory.clone())
                .font_features(tabular())
                .whitespace_nowrap(),
        )
        .into_any_element();
    (lines, end, name)
}

/// A worker, on one line: its name, its CPU and memory where it reports them, and where it stands. Never one task
/// under it: it runs as many as its number.
fn worker_row(
    id: &ElementId,
    worker: &LoadWorker,
    t: &LoadPeekText,
    cx: &App,
) -> ((AnyElement, AnyElement), SharedString) {
    let theme = cx.theme().tokens;
    let off = worker.state == WorkerState::Offline;
    let troubled = matches!(worker.state, WorkerState::Full | WorkerState::Unready);
    let standing = worker_standing(worker, t);
    let name_ink = colour(if off { theme.t_3 } else { theme.t_1 });
    let line = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(
            words(12.5, name_ink, worker.name.clone())
                .font_weight(FontWeight(520.))
                .flex_shrink(1.)
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        .into_any_element();
    let cpu = worker.cpu.filter(|_| !off).map(|cpu| {
        (
            t.worker_cpu(f64::from(percent(cpu))),
            t.worker_cpu_short,
            cpu,
            "cpu",
        )
    });
    let memory = worker.memory.filter(|_| !off).map(|memory| {
        (
            t.worker_memory(f64::from(percent(memory))),
            t.worker_memory_short,
            memory,
            "memory",
        )
    });
    let mut name = vec![worker.name.clone()];
    let meters: Vec<AnyElement> = cpu
        .into_iter()
        .chain(memory)
        .map(|(label, short, share, part)| {
            name.push(label.clone());
            meter(
                (id.clone(), format!("{}-{part}", worker.id)).into(),
                label,
                short,
                share,
                cx,
            )
            .into_any_element()
        })
        .collect();
    name.push(standing.clone());
    let ink = match (off, troubled) {
        (true, _) => theme.t_3,
        (false, true) => theme.danger,
        (false, false) => theme.t_2,
    };
    let end = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .flex_none()
        .children(meters)
        .child(
            figure(colour(ink), standing)
                .mt(px(1.))
                .min_w(px(34.))
                .text_right(),
        )
        .into_any_element();
    ((line, end), name.join(" ").into())
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::LoadPeek;
    use crate::primitives::{
        harness::{app, click, nodes, open},
        load::{LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadWorker, WorkerAgents, WorkerState},
    };

    fn load() -> LoadGlance {
        LoadGlance {
            cpu: 0.63,
            work: Some(0.54),
            memory: 0.61,
            work_memory: Some(0.21),
            memory_used: "19.5 GB".into(),
            memory_total: "32 GB".into(),
            swap: None,
            pressure: None,
            rows: Some(vec![
                LoadRow {
                    id: "coordinator".into(),
                    title: "Coordinator".into(),
                    project: Some("Kestrel".into()),
                    opens: None,
                    agent: Some("Claude Code".into()),
                    mark: None,
                    cpu: 0.05,
                    memory: "0.8 GB".into(),
                    processes: 4,
                },
                LoadRow {
                    id: "althar".into(),
                    title: "Althar".into(),
                    project: None,
                    opens: Some(false),
                    agent: None,
                    mark: None,
                    cpu: 0.03,
                    memory: "1.1 GB".into(),
                    processes: 9,
                },
            ]),
            history: vec![
                LoadPoint {
                    cpu: 0.5,
                    work: 0.4,
                },
                LoadPoint {
                    cpu: 0.63,
                    work: 0.54,
                },
            ],
        }
    }

    /// The WithWorkers and ReadsItsNumbers stories' plays: a row opens its work by its id, a worker's opens it, and
    /// Althar itself, with nothing to open, is no way in.
    #[test]
    fn its_rows_open_what_they_are() {
        let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let mut app = app();
        let heard = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let (work, worker) = (heard.clone(), heard.clone());
            LoadPeek::new("peek", load())
                .agents(Some(LoadAgents {
                    busy: 3,
                    configured: 4,
                    at_once: 4,
                    why: None,
                    waiting: 0,
                    on_workers: Some(6),
                }))
                .workers(vec![LoadWorker {
                    id: "wkr_free".into(),
                    name: "Linux worker 98b21d".into(),
                    state: WorkerState::Free,
                    agents: Some(WorkerAgents {
                        running: 0,
                        at_once: 4,
                    }),
                    cpu: Some(0.03),
                    memory: Some(0.18),
                    away: None,
                    why: None,
                    update_next: false,
                }])
                .on_open(move |at, _, _| work.borrow_mut().push(format!("open {at}")))
                .on_worker(move |at, _, _| worker.borrow_mut().push(format!("worker {at}")))
                .into_any_element()
        });
        let nodes = nodes(cx);
        let named = |role: Role, name: &str| {
            nodes
                .iter()
                .find(|node| {
                    node.node.role() == role
                        && node
                            .node
                            .label()
                            .is_some_and(|label| label.starts_with(name))
                })
                .map(|node| node.bounds)
        };
        assert!(named(Role::Heading, "WORKERS").is_some());
        assert!(named(Role::Heading, "RUNNING ON THIS").is_some());
        assert!(named(Role::Image, "CPU 3%").is_some());
        assert!(named(Role::Button, "Althar").is_none());
        let worker = named(Role::Button, "Linux worker 98b21d CPU 3% Mem 18% Free").unwrap();
        let coordinator = named(
            Role::Button,
            "Coordinator Kestrel · Claude Code · 4 processes 5% 0.8 GB",
        )
        .unwrap();
        for at in [worker, coordinator] {
            click(at.center(), cx);
        }
        assert_eq!(*opened.borrow(), ["worker wkr_free", "open coordinator"]);
    }
}
