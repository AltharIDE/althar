//! `board/SettleWays`: the two ways a finished task that isn't a change moves on, where the person can press them:
//! Done settles it, Keep for later takes it out of Needs you as it is.
//!
//! On a card ([`Place::Card`]), two glyphs for its corner; in the task's header ([`Place::Header`]), segments of the
//! chip that says where it stands, in the chip's colour: Fix it, Leave it, Ship, Done in words, then the pin. Each says
//! what it does on hover.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        ClickHandler, IconButton, IconButtonSize, Pressable, Spinner, SpinnerSize, Tooltip,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::Open;

static STYLES: Module = Module::new("board/SettleWays/SettleWays.module.css");

/// The glyphs of a header's segments, as `<Icon size={12}>`.
const GLYPH: f32 = 12.;

/// Which of them is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    Done,
    Keep,
    Ship,
    Fix,
    Leave,
}

/// Where they are: on a card, two glyphs for its corner; in the task's header, segments of its chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    #[default]
    Card,
    Header,
}

/// What a story's JSON gives them beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettleWaysProps {
    /// What Done does, on hover: that it stops its page, where it left one running.
    pub done_hint: Option<SharedString>,
    pub keep_hint: Option<SharedString>,
    /// What Ship does, on hover: how many commits go, and that its review runs first.
    pub ship_hint: Option<SharedString>,
    pub fix_hint: Option<SharedString>,
    pub leave_hint: Option<SharedString>,
    /// Which of them is under way: it says so, and the others wait.
    pub busy: Option<Way>,
    pub place: Place,
}

/// The ways a finished task moves on.
#[derive(IntoElement)]
pub struct SettleWays {
    id: ElementId,
    props: SettleWaysProps,
    on_done: Option<Open>,
    on_keep: Option<Open>,
    on_ship: Option<Open>,
    on_fix: Option<Open>,
    on_leave: Option<Open>,
    style: StyleRefinement,
}

impl SettleWays {
    pub fn new(id: impl Into<ElementId>, props: SettleWaysProps) -> SettleWays {
        SettleWays {
            id: id.into(),
            props,
            on_done: None,
            on_keep: None,
            on_ship: None,
            on_fix: None,
            on_leave: None,
            style: StyleRefinement::default(),
        }
    }

    /// Settles it; absent where it isn't the person's to settle here (a review with a draft).
    pub fn on_done(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SettleWays {
        self.on_done = Some(Rc::new(on));
        self
    }

    /// Takes it out of Needs you, as it is; absent once it is kept.
    pub fn on_keep(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SettleWays {
        self.on_keep = Some(Rc::new(on));
        self
    }

    /// Sends up what waits on its branch for Ship; in its header only, before the others.
    pub fn on_ship(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SettleWays {
        self.on_ship = Some(Rc::new(on));
        self
    }

    /// Hands what a review after a merge found to the lead; in its header only, first.
    pub fn on_fix(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SettleWays {
        self.on_fix = Some(Rc::new(on));
        self
    }

    /// Closes what a review after a merge found; in its header only, after Fix it.
    pub fn on_leave(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SettleWays {
        self.on_leave = Some(Rc::new(on));
        self
    }
}

impl Styled for SettleWays {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A tooltip round `control` where there is a hint, as `hinted` is.
fn hinted(
    id: &ElementId,
    which: &'static str,
    hint: Option<&SharedString>,
    control: El,
) -> AnyElement {
    match hint {
        None => control.into_any_element(),
        Some(hint) => Tooltip::new(
            (id.clone(), format!("{which}-tip")),
            control.into_any_element(),
            hint.clone(),
        )
        .into_any_element(),
    }
}

/// A tooltip round a glyph: its name first, as it is all the glyph says.
fn named(
    id: &ElementId,
    which: &'static str,
    name: &'static str,
    hint: Option<&SharedString>,
    control: impl althar_kit::primitives::Opener,
) -> AnyElement {
    let words = &words().kit.board.settle_ways;
    let label = match hint {
        None => name.to_string(),
        Some(hint) => words.named(name, hint),
    };
    Tooltip::new((id.clone(), format!("{which}-tip")), control, label).into_any_element()
}

impl SettleWays {
    /// A segment of the chip: under way, it says so and stays where focus is; the others wait.
    #[allow(clippy::too_many_arguments)]
    fn part(
        &self,
        which: Way,
        key: &'static str,
        icon: IconName,
        name: &'static str,
        words: Option<&'static str>,
        run: Open,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let busy = self.props.busy;
        let disabled = busy.is_some_and(|busy| busy != which);
        let under_way = busy == Some(which);
        let any_busy = busy.is_some();
        let (root, pointer) = Pressable {
            disabled,
            ignores_presses: under_way,
            on_click: Some(
                Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    crate::own_press(cx);
                    if !any_busy {
                        run(window, cx)
                    }
                }) as ClickHandler,
            ),
            ..Pressable::new(
                (self.id.clone(), key).into(),
                name.into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "part")
            .tag("button")
            .attr("type", "button")
            .when(under_way, |part| {
                part.attr("aria-busy", "true").attr("aria-disabled", "true")
            })
            .disabled(disabled)
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                // Said disabled as the web's is: Chromium's tree has no busy for a button, and Button says none.
                host.aria(Aria {
                    disabled: under_way || disabled,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .when_else(
                under_way,
                |part| {
                    part.element(
                        Spinner::new((self.id.clone(), format!("{key}-spinner")))
                            .size(SpinnerSize::Small),
                    )
                },
                |part| part.element(Icon::new(icon).size(GLYPH)),
            )
            .when_some(words, |part, words| part.text(words))
    }
}

impl RenderOnce for SettleWays {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.settle_ways;
        let ships = self.props.place == Place::Header && self.on_ship.is_some();
        let answers =
            self.props.place == Place::Header && (self.on_fix.is_some() || self.on_leave.is_some());
        if self.on_done.is_none() && self.on_keep.is_none() && !ships && !answers {
            return div().into_any_element();
        }
        let id = self.id.clone();
        let props = self.props.clone();
        if props.place == Place::Header {
            let fix = self.on_fix.clone().map(|run| {
                let part = self.part(
                    Way::Fix,
                    "fix",
                    IconName::Pencil,
                    text.fix,
                    Some(text.fix),
                    run,
                    window,
                    cx,
                );
                hinted(&id, "fix", props.fix_hint.as_ref(), part)
            });
            let leave = self.on_leave.clone().map(|run| {
                let part = self.part(
                    Way::Leave,
                    "leave",
                    IconName::Close,
                    text.leave,
                    Some(text.leave),
                    run,
                    window,
                    cx,
                );
                hinted(&id, "leave", props.leave_hint.as_ref(), part)
            });
            let ship = self.on_ship.clone().map(|run| {
                let part = self.part(
                    Way::Ship,
                    "ship",
                    IconName::Up,
                    text.ship,
                    Some(text.ship),
                    run,
                    window,
                    cx,
                );
                hinted(&id, "ship", props.ship_hint.as_ref(), part)
            });
            let done = self.on_done.clone().map(|run| {
                let part = self.part(
                    Way::Done,
                    "done",
                    IconName::Check,
                    text.done,
                    Some(text.done),
                    run,
                    window,
                    cx,
                );
                hinted(&id, "done", props.done_hint.as_ref(), part)
            });
            let keep = self.on_keep.clone().map(|run| {
                let part = self.part(
                    Way::Keep,
                    "keep",
                    IconName::Pin,
                    text.keep,
                    None,
                    run,
                    window,
                    cx,
                );
                named(
                    &id,
                    "keep",
                    text.keep,
                    props.keep_hint.as_ref(),
                    part.into_any_element(),
                )
            });
            return [fix, leave, ship, done, keep]
                .into_iter()
                .flatten()
                .fold(
                    el(&STYLES, "parts").tag("span").refine(&self.style),
                    El::element,
                )
                .into_any_element();
        }
        // On a card, the card is the button to the task, and these aren't.
        let busy = props.busy;
        let only = |run: Open| {
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                crate::own_press(cx);
                run(window, cx)
            }
        };
        let keep = self.on_keep.clone().map(|run| {
            named(
                &id,
                "keep",
                text.keep,
                props.keep_hint.as_ref(),
                IconButton::new((id.clone(), "keep"), IconName::Pin, text.keep)
                    .size(IconButtonSize::Small)
                    .tooltip(None)
                    .busy(busy == Some(Way::Keep))
                    .disabled(busy == Some(Way::Done))
                    .on_click(only(run)),
            )
        });
        let done = self.on_done.clone().map(|run| {
            named(
                &id,
                "done",
                text.done,
                props.done_hint.as_ref(),
                IconButton::new((id.clone(), "done"), IconName::Check, text.done)
                    .size(IconButtonSize::Small)
                    .tooltip(None)
                    .busy(busy == Some(Way::Done))
                    .disabled(busy == Some(Way::Keep))
                    .on_click(only(run)),
            )
        });
        [keep, done]
            .into_iter()
            .flatten()
            .fold(
                el(&STYLES, "ways").tag("span").refine(&self.style),
                El::element,
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{Place, SettleWays, SettleWaysProps, Way};
    use crate::harness::{app, click, nodes, open};

    fn press(name: &str, cx: &mut VisualTestContext) {
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a button named {name}"))
            .bounds
            .center();
        click(at, cx);
    }

    fn ways(
        place: Place,
        busy: Option<Way>,
        done: Rc<Cell<usize>>,
    ) -> impl Fn() -> gpui_kit::AnyElement {
        move || {
            let done = done.clone();
            SettleWays::new(
                "ways",
                SettleWaysProps {
                    place,
                    busy,
                    ..SettleWaysProps::default()
                },
            )
            .on_done(move |_, _| done.set(done.get() + 1))
            .on_keep(|_, _| {})
            .into_any_element()
        }
    }

    #[test]
    fn on_a_card_two_glyphs_each_named() {
        let done = Rc::new(Cell::new(0));
        let mut app = app();
        let make = ways(Place::Card, None, done.clone());
        let cx = open(&mut app, move |_, _| make());
        let names: Vec<_> = nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(names, ["Keep for later", "Done"]);
        press("Done", cx);
        assert_eq!(done.get(), 1);
    }

    #[test]
    fn in_a_header_one_under_way_says_so_and_the_other_waits() {
        let done = Rc::new(Cell::new(0));
        let mut app = app();
        let make = ways(Place::Header, Some(Way::Done), done.clone());
        let cx = open(&mut app, move |_, _| make());
        press("Done", cx);
        press("Keep for later", cx);
        assert_eq!(done.get(), 0);
        let nodes = nodes(cx);
        for name in ["Done", "Keep for later"] {
            let part = nodes
                .iter()
                .find(|node| node.node.label() == Some(name))
                .unwrap();
            assert!(part.node.is_disabled(), "{name} is said disabled");
        }
    }
}
