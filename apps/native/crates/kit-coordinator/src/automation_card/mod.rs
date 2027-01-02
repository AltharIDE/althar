//! `coordinator/AutomationCard`: an automation as one card, the same wherever it shows: in the coordinator's
//! conversation when it proposes or changes one, and on the automation's own page, where it is how you change it. The
//! plan card's own frame, head and foot, with the automation's mark where a task's card names the task. Its rows: when
//! it runs, and what narrows that ([`when`]), who leads each run, who reviews it, and what it ends in; what the coordinator changed shows what it was,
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
mod when;

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Icon, IconName},
    primitives::{Button, ButtonProps, ButtonVariant, KeyValues, LinkButton},
};
use althar_words::{types::AutomationCardText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

pub use ask::*;
pub use note::*;
pub use pick::{AutomationChoice, AutomationChoiceAsks};
pub use when::{
    AutomationFilter, AutomationLabel, AutomationMatch, AutomationOnly, AutomationStart,
    AutomationWrong,
};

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

/// One of its limits: named, then said, and what it was where the coordinator changed it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutomationLimit {
    pub name: SharedString,
    pub said: SharedString,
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
    /// What it was called, where the coordinator changed it.
    pub name_was: Option<SharedString>,
    pub project: SharedString,
    /// What each run is asked, as the person would say it to the coordinator.
    pub prompt: SharedString,
    pub prompt_was: Option<SharedString>,
    /// The prompt last given it, where that didn't go through: what Edit begins from.
    pub prompt_unsent: Option<SharedString>,
    pub stage: AutomationStage,
    /// Changed, and still on: the change holds from its next run.
    pub holds: bool,
    /// The prompt is a field from the start, ready to type.
    pub writing: bool,
    pub prompt_missing: bool,
    /// What is half written in it is kept under this name while it isn't drawn, its own among every card's.
    pub memory: Option<SharedString>,
    /// What can start it, with the choices of each.
    pub when: Vec<AutomationStart>,
    /// The choice it is on.
    pub when_value: SharedString,
    /// The whole of when it runs in words, which it says where it can't be changed.
    pub when_words: SharedString,
    /// When it runs next, in words: tomorrow at 9:00.
    pub next: Option<SharedString>,
    pub when_was: Option<SharedString>,
    /// Days and a time of the person's own, from "Another time…", starting from these.
    pub time: Option<AutomationTime>,
    /// The label it is on, where its choice asks for one, and how one can be compared.
    pub label: Option<AutomationLabel>,
    pub label_matches: Vec<AutomationMatch>,
    /// What narrows the event it runs on.
    pub only: Option<AutomationOnly>,
    /// It was asked to turn on while half written: each part says what it lacks.
    pub when_asked: bool,
    pub lead_was: Option<SharedString>,
    /// No row for a run that is itself a review.
    pub review: Option<AutomationReview>,
    pub ends: Vec<AutomationChoice>,
    pub ends_value: SharedString,
    pub ends_was: Option<SharedString>,
    pub busy: bool,
}

pub(crate) type Act = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type ActWith<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type Picker = Rc<dyn Fn(AutomationPick, &mut Window, &mut App) -> AnyElement>;

/// What the card keeps across frames.
#[derive(Default)]
struct Kept {
    /// As the person left them; until then, out where one of them changed.
    limits_shown: Option<bool>,
    /// When it runs is half written: turned on or tried from here, it says what it lacks first.
    unfinished: bool,
    asked: bool,
    /// Set as a pick opens something of its own, so shutting the menu doesn't take focus back.
    away: Rc<Cell<bool>>,
}

/// The card: `AutomationCard::new("nightly", props, picker)`.
#[derive(IntoElement)]
pub struct AutomationCard {
    id: ElementId,
    props: AutomationCardProps,
    picker: Picker,
    limits: Vec<AutomationLimit>,
    text: Option<AutomationCardText>,
    on_prompt_change: Option<ActWith<SharedString>>,
    on_when_change: Option<ActWith<SharedString>>,
    on_time_change: Option<ActWith<AutomationTime>>,
    on_label_change: Option<ActWith<AutomationLabel>>,
    on_start_change: Option<ActWith<SharedString>>,
    on_only_change: Option<ActWith<Vec<AutomationFilter>>>,
    on_unfinished: Option<ActWith<bool>>,
    wrong: Option<AutomationWrong>,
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
            on_start_change: None,
            on_only_change: None,
            on_unfinished: None,
            wrong: None,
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

    /// Its limits, folded out from the foot; where one changed, out from the start.
    pub fn limits(mut self, limits: impl IntoIterator<Item = AutomationLimit>) -> AutomationCard {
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

    /// Another start was picked, by its value: the consumer says which of its choices it is on from then. Without it, only
    /// the choices of the one it is on.
    pub fn on_start_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_start_change = Some(Rc::new(on));
        self
    }

    /// The choice that asks for a label, chosen with it, or its label changed.
    pub fn on_label_change(
        mut self,
        on: impl Fn(AutomationLabel, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_label_change = Some(Rc::new(on));
        self
    }

    /// Every filter that says something, changed.
    pub fn on_only_change(
        mut self,
        on: impl Fn(Vec<AutomationFilter>, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_only_change = Some(Rc::new(on));
        self
    }

    /// Whether when it runs is half written, so what is kept isn't what the card shows: what turns it on elsewhere asks
    /// for the rest first (`when_asked`).
    pub fn on_unfinished(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on_unfinished = Some(Rc::new(on));
        self
    }

    /// Why what a label or a filter is compared with won't do, in a sentence: a pattern that doesn't read.
    pub fn wrong(
        mut self,
        wrong: impl Fn(&AutomationLabel) -> Option<SharedString> + 'static,
    ) -> AutomationCard {
        self.wrong = Some(Rc::new(wrong));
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

/// An old value, struck through, said as what it was: in the line of the words before it, and broken where they are.
fn was(value: &SharedString, t: &AutomationCardText) -> El {
    el(&STYLES, "was")
        .tag("s")
        .inline(althar_kit::primitives::VisuallyHidden::new(format!(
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
        let changed_limit = self.limits.iter().any(|limit| limit.was.is_some());
        let (limits_shown, asked, away) = {
            let kept = state.read(cx);
            (
                kept.limits_shown.unwrap_or(changed_limit),
                kept.asked && kept.unfinished,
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
                .child({
                    let title = el(&LAUNCH, "title").tag("p").text(props.name.clone());
                    match &props.name_was {
                        Some(value) => title.text(" ").child(was(value, &t)),
                        None => title,
                    }
                });
        }
        head = head.child(
            prompt::Prompt {
                id: named(&id, "prompt"),
                prompt: props.prompt.clone(),
                unsent: props.prompt_unsent.clone(),
                kept,
                writing: props.writing,
                missing: props.prompt_missing,
                memory: props.memory.clone(),
                on_change: self.on_prompt_change.clone(),
                text: t,
            }
            .el(window, cx),
        );
        if let Some(value) = &props.prompt_was {
            head = head.child(el(&STYLES, "prompt").tag("p").child(was(value, &t)));
        }

        // When
        let when = when::When {
            id: named(&id, "when"),
            starts: props.when.clone(),
            value: props.when_value.clone(),
            said: props.when_words.clone(),
            time: props.time.clone(),
            label: props.label.clone(),
            label_matches: props.label_matches.clone(),
            only: props.only.clone(),
            was: props.when_was.clone(),
            next: props.next.clone(),
            asked: asked || props.when_asked,
            wrong: self.wrong.clone(),
            on_change: self.on_when_change.clone(),
            on_start: self.on_start_change.clone(),
            on_time: self.on_time_change.clone(),
            on_label: self.on_label_change.clone(),
            on_only: self.on_only_change.clone(),
            on_unfinished: {
                let (state, tell) = (state.clone(), self.on_unfinished.clone());
                Rc::new(move |now, window, cx| {
                    state.update(cx, |kept, cx| {
                        kept.unfinished = now;
                        kept.asked &= now;
                        cx.notify();
                    });
                    if let Some(tell) = &tell {
                        tell(now, window, cx);
                    }
                    window.refresh();
                })
            },
            text: t,
        };
        let mut rows = el(&STYLES, "rows")
            .tag("ol")
            .on(div().id(named(&id, "rows")).role(Role::List))
            .observed();
        for line in when.rows(window, cx) {
            rows = rows.child(line);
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
            shown: None,
            options: props.ends.clone(),
            on_change: self.on_ends_change.clone(),
            another: None,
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
            let limits = limits.into_iter().map(|limit| {
                let said = match &limit.was {
                    None => limit.said.into_any_element(),
                    Some(value) => El::new()
                        .text(limit.said)
                        .text(" ")
                        .child(was(value, &t))
                        .into_any_element(),
                };
                (limit.name, said)
            });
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
                                kept.limits_shown = Some(!limits_shown);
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
            // Half written, it says what it lacks first.
            let once = |then: Act| -> Act {
                let state = state.clone();
                Rc::new(move |window, cx| {
                    if state.read(cx).unfinished {
                        state.update(cx, |kept, cx| {
                            kept.asked = true;
                            cx.notify();
                        });
                        window.refresh();
                    } else {
                        then(window, cx);
                    }
                })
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
                foot = foot.element(button("try-once", t.try_once, held, once(on)));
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
                foot = foot.element(button("turn-on", words_of, primary, once(on)));
            }
            card = card.child(foot);
        }
        card
    }
}
