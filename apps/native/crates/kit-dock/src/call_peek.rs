//! `dock/CallPeek`: a call of the person's in the dock: why it needs them, the choices, what the agent knows, and the
//! button that records the answer. The button is never greyed out: pressed with nothing chosen, it says so.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{
        Button, ButtonVariant, ChoiceOption, Choices, FieldError, Problem, ProblemSize,
        ProblemWords,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{peek_detail, peek_foot, peek_head_words, peek_section};

static STYLES: Module = Module::new("dock/CallPeek/CallPeek.module.css");

/// One way to answer the call.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CallOption {
    pub id: SharedString,
    pub label: SharedString,
    #[serde(default)]
    pub note: Option<SharedString>,
}

/// What a story's JSON gives the peek beside its handlers and its error.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CallPeekProps {
    pub title: SharedString,
    /// Why it needs you.
    pub because: Option<SharedString>,
    pub detail: Option<SharedString>,
    pub options: Vec<CallOption>,
    /// What the agent knows.
    pub evidence: Vec<SharedString>,
    /// What answering releases.
    pub releases: Option<SharedString>,
    /// The choice, where the caller holds it.
    pub choice: Option<SharedString>,
    pub default_choice: Option<SharedString>,
    pub recording: bool,
}

/// What records an answer: the chosen option's id.
pub type Record = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A call of the person's, in the dock.
#[derive(IntoElement)]
pub struct CallPeek {
    id: ElementId,
    props: CallPeekProps,
    on_record: Option<Record>,
    on_choice_change: Option<Record>,
    error: Option<ProblemWords>,
}

impl CallPeek {
    pub fn new(id: impl Into<ElementId>, props: CallPeekProps) -> CallPeek {
        CallPeek {
            id: id.into(),
            props,
            on_record: None,
            on_choice_change: None,
            error: None,
        }
    }

    pub fn on_record(
        mut self,
        record: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> CallPeek {
        self.on_record = Some(Rc::new(record));
        self
    }

    pub fn on_choice_change(
        mut self,
        change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> CallPeek {
        self.on_choice_change = Some(Rc::new(change));
        self
    }

    /// Why the last answer didn't go, on a line of its own under the buttons.
    pub fn error(mut self, error: impl Into<ProblemWords>) -> CallPeek {
        self.error = Some(error.into());
        self
    }
}

/// What the peek keeps of itself: the choice where the caller doesn't hold it, and whether a press found none.
#[derive(Default)]
struct Kept {
    choice: Option<SharedString>,
    missing: bool,
}

impl RenderOnce for CallPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.dock.call_peek;
        let id = self.id;
        let props = self.props;
        let default = props.default_choice.clone();
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, move |_, _| Kept {
            choice: default,
            missing: false,
        });
        let controlled = props.choice.is_some();
        let (choice, missing) = {
            let kept = kept.read(cx);
            (props.choice.clone().or(kept.choice.clone()), kept.missing)
        };
        let options = props
            .options
            .iter()
            .map(|option| {
                let one = ChoiceOption::new(option.id.clone(), option.label.clone());
                match &option.note {
                    Some(note) => one.note(note.clone()),
                    None => one,
                }
            })
            .collect();
        let changed = self.on_choice_change.clone();
        let choosing = kept.clone();
        let mut choices = Choices::new((id.clone(), "choices"), options, choice.clone())
            .label(text.choice)
            .on_change(move |next, window, cx| {
                choosing.update(cx, |kept, _| {
                    if !controlled {
                        kept.choice = Some(next.clone());
                    }
                    kept.missing = false;
                });
                if let Some(changed) = &changed {
                    changed(&next, window, cx);
                }
            });
        if missing {
            choices = choices.described_by(text.missing);
        }
        let record = self.on_record.clone();
        let pressing = kept.clone();
        let button = Button::new((id.clone(), "record"), text.record)
            .variant(ButtonVariant::Signal)
            .busy(props.recording)
            .on_click(move |_, window, cx| match &choice {
                None => pressing.update(cx, |kept, _| kept.missing = true),
                Some(choice) => {
                    if let Some(record) = &record {
                        record(choice, window, cx);
                    }
                }
            });
        let after = match (missing, props.releases) {
            (true, _) => {
                Some(El::new().element(FieldError::new((id.clone(), "missing"), text.missing)))
            }
            (false, Some(releases)) => Some(El::new().tag("span").text(releases)),
            (false, None) => None,
        };
        let evidence = (!props.evidence.is_empty()).then(|| {
            peek_section(
                &id,
                text.knows.into(),
                [el(&STYLES, "evidence")
                    .tag("ul")
                    .on(div().id((id.clone(), "evidence")).role(Role::List))
                    .observed()
                    .children(props.evidence.iter().enumerate().map(|(at, line)| {
                        El::new()
                            .tag("li")
                            .on(div()
                                .id((id.clone(), SharedString::from(format!("evidence-{at}"))))
                                .role(Role::ListItem))
                            .observed()
                            .text(line.clone())
                    }))],
            )
        });
        let foot = peek_foot(
            [
                Some(El::new().element(button)),
                after,
                self.error.map(|error| {
                    el(&STYLES, "problem").tag("span").element(
                        Problem::new((id.clone(), "error"), error).size(ProblemSize::Small),
                    )
                }),
            ]
            .into_iter()
            .flatten(),
        );
        El::new()
            .style("display", "contents")
            .children(peek_head_words(&id, props.title, props.because))
            .when_some(props.detail, |peek, detail| peek.child(peek_detail(detail)))
            .child(peek_section(
                &id,
                text.choice.into(),
                [El::new().element(choices)],
            ))
            .when_some(evidence, |peek, evidence| peek.child(evidence))
            .child(foot)
    }
}
