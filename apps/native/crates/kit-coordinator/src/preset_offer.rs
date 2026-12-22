//! `coordinator/PresetOffer`: the offer to keep a task's parts as a preset, on the task's card: a quiet link with an
//! info mark, below the card's own actions, that opens a small form for the name. Where the parts are a built-in preset
//! but for one thing, it says so instead. Kept, it says so, with Undo.
//!
//! Keeping answers with what it came to: nothing, and the form shuts at once, or a task, whose failure the form says,
//! staying open for another name, as the web's promise does.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Align, Button, ButtonProps, ButtonSize, Field, FieldError, Form, HoverCard, IconButton,
        IconButtonProps, IconButtonSize, LinkButton, Placement, Popover, Provide, TooltipAt,
    },
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Task, Window, div,
    prelude::FluentBuilder as _,
};

static STYLES: Module = Module::new("coordinator/PresetOffer/PresetOffer.module.css");

/// The longest name a preset may have, in UTF-16 units, as `maxLength` counts.
const LONGEST: usize = 40;

/// A built-in preset the parts are but for one thing.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Near {
    pub preset: SharedString,
    pub differs: SharedString,
}

/// What keeping it came to: nothing where it was kept at once, or a task whose failure says why (empty where it says
/// nothing).
pub type Keeping = Option<Task<Result<(), SharedString>>>;

type OnKeep = Rc<dyn Fn(&str, &mut Window, &mut App) -> Keeping>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the offer keeps across frames.
#[derive(Default)]
struct Kept {
    open: bool,
    /// Which opening this is: the field starts at the offered name again with each.
    opening: usize,
    typed: SharedString,
    refused: Option<SharedString>,
    keeping: Option<Task<()>>,
}

/// The offer: `PresetOffer::new("offer", "Local, no review", keep, decline)`.
#[derive(IntoElement)]
pub struct PresetOffer {
    id: ElementId,
    name: SharedString,
    near: Option<Near>,
    kept: Option<SharedString>,
    on_keep: OnKeep,
    on_decline: Act,
    on_undo: Option<Act>,
}

impl PresetOffer {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        on_keep: impl Fn(&str, &mut Window, &mut App) -> Keeping + 'static,
        on_decline: impl Fn(&mut Window, &mut App) + 'static,
    ) -> PresetOffer {
        PresetOffer {
            id: id.into(),
            name: name.into(),
            near: None,
            kept: None,
            on_keep: Rc::new(on_keep),
            on_decline: Rc::new(on_decline),
            on_undo: None,
        }
    }

    pub fn near(mut self, near: Near) -> PresetOffer {
        self.near = Some(near);
        self
    }

    /// The name it was kept as: said, with Undo.
    pub fn kept(mut self, kept: impl Into<SharedString>) -> PresetOffer {
        self.kept = Some(kept.into());
        self
    }

    pub fn on_undo(mut self, undo: impl Fn(&mut Window, &mut App) + 'static) -> PresetOffer {
        self.on_undo = Some(Rc::new(undo));
        self
    }
}

impl RenderOnce for PresetOffer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.preset_offer;
        let id = self.id;
        let offer = el(&STYLES, "offer").tag("span");
        if let Some(kept) = self.kept {
            return offer
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Check).size(10.)),
                )
                .child(el(&STYLES, "words").tag("span").text(text.kept(&kept)))
                .when_some(self.on_undo, |offer, undo| {
                    offer.element(
                        LinkButton::new((id.clone(), "undo"), text.undo)
                            .on_click(move |_, window, cx| undo(window, cx)),
                    )
                })
                .into_any_element();
        }
        let state = window.use_keyed_state((id.clone(), "offer"), cx, |_, _| Kept::default());
        let (open, opening, typed, refused) = {
            let kept = state.read(cx);
            (
                kept.open,
                kept.opening,
                kept.typed.clone(),
                kept.refused.clone(),
            )
        };
        let name = self.name;
        let near = self.near;

        let trigger = LinkButton::new(
            (id.clone(), "keep"),
            match &near {
                None => SharedString::from(text.keep),
                Some(near) => text.nearly(&near.preset).into(),
            },
        );
        let close = {
            let state = state.clone();
            move |cx: &mut App| {
                state.update(cx, |kept, cx| {
                    kept.open = false;
                    cx.notify();
                })
            }
        };

        // What the form's submit does: the button's press, or Enter in the field.
        let submit: Act = {
            let (state, on_keep, on_decline, near, close) = (
                state.clone(),
                self.on_keep,
                self.on_decline.clone(),
                near.is_some(),
                close.clone(),
            );
            Rc::new(move |window, cx| {
                if near {
                    close(cx);
                    on_decline(window, cx);
                    return;
                }
                let typed = state.read(cx).typed.trim().to_owned();
                if typed.is_empty() {
                    return;
                }
                let Some(keeping) = on_keep(&typed, window, cx) else {
                    close(cx);
                    return;
                };
                let answered = state.clone();
                let task = window.spawn(cx, async move |cx| {
                    let came = keeping.await;
                    let _ = cx.update(|_, cx| {
                        answered.update(cx, |kept, cx| {
                            match came {
                                Ok(()) => kept.open = false,
                                Err(why) => {
                                    kept.refused = Some(if why.is_empty() {
                                        words().kit.coordinator.preset_offer.failed.into()
                                    } else {
                                        why
                                    });
                                }
                            }
                            cx.notify();
                        })
                    });
                });
                state.update(cx, |kept, _| kept.keeping = Some(task));
            })
        };

        let body = match &near {
            Some(near) => el(&STYLES, "text")
                .tag("span")
                .text(text.near(&near.preset, &near.differs)),
            None => {
                let field_id: ElementId =
                    (id.clone(), SharedString::from(format!("name-{opening}"))).into();
                let focus = window.use_keyed_state((id.clone(), "focus-name"), cx, |_, _| {
                    Rc::new(std::cell::Cell::new(false))
                });
                let focus = focus.read(cx).clone();
                let typing = state.clone();
                let mut field = Field::new(field_id)
                    .default_value(name.to_string())
                    .aria_label(text.name)
                    .invalid(refused.is_some())
                    .focus_when(focus.clone())
                    .max_length(LONGEST)
                    .on_change(move |value, _, cx| {
                        let typed = value.clone();
                        typing.update(cx, |kept, cx| {
                            kept.typed = typed;
                            kept.refused = None;
                            cx.notify();
                        })
                    });
                if let Some(refused) = &refused {
                    field = field.description(refused.clone());
                }
                let label = el(&STYLES, "label")
                    .tag("label")
                    .on(div()
                        .id((id.clone(), "label"))
                        .role(Role::Label)
                        .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, _| {
                            focus.set(true);
                            window.refresh();
                        }))
                    .text(text.name);
                let under = match refused {
                    None => el(&STYLES, "text").tag("span").text(text.what),
                    Some(refused) => El::new()
                        .style("display", "contents")
                        .element(FieldError::new((id.clone(), "refused"), refused)),
                };
                El::new()
                    .style("display", "contents")
                    .child(label)
                    .element(field)
                    .child(under)
            }
        };

        let foot = el(&STYLES, "foot")
            .tag("span")
            .when(near.is_none(), |foot| {
                let (close, decline) = (close.clone(), self.on_decline);
                foot.element(
                    LinkButton::new((id.clone(), "decline"), text.decline).on_click(
                        move |_, window, cx| {
                            close(cx);
                            decline(window, cx);
                        },
                    ),
                )
            })
            .child(el(&STYLES, "grow").tag("span"))
            .element(
                Button::new(
                    (id.clone(), "save"),
                    if near.is_none() {
                        text.save
                    } else {
                        text.got_it
                    },
                )
                .props(ButtonProps {
                    size: ButtonSize::Small,
                    disabled: near.is_none() && typed.trim().is_empty(),
                    ..ButtonProps::default()
                })
                .submit(true),
            );

        let form = Provide::new(
            Rc::new(Form::new(submit)),
            // The web's popover is in a portal: its content inherits the body's type, none of the offer's small quiet
            // line that doesn't wrap. The engine's cascade reaches an overlay's parts, so it is said again here.
            el(&STYLES, "form")
                .tag("form")
                .style("white-space", "normal")
                .style("font-size", "13px")
                .style("line-height", "1.45")
                .style("color", "var(--t-1)")
                .child(body)
                .child(foot)
                .into_any_element(),
        );

        let popover = {
            let state = state.clone();
            Popover::new((id.clone(), "popover"), trigger, text.label)
                .placement(Placement::Above)
                .align(Align::Start)
                .width(300.)
                .padded(false)
                .open(open)
                .on_open_change(move |next, _, cx| {
                    let name = name.clone();
                    state.update(cx, |kept, cx| {
                        if next {
                            kept.opening += 1;
                            kept.typed = name;
                            kept.refused = None;
                            kept.keeping = None;
                        }
                        kept.open = next;
                        cx.notify();
                    })
                })
                .child(form)
        };

        offer
            .element(popover)
            .child(
                // The info mark sits close to its link, its button's padding taken in.
                El::new()
                    .tag("span")
                    .style("display", "flex")
                    .style("margin", "-4px -4px -4px -6px")
                    .element(about(&id)),
            )
            .into_any_element()
    }
}

/// The info mark and its card, which says what parts and presets are. It has no tooltip of its own, which would close
/// the card as it tried to open.
fn about(id: &ElementId) -> AnyElement {
    let text = &words().kit.coordinator.preset_offer;
    let said = |parts: Vec<Part<SharedString>>| {
        let mut all = String::new();
        let line = parts
            .into_iter()
            .fold(El::new().tag("span"), |line, part| match part {
                Part::Words(words) => {
                    all.push_str(&words);
                    line.text(words.into_owned())
                }
                Part::Item(term) => {
                    all.push_str(&term);
                    line.child(El::new().tag("b").text(term))
                }
            });
        (line, all)
    };
    let (parts, parts_said) = said(text.parts(|term| SharedString::from(term.to_owned())));
    let (presets, presets_said) = said(text.presets(|term| SharedString::from(term.to_owned())));
    let card = el(&STYLES, "about").tag("span").child(parts).child(presets);
    let mark = IconButton::from_props(
        (id.clone(), "about"),
        IconButtonProps {
            icon: IconName::Info,
            label: text.about_label.into(),
            size: IconButtonSize::Small,
            tooltip: TooltipAt::None(false),
            ..IconButtonProps::default()
        },
    );
    HoverCard::new(
        (id.clone(), "about-card"),
        mark,
        card,
        format!("{parts_said} {presets_said}"),
    )
    .placement(Placement::Above)
    .width(300.)
    .into_any_element()
}
