//! `coordinator/TeamDialog`: who does a task, changed before it begins or after: its plan's steps, numbered and joined
//! by a line as the plan card shows them, each with its picker and why it was picked, then how the work ends. Nothing
//! changes until the person saves; a held task can start with its new team at once.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{Module, el},
    foundations::{vocabulary::TaskEnd, vocabulary_text::task_end_text},
    observe::Observe as _,
    primitives::{Button, ButtonVariant, Dialog, LinkButton, Problem, Segmented, SegmentedOption},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

static STYLES: Module = Module::new("coordinator/TeamDialog/TeamDialog.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnEnd = Rc<dyn Fn(TaskEnd, &mut Window, &mut App)>;

/// One step of the plan.
pub struct TeamDialogStep {
    pub id: SharedString,
    pub label: SharedString,
    /// Who does it: the consumer's model picker. Not shown while the step is skipped.
    pub picker: Option<AnyElement>,
    /// Why it was picked, in a line under the picker.
    pub why: Option<SharedString>,
    /// Left out of the plan: it says so, and `on_add` puts it back.
    pub skipped: bool,
    pub on_add: Option<Then>,
    /// Who does it, once it can't change any more.
    pub locked: Option<SharedString>,
}

/// Which action is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamBusy {
    Save,
    Start,
}

/// The dialog.
#[derive(IntoElement)]
pub struct TeamDialog {
    id: ElementId,
    task: SharedString,
    steps: Vec<TeamDialogStep>,
    end: Option<(TaskEnd, OnEnd)>,
    on_save: Option<Then>,
    on_start: Option<Then>,
    on_close: Then,
    busy: Option<TeamBusy>,
    error: Option<SharedString>,
    settled: Option<SharedString>,
    save_text: Option<SharedString>,
    over: Option<AnyElement>,
}

impl TeamDialog {
    pub fn new(
        id: impl Into<ElementId>,
        task: impl Into<SharedString>,
        steps: Vec<TeamDialogStep>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> TeamDialog {
        TeamDialog {
            id: id.into(),
            task: task.into(),
            steps,
            end: None,
            on_save: None,
            on_start: None,
            on_close: Rc::new(on_close),
            busy: None,
            error: None,
            settled: None,
            save_text: None,
            over: None,
        }
    }

    /// How the work ends, where it reaches the repository's host.
    pub fn end(
        mut self,
        value: TaskEnd,
        on_change: impl Fn(TaskEnd, &mut Window, &mut App) + 'static,
    ) -> TeamDialog {
        self.end = Some((value, Rc::new(on_change)));
        self
    }

    /// Saves it; without it where it can't change any more.
    pub fn on_save(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TeamDialog {
        self.on_save = Some(Rc::new(on));
        self
    }

    /// Saves and starts it, for a task held before it started.
    pub fn on_start(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TeamDialog {
        self.on_start = Some(Rc::new(on));
        self
    }

    pub fn busy(mut self, busy: Option<TeamBusy>) -> TeamDialog {
        self.busy = busy;
        self
    }

    pub fn error(mut self, error: Option<SharedString>) -> TeamDialog {
        self.error = error;
        self
    }

    /// Save's own words, where it does something else first (`text={{ save }}`).
    pub fn save_text(mut self, words: impl Into<SharedString>) -> TeamDialog {
        self.save_text = Some(words.into());
        self
    }

    /// Why its team can't change any more, said quietly under the steps.
    pub fn settled(mut self, settled: Option<SharedString>) -> TeamDialog {
        self.settled = settled;
        self
    }

    /// What one of its pickers opened, drawn over it: every model.
    pub fn over(mut self, over: Option<impl IntoElement>) -> TeamDialog {
        self.over = over.map(IntoElement::into_any_element);
        self
    }
}

const ENDS: [TaskEnd; 4] = [
    TaskEnd::DraftPr,
    TaskEnd::ReadyPr,
    TaskEnd::PushOnly,
    TaskEnd::KeepHere,
];

fn end_value(end: TaskEnd) -> &'static str {
    match end {
        TaskEnd::DraftPr => "draft",
        TaskEnd::ReadyPr => "ready",
        TaskEnd::PushOnly => "none",
        TaskEnd::KeepHere => "here",
    }
}

impl RenderOnce for TeamDialog {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.team_dialog;
        let id = self.id;
        let named =
            |what: &str| -> ElementId { (id.clone(), SharedString::from(what.to_owned())).into() };
        let mut shown: Vec<(SharedString, SharedString, AnyElement, Option<SharedString>)> =
            Vec::new();
        for step in self.steps {
            let (body, why) = if step.skipped {
                let add = step.on_add.map(|on| {
                    LinkButton::new(named(&format!("add-{}", step.id)), text.add(&step.label))
                        .on_click(move |_, window, cx| on(window, cx))
                });
                let mut line = el(&STYLES, "line").child(
                    el(&STYLES, "none")
                        .tag("span")
                        .text(text.skipped(&step.label)),
                );
                if let Some(add) = add {
                    line = line.element(add);
                }
                (line.into_any_element(), None)
            } else if let Some(locked) = step.locked {
                (
                    el(&STYLES, "line")
                        .child(el(&STYLES, "locked").tag("span").text(locked))
                        .into_any_element(),
                    step.why,
                )
            } else {
                let mut line = el(&STYLES, "line");
                if let Some(picker) = step.picker {
                    line = line.element(picker);
                }
                (line.into_any_element(), step.why)
            };
            shown.push((step.id, step.label, body, why));
        }
        if let Some((value, on_change)) = self.end {
            let options = ENDS
                .iter()
                .map(|end| SegmentedOption::new(end_value(*end), task_end_text(*end).short))
                .collect();
            let segmented = Segmented::new(named("end"), options, Some(end_value(value).into()))
                .label(text.end)
                .on_change(move |next, window, cx| {
                    if let Some(end) = ENDS.iter().find(|end| end_value(**end) == next.as_ref()) {
                        on_change(*end, window, cx);
                    }
                });
            shown.push((
                "end".into(),
                text.end.into(),
                segmented.into_any_element(),
                Some(task_end_text(value).note),
            ));
        }
        let steps = el(&STYLES, "steps")
            .tag("ol")
            .on(div().id(named("steps")).role(Role::List))
            .observed()
            .children(
                shown
                    .into_iter()
                    .enumerate()
                    .map(|(at, (step, label, body, why))| {
                        el(&STYLES, "step")
                            .tag("li")
                            .on(div()
                                .id(named(&format!("step-{step}")))
                                .role(Role::ListItem))
                            .observed()
                            .child(
                                el(&STYLES, "num")
                                    .tag("span")
                                    .attr("aria-hidden", "true")
                                    .text((at + 1).to_string()),
                            )
                            .child(
                                el(&STYLES, "body")
                                    .child(el(&STYLES, "name").tag("span").text(label))
                                    .element(body)
                                    .when_some(why.filter(|why| !why.is_empty()), |body, why| {
                                        body.child(el(&STYLES, "why").tag("p").text(why))
                                    }),
                            )
                    }),
            );
        let busy = self.busy;
        let close = self.on_close.clone();
        let cancel = self.on_close.clone();
        let mut actions: Vec<AnyElement> = vec![
            Button::new(
                named("cancel"),
                if self.on_save.is_none() && self.on_start.is_none() {
                    text.close
                } else {
                    text.cancel
                },
            )
            .variant(ButtonVariant::Quiet)
            .disabled(busy.is_some())
            .on_click(move |_, window, cx| cancel(window, cx))
            .into_any_element(),
        ];
        let starts = self.on_start.is_some();
        if let Some(save) = self.on_save {
            actions.push(
                Button::new(
                    named("save"),
                    self.save_text.take().unwrap_or(text.save.into()),
                )
                .variant(if starts {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Ink
                })
                .busy(busy == Some(TeamBusy::Save))
                .disabled(busy == Some(TeamBusy::Start))
                .on_click(move |_, window, cx| save(window, cx))
                .into_any_element(),
            );
        }
        if let Some(start) = self.on_start {
            actions.push(
                Button::new(named("start"), text.start)
                    .variant(ButtonVariant::Ink)
                    .busy(busy == Some(TeamBusy::Start))
                    .disabled(busy == Some(TeamBusy::Save))
                    .on_click(move |_, window, cx| start(window, cx))
                    .into_any_element(),
            );
        }
        let mut dialog = Dialog::new(named("dialog"), text.title, move |window, cx| {
            close(window, cx)
        })
        .description(self.task)
        .width(560.)
        .holding(busy.is_some())
        .actions(actions)
        .child(steps);
        if let Some(settled) = self.settled.filter(|settled| !settled.is_empty()) {
            dialog = dialog.child(
                el(&STYLES, "settled")
                    .tag("p")
                    .on(div().id(named("settled")).role(Role::Status))
                    // `role="status"`, read out politely.
                    .finish(|host| {
                        host.aria(Aria {
                            live: Some(Live::Polite),
                            ..Aria::default()
                        })
                        .observe()
                        .into_any_element()
                    })
                    .text(settled),
            );
        }
        if let Some(error) = self.error.filter(|error| !error.is_empty()) {
            dialog =
                dialog.child(el(&STYLES, "problem").styling(Problem::new(named("problem"), error)));
        }
        if let Some(over) = self.over {
            dialog = dialog.child(div().absolute().child(over));
        }
        dialog
    }
}
