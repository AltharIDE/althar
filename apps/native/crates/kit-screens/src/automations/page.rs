//! `screens/Automations`' `AutomationPage`: an automation's own page, in the Automations tab: a bar that stays at the top as
//! the page scrolls, with the way back to the list and what can be done to it (Run now, an on/off switch, Rename and
//! Delete), drawing a line under itself once the page scrolls beneath it; its name and where it stands, with a dot; a
//! violet band when it paused itself, saying why and what to do; then what it does (its card, which is how it is
//! changed), its limits, and its runs, each opening its task where it has one. A new one is this page blank: its name a
//! field the size of the title, its prompt ready to type, and Save, which keeps it off, or Turn on. What a new one is
//! missing is said under its field.
//!
//! The web takes the focus to the first field that says what is missing, and there scrolls to it; here its name takes it,
//! and its prompt says so where it is.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::AutomationRunState},
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Dialog, Field, FieldError, FieldSize,
        FirstInvalid, Form, Heading, HeadingLevel, IconButton, Menu, MenuItem, MenuTone, Pressable,
        Problem, Provide, Select, SelectOption, SelectVariant, Switch, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _, px,
};

use serde::Deserialize;

use super::marks::{AutomationRunMark, AutomationTone, AutomationTrigger, chip, run_mark};

static STYLES: Module = Module::new("screens/Automations/AutomationPage.module.css");

/// How long a name may be.
const LONGEST: usize = 60;

type Switches = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Says = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a limit is: a switch, a choice, or what holds, in words.
#[derive(Clone)]
pub enum LimitKind {
    Switch {
        on: bool,
        on_change: Switches,
    },
    Select {
        value: SharedString,
        options: Vec<SelectOption>,
        on_change: Says,
    },
    Words(SharedString),
}

/// One of its limits.
#[derive(Clone)]
pub struct AutomationLimit {
    pub id: SharedString,
    pub title: SharedString,
    pub note: Option<SharedString>,
    pub kind: LimitKind,
}

/// One run, as its row shows it: where it has a task, it opens it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunRow {
    #[serde(flatten)]
    pub run: AutomationRunMark,
    #[serde(default)]
    pub opens: bool,
}

/// The dot: filled while it is on, hollow while it isn't, violet once it paused itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusTone {
    On,
    #[default]
    Off,
    Yours,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationPageProps {
    pub name: SharedString,
    /// What it was renamed to that didn't go through: renaming it starts from it.
    pub unsent: Option<SharedString>,
    /// A new one, not made yet: its name is a field, and Save and Turn on make it.
    pub making: bool,
    /// Where it stands, in words, after a dot.
    pub status: SharedString,
    pub status_tone: StatusTone,
    pub tone: AutomationTone,
    pub paused: bool,
    pub trigger: AutomationTrigger,
    /// Not turned on yet: Try it once now and Turn on, in place of Run now and the switch.
    pub proposed: bool,
    pub on: bool,
    /// Why it paused itself, in a sentence: a violet band under its head, with what to do.
    pub paused_itself: Option<SharedString>,
    #[serde(skip)]
    pub limits: Vec<AutomationLimit>,
    /// Its runs, newest first; none for a new one.
    pub runs: Option<Vec<RunRow>>,
    /// What is said by its card in place of how it is changed, where it can't be.
    pub does_note: Option<SharedString>,
    pub error: Option<SharedString>,
    /// Something asked of it is on its way.
    pub busy: bool,
}

/// Whether what a new one needs beside its name is there.
type Checks = Rc<dyn Fn(&mut App) -> bool>;

#[derive(Clone, Default)]
struct Handlers {
    name: Option<Says>,
    switch: Option<Switches>,
    run_now: Option<Then>,
    current: Option<Then>,
    save: Option<Then>,
    turn_on: Option<Then>,
    rename: Option<Says>,
    delete: Option<Then>,
    back: Option<Then>,
    run: Option<Says>,
    check: Option<Checks>,
}

/// An automation's own page.
#[derive(IntoElement)]
pub struct AutomationPage {
    id: ElementId,
    props: AutomationPageProps,
    card: AnyElement,
    on: Handlers,
}

impl AutomationPage {
    /// `card` is what it does: its card, kept.
    pub fn new(
        id: impl Into<ElementId>,
        props: AutomationPageProps,
        card: impl IntoElement,
    ) -> AutomationPage {
        AutomationPage {
            id: id.into(),
            props,
            card: card.into_any_element(),
            on: Handlers::default(),
        }
    }

    pub fn on_name_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on.name = Some(Rc::new(on));
        self
    }

    pub fn on_switch(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on.switch = Some(Rc::new(on));
        self
    }

    /// Runs it now, or, proposed, tries it once.
    pub fn on_run_now(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationPage {
        self.on.run_now = Some(Rc::new(on));
        self
    }

    /// Opens the task of a run already under way, instead of starting a second.
    pub fn on_open_current_run(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on.current = Some(Rc::new(on));
        self
    }

    /// Makes a new one, off: it can be tried once from its page, and turned on.
    pub fn on_save(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationPage {
        self.on.save = Some(Rc::new(on));
        self
    }

    pub fn on_turn_on(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationPage {
        self.on.turn_on = Some(Rc::new(on));
        self
    }

    /// Whether the rest of a new one is ready to be made, beside its name: where it isn't, the consumer marks what is
    /// missing under its own field.
    pub fn check(mut self, check: impl Fn(&mut App) -> bool + 'static) -> AutomationPage {
        self.on.check = Some(Rc::new(check));
        self
    }

    pub fn on_rename(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on.rename = Some(Rc::new(on));
        self
    }

    pub fn on_delete(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationPage {
        self.on.delete = Some(Rc::new(on));
        self
    }

    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationPage {
        self.on.back = Some(Rc::new(on));
        self
    }

    pub fn on_open_run(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on.run = Some(Rc::new(on));
        self
    }
}

/// A new one's name: a field the size of the title it becomes, drawn as one with the page until it has the focus.
#[derive(IntoElement)]
struct Naming {
    id: ElementId,
    name: SharedString,
    missing: bool,
    focus: Rc<Cell<bool>>,
    on: Option<Says>,
}

impl RenderOnce for Naming {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.automation_page;
        let line = Field::state(self.id.clone(), window, cx);
        let focused = line.read(cx).focus_handle(cx).is_focused(window);
        let on = self.on;
        let field = Field::new(self.id)
            .on_line(&line)
            .size(FieldSize::Large)
            .aria_label(t.name)
            .placeholder(t.name_placeholder)
            .default_value(self.name.to_string())
            .invalid(self.missing)
            .focus_when(self.focus)
            .max_length(LONGEST)
            .on_change(move |name, window, cx| {
                if let Some(on) = &on {
                    on(name.clone(), window, cx);
                }
            });
        let naming = el(&STYLES, "naming").state(State::Focus, focused);
        if self.missing {
            naming
                .attr("aria-invalid", "true")
                .styling(field.description(t.name_missing))
        } else {
            naming.styling(field)
        }
    }
}

/// Which of a new one's actions was asked, so only it shows it is on its way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Save,
    TurnOn,
}

/// What the page keeps while it is drawn.
struct Kept {
    renaming: Option<SharedString>,
    deleting: bool,
    missing: bool,
    asked: Option<Asked>,
    focus: Rc<Cell<bool>>,
    /// Focus goes to the first of its fields that lacks something.
    lacks: FirstInvalid,
    /// Its title, which takes focus back once it is renamed.
    title: FocusHandle,
    scroll: ScrollHandle,
}

impl Kept {
    fn new(cx: &mut App) -> Kept {
        Kept {
            renaming: None,
            deleting: false,
            missing: false,
            asked: None,
            focus: Rc::default(),
            lacks: FirstInvalid::default(),
            title: cx.focus_handle(),
            scroll: ScrollHandle::default(),
        }
    }

    /// Its name is no longer being changed, kept or not: focus comes back to it.
    fn renamed(kept: &Entity<Kept>, window: &mut Window, cx: &mut App) {
        let title = kept.update(cx, |kept, cx| {
            kept.renaming = None;
            cx.notify();
            kept.title.clone()
        });
        window.focus(&title, cx);
    }
}

fn section(
    id: ElementId,
    class: &'static str,
    title: &'static str,
    note: Option<SharedString>,
) -> El {
    el(&STYLES, "section")
        .class(&STYLES, class)
        .tag("section")
        .on(div().id(id.clone()).role(Role::Region).aria_label(title))
        .observed()
        .child(
            el(&STYLES, "sectionHead")
                .tag("header")
                .child(el(&STYLES, "sectionTitle").styling(Heading::new(
                    (id, "title"),
                    HeadingLevel::H3,
                    title,
                )))
                .when_some(note, |head, note| {
                    head.child(el(&STYLES, "sectionNote").tag("p").text(note))
                }),
        )
}

impl AutomationPage {
    fn sub(&self, part: impl Into<SharedString>) -> ElementId {
        (self.id.clone(), part.into()).into()
    }

    /// A limit: its name and line on the left, its control or its words beside them.
    fn limit(&self, limit: &AutomationLimit) -> El {
        let id = self.sub(format!("limit-{}", limit.id));
        let words = el(&STYLES, "limitWords")
            .child(
                el(&STYLES, "limitTitle")
                    .tag("span")
                    .text(limit.title.clone()),
            )
            .when_some(limit.note.clone(), |words, note| {
                words.child(el(&STYLES, "limitNote").tag("span").text(note))
            });
        let control = el(&STYLES, "limitControl");
        let control = match limit.kind.clone() {
            LimitKind::Switch { on, on_change } => {
                let mut switch = Switch::new(id, on)
                    .label(limit.title.clone())
                    .on_change(move |on, window, cx| on_change(on, window, cx));
                if let Some(note) = limit.note.clone() {
                    switch = switch.described_by(note);
                }
                control.element(switch)
            }
            LimitKind::Select {
                value,
                options,
                on_change,
            } => control.child(
                el(&STYLES, "select").styling(
                    Select::new(id, options, Some(value))
                        .variant(SelectVariant::Filled)
                        .label(limit.title.clone())
                        .on_change(move |value, window, cx| on_change(value.clone(), window, cx)),
                ),
            ),
            LimitKind::Words(said) => control.child(el(&STYLES, "plain").tag("span").text(said)),
        };
        let row = el(&STYLES, "limit").child(words).child(control);
        if matches!(limit.kind, LimitKind::Switch { .. }) {
            row.class(&STYLES, "limitSwitch")
        } else {
            row
        }
    }

    /// Its name: the title, a field while a new one is named, or while it is renamed.
    fn name(&self, kept: &Entity<Kept>, cx: &App) -> El {
        let t = &words().kit.screens.automation_page;
        let props = &self.props;
        let (renaming, missing, focus) = {
            let kept = kept.read(cx);
            (kept.renaming.clone(), kept.missing, kept.focus.clone())
        };
        if props.making {
            let missing = missing && props.name.trim().is_empty();
            return El::new()
                .element(Naming {
                    id: self.sub("name"),
                    name: props.name.clone(),
                    missing,
                    focus,
                    on: self.on.name.clone(),
                })
                .when(missing, |name| {
                    name.element(FieldError::new(self.sub("name-missing"), t.name_missing))
                });
        }
        let Some(draft) = renaming else {
            return el(&STYLES, "title").styling(
                Heading::new(self.sub("title"), HeadingLevel::H2, props.name.clone())
                    .focus(&kept.read(cx).title.clone()),
            );
        };
        let (typing, leaving, ending) = (kept.clone(), kept.clone(), kept.clone());
        let (on, name) = (self.on.rename.clone(), props.name.clone());
        let typed = draft.clone();
        // Enter keeps it.
        let end: Then = Rc::new(move |window, cx| {
            Kept::renamed(&ending, window, cx);
            let renamed = typed.trim();
            if !renamed.is_empty()
                && renamed != name.as_ref()
                && let Some(on) = &on
            {
                on(renamed.to_owned().into(), window, cx);
            }
        });
        let field = Field::new(self.sub("rename"))
            .size(FieldSize::Large)
            .aria_label(t.name)
            .default_value(draft.to_string())
            .focus_when(focus)
            .selects_on_focus()
            .max_length(LONGEST)
            .on_change(move |name, _, cx| {
                let name = name.clone();
                typing.update(cx, |kept, cx| {
                    kept.renaming = Some(name);
                    cx.notify();
                });
            });
        // Leaving the field keeps it too, as a press anywhere else does.
        let left = end.clone();
        el(&STYLES, "rename")
            .tag("form")
            .on(div()
                .id(self.sub("renaming"))
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        Kept::renamed(&leaving, window, cx);
                    }
                })
                .on_mouse_down_out(move |_, window, cx| left(window, cx)))
            .element(Provide::new(
                Rc::new(Form::new(end)),
                el(&STYLES, "nameField").styling(field),
            ))
    }

    /// Makes a new one only once it has its name and what else it needs; what it lacks is said under each field.
    fn ready(
        &self,
        action: Asked,
        then: Then,
        kept: &Entity<Kept>,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        let (kept, check) = (kept.clone(), self.on.check.clone());
        let named = !self.props.making || !self.props.name.trim().is_empty();
        move |_, window, cx| {
            let rest = check.as_ref().is_none_or(|check| check(cx));
            kept.update(cx, |kept, cx| {
                kept.missing = !named;
                kept.lacks.0.set(!named || !rest);
                if named && rest {
                    kept.asked = Some(action);
                }
                cx.notify();
            });
            if named && rest {
                then(window, cx);
            }
        }
    }

    /// One made is run or turned on only once what its card shows is what is kept.
    fn once(&self, then: Then, kept: &Entity<Kept>) -> Then {
        let (kept, check) = (kept.clone(), self.on.check.clone());
        Rc::new(move |window, cx| {
            if check.as_ref().is_none_or(|check| check(cx)) {
                return then(window, cx);
            }
            kept.update(cx, |kept, cx| {
                kept.lacks.0.set(true);
                cx.notify();
            });
        })
    }

    /// Turned on or off: on, as [`Self::once`] has it.
    fn switches(&self, kept: &Entity<Kept>) -> Option<(Then, Then)> {
        let on = self.on.switch.clone()?;
        let off = on.clone();
        Some((
            self.once(Rc::new(move |window, cx| on(true, window, cx)), kept),
            Rc::new(move |window, cx| off(false, window, cx)),
        ))
    }

    /// What can be done to it, at the bar's end.
    fn actions(&self, kept: &Entity<Kept>, cx: &App) -> El {
        let t = &words().kit.screens.automation_page;
        let props = &self.props;
        let busy = props.busy;
        let asked = kept.read(cx).asked;
        let presses = |then: Then| {
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| then(window, cx)
        };
        let mut actions = el(&STYLES, "actions");
        if props.making {
            if let Some(save) = self.on.save.clone() {
                actions = actions.element(
                    Button::new(self.sub("save"), t.save)
                        .variant(ButtonVariant::Quiet)
                        .disabled(busy && asked != Some(Asked::Save))
                        .busy(busy && asked == Some(Asked::Save))
                        .on_click(self.ready(Asked::Save, save, kept)),
                );
            }
            if let Some(turn_on) = self.on.turn_on.clone() {
                actions = actions.element(
                    Button::new(self.sub("turn-on"), t.turn_on)
                        .disabled(busy && asked == Some(Asked::Save))
                        .busy(busy && asked != Some(Asked::Save))
                        .on_click(self.ready(Asked::TurnOn, turn_on, kept)),
                );
            }
            return actions;
        }
        if props.proposed {
            if let Some(run) = self.on.run_now.clone() {
                actions = actions.element(
                    Button::new(self.sub("try-once"), t.try_once)
                        .variant(ButtonVariant::Quiet)
                        .icon(IconName::Play)
                        .disabled(busy)
                        .on_click(presses(self.once(run, kept))),
                );
            }
            if let Some(turn_on) = self.on.turn_on.clone() {
                actions = actions.element(
                    Button::new(self.sub("turn-on"), t.turn_on)
                        .busy(busy)
                        .on_click(presses(self.once(turn_on, kept))),
                );
            }
        } else {
            if let Some(current) = self.on.current.clone() {
                actions = actions.element(
                    Button::new(self.sub("open-run"), t.open_run)
                        .variant(ButtonVariant::Quiet)
                        .icon(IconName::Chevron)
                        .on_click(presses(current)),
                );
            } else if let Some(run) = self.on.run_now.clone() {
                actions = actions.element(
                    Button::new(self.sub("run-now"), t.run_now)
                        .variant(ButtonVariant::Quiet)
                        .icon(IconName::Play)
                        .disabled(busy)
                        .on_click(presses(self.once(run, kept))),
                );
            }
            if let Some((on, off)) = self.switches(kept) {
                actions = actions.child(
                    el(&STYLES, "switch").tag("span").element(
                        Switch::new(self.sub("switch"), props.on)
                            .label(t.on)
                            .on_change(move |now, window, cx| match now {
                                true => on(window, cx),
                                false => off(window, cx),
                            }),
                    ),
                );
            }
        }
        if self.on.rename.is_none() && self.on.delete.is_none() {
            return actions;
        }
        // Rename takes focus on to the field, not back to the menu's button.
        let away = kept.clone();
        let mut menu = Menu::new(
            self.sub("more-menu"),
            IconButton::new(self.sub("more"), IconName::More, t.more),
            t.more,
        )
        .align(Align::End)
        .width(200.)
        .return_focus(move |cx| away.read(cx).renaming.is_none());
        if self.on.rename.is_some() {
            let name = props.unsent.clone().unwrap_or(props.name.clone());
            let kept = kept.clone();
            menu = menu.child(MenuItem::new(t.rename).icon(IconName::Pencil).on_select(
                move |_, _, cx| {
                    kept.update(cx, |kept, cx| {
                        kept.renaming = Some(name.clone());
                        kept.focus.set(true);
                        cx.notify();
                    });
                },
            ));
        }
        if self.on.delete.is_some() {
            let kept = kept.clone();
            menu = menu.child(
                MenuItem::new(t.delete)
                    .icon(IconName::Close)
                    .tone(MenuTone::Danger)
                    .on_select(move |_, _, cx| {
                        kept.update(cx, |kept, cx| {
                            kept.deleting = true;
                            cx.notify();
                        });
                    }),
            );
        }
        actions.element(menu)
    }

    /// It paused itself: why, and what to do.
    fn needs(&self, why: SharedString, kept: &Entity<Kept>) -> El {
        let t = &words().kit.screens.automation_page;
        let busy = self.props.busy;
        let mut needs = el(&STYLES, "needs").child(
            el(&STYLES, "needsWords")
                .child(el(&STYLES, "needsTitle").tag("span").text(t.paused_itself))
                .child(el(&STYLES, "needsNote").tag("span").text(why)),
        );
        if let Some(run) = self.on.run_now.clone() {
            let run = self.once(run, kept);
            needs = needs.element(
                Button::new(self.sub("run-it-now"), t.run_it_now)
                    .variant(ButtonVariant::Quiet)
                    .disabled(busy)
                    .on_click(move |_, window, cx| run(window, cx)),
            );
        }
        if let Some((on, _)) = self.switches(kept) {
            needs = needs.element(
                Button::new(self.sub("turn-back-on"), t.turn_back_on)
                    .variant(ButtonVariant::Signal)
                    .disabled(busy)
                    .on_click(move |_, window, cx| on(window, cx)),
            );
        }
        needs
    }

    fn run(&self, row: &RunRow, window: &mut Window, cx: &mut App) -> El {
        let said = &words().kit.screens.automation_page.said;
        let run = &row.run;
        let state = match run.state {
            AutomationRunState::Made => said.made,
            AutomationRunState::Nothing => said.nothing,
            AutomationRunState::Failed => said.failed,
            AutomationRunState::Missed => said.missed,
            AutomationRunState::Skipped => said.skipped,
            AutomationRunState::Running => said.running,
            AutomationRunState::Starting => said.starting,
            AutomationRunState::NeedsYou => said.needs_you,
        };
        let quiet = if run.state == AutomationRunState::Nothing {
            "runWords runQuiet"
        } else {
            "runWords"
        };
        let fill = |line: El| {
            line.child(run_mark(run.state))
                .child(el(&STYLES, "runAt").tag("span").text(run.at.clone()))
                .child(
                    el(&STYLES, quiet)
                        .tag("span")
                        .element(VisuallyHidden::new(format!("{state}: ")))
                        .text(run.words.clone()),
                )
        };
        let Some(on) = self.on.run.clone().filter(|_| row.opens) else {
            return fill(el(&STYLES, "run")).child(El::new().tag("span"));
        };
        let id = self.sub(format!("run-{}", run.id));
        let (opened, name) = (
            run.id.clone(),
            SharedString::from(format!("{} {state}: {}", run.at, run.words)),
        );
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| on(opened.clone(), window, cx))),
            ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        fill(
            el(&STYLES, "run")
                .tag("button")
                .id(id)
                .pointer(pointer)
                .on(root)
                .finish(|run| run.observe().into_any_element()),
        )
        .child(
            el(&STYLES, "runChevron")
                .tag("svg")
                .styling(Icon::new(IconName::Chevron).size(12.)),
        )
    }

    /// Asks before it is deleted.
    fn deleting(&self, kept: &Entity<Kept>) -> Option<Dialog> {
        let t = &words().kit.screens.automation_page;
        let on = self.on.delete.clone()?;
        let closes = || {
            let kept = kept.clone();
            move |cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    kept.deleting = false;
                    cx.notify();
                });
            }
        };
        let (close, cancel, done) = (closes(), closes(), closes());
        Some(
            Dialog::new(
                self.sub("delete"),
                t.delete_title(&self.props.name),
                move |_, cx| close(cx),
            )
            .description(t.delete_note)
            .actions([
                Button::new(self.sub("delete-cancel"), t.cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, _, cx| cancel(cx))
                    .into_any_element(),
                Button::new(self.sub("delete-confirm"), t.delete_confirm)
                    .variant(ButtonVariant::Danger)
                    .on_click(move |_, window, cx| {
                        done(cx);
                        on(window, cx);
                    })
                    .into_any_element(),
            ]),
        )
    }
}

impl RenderOnce for AutomationPage {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.automation_page;
        let kept = window.use_keyed_state((self.id.clone(), "kept"), cx, |_, cx| Kept::new(cx));
        let card = std::mem::replace(&mut self.card, div().into_any_element());
        let (scroll, deleting) = {
            let kept = kept.read(cx);
            (kept.scroll.clone(), kept.deleting)
        };
        let scrolled = scroll.offset().y < px(0.);
        let back = self.on.back.clone();
        let bar = el(&STYLES, "bar")
            .when(scrolled, |bar| bar.attr("data-scrolled", "true"))
            .child(
                el(&STYLES, "barInner")
                    .element(
                        Button::new(self.sub("back"), t.back)
                            .variant(ButtonVariant::Quiet)
                            .size(ButtonSize::Small)
                            .icon(IconName::ChevronL)
                            .class(&STYLES, "crumb")
                            .on_click(move |_, window, cx| {
                                if let Some(back) = &back {
                                    back(window, cx);
                                }
                            }),
                    )
                    .child(self.actions(&kept, cx)),
            );
        let props = self.props.clone();
        let dot = match props.status_tone {
            StatusTone::On => "dot",
            StatusTone::Off => "dot dotOff",
            StatusTone::Yours => "dot dotYours",
        };
        let head = el(&STYLES, "head")
            .tag("header")
            .on(div().id(self.sub("head")).role(Role::Banner))
            .observed()
            .child(chip(
                self.sub("chip"),
                props.tone,
                props.paused,
                props.trigger,
                44.,
            ))
            .child(
                el(&STYLES, "headWords").child(self.name(&kept, cx)).child(
                    el(&STYLES, "status")
                        .tag("p")
                        .child(el(&STYLES, dot).tag("span").attr("aria-hidden", "true"))
                        .text(props.status.clone()),
                ),
            );
        let note = (!props.making).then(|| {
            props
                .does_note
                .clone()
                .unwrap_or_else(|| t.does_note.into())
        });
        let mut body = el(
            &STYLES,
            if props.limits.is_empty() {
                "body"
            } else {
                "body split"
            },
        )
        .child(section(self.sub("does"), "does", t.does, note).element(card));
        // No limits to set, no heading over nothing.
        if !props.limits.is_empty() {
            let limits = props.limits.iter().map(|limit| self.limit(limit));
            body = body.child(
                section(self.sub("limits"), "limits", t.limits, None)
                    .child(el(&STYLES, "sheet").children(limits)),
            );
        }
        if let Some(runs) = &props.runs {
            let mut sheet = el(&STYLES, "sheet");
            if runs.is_empty() {
                sheet = sheet.child(el(&STYLES, "noRuns").tag("p").text(t.no_runs));
            }
            for run in runs {
                sheet = sheet.child(self.run(run, window, cx));
            }
            body = body.child(section(self.sub("runs"), "runs", t.runs, None).child(sheet));
        }
        let column = el(&STYLES, "column")
            .child(head)
            .when_some(props.error.clone(), |column, error| {
                column.child(el(&STYLES, "error").element(Problem::new(self.sub("error"), error)))
            })
            .when_some(props.paused_itself.clone(), |column, why| {
                column.child(self.needs(why, &kept))
            })
            .child(body);
        let dialog = deleting.then(|| self.deleting(&kept)).flatten();
        let lacks = kept.read(cx).lacks.clone();
        let view = el(&STYLES, "view")
            .attr("id", self.id.to_string())
            .on(div()
                .id(self.id.clone())
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .slides())
            .child(bar)
            .child(column)
            .when_some(dialog, |view, dialog| view.element(dialog));
        Provide::new(Rc::new(lacks), view)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use althar_kit::harness::{app, click, frame, keys, middle, node, open, typed};

    use gpui_kit::Styled as _;

    use super::*;

    /// Renamed, its name is chosen whole as its field opens, so what is typed takes its place.
    #[test]
    fn a_name_being_changed_is_typed_over() {
        let renamed: Rc<RefCell<Vec<SharedString>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let renamed = renamed.clone();
            move |_, _| {
                let renamed = renamed.clone();
                let props = AutomationPageProps {
                    name: "Nightly".into(),
                    ..AutomationPageProps::default()
                };
                let page = AutomationPage::new("page", props, div())
                    .on_rename(move |name, _, _| renamed.borrow_mut().push(name));
                div().w(gpui_kit::px(900.)).child(page).into_any_element()
            }
        });
        frame(cx);
        let t = &words().kit.screens.automation_page;
        click(middle(&node(cx, Role::Button, t.more)), cx);
        frame(cx);
        click(middle(&node(cx, Role::MenuItem, t.rename)), cx);
        frame(cx);
        frame(cx);
        typed("Weekly", cx);
        keys("enter", cx);
        assert_eq!(*renamed.borrow(), ["Weekly"]);
    }
}
