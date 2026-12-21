//! `thread/StartedTask`: a task a lead started (ADR-097), where its thread says so: one chip that stays one chip. It
//! names the task, says where it stands on the board in the board's own words (planned and counting down, working,
//! waiting on you, its pull request open with its checks, merged, done, abandoned), and which model leads it;
//! pressing it opens the task. The host keeps it current, so the end shows on the same chip.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName, TaskStatus},
    observe::Observe as _,
    primitives::{Model, ModelInfo, Pressable, TaskGlyph, ClickHandler},
};
use gpui_kit::{
    App, ElementId, IntoElement, RenderOnce, SharedString, Window,
};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/StartedTask/StartedTask.module.css");

/// Where the task stands: a running task's status, or how a settled one ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartedTone {
    Status(TaskStatus),
    Merged,
    Abandoned,
}

impl StartedTone {
    /// As the web says it: a status by its word, or `merged`, `abandoned`.
    pub fn of(word: &str) -> Option<StartedTone> {
        match word {
            "merged" => Some(StartedTone::Merged),
            "abandoned" => Some(StartedTone::Abandoned),
            "running" => Some(StartedTone::Status(TaskStatus::Running)),
            "you" => Some(StartedTone::Status(TaskStatus::Yours)),
            "done" => Some(StartedTone::Status(TaskStatus::Done)),
            "paused" => Some(StartedTone::Status(TaskStatus::Paused)),
            "queued" => Some(StartedTone::Status(TaskStatus::Queued)),
            "stopped" => Some(StartedTone::Status(TaskStatus::Stopped)),
            _ => None,
        }
    }

    /// Its class in the module (`s[tone]`).
    fn class(self) -> &'static str {
        match self {
            StartedTone::Merged => "chip merged",
            StartedTone::Abandoned => "chip abandoned",
            StartedTone::Status(TaskStatus::Running) => "chip running",
            StartedTone::Status(TaskStatus::Yours) => "chip you",
            StartedTone::Status(TaskStatus::Done) => "chip done",
            StartedTone::Status(TaskStatus::Paused) => "chip paused",
            StartedTone::Status(TaskStatus::Queued) => "chip queued",
            StartedTone::Status(TaskStatus::Stopped) => "chip stopped",
        }
    }
}

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// A started task, as a chip: its title, where it stands and who leads it. It opens the task.
#[derive(IntoElement)]
pub struct StartedTask {
    id: ElementId,
    title: SharedString,
    tone: StartedTone,
    word: SharedString,
    detail: Option<SharedString>,
    model: Option<ModelInfo>,
    on_click: Option<OnClick>,
}

impl StartedTask {
    /// `word` is where it stands, in the board's word for it: Working, Needs you, Merged.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        tone: StartedTone,
        word: impl Into<SharedString>,
    ) -> StartedTask {
        StartedTask {
            id: id.into(),
            title: title.into(),
            tone,
            word: word.into(),
            detail: None,
            model: None,
            on_click: None,
        }
    }

    /// What more the board says of it, in a few words: starts in 12s, #812 · checks pass.
    pub fn detail(mut self, detail: Option<impl Into<SharedString>>) -> StartedTask {
        self.detail = detail.map(Into::into).filter(|detail| !detail.is_empty());
        self
    }

    /// The model that leads it.
    pub fn model(mut self, model: Option<ModelInfo>) -> StartedTask {
        self.model = model;
        self
    }

    pub fn on_click(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> StartedTask {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for StartedTask {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// The mark beside the word: the board's glyph while it runs; a check for what merged; a stop for what was abandoned.
fn mark(id: &ElementId, tone: StartedTone) -> El {
    match tone {
        StartedTone::Status(status) => El::new()
            .tag("span")
            .element(TaskGlyph::new((id.clone(), "glyph"), status)),
        StartedTone::Merged => El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Check).size(11.)),
        StartedTone::Abandoned => El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Stop).size(11.)),
    }
}

impl IntoEl for StartedTask {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id;
        // Named by what it holds, in order.
        let mut name = vec![self.word.to_string(), self.title.to_string()];
        name.extend(self.detail.iter().map(ToString::to_string));
        if let Some(model) = &self.model {
            name.push(model.short.to_string());
            name.extend(model.via.iter().map(|via| format!(", {via}")));
        }
        let name: SharedString = name.join(" ").into();
        let button: ElementId = (id.clone(), "chip").into();
        let on = self.on_click;
        let forced = forced::take(Kind::new("button"));
        let (root, pointer) = Pressable {
            on_click: on.map(|on| {
                Rc::new(move |_: &_, window: &mut Window, cx: &mut App| on(window, cx))
                    as ClickHandler
            }),
            ..Pressable::new(button.clone(), name, forced)
        }
        .build(window, cx);
        let mut chip = el(&STYLES, self.tone.class())
            .tag("button")
            .attr("data-rhythm", Rhythm::Card.name())
            .id(button)
            .pointer(pointer)
            .on(root)
            .finish(|chip| chip.observe().into_any_element())
            .child(
                el(&STYLES, "stands")
                    .tag("span")
                    .child(mark(&id, self.tone))
                    .text(self.word),
            )
            .child(el(&STYLES, "title").tag("span").text(self.title));
        if let Some(detail) = self.detail {
            chip = chip.child(
                el(&STYLES, "detail")
                    .tag("span")
                    .attr("title", detail.clone())
                    .text(detail),
            );
        }
        if let Some(model) = self.model {
            chip = chip.child(
                el(&STYLES, "model")
                    .style("display", "inline-flex")
                    .styling(Model::new((id, "model"), model).short(true)),
            );
        }
        chip
    }
}
