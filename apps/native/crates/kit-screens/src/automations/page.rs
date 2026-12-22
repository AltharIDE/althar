//! `screens/Automations/AutomationPage`: an automation's own page, in the Automations tab: a bar that stays at the top as
//! the page scrolls, with the way back to the list and what can be done to it (Run now, an on/off switch, Rename and
//! Delete), drawing a line under itself once the page scrolls beneath it; its name and where it stands, with a dot; a
//! violet band when it paused itself, saying why and what to do; then what it does (its card, the same as in the
//! conversation, which is how it is changed), its limits, and its runs, each opening its task where it has one. Where the
//! page is wide, its limits stand in a column of their own beside what it does and its runs, each control under its words.
//! A new one is this page blank: its name a field the size of the title, its prompt ready to type, and Save, which keeps
//! it off, or Turn on; once saved it can be tried once. What a new one is missing is said under its field, and the first
//! such field takes focus: its name's here, and its prompt's by the card, which the consumer marks.
//!
//! The web's bar is `position: sticky` in the page that scrolls, which GPUI has no word for: here the bar stands still and
//! what is under it scrolls.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{AutomationRunState, Icon, IconName},
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Dialog, Field, FieldError, FieldSize, Form,
        Heading, HeadingLevel, IconButton, Menu, MenuItem, MenuTone, Pressable, Problem, Provide,
        Select, SelectOption, SelectVariant, Switch, VisuallyHidden, after_frame,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use super::marks::{AutomationTone, AutomationTrigger, automation_chip, run_mark};

static STYLES: Module = Module::new("screens/Automations/AutomationPage.module.css");

/// How long an automation's name may be, in characters.
const NAME_LENGTH: usize = 60;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Turn = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Said = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Check = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// The dot by where it stands: filled while it is on, hollow while it isn't, violet once it paused itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusTone {
    On,
    #[default]
    Off,
    Yours,
}

/// One of its limits: a switch, a choice, or what holds, in words.
pub struct AutomationLimit {
    pub id: SharedString,
    pub title: SharedString,
    pub note: Option<SharedString>,
    pub kind: LimitKind,
}

pub enum LimitKind {
    Switch {
        on: bool,
        on_change: Turn,
    },
    Select {
        value: SharedString,
        options: Vec<SelectOption>,
        on_change: Said,
    },
    Words(SharedString),
}

/// One run, as its row shows it: where it has a task, it opens it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AutomationRunRow {
    pub id: SharedString,
    pub state: AutomationRunState,
    pub at: SharedString,
    pub words: SharedString,
    pub opens: bool,
}

/// What a story's JSON gives the page, beside its card, its limits and its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationPageProps {
    pub name: SharedString,
    /// A new one, not made yet: its name is a field, and Save and Turn on make it.
    pub making: bool,
    /// Where it stands, in words, after a dot: Runs next tomorrow at 9:00, Paused, Off until you turn it on.
    pub status: SharedString,
    pub status_tone: StatusTone,
    pub tone: AutomationTone,
    pub paused: bool,
    /// What starts it, for its chip: a time, or pull requests as they come in.
    pub trigger: AutomationTrigger,
    /// Not turned on yet: Try it once now (once it is made) and Turn on, in place of Run now and the switch.
    pub proposed: bool,
    pub on: bool,
    /// Why it paused itself, in a sentence: a violet band under its head, with what to do.
    pub paused_itself: Option<SharedString>,
    /// Its runs, newest first; none for a new one.
    pub runs: Option<Vec<AutomationRunRow>>,
    /// What went wrong with the last thing asked of it.
    pub error: Option<SharedString>,
    /// Something asked of it is on its way.
    pub busy: bool,
}

/// Which of a new one's actions was asked, so only it shows it is on its way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Save,
    On,
}

/// What the page keeps across frames.
#[derive(Default)]
struct Kept {
    /// Its name as it is being changed; none while it isn't.
    renaming: Option<String>,
    /// Rename takes focus on to the field, not back to the menu's button.
    away: Rc<Cell<bool>>,
    /// The name's field takes focus as it is next drawn.
    focus: Rc<Cell<bool>>,
    /// Its title takes focus back once it is renamed.
    renamed: bool,
    deleting: bool,
    missing: bool,
    asked: Option<Asked>,
    scroll: ScrollHandle,
}

/// An automation's own page.
#[derive(IntoElement)]
pub struct AutomationPage {
    id: ElementId,
    props: AutomationPageProps,
    card: AnyElement,
    limits: Vec<AutomationLimit>,
    heading_level: HeadingLevel,
    does_note: Option<SharedString>,
    on_name_change: Option<Said>,
    on_switch: Option<Turn>,
    on_run_now: Option<Then>,
    on_open_current_run: Option<Then>,
    on_try_once: Option<Then>,
    on_save: Option<Then>,
    on_turn_on: Option<Then>,
    check: Option<Check>,
    on_rename: Option<Said>,
    on_delete: Option<Then>,
    on_back: Option<Then>,
    on_open_run: Option<Said>,
    style: StyleRefinement,
}

macro_rules! handlers {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {
        $($(#[$doc])*
        pub fn $name(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationPage {
            self.$name = Some(Rc::new(on));
            self
        })+
    };
}

impl AutomationPage {
    /// The page, with what it does: its card, kept.
    pub fn new(
        id: impl Into<ElementId>,
        props: AutomationPageProps,
        card: impl IntoElement,
    ) -> AutomationPage {
        AutomationPage {
            id: id.into(),
            props,
            card: card.into_any_element(),
            limits: Vec::new(),
            heading_level: HeadingLevel::H2,
            does_note: None,
            on_name_change: None,
            on_switch: None,
            on_run_now: None,
            on_open_current_run: None,
            on_try_once: None,
            on_save: None,
            on_turn_on: None,
            check: None,
            on_rename: None,
            on_delete: None,
            on_back: None,
            on_open_run: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn limits(mut self, limits: Vec<AutomationLimit>) -> AutomationPage {
        self.limits = limits;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> AutomationPage {
        self.heading_level = level;
        self
    }

    /// What is said of what it does, in words of the consumer's own (`text={{ doesNote }}`).
    pub fn does_note(mut self, words: impl Into<SharedString>) -> AutomationPage {
        self.does_note = Some(words.into());
        self
    }

    handlers!(
        on_run_now,
        /// Opens the task of a run already under way, instead of starting a second.
        on_open_current_run,
        on_try_once,
        /// Makes a new one, off: it can be tried once from its page, and turned on.
        on_save,
        on_turn_on,
        on_delete,
        on_back,
    );

    /// A new one's name, as it is typed.
    pub fn on_name_change(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on_name_change = Some(Rc::new(on));
        self
    }

    pub fn on_switch(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on_switch = Some(Rc::new(on));
        self
    }

    pub fn on_rename(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on_rename = Some(Rc::new(on));
        self
    }

    pub fn on_open_run(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> AutomationPage {
        self.on_open_run = Some(Rc::new(on));
        self
    }

    /// Whether the rest of a new one is ready to be made, beside its name: where it isn't, the consumer marks what is
    /// missing under its own field.
    pub fn check(
        mut self,
        check: impl Fn(&mut Window, &mut App) -> bool + 'static,
    ) -> AutomationPage {
        self.check = Some(Rc::new(check));
        self
    }
}

impl Styled for AutomationPage {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A button that does `then`.
fn act(id: ElementId, label: &'static str, then: &Then) -> Button {
    let then = then.clone();
    Button::new(id, label).on_click(move |_, window, cx| then(window, cx))
}

fn section(
    id: ElementId,
    class: &'static str,
    title: &'static str,
    note: Option<SharedString>,
    level: HeadingLevel,
    body: El,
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
                    level,
                    title,
                )))
                .when_some(note, |head, note| {
                    head.child(el(&STYLES, "sectionNote").tag("p").text(note))
                }),
        )
        .child(body)
}

/// A limit: its name and line on the left, its control or its words beside them.
fn limit(id: &ElementId, limit: AutomationLimit) -> El {
    let own: ElementId = (
        id.clone(),
        SharedString::from(format!("limit-{}", limit.id)),
    )
        .into();
    let (title, note) = (limit.title, limit.note);
    let mut row = el(&STYLES, "limit");
    let control = el(&STYLES, "limitControl");
    let control = match limit.kind {
        LimitKind::Switch { on, on_change } => {
            row = row.class(&STYLES, "limitSwitch");
            control.element(
                Switch::new(own, on)
                    .label(title.clone())
                    .when_some(note.clone(), |switch, note| switch.described_by(note))
                    .on_change(move |on, window, cx| on_change(on, window, cx)),
            )
        }
        LimitKind::Select {
            value,
            options,
            on_change,
        } => control.child(
            el(&STYLES, "select").styling(
                Select::new(own, options, Some(value))
                    .variant(SelectVariant::Filled)
                    .label(title.clone())
                    .on_change(move |value, window, cx| on_change(&value, window, cx)),
            ),
        ),
        LimitKind::Words(words) => control.child(el(&STYLES, "plain").tag("span").text(words)),
    };
    row.child(
        el(&STYLES, "limitWords")
            .child(el(&STYLES, "limitTitle").tag("span").text(title))
            .when_some(note, |words, note| {
                words.child(el(&STYLES, "limitNote").tag("span").text(note))
            }),
    )
    .child(control)
}

/// A name as it may be: no longer than it may be.
fn cut(name: &str) -> String {
    name.chars().take(NAME_LENGTH).collect()
}

impl AutomationPage {
    /// Its name being changed: Enter keeps it, Escape leaves it.
    fn rename(&self, draft: String, kept: &Entity<Kept>, cx: &App) -> El {
        let t = &words().kit.screens.automation_page;
        let id = &self.id;
        let end = {
            let (kept, name, on) = (
                kept.clone(),
                self.props.name.clone(),
                self.on_rename.clone(),
            );
            move |keeps: bool, window: &mut Window, cx: &mut App| {
                let Some(draft) = kept.update(cx, |kept, _| {
                    kept.renamed = true;
                    kept.renaming.take()
                }) else {
                    return;
                };
                window.refresh();
                let draft = draft.trim();
                if let Some(on) = &on
                    && keeps
                    && !draft.is_empty()
                    && draft != name.as_ref()
                {
                    on(&draft.to_owned().into(), window, cx);
                }
            }
        };
        let typing = kept.clone();
        let field = Field::new((id.clone(), "rename"))
            .size(FieldSize::Large)
            .aria_label(t.name)
            .default_value(draft)
            .focus_when(kept.read(cx).focus.clone())
            .on_change(move |typed, _, cx| {
                typing.update(cx, |kept, _| {
                    if kept.renaming.is_some() {
                        kept.renaming = Some(cut(typed));
                    }
                });
            });
        let (keeps, leaves) = (end.clone(), end);
        let form = el(&STYLES, "rename")
            .tag("form")
            .on(div().id((id.clone(), "rename-form")).on_key_down(
                move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.key == "escape" && !key.modifiers.modified() {
                        window.prevent_default();
                        cx.stop_propagation();
                        leaves(false, window, cx);
                    }
                },
            ))
            .child(el(&STYLES, "nameField").tag("input").styling(field));
        El::new().style("display", "contents").element(Provide::new(
            Rc::new(Form::new(Rc::new(move |window, cx| {
                keeps(true, window, cx)
            }))),
            form,
        ))
    }

    /// Its name: the title, a field while a new one is named, or while it is renamed, after which focus comes back to it.
    fn name(&self, kept: &Entity<Kept>, window: &mut Window, cx: &mut App) -> Vec<El> {
        let t = &words().kit.screens.automation_page;
        let id = &self.id;
        if self.props.making {
            let missing = kept.read(cx).missing && self.props.name.trim().is_empty();
            let on = self.on_name_change.clone();
            let field = Field::new((id.clone(), "naming"))
                .size(FieldSize::Large)
                .aria_label(t.name)
                .placeholder(t.name_placeholder)
                .default_value(self.props.name.to_string())
                .invalid(missing)
                .focus_when(kept.read(cx).focus.clone())
                .when(missing, |field| field.description(t.name_missing))
                .on_change(move |typed, window, cx| {
                    if let Some(on) = &on {
                        on(&cut(typed).into(), window, cx);
                    }
                    window.refresh();
                });
            let mut parts = vec![el(&STYLES, "naming").tag("input").styling(field)];
            if missing {
                parts.push(
                    El::new()
                        .style("display", "contents")
                        .element(FieldError::new(
                            (id.clone(), "name-missing"),
                            t.name_missing,
                        )),
                );
            }
            return parts;
        }
        if let Some(draft) = kept.read(cx).renaming.clone() {
            return vec![self.rename(draft, kept, cx)];
        }
        let focus =
            althar_kit::control::focus_handle(&(id.clone(), "title-focus").into(), window, cx);
        if kept.update(cx, |kept, _| std::mem::take(&mut kept.renamed)) {
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| focus.focus(window, cx));
        }
        vec![
            el(&STYLES, "title").styling(
                Heading::new(
                    (id.clone(), "title"),
                    self.heading_level,
                    self.props.name.clone(),
                )
                .focus(&focus),
            ),
        ]
    }

    /// A new one is made only once it has its name and what else it needs; what it lacks is said under each field.
    fn ready(
        &self,
        action: Asked,
        then: &Then,
        kept: &Entity<Kept>,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        let named = !self.props.name.trim().is_empty();
        let (check, then, kept) = (self.check.clone(), then.clone(), kept.clone());
        move |_, window, cx| {
            let rest = check.as_ref().is_none_or(|check| check(window, cx));
            let ready = named && rest;
            kept.update(cx, |kept, _| {
                kept.missing = !named;
                if !named {
                    kept.focus.set(true);
                }
                if ready {
                    kept.asked = Some(action);
                }
            });
            window.refresh();
            if ready {
                then(window, cx);
            }
        }
    }

    /// What can be done to it, at the bar's end.
    fn actions(&self, kept: &Entity<Kept>, cx: &App) -> Vec<AnyElement> {
        let t = &words().kit.screens.automation_page;
        let part = |own: &'static str| ElementId::from((self.id.clone(), own));
        let busy = self.props.busy;
        let mut actions: Vec<AnyElement> = Vec::new();
        if self.props.making {
            let saving = kept.read(cx).asked == Some(Asked::Save);
            if let Some(on) = &self.on_save {
                actions.push(
                    Button::new(part("save"), t.save)
                        .variant(ButtonVariant::Quiet)
                        .disabled(busy && !saving)
                        .busy(busy && saving)
                        .on_click(self.ready(Asked::Save, on, kept))
                        .into_any_element(),
                );
            }
            if let Some(on) = &self.on_turn_on {
                actions.push(
                    Button::new(part("turn-on"), t.turn_on)
                        .disabled(busy && saving)
                        .busy(busy && !saving)
                        .on_click(self.ready(Asked::On, on, kept))
                        .into_any_element(),
                );
            }
            return actions;
        }
        if self.props.proposed {
            actions.extend(self.on_try_once.as_ref().map(|on| {
                act(part("try-once"), t.try_once, on)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Play)
                    .disabled(busy)
                    .into_any_element()
            }));
            actions.extend(self.on_turn_on.as_ref().map(|on| {
                act(part("turn-on"), t.turn_on, on)
                    .busy(busy)
                    .into_any_element()
            }));
        } else {
            let run = match (&self.on_open_current_run, &self.on_run_now) {
                (Some(on), _) => {
                    Some(act(part("open-run"), t.open_run, on).icon(IconName::Chevron))
                }
                (None, Some(on)) => Some(
                    act(part("run-now"), t.run_now, on)
                        .icon(IconName::Play)
                        .disabled(busy),
                ),
                (None, None) => None,
            };
            actions
                .extend(run.map(|button| button.variant(ButtonVariant::Quiet).into_any_element()));
            if let Some(on) = self.on_switch.clone() {
                actions.push(
                    el(&STYLES, "switch")
                        .tag("span")
                        .element(
                            Switch::new(part("switch"), self.props.on)
                                .label(t.on)
                                .on_change(move |to, window, cx| on(to, window, cx)),
                        )
                        .into_any_element(),
                );
            }
        }
        if self.on_rename.is_some() || self.on_delete.is_some() {
            actions.push(self.more(kept, cx).into_any_element());
        }
        actions
    }

    fn more(&self, kept: &Entity<Kept>, cx: &App) -> Menu {
        let t = &words().kit.screens.automation_page;
        let part = |own: &'static str| ElementId::from((self.id.clone(), own));
        let away = kept.read(cx).away.clone();
        let mut menu = Menu::new(
            part("more"),
            IconButton::new(part("more-button"), IconName::More, t.more),
            t.more,
        )
        .align(Align::End)
        .width(200.)
        .return_focus(move |_| !away.replace(false));
        if self.on_rename.is_some() {
            let (kept, name) = (kept.clone(), self.props.name.to_string());
            menu = menu.child(MenuItem::new(t.rename).icon(IconName::Pencil).on_select(
                move |_, window, cx| {
                    kept.update(cx, |kept, _| {
                        kept.away.set(true);
                        kept.focus.set(true);
                        kept.renaming = Some(name.clone());
                    });
                    window.refresh();
                },
            ));
        }
        if self.on_delete.is_some() {
            let kept = kept.clone();
            menu = menu.child(
                MenuItem::new(t.delete)
                    .icon(IconName::Close)
                    .tone(MenuTone::Danger)
                    .on_select(move |_, window, cx| {
                        kept.update(cx, |kept, _| kept.deleting = true);
                        window.refresh();
                    }),
            );
        }
        menu
    }

    /// Why it paused itself, and what to do.
    fn needs(&self, why: &SharedString) -> El {
        let t = &words().kit.screens.automation_page;
        let part = |own: &'static str| ElementId::from((self.id.clone(), own));
        let busy = self.props.busy;
        let mut needs = el(&STYLES, "needs").child(
            el(&STYLES, "needsWords")
                .child(el(&STYLES, "needsTitle").tag("span").text(t.paused_itself))
                .child(el(&STYLES, "needsNote").tag("span").text(why.clone())),
        );
        if let Some(on) = &self.on_run_now {
            needs = needs.element(
                act(part("run-it-now"), t.run_it_now, on)
                    .variant(ButtonVariant::Quiet)
                    .disabled(busy),
            );
        }
        if let Some(on) = self.on_switch.clone() {
            needs = needs.element(
                Button::new(part("turn-back-on"), t.turn_back_on)
                    .variant(ButtonVariant::Signal)
                    .disabled(busy)
                    .on_click(move |_, window, cx| on(true, window, cx)),
            );
        }
        needs
    }

    fn runs(&self, runs: &[AutomationRunRow], window: &mut Window, cx: &mut App) -> El {
        let t = &words().kit.screens.automation_page;
        let mut sheet = el(&STYLES, "sheet");
        if runs.is_empty() {
            sheet = sheet.child(el(&STYLES, "noRuns").tag("p").text(t.no_runs));
        }
        for run in runs {
            let state = match run.state {
                AutomationRunState::Starting => t.said.starting,
                AutomationRunState::Running => t.said.running,
                AutomationRunState::NeedsYou => t.said.needs_you,
                AutomationRunState::Made => t.said.made,
                AutomationRunState::Nothing => t.said.nothing,
                AutomationRunState::Failed => t.said.failed,
                AutomationRunState::Missed => t.said.missed,
                AutomationRunState::Skipped => t.said.skipped,
            };
            let said = format!("{state}: ");
            let row = el(&STYLES, "run");
            let opens = self.on_open_run.clone().filter(|_| run.opens);
            let own: ElementId = (
                self.id.clone(),
                SharedString::from(format!("run-{}", run.id)),
            )
                .into();
            let row = match opens.clone() {
                Some(on) => {
                    let id = run.id.clone();
                    let name = format!("{} {said}{}", run.at, run.words);
                    let (root, pointer) = Pressable {
                        on_click: Some(Rc::new(move |_, window, cx| on(&id, window, cx))),
                        ..Pressable::new(
                            own.clone(),
                            name.into(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    row.tag("button")
                        .id(own)
                        .pointer(pointer)
                        .on(root)
                        .observed()
                }
                None => row,
            };
            let row = row
                .child(run_mark(run.state))
                .child(el(&STYLES, "runAt").tag("span").text(run.at.clone()))
                .child(
                    el(&STYLES, "runWords")
                        .tag("span")
                        .when(run.state == AutomationRunState::Nothing, |words| {
                            words.class(&STYLES, "runQuiet")
                        })
                        .element(VisuallyHidden::new(said))
                        .text(run.words.clone()),
                );
            sheet = sheet.child(match opens {
                Some(_) => row.child(
                    el(&STYLES, "runChevron")
                        .tag("svg")
                        .styling(Icon::new(IconName::Chevron).size(12.)),
                ),
                None => row.child(El::new().tag("span")),
            });
        }
        sheet
    }

    /// Asked before it is deleted.
    fn ask_delete(&self, kept: &Entity<Kept>) -> Option<Dialog> {
        let t = &words().kit.screens.automation_page;
        let on_delete = self.on_delete.clone()?;
        let part = |own: &'static str| ElementId::from((self.id.clone(), own));
        let kept = kept.clone();
        let close = move |window: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, _| kept.deleting = false);
            window.refresh();
        };
        let (cancel, confirm) = (close.clone(), close.clone());
        Some(
            Dialog::new(part("delete"), t.delete_title(&self.props.name), close)
                .description(t.delete_note)
                .actions([
                    Button::new(part("delete-cancel"), t.cancel)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| cancel(window, cx))
                        .into_any_element(),
                    Button::new(part("delete-confirm"), t.delete_confirm)
                        .variant(ButtonVariant::Danger)
                        .on_click(move |_, window, cx| {
                            confirm(window, cx);
                            on_delete(window, cx);
                        })
                        .into_any_element(),
                ]),
        )
    }
}

impl RenderOnce for AutomationPage {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.automation_page;
        let id = self.id.clone();
        let part = |own: &'static str| ElementId::from((id.clone(), own));
        let kept = window.use_keyed_state(part("kept"), cx, |_, _| Kept::default());
        let inner = self.heading_level.below();
        let scroll = kept.read(cx).scroll.clone();
        let scrolled = scroll.offset().y < px(0.);

        let actions = self.actions(&kept, cx);
        let mut ends = el(&STYLES, "actions");
        for action in actions {
            ends = ends.element(action);
        }
        let on_back = self.on_back.clone();
        let crumb = Button::new(part("back"), t.back)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .icon(IconName::ChevronL)
            .class(&STYLES, "crumb")
            .on_click(move |_, window, cx| {
                if let Some(on) = &on_back {
                    on(window, cx);
                }
            });
        let bar = el(&STYLES, "bar")
            .when(scrolled, |bar| bar.attr("data-scrolled", "true"))
            .child(el(&STYLES, "barInner").element(crumb).child(ends));

        let dot = match self.props.status_tone {
            StatusTone::On => None,
            StatusTone::Off => Some("dotOff"),
            StatusTone::Yours => Some("dotYours"),
        };
        let mut words_of = el(&STYLES, "headWords");
        for one in self.name(&kept, window, cx) {
            words_of = words_of.child(one);
        }
        let head = el(&STYLES, "head")
            .tag("header")
            .child(automation_chip(
                part("live"),
                self.props.tone,
                self.props.paused,
                self.props.trigger,
                44.,
            ))
            .child(
                words_of.child(
                    el(&STYLES, "status")
                        .tag("p")
                        .child(
                            el(&STYLES, "dot")
                                .tag("span")
                                .when_some(dot, |it, dot| it.class(&STYLES, dot))
                                .attr("aria-hidden", "true"),
                        )
                        .text(self.props.status.clone()),
                ),
            );

        let limits = std::mem::take(&mut self.limits);
        let split = !limits.is_empty();
        let does_note =
            (!self.props.making).then(|| self.does_note.take().unwrap_or(t.does_note.into()));
        let card = std::mem::replace(&mut self.card, div().into_any_element());
        let mut body = el(&STYLES, "body")
            .when(split, |body| body.class(&STYLES, "split"))
            .child(section(
                part("does"),
                "does",
                t.does,
                does_note,
                inner,
                El::new().style("display", "contents").element(card),
            ));
        // No limits to set, no heading over nothing.
        if split {
            let mut sheet = el(&STYLES, "sheet");
            for one in limits {
                sheet = sheet.child(limit(&id, one));
            }
            body = body.child(section(
                part("limits"),
                "limits",
                t.limits,
                None,
                inner,
                sheet,
            ));
        }
        if let Some(runs) = self.props.runs.clone() {
            let runs = self.runs(&runs, window, cx);
            body = body.child(section(part("runs"), "runs", t.runs, None, inner, runs));
        }

        let mut column = el(&STYLES, "column").child(head);
        if let Some(error) = &self.props.error {
            column = column.child(
                el(&STYLES, "error").element(Problem::new(part("error"), error.to_string())),
            );
        }
        if let Some(why) = &self.props.paused_itself {
            column = column.child(self.needs(why));
        }
        let deleting = kept.read(cx).deleting;
        let asking = deleting.then(|| self.ask_delete(&kept)).flatten();
        el(&STYLES, "view")
            .id(id.clone())
            .on(div().id(id.clone()))
            .refine(&self.style)
            .style("display", "flex")
            .style("flex-direction", "column")
            .style("overflow", "hidden")
            .child(bar)
            .child(
                El::new()
                    .style("flex", "1")
                    .style("min-height", "0")
                    .id(part("scroller"))
                    .on(div()
                        .id(part("scroller"))
                        .overflow_y_scroll()
                        .track_scroll(&scroll))
                    .child(column.child(body)),
            )
            .when_some(asking, |view, asking| view.element(asking))
    }
}
