//! `composer/ModelPick`: which model sits behind a conversation, and how hard it thinks. The short list is your pins;
//! everything else is one step away, in whatever the consumer opens for `on_browse`.
//!
//! Its trigger is a quiet chip in a composer's toolbar or a bordered field in a form's row; open, a popover lists the
//! pins as a radio group (arrows move and pick, round from the last to the first, as Radix's `RadioGroup` with
//! `loop`), the effort as a segmented row with whether it is the model's default, and the rows that open every model,
//! the team, or take the model off. A pick the consumer says needs a yes first (`confirm`) asks in the list, its
//! proceed taking focus as it appears.
//!
//! The web's module reaches into the parts it holds: `.name > span` (the model's name, cut with "…") and
//! `.efforts [role='radio']` (the efforts closer together). [`Model`] and [`Segmented`] are drawn by the kit as
//! elements the module's selectors don't see, so those two rules are given to them as what a consumer sets on them.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    control::{Pointer, focus_handle},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, LinkButton, Model, ModelInfo, OpenWith,
        Placement, Popover, Pressable, Segmented, SegmentedOption,
        roving::{Orientation, Roving},
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, KeyUpEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    accesskit, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/ModelPick/ModelPick.module.css");

/// How the trigger is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelPickVariant {
    /// In a composer's toolbar.
    #[default]
    Quiet,
    /// Bordered, in a row of a form, like a plan's steps.
    Field,
}

impl ModelPickVariant {
    fn class(self) -> &'static str {
        match self {
            ModelPickVariant::Quiet => "quiet",
            ModelPickVariant::Field => "field",
        }
    }
}

/// Where the list opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Opens {
    /// In a composer.
    #[default]
    Above,
    /// In a plan.
    Below,
}

/// The words a consumer may give in place of the kit's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ModelPickWords {
    pub proceed: Option<SharedString>,
    pub cancel: Option<SharedString>,
    /// Said on the row that takes it off, in place of Remove from this step.
    pub remove: Option<SharedString>,
}

/// What a story's JSON gives a picker, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelPickProps {
    /// The model in use.
    pub model: ModelInfo,
    /// Your short list. The model in use shows first when it is not on it.
    pub pinned: Vec<ModelInfo>,
    /// The effort in use, if the model has any.
    pub effort: Option<SharedString>,
    /// The model's default effort, to say when this conversation has moved away from it.
    pub default_effort: Option<SharedString>,
    /// How many models there are in all, on the browse row.
    pub count: Option<f64>,
    /// Whose model this is: Lead, Coordinator, Review.
    pub owner: SharedString,
    pub variant: ModelPickVariant,
    pub placement: Opens,
    /// The model waiting on a yes, where the consumer holds it.
    pub asking: Option<Option<ModelInfo>>,
    pub default_asking: Option<ModelInfo>,
    pub open: Option<bool>,
    pub default_open: bool,
    pub text: ModelPickWords,
}

type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Confirm = Rc<dyn Fn(&ModelInfo) -> Option<SharedString>>;

/// Which model sits behind a conversation, and how hard it thinks ([module docs](self)).
#[derive(IntoElement)]
pub struct ModelPick {
    id: ElementId,
    props: ModelPickProps,
    on_change: Option<On<SharedString>>,
    on_effort: Option<On<SharedString>>,
    on_make_default: Option<On<SharedString>>,
    on_browse: Option<Then>,
    on_remove: Option<Then>,
    on_team: Option<Then>,
    on_open_change: Option<On<bool>>,
    on_asking_change: Option<On<Option<ModelInfo>>>,
    confirm: Option<Confirm>,
    /// The chip's states as a `States` cell forces them, taken as it is made.
    forced: Forced,
}

impl ModelPick {
    pub fn new(id: impl Into<ElementId>, props: ModelPickProps) -> ModelPick {
        let label = chip_label(&props);
        ModelPick {
            id: id.into(),
            forced: forced::take(Kind::new("button").attr("aria-label", &label)),
            props,
            on_change: None,
            on_effort: None,
            on_make_default: None,
            on_browse: None,
            on_remove: None,
            on_team: None,
            on_open_change: None,
            on_asking_change: None,
            confirm: None,
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ModelPick {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_effort(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ModelPick {
        self.on_effort = Some(Rc::new(on));
        self
    }

    /// Make the effort in use the model's default. Without it, there is no link.
    pub fn on_make_default(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ModelPick {
        self.on_make_default = Some(Rc::new(on));
        self
    }

    /// Open every model, in a browser the consumer shows. Without it, there is no such row.
    pub fn on_browse(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ModelPick {
        self.on_browse = Some(Rc::new(on));
        self
    }

    /// Take this model off what it was picked for. Without it, there is no such row.
    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ModelPick {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// In a plan's row, below which its list opens: `remove` is what taking the model off is there, as skipping its step.
    pub fn in_a_row(mut self, remove: Option<SharedString>) -> ModelPick {
        self.props.variant = ModelPickVariant::Field;
        self.props.placement = Opens::Below;
        self.props.text.remove = remove;
        self
    }

    /// Open everyone on the work, in a dialog the consumer shows. Without it, there is no such row.
    pub fn on_team(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ModelPick {
        self.on_team = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ModelPick {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    pub fn on_asking_change(
        mut self,
        on: impl Fn(Option<ModelInfo>, &mut Window, &mut App) + 'static,
    ) -> ModelPick {
        self.on_asking_change = Some(Rc::new(on));
        self
    }

    /// What picking a model would do that needs a yes first, in a sentence: picking such a model asks, in the list,
    /// before `on_change`.
    pub fn confirm(
        mut self,
        confirm: impl Fn(&ModelInfo) -> Option<SharedString> + 'static,
    ) -> ModelPick {
        self.confirm = Some(Rc::new(confirm));
        self
    }
}

/// The chip's name: whose model it is, the model, and its effort.
fn chip_label(props: &ModelPickProps) -> String {
    let level = level(&props.model, props.effort.as_ref());
    words()
        .kit
        .composer
        .model_pick
        .current(&props.owner, &props.model.short, level.as_deref())
}

/// The list shown: the pins, with the model in use first where it isn't one.
pub fn shown(model: &ModelInfo, pinned: &[ModelInfo]) -> Vec<ModelInfo> {
    if pinned.iter().any(|pin| pin.id == model.id) {
        pinned.to_vec()
    } else {
        std::iter::once(model.clone())
            .chain(pinned.iter().cloned())
            .collect()
    }
}

/// The effort the chip says: none for a model with no levels, nor for a level called "Default", which says nothing
/// of how hard it thinks (the list still has it).
pub fn chip_level(model: &ModelInfo, effort: Option<&SharedString>) -> Option<SharedString> {
    level(model, effort).filter(|level| !level.eq_ignore_ascii_case("default"))
}

/// The effort in use: none for a model with no levels, whatever the effort says.
fn level(model: &ModelInfo, effort: Option<&SharedString>) -> Option<SharedString> {
    (!model.efforts.is_empty())
        .then(|| effort.cloned())
        .flatten()
}

impl RenderOnce for ModelPick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.model_pick;
        let id = self.id.clone();
        let p = self.props;
        let model = p.model.clone();

        // Open and asking are the consumer's where it holds them, and kept here where it doesn't.
        let open_state = window.use_keyed_state((id.clone(), "open"), cx, |_, _| p.default_open);
        let asking_state =
            window.use_keyed_state((id.clone(), "asking"), cx, |_, _| p.default_asking.clone());
        let is_open = p.open.unwrap_or(*open_state.read(cx));
        let asking = match &p.asking {
            Some(asking) => asking.clone(),
            None => asking_state.read(cx).clone(),
        };
        let set_asking: On<Option<ModelInfo>> = {
            let (state, on) = (asking_state.clone(), self.on_asking_change.clone());
            Rc::new(move |next, window, cx| {
                state.update(cx, |asking, _| *asking = next.clone());
                if let Some(on) = &on {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };
        // Closing the list puts the question away unanswered.
        let set_open: On<bool> = {
            let (state, on, set_asking, asked) = (
                open_state.clone(),
                self.on_open_change.clone(),
                set_asking.clone(),
                asking.is_some(),
            );
            Rc::new(move |next, window, cx| {
                if !next && asked {
                    set_asking(None, window, cx);
                }
                state.update(cx, |open, _| *open = next);
                if let Some(on) = &on {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };
        let question = asking
            .as_ref()
            .and_then(|asking| self.confirm.as_ref().and_then(|confirm| confirm(asking)));
        let pick: On<ModelInfo> = {
            let (confirm, on_change, set_asking) = (
                self.confirm.clone(),
                self.on_change.clone(),
                set_asking.clone(),
            );
            Rc::new(move |x, window, cx| {
                if confirm.as_ref().and_then(|confirm| confirm(&x)).is_none() {
                    if let Some(on) = &on_change {
                        on(x.id.clone(), window, cx);
                    }
                } else {
                    set_asking(Some(x), window, cx);
                }
            })
        };

        let list = shown(&model, &p.pinned);
        let level = level(&model, p.effort.as_ref());
        let shown_level = chip_level(&model, p.effort.as_ref());

        let trigger = OpenWith(Box::new({
            let id = (id.clone(), "chip");
            let label: SharedString = chip_label(&p).into();
            let (model, variant, forced) = (model.clone(), p.variant, self.forced);
            move |opening| {
                (
                    Chip {
                        id: id.into(),
                        label,
                        model,
                        level: shown_level,
                        variant,
                        focus: opening.focus,
                        expanded: opening.expanded.unwrap_or(false),
                        popup: opening.popup,
                        forced,
                    }
                    .into_any_element(),
                    true,
                )
            }
        }));

        // The pins, as a radio group.
        let focuses: Vec<FocusHandle> = list
            .iter()
            .map(|x| focus_handle(&(id.clone(), format!("pin-{}", x.id)).into(), window, cx))
            .collect();
        let checked = list.iter().position(|x| x.id == model.id);
        let choose: On<usize> = {
            let (list, current, pick) = (list.clone(), model.id.clone(), pick.clone());
            Rc::new(move |index, window, cx| {
                if list[index].id != current {
                    pick(list[index].clone(), window, cx);
                }
            })
        };
        let roving = Roving {
            focuses: focuses.clone(),
            enabled: (0..list.len()).collect(),
            choose,
            orientation: Orientation::Vertical,
        };
        let options = list.iter().enumerate().map(|(index, x)| {
            Pin {
                id: (id.clone(), format!("pin-{}", x.id)).into(),
                index,
                model: x.clone(),
                checked: checked == Some(index),
                stop: checked.unwrap_or(0) == index,
                focus: focuses[index].clone(),
                roving: roving.clone(),
            }
            .make(window, cx)
        });
        let pins = el(&STYLES, "list")
            .on(div()
                .id((id.clone(), "pins"))
                .role(Role::RadioGroup)
                .aria_label(t.pinned))
            .observed()
            .children(options);

        let ask = asking.clone().zip(question).map(|(asking, question)| {
            let proceed = focus_handle(&(id.clone(), "proceed").into(), window, cx);
            // The question takes focus as it appears, so a keyboard answers it at once.
            if is_open {
                let focus = proceed.clone();
                window.on_next_frame(move |window, cx| {
                    if !focus.contains_focused(window, cx) {
                        focus.focus(window, cx);
                    }
                });
            }
            let (yes, no) = (set_asking.clone(), set_asking.clone());
            let on_change = self.on_change.clone();
            el(&STYLES, "ask")
                .on(div()
                    .id((id.clone(), "ask"))
                    .role(Role::Group)
                    .aria_label(question.clone()))
                .observed()
                .child(el(&STYLES, "question").tag("p").text(question))
                .child(
                    el(&STYLES, "answers")
                        .element(
                            Button::new(
                                (id.clone(), "proceed"),
                                p.text.proceed.clone().unwrap_or(t.proceed.into()),
                            )
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Signal)
                            .track_focus(&proceed)
                            .on_click(move |_, window, cx| {
                                yes(None, window, cx);
                                if let Some(on) = &on_change {
                                    on(asking.id.clone(), window, cx);
                                }
                            }),
                        )
                        .element(
                            Button::new(
                                (id.clone(), "cancel"),
                                p.text.cancel.clone().unwrap_or(t.cancel.into()),
                            )
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, window, cx| no(None, window, cx)),
                        ),
                )
        });

        let section = level.clone().map(|level| {
            let note = if p.default_effort.as_ref() == Some(&level) {
                el(&STYLES, "sectionNote")
                    .tag("span")
                    .text(t.is_default(&model.short))
            } else {
                let default = p.default_effort.clone();
                el(&STYLES, "sectionNote")
                    .tag("span")
                    .when_some(default.clone(), |note, default| {
                        note.text(t.other_default(&default))
                    })
                    .when_some(self.on_make_default.clone(), |note, on| {
                        let level = level.clone();
                        note.when(default.is_some(), |note| note.text(" · "))
                            .inline(
                                LinkButton::new((id.clone(), "make-default"), t.make_default)
                                    .on_click(move |_, window, cx| on(level.clone(), window, cx)),
                            )
                    })
            };
            let on_effort = self.on_effort.clone();
            el(&STYLES, "section")
                .child(
                    el(&STYLES, "sectionTop")
                        .child(
                            el(&STYLES, "sectionKey")
                                .tag("span")
                                .attr("aria-hidden", "true")
                                .text(t.effort),
                        )
                        .child(note),
                )
                .child(
                    El::new().class(&STYLES, "efforts").element(
                        Segmented::new(
                            (id.clone(), "efforts"),
                            model
                                .efforts
                                .iter()
                                .map(|level| SegmentedOption::new(level.clone(), level.clone()))
                                .collect(),
                            Some(level),
                        )
                        .label(t.effort)
                        .option_padding(6.)
                        .on_change(move |level, window, cx| {
                            if let Some(on) = &on_effort {
                                on(level, window, cx);
                            }
                        }),
                    ),
                )
        });

        let row = |key: &'static str,
                   words: SharedString,
                   remove: bool,
                   follows: bool,
                   count: Option<f64>,
                   on: Then| {
            let set_open = set_open.clone();
            let row_id: ElementId = (id.clone(), key).into();
            RowButton {
                id: row_id,
                words,
                remove,
                follows,
                count,
                chevron: !(remove && key == "remove"),
                on: Rc::new(move |window, cx| {
                    set_open(false, window, cx);
                    on(window, cx);
                }),
            }
        };

        let (browses, teams) = (self.on_browse.is_some(), self.on_team.is_some());
        let pop = el(&STYLES, "pop")
            .child(el(&STYLES, "head").text(p.owner.clone()))
            .child(pins)
            .when_some(ask, |pop, ask| pop.child(ask))
            .when_some(section, |pop, section| pop.child(section))
            .when_some(self.on_browse.clone(), |pop, on| {
                pop.element(row("browse", t.all.into(), false, false, p.count, on))
            })
            .when_some(self.on_team.clone(), |pop, on| {
                pop.element(row("team", t.team.into(), true, browses, None, on))
            })
            .when_some(self.on_remove.clone(), |pop, on| {
                pop.element(row(
                    "remove",
                    p.text.remove.clone().unwrap_or(t.remove.into()),
                    true,
                    browses || teams,
                    None,
                    on,
                ))
            });

        let set = set_open.clone();
        Popover::new(id, trigger, t.label(&p.owner))
            .placement(match p.placement {
                Opens::Above => Placement::Above,
                Opens::Below => Placement::Below,
            })
            .align(Align::Start)
            // Wide enough for the six efforts Claude Code offers, each on its own.
            .width(328.)
            .padded(false)
            .open(is_open)
            .on_open_change(move |next, window, cx| set(next, window, cx))
            .child(pop)
    }
}

/// The chip that opens the list.
#[derive(IntoElement)]
struct Chip {
    id: ElementId,
    label: SharedString,
    model: ModelInfo,
    level: Option<SharedString>,
    variant: ModelPickVariant,
    focus: FocusHandle,
    expanded: bool,
    popup: Option<HasPopup>,
    forced: Forced,
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        let popup = self.popup;
        el(&STYLES, "button")
            .tag("button")
            .maybe_class(&STYLES, self.variant.class())
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(self.id.clone())
            .pointer(pointer)
            .on(root)
            .finish(move |button| {
                button
                    .aria(Aria {
                        has_popup: popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(
                Model::new((self.id, "model"), self.model)
                    .short(true)
                    .class(&STYLES, "name")
                    .el(),
            )
            .child(
                el(&STYLES, "tail")
                    .tag("span")
                    .when_some(self.level, |tail, level| {
                        tail.child(el(&STYLES, "effort").tag("span").text(level))
                    })
                    .child(
                        el(&STYLES, "chev")
                            .tag("svg")
                            .styling(Icon::new(IconName::ChevronD).size(10.)),
                    ),
            )
    }
}

/// One of the pins: a radio.
struct Pin {
    id: ElementId,
    index: usize,
    model: ModelInfo,
    checked: bool,
    /// The group's one stop in the tab order.
    stop: bool,
    focus: FocusHandle,
    roving: Roving,
}

impl Pin {
    fn make(self, window: &mut Window, cx: &mut App) -> El {
        let Pin {
            id,
            index,
            model,
            checked,
            stop,
            focus,
            roving,
        } = self;
        let forced = forced::take(
            Kind::new("button")
                .role("radio")
                .attr("aria-checked", if checked { "true" } else { "false" }),
        );
        let pointer = Pointer::read(&id, &focus, forced, window, cx);
        // Its name, as a browser reads it from what it holds: the name, where it runs, and how it is reached.
        let mut name = model.name.to_string();
        if let Some(route) = &model.route {
            name = format!("{name} {route}");
        }
        if let Some(via) = &model.via {
            name = format!("{name} , {via}");
        }
        let (choose, keys, space) = (roving.clone(), roving.clone(), roving);
        let host = div()
            .id(id.clone())
            .role(Role::RadioButton)
            .aria_label(SharedString::from(name))
            .aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
            .track_focus(&focus.tab_stop(stop))
            .on_click(move |event, window, cx| {
                if !event.is_keyboard() {
                    (choose.choose)(index, window, cx);
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| keys.key(index, event, window, cx))
            .on_key_up(move |event: &KeyUpEvent, window, cx| {
                if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                    (space.choose)(index, window, cx);
                }
            });
        let host = Pointer::track(&id, host, window, cx);
        el(&STYLES, "option")
            .tag("button")
            .attr("role", "radio")
            .attr("aria-checked", if checked { "true" } else { "false" })
            .when(checked, |option| option.class(&STYLES, "current"))
            .id(id.clone())
            .pointer(pointer)
            .on(host)
            .observed()
            .child(Model::new((id, "model"), model).el())
            .child(
                el(&STYLES, "check")
                    .tag("svg")
                    .styling(Icon::new(IconName::Check).size(11.)),
            )
    }
}

/// A row at the foot: every model, the team, or taking the model off.
#[derive(IntoElement)]
struct RowButton {
    id: ElementId,
    words: SharedString,
    remove: bool,
    /// Another row is over it: the space between is none (`.all + .remove`), which each, in a tree of its own, can't see.
    follows: bool,
    count: Option<f64>,
    chevron: bool,
    on: Then,
}

impl RenderOnce for RowButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on.clone();
        // Its name, as a browser reads it from what it holds: its words, and the count beside them.
        let name: SharedString = match self.count {
            Some(count) => format!("{} {count}", self.words).into(),
            None => self.words.clone(),
        };
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
            ..Pressable::new(self.id.clone(), name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        el(&STYLES, "all")
            .tag("button")
            .when(self.remove, |row| row.class(&STYLES, "remove"))
            .when(self.follows, |row| row.style("margin-top", "0"))
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
            .text(self.words)
            .when_some(self.count, |row, count| {
                row.child(el(&STYLES, "count").tag("span").text(count.to_string()))
            })
            .when(self.chevron, |row| {
                row.child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Chevron).size(10.)),
                )
            })
    }
}
