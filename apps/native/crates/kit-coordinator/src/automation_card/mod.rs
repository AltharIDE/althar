//! `coordinator/AutomationCard`: an automation as one card, the same wherever it shows: in the coordinator's
//! conversation when it proposes or changes one, and on the automation's own page, where it is how you change it. The
//! plan card's own frame, head and foot, with the automation's mark where a task's card names the task. Its rows: when
//! it runs, who leads each run, who reviews it, and what it ends in; what the coordinator changed shows what it was,
//! struck through. Once it is on, the conversation folds it to a line ([`AutomationNote`]); asked to resume it or run
//! it now, it is a small ask ([`AutomationAsk`]).
//!
//! `onTimeChange` and its field: GPUI has no `<input type="time">`, so "Another time…" takes its time in a field of
//! hours and minutes on a 24-hour clock ([`another`]), without Chromium's picker button or its 12-hour locale form,
//! and with one tab stop where Chromium has one for each segment (← and → move between them).

mod another;
mod ask;
mod note;
mod pick;
mod prompt;
#[cfg(test)]
mod tests;

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Icon, IconName},
    primitives::{Button, ButtonProps, ButtonVariant, KeyValues, LinkButton},
};
use althar_words::{types::AutomationCardText, words};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

pub use ask::*;
pub use note::*;
pub use pick::{AutomationChoice, AutomationChoiceAsks};

static STYLES: Module = Module::new("coordinator/AutomationCard/AutomationCard.module.css");
static LAUNCH: Module = Module::new("coordinator/TaskLaunch/TaskLaunch.module.css");

/// Days of the week and a time, as "Another time…" sets them: days as ISO numbers them, 1 for Monday; the time on a
/// 24-hour clock, 09:00.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AutomationTime {
    pub days: Vec<u8>,
    pub at: SharedString,
}

/// Who a picker is for: the lead of each run, or its reviewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationRole {
    Lead,
    Review,
}

/// What the consumer's picker is given: the seat it picks for, and whose pick it is, for its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomationPick {
    pub role: AutomationRole,
    pub owner: SharedString,
}

/// A row's review: none, or a reviewer in the picker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationReview {
    pub on: bool,
    /// What it was, where the coordinator changed it.
    pub was: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationStage {
    /// In the conversation: nothing runs until it is turned on.
    #[default]
    Proposed,
    /// The coordinator changed it, each old value struck through.
    Changed,
    /// On its own page, where it is changed: no kicker, no name, no foot.
    Kept,
}

/// What a story's JSON gives the card beside its handlers, its picker and its limits.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationCardProps {
    pub name: SharedString,
    pub project: SharedString,
    /// What each run is asked, as the person would say it to the coordinator.
    pub prompt: SharedString,
    pub stage: AutomationStage,
    /// Changed, and still on: the change holds from its next run.
    pub holds: bool,
    /// The prompt is a field from the start, ready to type.
    pub writing: bool,
    pub prompt_missing: bool,
    pub when: Vec<AutomationChoice>,
    pub when_value: SharedString,
    /// When it runs next, in words: tomorrow at 9:00.
    pub next: Option<SharedString>,
    pub when_was: Option<SharedString>,
    /// Days and a time of the person's own, from "Another time…", starting from these.
    pub time: Option<AutomationTime>,
    /// The label a choice that asks for one starts from.
    pub label: Option<SharedString>,
    pub lead_was: Option<SharedString>,
    /// No row for a run that is itself a review.
    pub review: Option<AutomationReview>,
    pub ends: Vec<AutomationChoice>,
    pub ends_value: SharedString,
    pub ends_was: Option<SharedString>,
    pub busy: bool,
}

/// A choice that asks for a label, with the label set.
type OnLabel = Rc<dyn Fn(SharedString, SharedString, &mut Window, &mut App)>;
pub(crate) type Act = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type ActWith<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type Picker = Rc<dyn Fn(AutomationPick, &mut Window, &mut App) -> AnyElement>;

/// What the card keeps across frames.
#[derive(Default)]
struct Kept {
    limits_shown: bool,
    /// What opens in place under When: days and a time, or a label for the choice that asks one, by its value.
    another: bool,
    asking: Option<SharedString>,
    /// Which opening this is: what is set in place starts afresh with each.
    opening: usize,
    /// Set as a pick opens something of its own, so shutting the menu doesn't take focus back.
    away: Rc<Cell<bool>>,
}

/// The card: `AutomationCard::new("nightly", props, picker)`.
#[derive(IntoElement)]
pub struct AutomationCard {
    id: ElementId,
    props: AutomationCardProps,
    picker: Picker,
    limits: Vec<(SharedString, AnyElement)>,
    text: Option<AutomationCardText>,
    on_prompt_change: Option<ActWith<SharedString>>,
    on_when_change: Option<ActWith<SharedString>>,
    on_time_change: Option<ActWith<AutomationTime>>,
    on_label_change: Option<OnLabel>,
    on_add_reviewer: Option<Act>,
    on_skip_reviewer: Option<Act>,
    on_ends_change: Option<ActWith<SharedString>>,
    on_try_once: Option<Act>,
    on_turn_on: Option<Act>,
    on_undo: Option<Act>,
    on_open: Option<Act>,
    style: StyleRefinement,
}

macro_rules! handlers {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        pub fn $name(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationCard {
            self.$name = Some(Rc::new(on));
            self
        }
    )*};
}

impl AutomationCard {
    pub fn new(
        id: impl Into<ElementId>,
        props: AutomationCardProps,
        picker: impl Fn(AutomationPick, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> AutomationCard {
        AutomationCard {
            id: id.into(),
            props,
            picker: Rc::new(picker),
            limits: Vec::new(),
            text: None,
            on_prompt_change: None,
            on_when_change: None,
            on_time_change: None,
            on_label_change: None,
            on_add_reviewer: None,
            on_skip_reviewer: None,
            on_ends_change: None,
            on_try_once: None,
            on_turn_on: None,
            on_undo: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its limits, folded out from the foot: each named, then said.
    pub fn limits(
        mut self,
        limits: impl IntoIterator<Item = (SharedString, AnyElement)>,
    ) -> AutomationCard {
        self.limits = limits.into_iter().collect();
        self
    }

    /// Words in place of the kit's.
    pub fn text(mut self, text: AutomationCardText) -> AutomationCard {
        self.text = Some(text);
        self
    }

    /// A new prompt, from Edit and Done on its page, or each change while it is written. Without it, there is no Edit.
    pub fn on_prompt_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_prompt_change = Some(Rc::new(on));
        self
    }

    pub fn on_when_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_when_change = Some(Rc::new(on));
        self
    }

    /// With `time`, the When menu offers "Another time…".
    pub fn on_time_change(
        mut self,
        on: impl Fn(AutomationTime, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_time_change = Some(Rc::new(on));
        self
    }

    /// A choice that asks for a label, chosen with the label set. Without it, the menu doesn't offer those choices.
    pub fn on_label_change(
        mut self,
        on: impl Fn(SharedString, SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_label_change = Some(Rc::new(on));
        self
    }

    pub fn on_ends_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_ends_change = Some(Rc::new(on));
        self
    }

    handlers!(
        on_add_reviewer,
        on_skip_reviewer,
        on_try_once,
        on_turn_on,
        on_undo,
        /// Opens it in the project's Automations.
        on_open
    );
}

impl Styled for AutomationCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn named(id: &ElementId, what: impl Into<SharedString>) -> ElementId {
    (id.clone(), what.into()).into()
}

/// An old value, struck through, said as what it was.
fn was(value: &SharedString, t: &AutomationCardText) -> El {
    el(&STYLES, "was")
        .tag("s")
        .element(althar_kit::primitives::VisuallyHidden::new(format!(
            "{} ",
            t.was
        )))
        .text(value.clone())
}

/// A row of the card: its mark, its name, who or what, a note, and an action at its end.
fn row(
    id: &ElementId,
    key: &str,
    icon: IconName,
    label: &'static str,
    who: El,
    why: Option<El>,
    act: Option<El>,
) -> El {
    let cell = |class| el(&STYLES, class).tag("span");
    let who_cell = cell("who").child(who);
    let mut why_cell = cell("why");
    if let Some(why) = why {
        why_cell = why_cell.child(why);
    }
    let mut act_cell = cell("act");
    if let Some(act) = act {
        act_cell = act_cell.child(act);
    }
    el(&STYLES, "row")
        .tag("li")
        .on(div()
            .id(named(id, format!("row-{key}")))
            .role(Role::ListItem))
        .observed()
        .child(cell("rowIcon").child(El::new().tag("svg").styling(Icon::new(icon).size(13.))))
        .child(cell("label").text(label))
        .child(who_cell)
        .child(why_cell)
        .child(act_cell)
}

/// A part that isn't the engine's, in the tree with no box of its own.
fn contents(element: impl IntoElement) -> El {
    El::new().style("display", "contents").element(element)
}

impl RenderOnce for AutomationCard {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.text.unwrap_or(words().kit.coordinator.automation_card);
        let id = self.id.clone();
        let state = window.use_keyed_state(named(&id, "automation"), cx, |_, _| Kept::default());
        let (limits_shown, another, asking, opening, away) = {
            let kept = state.read(cx);
            (
                kept.limits_shown,
                kept.another,
                kept.asking.clone(),
                kept.opening,
                kept.away.clone(),
            )
        };
        let props = std::mem::take(&mut self.props);
        let kept = props.stage == AutomationStage::Kept;

        let mut head = el(&LAUNCH, "head")
            .id(named(&id, "head"))
            .when(kept, |head| head.class(&STYLES, "keptHead"));
        if !kept {
            head = head
                .child(
                    el(&LAUNCH, "kicker")
                        .class(&STYLES, "kicker")
                        .tag("span")
                        .child(
                            el(&STYLES, "glyph")
                                .tag("svg")
                                .styling(Icon::new(IconName::Automation).size(13.)),
                        )
                        .text(t.kicker(&props.project, props.stage == AutomationStage::Changed)),
                )
                .child(el(&LAUNCH, "title").tag("p").text(props.name.clone()));
        }
        head = head.child(
            prompt::Prompt {
                id: named(&id, "prompt"),
                prompt: props.prompt.clone(),
                kept,
                writing: props.writing,
                missing: props.prompt_missing,
                on_change: self.on_prompt_change.clone(),
                text: t,
            }
            .el(window, cx),
        );

        // When
        let set_up = |state: &Entity<Kept>, asking: Option<SharedString>, cx: &mut App| {
            state.update(cx, |kept, cx| {
                kept.another = asking.is_none();
                kept.asking = asking;
                kept.opening += 1;
                cx.notify();
            })
        };
        let can_time = self.on_time_change.is_some() && props.time.is_some();
        let on_another: Option<Act> = can_time.then(|| {
            let state = state.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| set_up(&state, None, cx)) as Act
        });
        let on_ask: Option<ActWith<SharedString>> = self.on_label_change.is_some().then(|| {
            let state = state.clone();
            Rc::new(move |value, _: &mut Window, cx: &mut App| set_up(&state, Some(value), cx))
                as ActWith<SharedString>
        });
        let when = pick::Pick {
            id: named(&id, "when"),
            label: t.when_menu.into(),
            value: props.when_value.clone(),
            options: props.when.clone(),
            on_change: self.on_when_change.clone(),
            another: on_another.map(|act| (t.another.into(), act)),
            on_ask,
            away: away.clone(),
        };
        let why = match (&props.when_was, &props.next) {
            (Some(value), _) => Some(was(value, &t)),
            (None, Some(next)) => {
                let label = props
                    .when
                    .iter()
                    .find(|option| option.value == props.when_value)
                    .map_or(&props.when_value, |option| &option.label);
                Some(
                    El::new()
                        .style("display", "contents")
                        .text(t.next(&t.untimed(next, label))),
                )
            }
            (None, None) => None,
        };
        let mut rows = el(&STYLES, "rows")
            .tag("ol")
            .on(div().id(named(&id, "rows")).role(Role::List))
            .observed()
            .child(row(
                &id,
                "when",
                IconName::Clock,
                t.when,
                when.el(),
                why,
                None,
            ));

        let close = |state: &Entity<Kept>| -> Act {
            let state = state.clone();
            Rc::new(move |_, cx| {
                state.update(cx, |kept, cx| {
                    kept.another = false;
                    kept.asking = None;
                    cx.notify();
                })
            })
        };
        if let (true, Some(time), Some(on)) = (another, &props.time, self.on_time_change.clone()) {
            let shut = close(&state);
            rows = rows.child(
                another::AnotherTime {
                    id: named(&id, format!("another-{opening}")),
                    start: time.clone(),
                    on_cancel: close(&state),
                    on_set: Rc::new(move |chosen, window, cx| {
                        shut(window, cx);
                        on(chosen, window, cx);
                    }),
                    text: t,
                }
                .el(window, cx),
            );
        }
        if let (Some(value), Some(on)) = (asking, self.on_label_change.clone()) {
            let shut = close(&state);
            rows = rows.child(
                another::AnotherLabel {
                    id: named(&id, format!("label-{opening}")),
                    start: props.label.clone().unwrap_or_default(),
                    on_cancel: close(&state),
                    on_set: Rc::new(move |chosen, window, cx| {
                        shut(window, cx);
                        on(value.clone(), chosen, window, cx);
                    }),
                    text: t,
                }
                .el(window, cx),
            );
        }

        // Lead and review
        let picker = self.picker.clone();
        let pick = |role, owner: &'static str, window: &mut Window, cx: &mut App| {
            contents(picker(
                AutomationPick {
                    role,
                    owner: owner.into(),
                },
                window,
                cx,
            ))
        };
        let lead = pick(AutomationRole::Lead, t.lead_owner, window, cx);
        rows = rows.child(row(
            &id,
            "lead",
            IconName::Agents,
            t.lead,
            lead,
            props.lead_was.as_ref().map(|value| was(value, &t)),
            None,
        ));
        if let Some(review) = &props.review {
            let who = if review.on {
                pick(AutomationRole::Review, t.review_owner, window, cx)
            } else {
                el(&STYLES, "none").tag("span").text(t.none)
            };
            let act = if review.on {
                self.on_skip_reviewer.clone().map(|on| {
                    contents(
                        LinkButton::new(named(&id, "skip"), t.skip)
                            .class(&STYLES, "skip")
                            .on_click(move |_, window, cx| on(window, cx)),
                    )
                })
            } else {
                self.on_add_reviewer.clone().map(|on| {
                    contents(
                        LinkButton::new(named(&id, "add-reviewer"), t.add_reviewer)
                            .on_click(move |_, window, cx| on(window, cx)),
                    )
                })
            };
            rows = rows.child(row(
                &id,
                "review",
                IconName::Check,
                t.review,
                who,
                review.was.as_ref().map(|value| was(value, &t)),
                act,
            ));
        }

        // Ends in
        let ends = pick::Pick {
            id: named(&id, "ends"),
            label: t.ends_menu.into(),
            value: props.ends_value.clone(),
            options: props.ends.clone(),
            on_change: self.on_ends_change.clone(),
            another: None,
            on_ask: None,
            away,
        };
        rows = rows.child(row(
            &id,
            "ends",
            IconName::Pr,
            t.ends,
            ends.el(),
            props.ends_was.as_ref().map(|value| was(value, &t)),
            None,
        ));

        let has_limits = !self.limits.is_empty();
        let limits = std::mem::take(&mut self.limits);
        let mut card = el(&LAUNCH, "launch")
            .class(&STYLES, "card")
            .attr("data-rhythm", Rhythm::Card.name())
            .id(named(&id, "card"))
            .refine(&self.style)
            .child(head)
            .child(rows);
        if limits_shown && has_limits {
            card =
                card.child(el(&STYLES, "limits").element(KeyValues::new(limits).key_width(170.)));
        }
        if !kept {
            let changed = props.stage == AutomationStage::Changed;
            let said: SharedString = if !changed {
                t.proposed.into()
            } else if props.holds {
                t.holds(props.next.as_deref()).into()
            } else {
                t.again.into()
            };
            let mut estimate = el(&LAUNCH, "estimate").tag("span").text(said);
            if has_limits {
                let state = state.clone();
                estimate = estimate
                    .child(
                        el(&STYLES, "dot")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(" · "),
                    )
                    .inline(
                        LinkButton::new(
                            named(&id, "limits"),
                            if limits_shown {
                                t.hide_limits
                            } else {
                                t.limits
                            },
                        )
                        .expanded(limits_shown)
                        .on_click(move |_, _, cx| {
                            state.update(cx, |kept, cx| {
                                kept.limits_shown = !kept.limits_shown;
                                cx.notify();
                            })
                        }),
                    );
            }
            let mut foot = el(&LAUNCH, "foot").class(&STYLES, "foot").child(estimate);
            let button = |key: &str, words_of: &'static str, props_of: ButtonProps, on: Act| {
                Button::new(named(&id, key.to_owned()), words_of)
                    .props(props_of)
                    .on_click(move |_, window, cx| on(window, cx))
            };
            let quiet = ButtonProps {
                variant: ButtonVariant::Quiet,
                ..ButtonProps::default()
            };
            let held = ButtonProps {
                disabled: props.busy,
                ..quiet.clone()
            };
            if changed && let Some(on) = self.on_undo.clone() {
                foot = foot.element(button("undo", t.undo, held.clone(), on));
            }
            if !changed && let Some(on) = self.on_try_once.clone() {
                foot = foot.element(button("try-once", t.try_once, held, on));
            }
            if changed && props.holds {
                if let Some(on) = self.on_open.clone() {
                    foot = foot.element(button("open", t.open, quiet, on));
                }
            } else if let Some(on) = self.on_turn_on.clone() {
                let words_of = if changed { t.update } else { t.turn_on };
                let primary = ButtonProps {
                    busy: props.busy,
                    ..ButtonProps::default()
                };
                foot = foot.element(button("turn-on", words_of, primary, on));
            }
            card = card.child(foot);
        }
        card
    }
}
