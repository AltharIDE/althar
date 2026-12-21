//! `LoadPeek.tsx`'s readings, as the shared kit will have them: how hard a computer works (the trace of its last
//! readings, then CPU, memory with swap under it, and its agents), each figure a row of `LoadPeek.module.css`'s `.row`
//! with a bar split into Althar's part and the rest. Settings' Computers draws the same rows for the workspace and its
//! workers (`packages/ui/layers.js`' LOAD), so they are written here as the shared kit would have them
//! (`althar_kit::primitives::load`), to be swapped for its own once it has them.

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, FontFeatures, FontWeight, Hsla, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder as _, px, relative,
};

use althar_kit::{
    ActiveTheme,
    control::eased_number_over,
    foundations::picture::{Picture, css},
    theme::colour,
};

use super::load::{LoadAgents, LoadGlance, LoadPoint, fewer_of, fewer_words, percent};

/// `font-variant-numeric: tabular-nums`, beside the root's own features.
pub fn tabular<E: Styled>(part: E) -> E {
    let mut features: Vec<(String, u32)> = tokens::root::FONT_FEATURES
        .iter()
        .map(|(tag, value)| (tag.to_string(), *value))
        .collect();
    features.push(("tnum".into(), 1));
    part.font_features(FontFeatures(std::sync::Arc::new(features)))
}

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

/// A share of the whole as a bar: Althar's part in cobalt, the rest in ink. Decoration: the words beside it say the
/// numbers. Each part's width eases over `--slow` as the share changes.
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
}

impl RenderOnce for SplitBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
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
        div()
            .flex()
            .gap(px(1.))
            .h(px(4.))
            .w_full()
            .rounded(px(99.))
            .bg(colour(theme.chip))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .w(relative(ours))
                    .bg(colour(theme.live)),
            )
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .w(relative(rest))
                    .bg(colour(theme.t_3)),
            )
    }
}

/// The CPU over the last readings, right to left from now: all of it as a line, Althar's part as cobalt under it.
/// Fewer readings than there is room for begin part way along, at a dot, the room before them left empty. Drawn as the
/// web's `<svg>` is, from the same path data.
#[derive(IntoElement)]
pub struct Trace {
    points: Vec<LoadPoint>,
    slots: usize,
    width: f32,
    height: f32,
}

impl Trace {
    pub fn new(points: Vec<LoadPoint>, slots: usize, width: f32, height: f32) -> Trace {
        Trace {
            points,
            slots,
            width,
            height,
        }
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
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>"#,
            w = self.width,
            h = self.height,
        )
    }
}

impl RenderOnce for Trace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let document = self.document(colour(theme.t_3), colour(theme.live));
        div()
            .flex_none()
            .w(px(self.width))
            .h(px(self.height))
            .child(Picture::new(document))
    }
}

/// `.row`'s figure and name (`.name`, `.figure`): a reading's first line.
fn head(name: SharedString, figure: SharedString, cx: &App) -> impl IntoElement {
    let theme = cx.theme().tokens;
    // `align-items: baseline` on the web: the two are one size on one line, so their tops are where their baselines
    // put them, and GPUI's flex finds no baseline in a box of words.
    div()
        .flex()
        .items_start()
        .justify_between()
        .child(
            div()
                .min_w(px(0.))
                .text_size(px(12.))
                .text_color(colour(theme.t_2))
                .child(name),
        )
        .child(tabular(
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(colour(theme.t_1))
                .whitespace_nowrap()
                .child(figure),
        ))
}

/// `.work`: a line under a reading's bar, small and quiet, with the cobalt key where it is Althar's part.
fn under(key: bool, words: SharedString, cx: &App) -> impl IntoElement {
    let theme = cx.theme().tokens;
    tabular(
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(colour(theme.t_3)),
    )
    .when(key, |line| {
        line.child(
            div()
                .flex_none()
                .size(px(6.))
                .rounded(px(2.))
                .bg(colour(theme.live)),
        )
    })
    .child(words)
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
}

impl RenderOnce for Figure {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let shows = self.ours.is_some_and(|ours| ours > 0.);
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(head(self.name, self.figure, cx))
            .child(SplitBar::new(self.id, self.total, self.ours.unwrap_or(0.)))
            .when(shows, |row| {
                row.child(under(true, self.work.unwrap_or_default(), cx))
            })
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
}

impl RenderOnce for Agents {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &althar_words::words().kit.chrome.load_peek;
        let agents = self.agents;
        let share = agents.busy as f32 / agents.configured.max(1) as f32;
        let fewer = fewer_of(&agents);
        let away = agents.on_workers.unwrap_or(0);
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(head(
                t.agents.into(),
                t.agents_figure(f64::from(agents.busy), f64::from(agents.configured))
                    .into(),
                cx,
            ))
            .child(SplitBar::new(self.id, share, share))
            .when(away > 0, |row| {
                row.child(under(false, t.on_workers(f64::from(away)).into(), cx))
            })
            .when_some(fewer, |row, (at_once, why)| {
                row.child(under(false, fewer_words(at_once, why).into(), cx))
            })
            .when(agents.waiting > 0, |row| {
                row.child(under(
                    false,
                    t.waiting(f64::from(agents.waiting)).into(),
                    cx,
                ))
            })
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &althar_words::words().kit.chrome.load_peek;
        let theme = cx.theme().tokens;
        let load = self.load;
        let id = self.id;
        let slots = self.slots.unwrap_or(load.history.len());
        let trace = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(Trace::new(load.history.clone(), slots, self.width, 40.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(10.5))
                    .text_color(colour(theme.t_3))
                    .child(t.ago)
                    .child(t.now),
            );
        let cpu = Figure::new(
            (id.clone(), "cpu"),
            t.cpu,
            t.percent(f64::from(percent(load.cpu))),
            load.cpu,
            load.work,
        )
        .work(t.work(f64::from(percent(load.work.unwrap_or(0.)))));
        let memory = div()
            .flex()
            .flex_col()
            .gap(px(if self.along { 18. } else { 10. }))
            .child(
                Figure::new(
                    (id.clone(), "memory"),
                    t.memory,
                    t.memory_figure(&load.memory_used, &load.memory_total),
                    load.memory,
                    load.work_memory,
                )
                .work(t.work(f64::from(percent(load.work_memory.unwrap_or(0.))))),
            )
            .when_some(load.swap.as_ref(), |memory, swap| {
                memory.child(Figure::new(
                    (id.clone(), "swap"),
                    t.swap,
                    t.memory_figure(&swap.used, &swap.total),
                    swap.share,
                    None,
                ))
            });
        let agents = self
            .agents
            .map(|agents| Agents::new((id.clone(), "agents"), agents).into_any_element());
        if self.along {
            // `.along`: the trace's column, then a column each for CPU, memory and the agents, 30px apart. The
            // container query that folds it to two columns under 720px is the consumer's width to give.
            let column = |part: AnyElement| div().flex_1().min_w(px(0.)).child(part);
            return div()
                .flex()
                .items_start()
                .gap(px(30.))
                .min_w(px(0.))
                .child(div().flex_none().w(px(240.)).min_w(px(180.)).child(trace))
                .child(column(cpu.into_any_element()))
                .child(column(memory.into_any_element()))
                .when_some(agents, |row, agents| row.child(column(agents)))
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .min_w(px(0.))
            .child(trace)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(cpu)
                    .child(memory)
                    .when_some(agents, |machine, agents| machine.child(agents)),
            )
            .into_any_element()
    }
}

/// `font-weight: 520`, the titles' weight on Inter's variable axis.
pub const TITLE_WEIGHT: FontWeight = FontWeight(520.);

#[cfg(test)]
mod tests {
    use super::{Trace, to_fixed1};
    use crate::load_meter::load::LoadPoint;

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
