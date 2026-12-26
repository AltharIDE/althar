//! `thread/Thread`: a conversation's column, and the measure it shares with its composer.
//!
//! A new turn is 30 px from the last, and everything inside a turn is 14 px from what comes before it; parts that
//! belong together sit closer, each saying its rhythm on its root (`data-rhythm`), which the module's selectors read.
//! What lands in it rises into its place (`althar_kit::motion::arrivals`).

use althar_kit::css::{El, Module, el};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};

use crate::part::{Held, IntoEl, holding};

static STYLES: Module = Module::new("thread/Thread/Thread.module.css");

/// A conversation's column. Turns and messages are named articles, so a screen reader can move between them.
#[derive(IntoElement)]
pub struct Thread {
    id: ElementId,
    label: SharedString,
    busy: bool,
    children: Vec<Held>,
    style: StyleRefinement,
}

impl Thread {
    /// A thread named `label`, for assistive technology.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Thread {
        Thread {
            id: id.into(),
            label: label.into(),
            busy: false,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// More is arriving (`aria-busy`).
    pub fn busy(mut self, busy: bool) -> Thread {
        self.busy = busy;
        self
    }

    /// A part of the flow it holds, which its spacing reads.
    pub fn part(mut self, part: El) -> Thread {
        self.children.push(Held::El(part));
        self
    }

    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> Thread {
        self.children.extend(held);
        self
    }
}

impl ParentElement for Thread {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Held::Any));
    }
}

impl Styled for Thread {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Thread {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Thread {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let busy = self.busy;
        let thread = el(&STYLES, "thread")
            .tag("section")
            .attr("data-arrivals", "")
            .attr("data-thread-column", "")
            .on(div().id(self.id).role(Role::Region).aria_label(self.label))
            .observed()
            .refine(&self.style)
            // `aria-busy` on a region isn't a state a screen reader gets from the web's; it stays an attribute here.
            .when(busy, |thread| thread.attr("aria-busy", "true"));
        holding(thread, self.children)
    }
}

/// The column's width and gutters, shared by the thread and its composer so they line up.
#[derive(IntoElement)]
pub struct ThreadMeasure {
    wide: bool,
    children: Vec<Held>,
    style: StyleRefinement,
}

impl Default for ThreadMeasure {
    fn default() -> ThreadMeasure {
        ThreadMeasure::new()
    }
}

impl ThreadMeasure {
    pub fn new() -> ThreadMeasure {
        ThreadMeasure {
            wide: false,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn wide(mut self, wide: bool) -> ThreadMeasure {
        self.wide = wide;
        self
    }

    /// What it holds, the parts of a thread's flow as elements of its own tree.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> ThreadMeasure {
        self.children.extend(held);
        self
    }
}

impl ParentElement for ThreadMeasure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Held::Any));
    }
}

impl Styled for ThreadMeasure {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ThreadMeasure {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let measure =
            el(&STYLES, if self.wide { "measure wide" } else { "measure" }).refine(&self.style);
        holding(measure, self.children)
    }
}
