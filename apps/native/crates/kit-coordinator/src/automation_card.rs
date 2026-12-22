//! `coordinator/AutomationCard`: an automation as one card, the same wherever it shows: in the coordinator's conversation
//! when it proposes or changes one, and on the automation's own page, where it is how you change it. The plan card's own
//! frame, head and foot, with the automation's mark where a task's card names the task. Its rows: when it runs, who leads
//! each run, who reviews it, and what it ends in; what the coordinator changed shows what it was, struck through. In the
//! conversation its foot says where it stands and offers what it can do there; on its page it drops its kicker and its
//! name, and its prompt is its head, with Edit.
//!
//! The web's time field is the browser's own (`type="time"`); here it is a field the time is typed in, 09:00, and Done
//! waits for one a clock can show. The conversation's folded line and small ask (`AutomationNote`, `AutomationAsk`)
//! aren't ported.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        ActionButton, Button, ButtonSize, ButtonVariant, Field, FieldError, Form, KeyValues,
        LinkButton, Menu, MenuItem, MenuPick, MenuRadioGroup, MenuRadioItem, MenuSeparator,
        Pressable, Provide,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div, prelude::FluentBuilder as _,
};

static LAUNCH: Module = Module::new("coordinator/TaskLaunch/TaskLaunch.module.css");
static STYLES: Module = Module::new("coordinator/AutomationCard/AutomationCard.module.css");

/// One choice of a row's menu: what it is, and the words it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutomationChoice {
    pub value: SharedString,
    pub label: SharedString,
    /// The group it is drawn in, under a small heading of this name; those in none come first.
    pub group: Option<SharedString>,
    /// Picking it asks for a label first, in place under the row, which it is chosen with.
    pub asks: bool,
}

/// Days of the week and a time, as "Another time…" sets them: 1 for Monday; the time on a 24-hour clock, 09:00.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutomationTime {
    pub days: Vec<u8>,
    pub at: String,
}

/// Where the card shows: proposed in the conversation, nothing runs until it is turned on; changed by the coordinator,
/// each old value struck through; kept, on its own page, where it is changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutomationStage {
    Proposed,
    Changed,
    #[default]
    Kept,
}

/// Who reviews each run's work: none, or the one in the picker, and who it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutomationReview {
    pub on: bool,
    pub was: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutomationCardProps {
    pub name: SharedString,
    pub project: SharedString,
    /// What each run is asked, as the person would say it to the coordinator.
    pub prompt: SharedString,
    pub stage: AutomationStage,
    /// Changed, and still on: the change holds from its next run.
    pub holds: bool,
    /// The prompt is a field from the start, each change said at once: a new automation's.
    pub writing: bool,
    /// The prompt being written says nothing, and must.
    pub prompt_missing: bool,
    pub when: Vec<AutomationChoice>,
    pub when_value: SharedString,
    /// When it runs next, in words: tomorrow at 9:00.
    pub next: Option<SharedString>,
    pub when_was: Option<SharedString>,
    /// What "Another time…" starts from.
    pub time: Option<AutomationTime>,
    /// The label a choice that asks for one starts from.
    pub label: SharedString,
    pub lead_was: Option<SharedString>,
    /// No row for a run that is itself a review.
    pub review: Option<AutomationReview>,
    pub ends: Vec<AutomationChoice>,
    pub ends_value: SharedString,
    pub ends_was: Option<SharedString>,
    /// Its limits, folded out from the foot: each named, then said.
    pub limits: Vec<(SharedString, SharedString)>,
    pub busy: bool,
}

type Says = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Times = Rc<dyn Fn(AutomationTime, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone, Default)]
struct Handlers {
    prompt: Option<Says>,
    when: Option<Says>,
    time: Option<Times>,
    label: Option<Says>,
    ends: Option<Says>,
    add_review: Option<Then>,
    skip_review: Option<Then>,
    try_once: Option<Then>,
    turn_on: Option<Then>,
    undo: Option<Then>,
    open: Option<Then>,
}

/// An automation as one card.
#[derive(IntoElement)]
pub struct AutomationCard {
    id: ElementId,
    props: AutomationCardProps,
    lead: AnyElement,
    reviewer: Option<AnyElement>,
    on: Handlers,
}

macro_rules! hears {
    ($($(#[$said:meta])* $name:ident => $field:ident: Then;)*) => {$(
        $(#[$said])*
        pub fn $name(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationCard {
            self.on.$field = Some(Rc::new(on));
            self
        }
    )*};
    ($($(#[$said:meta])* $name:ident => $field:ident;)*) => {$(
        $(#[$said])*
        pub fn $name(
            mut self,
            on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
        ) -> AutomationCard {
            self.on.$field = Some(Rc::new(on));
            self
        }
    )*};
}

impl AutomationCard {
    /// `lead` is the consumer's picker of who leads each run.
    pub fn new(
        id: impl Into<ElementId>,
        props: AutomationCardProps,
        lead: impl IntoElement,
    ) -> AutomationCard {
        AutomationCard {
            id: id.into(),
            props,
            lead: lead.into_any_element(),
            reviewer: None,
            on: Handlers::default(),
        }
    }

    /// The consumer's picker of who reviews each run.
    pub fn reviewer(mut self, reviewer: impl IntoElement) -> AutomationCard {
        self.reviewer = Some(reviewer.into_any_element());
        self
    }

    /// Days and a time of the person's own, from "Another time…".
    pub fn on_time_change(
        mut self,
        on: impl Fn(AutomationTime, &mut Window, &mut App) + 'static,
    ) -> AutomationCard {
        self.on.time = Some(Rc::new(on));
        self
    }

    hears! {
        /// A new prompt, from Edit and Done, or as it is written.
        on_prompt_change => prompt;
        on_when_change => when;
        /// A choice that asks for a label, chosen with the label set.
        on_label_change => label;
        on_ends_change => ends;
    }

    hears! {
        on_add_review => add_review: Then;
        on_skip_review => skip_review: Then;
        on_try_once => try_once: Then;
        on_turn_on => turn_on: Then;
        on_undo => undo: Then;
        /// Opens it in the project's Automations.
        on_open => open: Then;
    }
}

/// What opens in place under When: days and a time, or a label.
enum Asked {
    Time(AutomationTime),
    Label(SharedString),
}

/// What the card keeps while it is drawn.
#[derive(Default)]
struct Kept {
    /// The prompt being changed.
    draft: Option<SharedString>,
    /// Done on a blank prompt keeps it open, saying why.
    blank: bool,
    asked: Option<Asked>,
    /// Set with nothing in it: said under its field.
    missing: bool,
    limits: bool,
    /// A field takes the focus as it is next drawn.
    focus: Rc<Cell<bool>>,
    /// A new one's prompt took the focus as it was first drawn.
    begun: bool,
}

/// Whether a clock can show a time: 09:00, 22:30; an hour with one figure is taken with its nought.
fn time_of(typed: &str) -> Option<String> {
    let (hours, minutes) = typed.trim().split_once(':')?;
    let figures = |part: &str, most: u8| {
        let whole = !part.is_empty() && part.len() <= 2 && part.bytes().all(|b| b.is_ascii_digit());
        whole
            .then(|| part.parse::<u8>().ok())
            .flatten()
            .filter(|n| *n <= most)
    };
    let (hours, minutes) = (
        figures(hours, 23)?,
        figures(minutes, 59).filter(|_| minutes.len() == 2)?,
    );
    Some(format!("{hours:02}:{minutes:02}"))
}

/// An old value, struck through, said as what it was.
fn was(value: &SharedString) -> El {
    let t = &words().kit.coordinator.automation_card;
    el(&STYLES, "was")
        .tag("s")
        .attr("aria-label", format!("{} {value}", t.was))
        .text(value.clone())
}

/// A row of the card: its mark, its name, who or what, a note, and an action at its end.
fn row(icon: IconName, label: &'static str, who: El, why: Option<El>, act: Option<El>) -> El {
    el(&STYLES, "row")
        .tag("li")
        .child(
            el(&STYLES, "rowIcon")
                .tag("span")
                .element(Icon::new(icon).size(13.)),
        )
        .child(el(&STYLES, "label").tag("span").text(label))
        .child(who)
        .child(
            el(&STYLES, "why")
                .tag("span")
                .when_some(why, |cell, why| cell.child(why)),
        )
        .child(
            el(&STYLES, "act")
                .tag("span")
                .when_some(act, |cell, act| cell.child(act)),
        )
}

fn who() -> El {
    el(&STYLES, "who").tag("span")
}

impl AutomationCard {
    fn sub(&self, part: &'static str) -> ElementId {
        (self.id.clone(), part).into()
    }

    /// One of a few words, from a menu drawn as the plan card's pickers are; without a way to change it, the words alone.
    /// Choices in groups are drawn under a small heading each, apart; one that asks for more, at the end of its group.
    fn pick(
        &self,
        part: &'static str,
        label: &'static str,
        value: &SharedString,
        options: &[AutomationChoice],
        on_change: Option<Says>,
        kept: &Entity<Kept>,
    ) -> El {
        let shown = options
            .iter()
            .find(|option| option.value == *value && !option.asks)
            .map_or_else(|| value.clone(), |option| option.label.clone());
        let Some(on_change) = on_change else {
            return who().child(el(&STYLES, "plain").tag("span").text(shown));
        };
        let t = &words().kit.coordinator.automation_card;
        let id = self.sub(part);
        let trigger = ActionButton::new((id.clone(), "pick"), shown)
            .class(&STYLES, "pick")
            .trailing_icon(IconName::ChevronD);
        // Picking "Another time…", or a choice that asks for more, takes focus on to what it opens, not back to the button.
        let away = kept.clone();
        let mut menu = Menu::new((id, "menu"), trigger, label)
            .width(320.)
            .return_focus(move |cx| away.read(cx).asked.is_none());
        let asks = |asked: Rc<dyn Fn() -> Asked>| {
            let kept = kept.clone();
            move |_: MenuPick, _: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    kept.asked = Some(asked());
                    kept.missing = false;
                    kept.focus.set(true);
                    cx.notify();
                });
            }
        };
        let mut groups: Vec<Option<SharedString>> = vec![None];
        for option in options {
            if !groups.contains(&option.group) {
                groups.push(option.group.clone());
            }
        }
        let time = (part == "when" && self.on.time.is_some())
            .then(|| self.props.time.clone())
            .flatten();
        for (i, group) in groups.into_iter().enumerate() {
            if i > 0 {
                menu = menu.child(MenuSeparator::new());
            }
            let change = on_change.clone();
            let mut radios =
                MenuRadioGroup::new(group.clone().unwrap_or_else(|| label.into()), value.clone())
                    .on_change(move |value, window, cx| {
                        change(SharedString::from(value.to_string()), window, cx);
                    });
            for option in options.iter().filter(|option| option.group == group) {
                if !option.asks {
                    radios = radios.child(MenuRadioItem::new(
                        option.value.clone(),
                        option.label.clone(),
                    ));
                } else if self.on.label.is_some() {
                    let start = self.props.label.clone();
                    radios = radios.child(
                        MenuItem::new(option.label.clone())
                            .on_select(asks(Rc::new(move || Asked::Label(start.clone())))),
                    );
                }
            }
            if let Some(time) = time.clone().filter(|_| i == 0) {
                radios = radios.child(
                    MenuItem::new(t.another)
                        .on_select(asks(Rc::new(move || Asked::Time(time.clone())))),
                );
            }
            menu = menu.child(radios);
        }
        who().element(menu)
    }

    /// What opens in place under When, with Cancel and Done; Escape puts it away.
    fn asked(&self, kept: &Entity<Kept>, window: &mut Window, cx: &mut App) -> Option<El> {
        let t = &words().kit.coordinator.automation_card;
        let (missing, focus) = {
            let kept = kept.read(cx);
            (kept.missing, kept.focus.clone())
        };
        let close = {
            let kept = kept.clone();
            move |cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    kept.asked = None;
                    kept.missing = false;
                    cx.notify();
                });
            }
        };
        let lacks = {
            let kept = kept.clone();
            move |cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    kept.missing = true;
                    kept.focus.set(true);
                    cx.notify();
                });
            }
        };
        let shown = match &kept.read(cx).asked {
            None => return None,
            Some(Asked::Time(time)) => Ok(time.clone()),
            Some(Asked::Label(label)) => Err(label.clone()),
        };
        let time = shown.is_ok();
        let (body, set, error): (Vec<El>, Then, &'static str) = match shown {
            Ok(time) => {
                let on = self.on.time.clone()?;
                let days = el(&STYLES, "days")
                    .on(div()
                        .id(self.sub("days"))
                        .role(Role::Group)
                        .aria_label(t.days))
                    .observed();
                let mut days = days;
                for (i, day) in (1_u8..=7).enumerate() {
                    days = days.child(self.day(
                        day,
                        t.day_names[i],
                        t.day_short[i],
                        &time,
                        kept,
                        window,
                        cx,
                    ));
                }
                let typing = kept.clone();
                let field = Field::new(self.sub("time"))
                    .aria_label(t.time)
                    .default_value(time.at.clone())
                    .invalid(time_of(&time.at).is_none())
                    .on_change(move |value, _, cx| {
                        typing.update(cx, |kept, cx| {
                            if let Some(Asked::Time(time)) = &mut kept.asked {
                                time.at = value.to_string();
                            }
                            cx.notify();
                        });
                    });
                let close = close.clone();
                let set: Then = Rc::new(move |window, cx| {
                    if time.days.is_empty() {
                        return lacks(cx);
                    }
                    // Done waits for a time a clock can show.
                    let Some(at) = time_of(&time.at) else {
                        return;
                    };
                    close(cx);
                    on(
                        AutomationTime {
                            days: time.days.clone(),
                            at,
                        },
                        window,
                        cx,
                    );
                });
                let at = el(&STYLES, "at")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(t.at);
                let typed = El::new().element(Provide::new(
                    Rc::new(Form::new(set.clone())),
                    el(&STYLES, "time").styling(field),
                ));
                (vec![days, at, typed], set, t.no_days)
            }
            Err(label) => {
                let on = self.on.label.clone()?;
                let typing = kept.clone();
                let field = Field::new(self.sub("label"))
                    .aria_label(t.label)
                    .placeholder(t.label)
                    .default_value(label.to_string())
                    .invalid(missing)
                    .focus_when(focus)
                    .on_change(move |value, _, cx| {
                        typing.update(cx, |kept, cx| {
                            kept.asked = Some(Asked::Label(value.clone()));
                            if !value.trim().is_empty() {
                                kept.missing = false;
                            }
                            cx.notify();
                        });
                    });
                let close = close.clone();
                let set: Then = Rc::new(move |window, cx| {
                    let label = label.trim();
                    if label.is_empty() {
                        return lacks(cx);
                    }
                    close(cx);
                    on(label.to_owned().into(), window, cx);
                });
                let typed = el(&STYLES, "labelField").element(Provide::new(
                    Rc::new(Form::new(set.clone())),
                    El::new().style("width", "100%").styling(field),
                ));
                (vec![typed], set, t.no_label)
            }
        };
        let (escape, cancel) = (close.clone(), close);
        let host = div()
            .id(self.sub(if time {
                "another-time"
            } else {
                "another-label"
            }))
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    escape(cx);
                }
            });
        Some(
            el(&STYLES, "another")
                .tag("li")
                .on(host)
                .children(body)
                .child(
                    el(&STYLES, "anotherEnd")
                        .tag("span")
                        .element(
                            LinkButton::new(self.sub("another-cancel"), t.cancel)
                                .on_click(move |_, _, cx| cancel(cx)),
                        )
                        .element(
                            Button::new(self.sub("another-set"), t.set)
                                .size(ButtonSize::Small)
                                .on_click(move |_, window, cx| set(window, cx)),
                        ),
                )
                .when(missing, |another| {
                    another.child(
                        el(&STYLES, "anotherError")
                            .tag("span")
                            .element(FieldError::new(self.sub("another-error"), error)),
                    )
                }),
        )
    }

    /// A day's toggle.
    #[allow(clippy::too_many_arguments)]
    fn day(
        &self,
        day: u8,
        name: &'static str,
        short: &'static str,
        time: &AutomationTime,
        kept: &Entity<Kept>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let on = time.days.contains(&day);
        let id: ElementId = (self.id.clone(), SharedString::from(format!("day-{day}"))).into();
        let kept = kept.clone();
        let (root, pointer) = Pressable {
            pressed: Some(on),
            on_click: Some(Rc::new(move |_, _, cx| {
                kept.update(cx, |kept, cx| {
                    if let Some(Asked::Time(time)) = &mut kept.asked {
                        if on {
                            time.days.retain(|one| *one != day);
                        } else {
                            time.days.push(day);
                            time.days.sort_unstable();
                        }
                        kept.missing &= time.days.is_empty();
                    }
                    cx.notify();
                });
            })),
            ..Pressable::new(id.clone(), name.into(), forced::take(Kind::new("button")))
        }
        .build(window, cx);
        el(&STYLES, "day")
            .tag("button")
            .attr("aria-pressed", if on { "true" } else { "false" })
            .id(id)
            .pointer(pointer)
            .on(root)
            .finish(|day| day.observe().into_any_element())
            .text(short)
    }

    /// The prompt: its words, or a field to change them in; one that says nothing where it must is said under its field.
    fn prompt(&self, kept: &Entity<Kept>, cx: &mut App) -> El {
        let t = &words().kit.coordinator.automation_card;
        let props = &self.props;
        let (draft, blank, focus, begun) = {
            let kept = kept.read(cx);
            (
                kept.draft.clone(),
                kept.blank,
                kept.focus.clone(),
                kept.begun,
            )
        };
        let area = |id: ElementId, value: &str, invalid: bool| {
            Field::area(id)
                .rows(3)
                .aria_label(t.prompt_label)
                .placeholder(t.prompt_placeholder)
                .default_value(value.to_owned())
                .invalid(invalid)
                .focus_when(focus.clone())
        };
        if let Some(on) = self.on.prompt.clone().filter(|_| props.writing) {
            if !begun {
                focus.set(true);
                kept.update(cx, |kept, _| kept.begun = true);
            }
            let field = area(self.sub("prompt"), &props.prompt, props.prompt_missing)
                .on_change(move |value, window, cx| on(value.clone(), window, cx));
            return el(&STYLES, "promptWriting")
                .child(el(&STYLES, "area").styling(field))
                .when(props.prompt_missing, |prompt| {
                    prompt.element(FieldError::new(
                        self.sub("prompt-missing"),
                        t.prompt_missing,
                    ))
                });
        }
        if let (Some(on), Some(draft)) = (self.on.prompt.clone(), draft) {
            let (typing, leaving, done) = (kept.clone(), kept.clone(), kept.clone());
            let field =
                area(self.sub("prompt-edit"), &draft, blank).on_change(move |value, _, cx| {
                    typing.update(cx, |kept, cx| {
                        kept.blank &= value.trim().is_empty();
                        kept.draft = Some(value.clone());
                        cx.notify();
                    });
                });
            let was = props.prompt.clone();
            return el(&STYLES, "promptEdit")
                .on(div().id(self.sub("prompt-editing")).capture_key_down(
                    move |event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            leaving.update(cx, |kept, cx| {
                                kept.draft = None;
                                kept.blank = false;
                                cx.notify();
                            });
                        }
                    },
                ))
                .child(el(&STYLES, "area").styling(field))
                .when(blank, |prompt| {
                    prompt.element(FieldError::new(
                        self.sub("prompt-missing"),
                        t.prompt_missing,
                    ))
                })
                .child(el(&STYLES, "promptButtons").element(
                    LinkButton::new(self.sub("prompt-done"), t.done).on_click(
                        move |_, window, cx| {
                            let said = draft.trim().to_owned();
                            done.update(cx, |kept, cx| {
                                kept.blank = said.is_empty();
                                kept.focus.set(said.is_empty());
                                if !said.is_empty() {
                                    kept.draft = None;
                                }
                                cx.notify();
                            });
                            if !said.is_empty() && said != was.trim() {
                                on(said.into(), window, cx);
                            }
                        },
                    ),
                ));
        }
        let classes = if props.stage == AutomationStage::Kept {
            "prompt promptHead"
        } else {
            "prompt"
        };
        let mut said = el(&STYLES, classes).tag("p");
        said = if props.prompt.is_empty() {
            said.child(
                el(&STYLES, "placeholder")
                    .tag("span")
                    .text(t.prompt_placeholder),
            )
        } else {
            said.text(props.prompt.clone())
        };
        if self.on.prompt.is_some() {
            let (editing, prompt) = (kept.clone(), props.prompt.clone());
            said =
                said.text(" ")
                    .inline(LinkButton::new(self.sub("prompt-open"), t.edit).on_click(
                        move |_, _, cx| {
                            editing.update(cx, |kept, cx| {
                                kept.draft = Some(prompt.clone());
                                kept.blank = false;
                                kept.focus.set(true);
                                cx.notify();
                            });
                        },
                    ));
        }
        said
    }

    /// The review's row's action: Skip, or Add a reviewer.
    fn review_act(&self, on: bool) -> Option<El> {
        let t = &words().kit.coordinator.automation_card;
        let act = if on {
            self.on.skip_review.clone()
        } else {
            self.on.add_review.clone()
        }?;
        let press = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            act(window, cx);
        };
        Some(El::new().element(if on {
            LinkButton::new(self.sub("skip"), t.skip)
                .class(&STYLES, "skip")
                .on_click(press)
        } else {
            LinkButton::new(self.sub("add"), t.add_reviewer).on_click(press)
        }))
    }

    /// In the conversation, where it stands and what it can do there.
    fn foot(&self, kept: &Entity<Kept>, shown: bool) -> El {
        let t = &words().kit.coordinator.automation_card;
        let props = &self.props;
        let changed = props.stage == AutomationStage::Changed;
        let stands = if !changed {
            t.proposed.to_owned()
        } else if props.holds {
            t.holds(props.next.as_deref())
        } else {
            t.again.to_owned()
        };
        let mut estimate = el(&LAUNCH, "estimate").tag("span").text(stands);
        if !props.limits.is_empty() {
            let kept = kept.clone();
            estimate = estimate
                .child(
                    el(&STYLES, "dot")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text(" · "),
                )
                .inline(
                    LinkButton::new(
                        self.sub("limits"),
                        if shown { t.hide_limits } else { t.limits },
                    )
                    .expanded(shown)
                    .on_click(move |_, _, cx| {
                        kept.update(cx, |kept, cx| {
                            kept.limits = !kept.limits;
                            cx.notify();
                        });
                    }),
                );
        }
        let button = |part, label, then: &Option<Then>| {
            then.clone().map(|then| {
                Button::new(self.sub(part), label).on_click(move |_, window, cx| then(window, cx))
            })
        };
        let quiet = |button: Option<Button>| {
            button.map(|button| button.variant(ButtonVariant::Quiet).disabled(props.busy))
        };
        let first = if changed {
            quiet(button("undo", t.undo, &self.on.undo))
        } else {
            quiet(button("try-once", t.try_once, &self.on.try_once))
        };
        let last = if changed && props.holds {
            button("open", t.open, &self.on.open).map(|button| button.variant(ButtonVariant::Quiet))
        } else {
            let label = if changed { t.update } else { t.turn_on };
            button("turn-on", label, &self.on.turn_on).map(|button| button.busy(props.busy))
        };
        el(&LAUNCH, "foot")
            .class(&STYLES, "foot")
            .child(estimate)
            .when_some(first, |foot, button| foot.element(button))
            .when_some(last, |foot, button| foot.element(button))
    }
}

impl RenderOnce for AutomationCard {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.coordinator.automation_card;
        let kept = window.use_keyed_state((self.id.clone(), "kept"), cx, |_, _| Kept::default());
        let page = self.props.stage == AutomationStage::Kept;
        let lead = std::mem::replace(&mut self.lead, div().into_any_element());
        let reviewer = self.reviewer.take();
        let mut head = el(&LAUNCH, "head");
        if page {
            head = head.class(&STYLES, "keptHead");
        } else {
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
                        .text(t.kicker(
                            &self.props.project,
                            self.props.stage == AutomationStage::Changed,
                        )),
                )
                .child(el(&LAUNCH, "title").tag("p").text(self.props.name.clone()));
        }
        let head = head.child(self.prompt(&kept, cx));
        let props = &self.props;
        let why = match (&props.when_was, &props.next) {
            (Some(value), _) => Some(was(value)),
            (None, Some(next)) => {
                let label = props
                    .when
                    .iter()
                    .find(|option| option.value == props.when_value)
                    .map_or(&props.when_value, |option| &option.label);
                Some(El::new().tag("span").text(t.next(&t.untimed(next, label))))
            }
            _ => None,
        };
        let when = self.pick(
            "when",
            t.when_menu,
            &props.when_value,
            &props.when,
            self.on.when.clone(),
            &kept,
        );
        let ends = self.pick(
            "ends",
            t.ends_menu,
            &props.ends_value,
            &props.ends,
            self.on.ends.clone(),
            &kept,
        );
        let mut rows =
            el(&STYLES, "rows")
                .tag("ol")
                .child(row(IconName::Clock, t.when, when, why, None));
        if let Some(asked) = self.asked(&kept, window, cx) {
            rows = rows.child(asked);
        }
        rows = rows.child(row(
            IconName::Agents,
            t.lead,
            who().element(lead),
            props.lead_was.as_ref().map(was),
            None,
        ));
        if let Some(review) = &props.review {
            let who = match reviewer.filter(|_| review.on) {
                Some(reviewer) => who().element(reviewer),
                None => who().child(el(&STYLES, "none").tag("span").text(t.none)),
            };
            rows = rows.child(row(
                IconName::Check,
                t.review,
                who,
                review.was.as_ref().map(was),
                self.review_act(review.on),
            ));
        }
        rows = rows.child(row(
            IconName::Pr,
            t.ends,
            ends,
            props.ends_was.as_ref().map(was),
            None,
        ));
        let shown = kept.read(cx).limits && !props.limits.is_empty();
        el(&LAUNCH, "launch")
            .class(&STYLES, "card")
            .attr("data-rhythm", Rhythm::Card.name())
            .id(self.id.clone())
            .child(head)
            .child(rows)
            .when(shown, |card| {
                card.child(
                    el(&STYLES, "limits").element(
                        KeyValues::new(props.limits.iter().map(|(name, said)| {
                            (name.clone(), div().child(said.clone()).into_any_element())
                        }))
                        .key_width(170.),
                    ),
                )
            })
            .when(!page, |card| card.child(self.foot(&kept, shown)))
    }
}

#[cfg(test)]
mod tests {
    use super::time_of;

    #[test]
    fn a_time_is_one_a_clock_shows() {
        assert_eq!(time_of("09:00").as_deref(), Some("09:00"));
        assert_eq!(time_of(" 7:30 ").as_deref(), Some("07:30"));
        for not in ["24:00", "9", "9:5", "12:60", "", "+1:00"] {
            assert_eq!(time_of(not), None, "{not}");
        }
    }
}
