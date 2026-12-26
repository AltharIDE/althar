//! `thread/Furniture`: the thread's own lines, which no one said: [`ThreadDivider`], a line across it that marks a
//! change of scene (it may carry one action, and what it is built on folded under it); [`Interrupted`] and
//! [`Restarted`]; [`LimitMoved`], a usage limit the project's rule handled; [`ThreadEmpty`]; [`ModelSwap`] and
//! [`LeadLine`], who leads; and [`JumpToLatest`], the pill that takes you to what arrived below.
//!
//! The web's pill presses down by `transform: scale()`, which the engine draws as it draws every transform of a
//! scale; its `:active` background and shadow are the module's.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Heading, HeadingLevel, LinkButton, LiveDot, Model, ModelInfo, Pressable, Spinner,
        SpinnerSize, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use crate::{
    note_details::NoteDetails,
    part::{IntoEl, lazy},
};

pub(crate) static STYLES: Module = Module::new("thread/Furniture/Furniture.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Fill = Box<dyn FnOnce(El) -> El>;

fn icon(name: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(name).size(size))
}

fn rule() -> El {
    el(&STYLES, "rule").tag("span").attr("aria-hidden", "true")
}

/// A line across the thread that marks a change of scene: the lead changed, the task resumed. It may carry one action.
#[derive(IntoElement)]
pub struct ThreadDivider {
    id: ElementId,
    icon: IconName,
    children: Fill,
    details: Option<SharedString>,
    action: Option<(SharedString, Then)>,
}

impl ThreadDivider {
    /// `children` fills what the line says.
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        children: impl FnOnce(El) -> El + 'static,
    ) -> ThreadDivider {
        ThreadDivider {
            id: id.into(),
            icon,
            children: Box::new(children),
            details: None,
            action: None,
        }
    }

    /// What the line says, as words.
    pub fn said(
        id: impl Into<ElementId>,
        icon: IconName,
        said: impl Into<SharedString>,
    ) -> ThreadDivider {
        let said: SharedString = said.into();
        ThreadDivider::new(id, icon, move |span| span.text(said))
    }

    /// What the line is built on, such as a host's raw answer: folded under it as Details.
    pub fn details(mut self, details: impl Into<SharedString>) -> ThreadDivider {
        self.details = Some(details.into());
        self
    }

    /// The one action it may carry.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        on_action: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ThreadDivider {
        self.action = Some((label.into(), Rc::new(on_action)));
        self
    }
}

impl RenderOnce for ThreadDivider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for ThreadDivider {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id;
        // Not role=separator: a separator's content is hidden from assistive technology, and this one says something.
        let mut line = el(&STYLES, "divider")
            .child(icon(self.icon, 11.))
            .child((self.children)(El::new().tag("span")))
            .child(rule());
        if let Some((label, on)) = self.action {
            let action: ElementId = (id.clone(), "action").into();
            line = line.child(el(&STYLES, "action").element(lazy(move |_, _| {
                LinkButton::new(action, label).on_click(move |_, window, cx| on(window, cx))
            })));
        }
        match self.details {
            None => line,
            Some(details) => el(&STYLES, "withDetails")
                .child(line)
                .child(NoteDetails::new((id, "details"), details).into_el(window, cx)),
        }
    }
}

/// You interrupted the agent's turn here, with the composer's square. The task kept going.
#[derive(IntoElement)]
pub struct Interrupted;

impl RenderOnce for Interrupted {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Interrupted {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        el(&STYLES, "stopped")
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Square).size(10.).filled(true)),
            )
            .text(words().kit.thread.interrupted.interrupted)
    }
}

/// Althar restarted while the task ran. It first checks what had already happened, so nothing is done twice, then
/// carries on. Asking you is only for when that check can't tell.
#[derive(IntoElement)]
pub struct Restarted {
    id: ElementId,
    checking: bool,
}

impl Restarted {
    pub fn new(id: impl Into<ElementId>) -> Restarted {
        Restarted {
            id: id.into(),
            checking: false,
        }
    }

    pub fn checking(mut self, checking: bool) -> Restarted {
        self.checking = checking;
        self
    }
}

impl RenderOnce for Restarted {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Restarted {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.restarted;
        let mark = if self.checking {
            El::new()
                .tag("span")
                .element(Spinner::new((self.id.clone(), "spinner")).size(SpinnerSize::Small))
        } else {
            icon(IconName::Corner, 11.)
        };
        el(&STYLES, "divider")
            .tag("output")
            .on(div().id(self.id).role(Role::Status))
            .finish(|line| {
                line.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(mark)
            .child(El::new().tag("span").text(if self.checking {
                t.checking
            } else {
                t.carried_on
            }))
            .child(rule())
    }
}

/// A usage limit the project's rule handled: the work moved, and says so. Or no one was free, and it waits.
#[derive(IntoElement)]
pub struct LimitMoved {
    id: ElementId,
    what: SharedString,
    to: Option<ModelInfo>,
    runtime: SharedString,
    resets: SharedString,
    project: SharedString,
}

impl LimitMoved {
    /// `what` moved or waits: The lead, Review. `runtime` ran out, until `resets`, by `project`'s rule.
    pub fn new(
        id: impl Into<ElementId>,
        what: impl Into<SharedString>,
        runtime: impl Into<SharedString>,
        resets: impl Into<SharedString>,
        project: impl Into<SharedString>,
    ) -> LimitMoved {
        LimitMoved {
            id: id.into(),
            what: what.into(),
            to: None,
            runtime: runtime.into(),
            resets: resets.into(),
            project: project.into(),
        }
    }

    /// The model it moved to. Without one, it waits.
    pub fn to(mut self, to: Option<ModelInfo>) -> LimitMoved {
        self.to = to;
        self
    }
}

impl RenderOnce for LimitMoved {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for LimitMoved {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.limit_moved;
        let line = el(&STYLES, "gc")
            .attr("data-rhythm", Rhythm::Change.name())
            .child(icon(IconName::Clock, 11.));
        let line = match self.to {
            Some(to) => line
                .child(
                    el(&STYLES, "gcTitle")
                        .tag("span")
                        .text(t.moved_to(&self.what)),
                )
                .child(
                    El::new()
                        .style("display", "inline-flex")
                        .styling(Model::new((self.id, "model"), to).short(true).strong(true)),
                )
                .child(el(&STYLES, "gcNote").tag("span").text(format!(
                    "· {}",
                    t.moved_why(&self.runtime, &self.resets, &self.project)
                ))),
            None => line
                .child(
                    el(&STYLES, "gcTitle")
                        .tag("span")
                        .text(t.waits(&self.what, &self.resets)),
                )
                .child(
                    el(&STYLES, "gcNote")
                        .tag("span")
                        .text(format!("· {}", t.waits_why(&self.runtime))),
                ),
        };
        line.child(rule())
    }
}

/// An empty conversation: what it is for, before anything is said.
#[derive(IntoElement)]
pub struct ThreadEmpty {
    id: ElementId,
    kicker: Option<SharedString>,
    title: SharedString,
    children: Option<Fill>,
    heading_level: HeadingLevel,
}

impl ThreadEmpty {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ThreadEmpty {
        ThreadEmpty {
            id: id.into(),
            kicker: None,
            title: title.into(),
            children: None,
            heading_level: HeadingLevel::H2,
        }
    }

    pub fn kicker(mut self, kicker: Option<impl Into<SharedString>>) -> ThreadEmpty {
        self.kicker = kicker.map(Into::into).filter(|kicker| !kicker.is_empty());
        self
    }

    /// What it says under the title, to fill.
    pub fn children(mut self, children: impl FnOnce(El) -> El + 'static) -> ThreadEmpty {
        self.children = Some(Box::new(children));
        self
    }

    /// The title's rank in the page's outline.
    pub fn heading_level(mut self, level: HeadingLevel) -> ThreadEmpty {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for ThreadEmpty {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for ThreadEmpty {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let mut empty = el(&STYLES, "empty");
        if let Some(kicker) = self.kicker {
            empty = empty.child(el(&STYLES, "kicker").tag("span").text(kicker));
        }
        let tag = match self.heading_level {
            HeadingLevel::H1 => "h1",
            HeadingLevel::H2 => "h2",
            HeadingLevel::H3 => "h3",
            HeadingLevel::H4 => "h4",
            HeadingLevel::H5 => "h5",
            HeadingLevel::H6 => "h6",
        };
        empty = empty.child(el(&STYLES, "emptyTitle").tag(tag).styling(Heading::new(
            (self.id, "title"),
            self.heading_level,
            self.title,
        )));
        match self.children {
            Some(fill) => empty.child(fill(el(&STYLES, "emptyText").tag("p"))),
            None => empty,
        }
    }
}

/// The lead changed mid-thread: who took over, and what it picks up from.
#[derive(IntoElement)]
pub struct ModelSwap {
    id: ElementId,
    to: ModelInfo,
    note: Option<SharedString>,
}

impl ModelSwap {
    pub fn new(id: impl Into<ElementId>, to: ModelInfo) -> ModelSwap {
        ModelSwap {
            id: id.into(),
            to,
            note: None,
        }
    }

    /// What it picks up from.
    pub fn note(mut self, note: Option<impl Into<SharedString>>) -> ModelSwap {
        self.note = note.map(Into::into).filter(|note| !note.is_empty());
        self
    }
}

impl RenderOnce for ModelSwap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for ModelSwap {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.model_line;
        let line = el(&STYLES, "swap")
            .child(El::new().tag("span").text(t.changed_to))
            .child(
                el(&STYLES, "swapModel")
                    .style("display", "inline-flex")
                    .styling(Model::new((self.id, "model"), self.to)),
            );
        match self.note {
            Some(note) => line.child(
                el(&STYLES, "swapNote")
                    .tag("span")
                    .text(format!("· {note}")),
            ),
            None => line,
        }
    }
}

/// Once a task has started, who leads it is one line at the top of the thread.
#[derive(IntoElement)]
pub struct LeadLine {
    id: ElementId,
    model: ModelInfo,
    why: SharedString,
}

impl LeadLine {
    /// `why` is why the coordinator recommended it.
    pub fn new(
        id: impl Into<ElementId>,
        model: ModelInfo,
        why: impl Into<SharedString>,
    ) -> LeadLine {
        LeadLine {
            id: id.into(),
            model,
            why: why.into(),
        }
    }
}

impl RenderOnce for LeadLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for LeadLine {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.model_line;
        el(&STYLES, "swap")
            .child(El::new().tag("span").text(t.lead))
            .child(
                el(&STYLES, "swapModel")
                    .style("display", "inline-flex")
                    .styling(Model::new((self.id, "model"), self.model)),
            )
            .child(
                el(&STYLES, "swapNote")
                    .tag("span")
                    .text(format!("· {} · {}", t.recommended, self.why)),
            )
    }
}

/// You scrolled up and things arrived below: a pill that takes you there.
#[derive(IntoElement)]
pub struct JumpToLatest {
    id: ElementId,
    count: Option<u32>,
    on_jump: Then,
}

impl JumpToLatest {
    pub fn new(
        id: impl Into<ElementId>,
        on_jump: impl Fn(&mut Window, &mut App) + 'static,
    ) -> JumpToLatest {
        JumpToLatest {
            id: id.into(),
            count: None,
            on_jump: Rc::new(on_jump),
        }
    }

    /// How many things arrived below. Without it, the pill says only that it goes to the latest.
    pub fn count(mut self, count: Option<u32>) -> JumpToLatest {
        self.count = count;
        self
    }
}

impl RenderOnce for JumpToLatest {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for JumpToLatest {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.jump_to_latest;
        let some = self.count.filter(|count| *count > 0);
        let said: SharedString = match some {
            Some(count) => t.new(f64::from(count)).into(),
            None => t.latest.into(),
        };
        // Named by what it holds: its words, and the words only a reader hears.
        let name: SharedString = match some {
            Some(_) => format!("{said} , {}", t.goes).into(),
            None => said.clone(),
        };
        let forced = forced::take(Kind::new("button"));
        let (root, pointer) = Pressable {
            on_click: Some({
                let on = self.on_jump;
                Rc::new(move |_, window, cx| on(window, cx))
            }),
            ..Pressable::new(self.id.clone(), name, forced)
        }
        .build(window, cx);
        let mut pill = el(&STYLES, "jump")
            .tag("button")
            .id(self.id.clone())
            .pointer(pointer)
            .on(root)
            .finish(|pill| pill.observe().into_any_element());
        if some.is_some() {
            pill = pill.element(LiveDot::new((self.id, "dot")).pulse(true));
        }
        pill = pill.text(said);
        if some.is_some() {
            pill = pill.element(VisuallyHidden::new(format!(", {}", t.goes)));
        }
        pill.child(icon(IconName::Down, 11.))
    }
}
