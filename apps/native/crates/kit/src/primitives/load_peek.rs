//! `chrome/LoadMeter/LoadPeek`'s readings (`LoadReadings`): how hard a computer works, the trace of its last readings,
//! then CPU, memory with swap under it, and its agents, each figure a row of `LoadPeek.module.css`'s `.row` with a bar
//! split into Althar's part and the rest.
//!
//! They live in the kit's primitives rather than the chrome area's crate, beside `load.rs`, since the setup area's
//! Computers lays them along a row for the workspace and areas never import each other. The peek itself, which holds
//! them over the workers and the work, is the chrome area's.

use althar_tokens as tokens;
use gpui_kit::{
    App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, prelude::FluentBuilder as _, px, relative,
};

use crate::{
    ActiveTheme,
    control::eased_number_over,
    css::{El, Module, el},
    foundations::picture::{Picture, css},
    primitives::load::{LoadAgents, LoadGlance, LoadPoint, fewer_of, fewer_words, percent},
    theme::colour,
};

/// The module the readings and the peek that holds them are styled by.
pub static PEEK: Module = Module::new("chrome/LoadMeter/LoadPeek.module.css");

fn clamp(share: f32) -> f32 {
    share.clamp(0., 1.)
}

/// `Number.prototype.toFixed(1)`: the nearest tenth, a tie going up, as JavaScript writes it.
pub fn to_fixed1(number: f64) -> String {
    // The double's exact decimal digits, then rounded half up on them.
    let exact = format!("{:.40}", number.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, "0"));
    let digits: Vec<u8> = fraction.bytes().map(|b| b - b'0').collect();
    let mut tenths: u64 = whole.parse::<u64>().unwrap_or(0) * 10 + u64::from(digits[0]);
    let rest = &digits[1..];
    if rest.first().is_some_and(|d| *d >= 5) {
        tenths += 1;
    }
    let sign = if number < 0. && tenths > 0 { "-" } else { "" };
    format!("{sign}{}.{}", tenths / 10, tenths % 10)
}

/// `width: <share>%`, as an inline style.
fn percent_of(share: f32) -> String {
    format!("{:.4}%", share * 100.)
}

/// A share of the whole as a bar: Althar's part in cobalt, the rest in ink. Decoration: the words beside it say the
/// numbers. The bar is the module's (`.bar`, `.ours`, `.rest`); each part's width eases over `--slow` as the share
/// changes, which the engine doesn't draw for a size, so the easing is made here and given as the inline `width`.
#[derive(IntoElement)]
pub struct SplitBar {
    id: ElementId,
    total: f32,
    ours: f32,
}

impl SplitBar {
    pub fn new(id: impl Into<ElementId>, total: f32, ours: f32) -> SplitBar {
        SplitBar {
            id: id.into(),
            total,
            ours,
        }
    }

    /// `<SplitBar>`'s tree.
    pub(super) fn tree(self, window: &mut Window, cx: &mut App) -> El {
        let all = clamp(self.total);
        let mine = all.min(clamp(self.ours));
        // `.bar i { transition: width var(--slow) var(--ease) }`, nothing with less motion.
        let width = |part: &str, share: f32, window: &mut Window, cx: &mut App| {
            eased_number_over(
                (self.id.clone(), SharedString::from(part.to_string())),
                share,
                tokens::SLOW,
                tokens::EASE,
                window,
                cx,
            )
        };
        let (ours, rest) = (
            width("ours", mine, window, cx),
            width("rest", all - mine, window, cx),
        );
        el(&PEEK, "bar")
            .tag("span")
            .attr("aria-hidden", "true")
            .child(el(&PEEK, "ours").tag("i").style("width", percent_of(ours)))
            .child(el(&PEEK, "rest").tag("i").style("width", percent_of(rest)))
    }
}

impl RenderOnce for SplitBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.tree(window, cx)
    }
}

/// How far past its box the trace's dot and line may draw: the dot's radius.
const OUT: f32 = 2.;

/// The CPU over the last readings, right to left from now: all of it as a line, Althar's part as cobalt under it.
/// Fewer readings than there is room for begin part way along, at a dot, the room before them left empty. Drawn as the
/// web's `<svg>` is, from the same path data: the engine draws no `<path>`, so the document stays hand-written beside
/// the `.spark` element that sizes and places it.
#[derive(IntoElement)]
pub struct Trace {
    points: Vec<LoadPoint>,
    slots: usize,
    width: f32,
    height: f32,
    /// Laid along a row, it is as wide as its column (`.along .spark`), not at its width.
    along: bool,
}

impl Trace {
    pub fn new(points: Vec<LoadPoint>, slots: usize, width: f32, height: f32) -> Trace {
        Trace {
            points,
            slots,
            width,
            height,
            along: false,
        }
    }

    fn along(mut self, along: bool) -> Trace {
        self.along = along;
        self
    }

    /// The document the web's `<svg>` is: its area, its line and the dot it begins at, in the theme's inks.
    pub fn document(&self, line: Hsla, ours: Hsla) -> String {
        let (width, height) = (f64::from(self.width), f64::from(self.height));
        let pad = 1.5;
        let count = self.points.len();
        let from = self.slots.saturating_sub(count);
        let room = (self.slots.max(2) - 1) as f64;
        let x = |i: usize| to_fixed1(((from + i) as f64 / room) * width);
        let y = |v: f32| to_fixed1(pad + (1. - f64::from(clamp(v))) * (height - pad * 2.));
        let mut body = String::new();
        if count > 1 {
            let mut area = format!("M{} {}", x(0), y(0.));
            for (i, point) in self.points.iter().enumerate() {
                area.push_str(&format!("L{} {}", x(i), y(point.work)));
            }
            area.push_str(&format!("L{} {}Z", x(count - 1), y(0.)));
            let mut trail = String::new();
            for (i, point) in self.points.iter().enumerate() {
                let step = if i == 0 { 'M' } else { 'L' };
                trail.push_str(&format!("{step}{} {}", x(i), y(point.cpu)));
            }
            body.push_str(&format!(
                r#"<path d="{area}" fill="{}" fill-opacity="0.22"/><path d="{trail}" fill="none" stroke="{}" stroke-width="1.25" stroke-linejoin="round" stroke-linecap="round"/>"#,
                css(ours),
                css(line),
            ));
        }
        if count > 0 && from > 0 {
            body.push_str(&format!(
                r#"<circle cx="{}" cy="{}" r="2" fill="{}"/>"#,
                x(0),
                y(self.points[0].cpu),
                css(line)
            ));
        }
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="-{OUT} -{OUT} {w} {h}">{body}</svg>"#,
            w = self.width + 2. * OUT,
            h = self.height + 2. * OUT,
        )
    }

    /// `<svg className={s.spark} width height>`.
    pub(super) fn tree(&self, cx: &App) -> El {
        let theme = cx.theme().tokens;
        let document = self.document(colour(theme.t_3), colour(theme.live));
        // The picture sits in a box of the svg's own size, which GPUI measures where the engine doesn't find the
        // width of an `<svg>`'s picture; laid along, it is as wide as its column and as tall as its view box says at
        // that width (`.along .spark { height: auto }`).
        let picture = Picture::new(document);
        // `overflow: visible`: the document is `OUT` larger all round than the box, so what it begins and ends with
        // isn't cut in half at the box's edge.
        let over = || div().absolute().top(px(-OUT)).left(px(-OUT));
        let picture = if self.along {
            let shape = div().w_full().pt(relative(self.height / self.width));
            // As much larger as the drawing is itself, so it keeps its shape.
            let (across, down) = (relative(-OUT / self.width), relative(-OUT / self.height));
            let over = (div().absolute().top(down).bottom(down))
                .left(across)
                .right(across);
            div()
                .relative()
                .w_full()
                .child(shape)
                .child(over.child(picture))
        } else {
            let over = over()
                .w(px(self.width + 2. * OUT))
                .h(px(self.height + 2. * OUT));
            (div().relative().flex_none())
                .w(px(self.width))
                .h(px(self.height))
                .child(over.child(picture))
        };
        el(&PEEK, "spark")
            .tag("svg")
            .attr("aria-hidden", "true")
            .element(picture)
    }
}

impl RenderOnce for Trace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.tree(cx)
    }
}

/// One reading as a row (`.row`): its name and figure, a bar of the whole with Althar's part, and Althar's part said
/// under it where there is any. Settings' Computers draws the workspace's spend the same way.
#[derive(IntoElement)]
pub struct Figure {
    id: ElementId,
    name: SharedString,
    figure: SharedString,
    total: f32,
    ours: Option<f32>,
    work: Option<SharedString>,
}

impl Figure {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        figure: impl Into<SharedString>,
        total: f32,
        ours: Option<f32>,
    ) -> Figure {
        Figure {
            id: id.into(),
            name: name.into(),
            figure: figure.into(),
            total,
            ours,
            work: None,
        }
    }

    /// What Althar's part is said as, under the bar.
    pub fn work(mut self, work: impl Into<SharedString>) -> Figure {
        self.work = Some(work.into());
        self
    }

    /// `<Figure>`'s tree.
    pub(super) fn tree(self, window: &mut Window, cx: &mut App) -> El {
        let shows = self.ours.is_some_and(|ours| ours > 0.);
        el(&PEEK, "row")
            .child(el(&PEEK, "name").tag("span").text(self.name))
            .child(el(&PEEK, "figure").tag("span").text(self.figure))
            .child(SplitBar::new(self.id, self.total, self.ours.unwrap_or(0.)).tree(window, cx))
            .when(shows, |row| {
                row.child(
                    el(&PEEK, "work")
                        .tag("span")
                        .child(el(&PEEK, "key").tag("i").attr("aria-hidden", "true"))
                        .text(self.work.unwrap_or_default()),
                )
            })
    }
}

impl RenderOnce for Figure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.tree(window, cx)
    }
}

/// The agents beside CPU and memory, in their form: how many work of the number, all of them Althar's; under it, how
/// many more run on the workspace's workers (the number counts only this computer's), fewer for now and why, and what
/// waits.
#[derive(IntoElement)]
pub struct Agents {
    id: ElementId,
    agents: LoadAgents,
}

impl Agents {
    pub fn new(id: impl Into<ElementId>, agents: LoadAgents) -> Agents {
        Agents {
            id: id.into(),
            agents,
        }
    }

    /// `<Agents>`'s tree.
    pub(super) fn tree(self, window: &mut Window, cx: &mut App) -> El {
        let t = &althar_words::words().kit.chrome.load_peek;
        let agents = self.agents;
        let share = agents.busy as f32 / agents.configured.max(1) as f32;
        let fewer = fewer_of(&agents);
        let away = agents.on_workers.unwrap_or(0);
        let work = |words: SharedString| el(&PEEK, "work").tag("span").text(words);
        el(&PEEK, "row")
            .child(el(&PEEK, "name").tag("span").text(t.agents))
            .child(
                el(&PEEK, "figure")
                    .tag("span")
                    .text(t.agents_figure(f64::from(agents.busy), f64::from(agents.configured))),
            )
            .child(SplitBar::new(self.id, share, share).tree(window, cx))
            .when(away > 0, |row| {
                row.child(work(t.on_workers(f64::from(away)).into()))
            })
            .when_some(fewer, |row, (at_once, why)| {
                row.child(work(fewer_words(at_once, why).into()))
            })
            .when(agents.waiting > 0, |row| {
                row.child(work(t.waiting(f64::from(agents.waiting)).into()))
            })
    }
}

impl RenderOnce for Agents {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.tree(window, cx)
    }
}

/// How hard a computer works, as the peek reads it: the trace, then CPU, memory and its agents (`LoadReadings`).
/// `along` lays them along a row, the trace and then a column a figure, as Settings' Computers has the workspace.
#[derive(IntoElement)]
pub struct LoadReadings {
    id: ElementId,
    load: LoadGlance,
    agents: Option<LoadAgents>,
    slots: Option<usize>,
    width: f32,
    along: bool,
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
        }
    }

    pub fn agents(mut self, agents: Option<LoadAgents>) -> LoadReadings {
        self.agents = agents;
        self
    }

    /// How many readings the trace has room for; as many as there are, unless given.
    pub fn slots(mut self, slots: Option<usize>) -> LoadReadings {
        self.slots = slots;
        self
    }

    /// The trace's width, in px.
    pub fn width(mut self, width: f32) -> LoadReadings {
        self.width = width;
        self
    }

    pub fn along(mut self, along: bool) -> LoadReadings {
        self.along = along;
        self
    }
}

impl RenderOnce for LoadReadings {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &althar_words::words().kit.chrome.load_peek;
        let load = self.load;
        let id = self.id;
        let slots = self.slots.unwrap_or(load.history.len());
        let trace = el(&PEEK, "trace")
            .child(
                Trace::new(load.history.clone(), slots, self.width, 40.)
                    .along(self.along)
                    .tree(cx),
            )
            .child(
                el(&PEEK, "axis")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .child(El::new().tag("span").text(t.ago))
                    .child(El::new().tag("span").text(t.now)),
            );
        let cpu = Figure::new(
            (id.clone(), "cpu"),
            t.cpu,
            t.percent(f64::from(percent(load.cpu))),
            load.cpu,
            load.work,
        )
        .work(t.work(f64::from(percent(load.work.unwrap_or(0.)))))
        .tree(window, cx);
        // Swap goes with memory, under it, so laid along they share a column.
        let memory = el(&PEEK, "memory")
            .child(
                Figure::new(
                    (id.clone(), "memory"),
                    t.memory,
                    t.memory_figure(&load.memory_used, &load.memory_total),
                    load.memory,
                    load.work_memory,
                )
                .work(t.work(f64::from(percent(load.work_memory.unwrap_or(0.)))))
                .tree(window, cx),
            )
            .when_some(load.swap.as_ref(), |memory, swap| {
                memory.child(
                    Figure::new(
                        (id.clone(), "swap"),
                        t.swap,
                        t.memory_figure(&swap.used, &swap.total),
                        swap.share,
                        None,
                    )
                    .tree(window, cx),
                )
            });
        let agents = self
            .agents
            .map(|agents| Agents::new((id.clone(), "agents"), agents).tree(window, cx));
        el(&PEEK, "readings")
            .when(self.along, |readings| readings.class(&PEEK, "along"))
            .child(trace)
            .child(
                el(&PEEK, "machine")
                    .child(cpu)
                    .child(memory)
                    .when_some(agents, |machine, agents| machine.child(agents)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Trace, to_fixed1};
    use crate::primitives::load::LoadPoint;

    #[test]
    fn tenths_are_written_as_javascript_writes_them() {
        assert_eq!(to_fixed1(0.25), "0.3");
        assert_eq!(to_fixed1(13.75), "13.8");
        assert_eq!(to_fixed1(1.45), "1.4"); // 1.45 is a little under, as a double
        assert_eq!(to_fixed1(276.), "276.0");
        assert_eq!(to_fixed1(0.04), "0.0");
    }

    /// A trace with fewer readings than room begins part way, at a dot, with nothing before it; one reading is a dot
    /// alone; with room for them all, no dot.
    #[test]
    fn a_trace_begins_where_its_readings_do() {
        let point = |cpu| LoadPoint { cpu, work: 0.1 };
        let part = Trace::new(vec![point(0.5), point(0.6)], 40, 276., 40.)
            .document(gpui_kit::black(), gpui_kit::black());
        assert!(part.contains("<circle cx=\"268.9\" cy=\"20.0\""), "{part}");
        assert!(
            part.contains("d=\"M268.9 38.5L268.9 34.8L276.0 34.8L276.0 38.5Z\""),
            "{part}"
        );
        let one = Trace::new(vec![point(0.5)], 40, 276., 40.)
            .document(gpui_kit::black(), gpui_kit::black());
        assert!(one.contains("<circle") && !one.contains("<path"));
        let full = Trace::new(vec![point(0.5), point(0.6)], 2, 276., 40.)
            .document(gpui_kit::black(), gpui_kit::black());
        assert!(
            !full.contains("<circle") && full.contains("M0.0 20.0L276.0 16.3"),
            "{full}"
        );
    }
}
