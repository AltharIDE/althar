//! `thread/WorkStep`: a step of the work in a task's thread: a new change, a change shipped, a pull request merged. A
//! small stamp where Althar's name stands on its other lines, then a few words, and its button at their end. It never
//! wraps: what doesn't fit ends in an ellipsis, the whole on hover.
//!
//! The action's `font: inherit; font-weight: 550` is set on the link button in Rust: the engine's `styling` carries a
//! class's box, place and colour onto a component, not its font.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    primitives::LinkButton,
};
use gpui_kit::{
    App, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Styled as _, Window, px,
};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/WorkStep/WorkStep.module.css");

/// A change started is work under way, in cobalt; one shipped or merged is done, in green.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    #[default]
    New,
    Done,
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;
type Fill = Box<dyn FnOnce(El) -> El>;

/// Its one way on, at the end of its line: "Keep them together", "Drop it".
pub struct Action {
    pub label: SharedString,
    pub on_press: Press,
    pub busy: bool,
}

/// A step of the work.
#[derive(IntoElement)]
pub struct WorkStep {
    id: ElementId,
    stamp: SharedString,
    tone: Tone,
    words: Fill,
    title: Option<SharedString>,
    action: Option<Action>,
}

impl WorkStep {
    /// What happened, in a word or two: "New change", "Shipped", "Merged".
    pub fn new(id: impl Into<ElementId>, stamp: impl Into<SharedString>) -> WorkStep {
        WorkStep {
            id: id.into(),
            stamp: stamp.into(),
            tone: Tone::New,
            words: Box::new(|words| words),
            title: None,
            action: None,
        }
    }

    pub fn tone(mut self, tone: Tone) -> WorkStep {
        self.tone = tone;
        self
    }

    /// A few words.
    pub fn said(mut self, said: impl Into<SharedString>) -> WorkStep {
        let said: SharedString = said.into();
        self.words = Box::new(move |words| words.text(said));
        self
    }

    /// A few words, the change named in ink, its branch as code: what the span holds, to fill.
    pub fn said_with(mut self, fill: impl FnOnce(El) -> El + 'static) -> WorkStep {
        self.words = Box::new(fill);
        self
    }

    /// The whole of it, on hover, where it doesn't fit on its line.
    pub fn title(mut self, title: impl Into<SharedString>) -> WorkStep {
        self.title = Some(title.into());
        self
    }

    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        busy: bool,
        on_press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> WorkStep {
        self.action = Some(Action {
            label: label.into(),
            on_press: Rc::new(on_press),
            busy,
        });
        self
    }
}

impl RenderOnce for WorkStep {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for WorkStep {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let mut step = el(&STYLES, "step")
            .tag("p")
            .attr("data-rhythm", Rhythm::Fold.name());
        if let Some(title) = self.title {
            step = step.attr("title", title);
        }
        step = step
            .child(
                el(
                    &STYLES,
                    if self.tone == Tone::Done {
                        "stamp done"
                    } else {
                        "stamp"
                    },
                )
                .tag("span")
                .text(self.stamp),
            )
            .child((self.words)(el(&STYLES, "words").tag("span")));
        if let Some(Action {
            label,
            on_press,
            busy,
        }) = self.action
        {
            let id: ElementId = (self.id, "action").into();
            let mut action = el(&STYLES, "action").style("display", "inline-flex");
            if busy {
                action = action.attr("aria-busy", "true");
            }
            step = step.child(
                action.styling(
                    LinkButton::new(id, label)
                        // `.action { font: inherit; font-weight: 550 }`: the line's own size, which the engine's
                        // `styling` (box, place, colour) doesn't carry onto a component.
                        .text_size(px(12.5))
                        .font_weight(FontWeight(550.))
                        .disabled(busy)
                        .on_click(move |_, window, cx| on_press(window, cx)),
                ),
            );
        }
        step
    }
}
