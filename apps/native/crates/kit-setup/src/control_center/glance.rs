//! What a module shows at a glance: where something stands in a word ([`ControlLine`]), the agents one under another
//! ([`ControlAgents`]), marks as many to a row as there is room for ([`ControlMarks`]), and where something stands in
//! words ([`ControlWords`]).

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    control::edge,
    foundations::{Brand, BrandChip},
    primitives::{VisuallyHidden, provided},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, BoxShadow, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, point, prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

use super::{ControlLineText, modules::Narrow};

/// What a module shows at a glance, and what it says in words: the module's name is made of its glances' words, as a
/// button's is of the text inside it.
pub trait Glance: IntoElement {
    fn words(&self) -> SharedString;
}

/// The kit's words for a line (`controlLineText`).
pub fn control_line_text() -> &'static ControlLineText {
    &words().kit.setup.control_line
}

/// A line's words, each in place of the kit's where given.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LineText {
    /// What a screen reader hears after a line only the person can fix: needs you.
    pub yours: Option<SharedString>,
}

impl LineText {
    fn yours(&self) -> SharedString {
        self.yours
            .clone()
            .unwrap_or_else(|| control_line_text().yours.into())
    }
}

/// How a line stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineTone {
    /// It can't run for now, and comes back by itself.
    Quiet,
    /// Only the person can fix it: in violet with a dot.
    Yours,
}

/// A chip on the frosted sheet: flat, its hairline the page's (`.flatChip`).
fn flat_chip(brand: Option<Brand>, size: f32, cx: &App) -> BrandChip {
    BrandChip::new(brand)
        .size(size)
        .shadow(vec![edge(1., colour(cx.theme().tokens.line))])
}

/// Where something stands, in a word under its name: quiet, or violet with a dot where only the person can put it
/// right, which a screen reader hears as "needs you". In a narrow module it runs on rather than being cut short.
#[derive(IntoElement)]
pub struct ControlLine {
    words: SharedString,
    tone: Option<LineTone>,
    text: LineText,
}

impl ControlLine {
    pub fn new(words: impl Into<SharedString>) -> ControlLine {
        ControlLine {
            words: words.into(),
            tone: None,
            text: LineText::default(),
        }
    }

    pub fn tone(mut self, tone: Option<LineTone>) -> ControlLine {
        self.tone = tone;
        self
    }

    pub fn text(mut self, text: LineText) -> ControlLine {
        self.text = text;
        self
    }
}

impl Glance for ControlLine {
    fn words(&self) -> SharedString {
        match self.tone {
            Some(LineTone::Yours) => format!("{}, {}", self.words, self.text.yours()).into(),
            _ => self.words.clone(),
        }
    }
}

/// `vertical-align: middle` for the line's dot: its margin box's middle on the baseline plus half the x-height, in
/// the line's 11px Inter on 1.35. From the line box's top to the dot's.
const DOT_TOP: f32 = 4.9;

impl RenderOnce for ControlLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let yours = self.tone == Some(LineTone::Yours);
        let narrow = provided::<Narrow>().is_some_and(|narrow| narrow.0);
        div()
            .relative()
            .flex()
            .items_start()
            .min_w(px(0.))
            .overflow_hidden()
            .text_size(px(11.))
            .line_height(relative(1.35))
            .text_color(colour(if yours { theme.signal } else { theme.t_3 }))
            .when(yours, |line| {
                line.child(
                    div()
                        .flex_none()
                        .mt(px(DOT_TOP))
                        .mr(px(5.))
                        .size(px(6.))
                        .rounded(px(99.))
                        .bg(colour(theme.signal)),
                )
            })
            .child(
                div()
                    .min_w(px(0.))
                    .map(|words| match narrow {
                        true => words,
                        false => words.truncate(),
                    })
                    .child(self.words),
            )
            .when(yours, |line| {
                line.child(VisuallyHidden::new(format!(", {}", self.text.yours())))
            })
    }
}

/// An agent at a glance.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentGlance {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    /// One line: how many accounts while all is well, or what is off.
    pub line: SharedString,
    #[serde(default)]
    pub tone: Option<LineTone>,
}

/// The agents, one under another, each with a word on where it stands: inside the Agents module, spread down its
/// height.
#[derive(IntoElement)]
pub struct ControlAgents {
    agents: Rc<[AgentGlance]>,
    text: LineText,
}

impl ControlAgents {
    pub fn new(agents: impl Into<Rc<[AgentGlance]>>) -> ControlAgents {
        ControlAgents {
            agents: agents.into(),
            text: LineText::default(),
        }
    }

    pub fn text(mut self, text: LineText) -> ControlAgents {
        self.text = text;
        self
    }
}

impl Glance for ControlAgents {
    fn words(&self) -> SharedString {
        let words: Vec<String> = self
            .agents
            .iter()
            .map(|agent| {
                let line = ControlLine::new(agent.line.clone())
                    .tone(agent.tone)
                    .text(self.text.clone());
                format!("{} {}", agent.name, line.words())
            })
            .collect();
        words.join(" ").into()
    }
}

impl RenderOnce for ControlAgents {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // `display: grid; align-content: space-evenly; gap: 10px`, as a column spread evenly.
        div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_evenly()
            .gap(px(10.))
            .children(self.agents.iter().map(|agent| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_w(px(0.))
                    .child(flat_chip(agent.brand, 30., cx))
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colour(theme.t_1))
                                    .truncate()
                                    .child(agent.name.clone()),
                            )
                            .child(
                                ControlLine::new(agent.line.clone())
                                    .tone(agent.tone)
                                    .text(self.text.clone()),
                            ),
                    )
            }))
    }
}

/// A mark at a glance.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkGlance {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    /// Not connected: drawn faint.
    #[serde(default)]
    pub faint: bool,
    /// It needs the person: a violet dot on it.
    #[serde(default)]
    pub yours: bool,
}

/// Marks, small, as many to a row as there is room for, faint for what isn't set up, a dot on what needs you: inside
/// the code hosts module, in the middle of what the module has to spare.
#[derive(IntoElement)]
pub struct ControlMarks {
    marks: Rc<[MarkGlance]>,
    text: LineText,
}

impl ControlMarks {
    pub fn new(marks: impl Into<Rc<[MarkGlance]>>) -> ControlMarks {
        ControlMarks {
            marks: marks.into(),
            text: LineText::default(),
        }
    }

    pub fn text(mut self, text: LineText) -> ControlMarks {
        self.text = text;
        self
    }

    fn said(&self, mark: &MarkGlance) -> SharedString {
        match mark.yours {
            true => format!("{}, {}", mark.name, self.text.yours()).into(),
            false => mark.name.clone(),
        }
    }
}

impl Glance for ControlMarks {
    fn words(&self) -> SharedString {
        let words: Vec<SharedString> = self.marks.iter().map(|mark| self.said(mark)).collect();
        words.join(" ").into()
    }
}

impl RenderOnce for ControlMarks {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let dot_ring = BoxShadow {
            color: colour(theme.paper),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.5),
            inset: false,
        };
        // `margin-block: auto`: in the middle of what the module has to spare, between its head and its line.
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(8.))
            .gap_y(px(7.))
            .my_auto()
            .children(self.marks.iter().map(|mark| {
                div()
                    .relative()
                    .flex()
                    .when(mark.faint, |mark| mark.opacity(0.38))
                    .child(flat_chip(mark.brand, 24., cx))
                    .child(VisuallyHidden::new(self.said(mark)))
                    .when(mark.yours, |mark| {
                        mark.child(
                            div()
                                .absolute()
                                .top(px(-2.))
                                .right(px(-2.))
                                .size(px(7.))
                                .rounded(px(99.))
                                .bg(colour(theme.signal))
                                .shadow(vec![dot_ring.clone()]),
                        )
                    })
            }))
    }
}

/// Where something stands in words, with a quieter line under them, which wraps up to three lines: inside a module
/// with nothing to count.
#[derive(IntoElement)]
pub struct ControlWords {
    title: SharedString,
    line: Option<SharedString>,
    brand: Option<Brand>,
    mark: Option<AnyElement>,
}

impl ControlWords {
    /// Where it stands, in a few words: Connected as balazs.
    pub fn new(title: impl Into<SharedString>) -> ControlWords {
        ControlWords {
            title: title.into(),
            line: None,
            brand: None,
            mark: None,
        }
    }

    /// A quieter line under it, which wraps: what always asks you.
    pub fn line(mut self, line: impl Into<SharedString>) -> ControlWords {
        self.line = Some(line.into());
        self
    }

    /// The mark of the product it is about, before the words.
    pub fn brand(mut self, brand: Brand) -> ControlWords {
        self.brand = Some(brand);
        self
    }

    /// Any other picture before the words, 30px square: a project's mark.
    pub fn mark(mut self, mark: impl IntoElement) -> ControlWords {
        self.mark = Some(mark.into_any_element());
        self
    }
}

impl Glance for ControlWords {
    fn words(&self) -> SharedString {
        super::modules::joined(std::iter::once(&self.title).chain(self.line.as_ref()))
    }
}

impl RenderOnce for ControlWords {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w(px(0.))
            .when_some(self.brand, |words, brand| {
                words.child(flat_chip(Some(brand), 30., cx))
            })
            .children(self.mark)
            .child(
                div()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colour(theme.t_1))
                            .child(self.title),
                    )
                    .when_some(self.line, |words, line| {
                        words.child(
                            div()
                                .text_size(px(11.5))
                                .line_height(relative(1.45))
                                .text_color(colour(theme.t_3))
                                .line_clamp(3)
                                .child(line),
                        )
                    }),
            )
    }
}
