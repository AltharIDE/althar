//! `board/NextRow`: one row of the queue up next. A task not started has no track yet: its steps are decided when it
//! starts. What it can say is where it is in line and what it waits for: another task, a free worker, or a call of
//! yours, in violet like every call. One under way says it continues, and with what. One that can start now turns its
//! line into Start while the row is pointed at or has focus; one that hasn't begun, into Hold beside it; and a menu of
//! what else it can do sits at the line's end, out of sight until then too.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::Wait},
    observe::ObservePart as _,
    primitives::{ClickHandler, Pressable},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{Open, Shape, card, card_title};

static STYLES: Module = Module::new("board/NextRow/NextRow.module.css");

/// The line's glyph's size, as its `<Icon size={11}>` says it.
const GLYPH: f32 = 11.;

/// What a story's JSON gives a row beside its slots and handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextRowProps {
    /// Its place in line, from 1.
    #[serde(default)]
    pub place: u32,
    pub task: SharedString,
    /// What kind of work, in a word.
    #[serde(default)]
    pub kind: Option<SharedString>,
    /// It is under way and goes on: the step it goes on with, or an empty string for none worth naming.
    #[serde(default)]
    pub continues: Option<SharedString>,
    pub title: SharedString,
    pub wait: Wait,
    /// What it waits for, in a line: Starts when 419 merges.
    pub reason: SharedString,
    #[serde(default)]
    pub current: bool,
}

/// The window's own words for a task's reference.
type TaskWords = Rc<dyn Fn(&str) -> String>;

/// One row of the queue up next.
#[derive(IntoElement)]
pub struct NextRow {
    id: ElementId,
    props: NextRowProps,
    foot: Option<AnyElement>,
    menu: Option<AnyElement>,
    on_open: Option<Open>,
    on_start: Option<Open>,
    start_words: Option<SharedString>,
    on_hold: Option<Open>,
    task_words: Option<TaskWords>,
    style: StyleRefinement,
}

impl NextRow {
    pub fn new(id: impl Into<ElementId>, props: NextRowProps) -> NextRow {
        NextRow {
            id: id.into(),
            props,
            foot: None,
            menu: None,
            on_open: None,
            on_start: None,
            start_words: None,
            on_hold: None,
            task_words: None,
            style: StyleRefinement::default(),
        }
    }

    /// One fact, at its foot, as on a card.
    pub fn foot(mut self, foot: impl IntoElement) -> NextRow {
        self.foot = Some(foot.into_any_element());
        self
    }

    /// What else it can do, as a menu's trigger, at its line's end.
    pub fn menu(mut self, menu: impl IntoElement) -> NextRow {
        self.menu = Some(menu.into_any_element());
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> NextRow {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// The window's own words for its task's reference (`text.task`).
    pub fn task_words(mut self, words: impl Fn(&str) -> String + 'static) -> NextRow {
        self.task_words = Some(Rc::new(words));
        self
    }

    /// Starts it now.
    pub fn on_start(mut self, start: impl Fn(&mut Window, &mut App) + 'static) -> NextRow {
        self.on_start = Some(Rc::new(start));
        self
    }

    /// The window's own words for starting it (`text.start`): Start anyway.
    pub fn start_words(mut self, words: impl Into<SharedString>) -> NextRow {
        self.start_words = Some(words.into());
        self
    }

    /// Holds it, out of the line, until it is started.
    pub fn on_hold(mut self, hold: impl Fn(&mut Window, &mut App) + 'static) -> NextRow {
        self.on_hold = Some(Rc::new(hold));
        self
    }
}

impl Styled for NextRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The line's glyph, by what it waits for.
fn glyph(wait: Wait) -> IconName {
    match wait {
        Wait::After => IconName::After,
        Wait::Workers => IconName::Clock,
        Wait::You => IconName::Hold,
    }
}

/// One of the line's own buttons, Start or Hold, over the row's press.
fn press(
    id: ElementId,
    icon: IconName,
    words: SharedString,
    on: Open,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (root, pointer) = Pressable {
        on_click: Some(
            Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                crate::own_press(cx);
                on(window, cx)
            }) as ClickHandler,
        ),
        ..Pressable::new(id, words.clone(), forced::take(Kind::new("button")))
    }
    .build(window, cx);
    el(&STYLES, "start")
        .tag("button")
        .attr("type", "button")
        .pointer(pointer)
        .on(root)
        .observed()
        .element(Icon::new(icon).size(GLYPH))
        .text(words)
}

impl RenderOnce for NextRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.next_row;
        let id = self.id;
        let props = self.props;
        let reference = match &self.task_words {
            Some(words) => words(&props.task),
            None => text.task(&props.task),
        };
        let kind = props.kind.filter(|kind| !kind.is_empty());
        let row = card(&id, Shape::Row, props.current, self.on_open.clone())
            .maybe_class(&STYLES, "next")
            .refine(&self.style);
        let title = card_title(&id, props.title, self.on_open, window, cx).class(&STYLES, "title");
        let place = el(&STYLES, "place")
            .tag("span")
            .text(text.place(props.place as f64));
        let row = match reference.is_empty() && kind.is_none() && props.continues.is_none() {
            true => row.child(el(&STYLES, "placed").child(place).child(title)),
            false => row
                .child(
                    el(&crate::BOARD, "top")
                        .child(place)
                        // No words in it where the window names no task, so `.ref:empty` takes its gap away.
                        .child(
                            el(&crate::BOARD, "ref")
                                .tag("span")
                                .when(!reference.is_empty(), |reference_el| {
                                    reference_el.text(reference.clone())
                                }),
                        )
                        .when_some(kind, |top, kind| {
                            top.child(El::new().tag("span").text(kind))
                        })
                        .when_some(props.continues, |top, step| {
                            let step = (!step.is_empty()).then_some(step.as_ref());
                            top.child(
                                el(&STYLES, "continues")
                                    .tag("span")
                                    .text(text.continues(step)),
                            )
                        }),
                )
                .child(title),
        };
        let rests = self.on_start.is_some() || self.on_hold.is_some();
        let line = el(
            &STYLES,
            if props.wait == Wait::You {
                "wait you"
            } else {
                "wait"
            },
        )
        .tag("span")
        .child(
            el(&STYLES, if rests { "reason rest" } else { "reason" })
                .tag("span")
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(glyph(props.wait)).size(GLYPH)),
                )
                .child(el(&STYLES, "words").tag("span").text(props.reason)),
        )
        .when_some(self.on_start, |line, on| {
            line.child(press(
                (id.clone(), "start").into(),
                IconName::Play,
                (self.start_words.clone()).unwrap_or_else(|| text.start.into()),
                on,
                window,
                cx,
            ))
        })
        .when_some(self.on_hold, |line, on| {
            line.child(press(
                (id.clone(), "hold").into(),
                IconName::Hold,
                text.hold.into(),
                on,
                window,
                cx,
            ))
        })
        .when_some(self.menu, |line, menu| {
            // Shown as the row is hovered or has the focus: a part that moves, named as the web's capture names it.
            line.child(
                el(&STYLES, "menu")
                    .tag("span")
                    .id((id.clone(), "menu"))
                    // The menu's press is its own, not the row's, which would open the task under it.
                    .on(div()
                        .id((id.clone(), "menu"))
                        .on_click(|_, _, cx| crate::own_press(cx)))
                    .finish(|menu| menu.part("menu").into_any_element())
                    .element(menu),
            )
        });
        row.child(line).when_some(self.foot, |row, foot| {
            row.child(el(&crate::BOARD, "foot").element(foot))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use althar_kit::primitives::Button;
    use gpui_kit::{IntoElement, Role};

    use super::{NextRow, NextRowProps, Wait};
    use crate::harness::{app, click, nodes, open};

    /// A press on what stands in its menu's place, as one that opens a menu, isn't the row's.
    #[test]
    fn its_menu_is_pressed_apart_from_the_rows_own_press() {
        let opened = Rc::new(Cell::new(0));
        let mut app = app();
        let o = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let o = o.clone();
            let props = NextRowProps {
                place: 1,
                task: "419".into(),
                kind: None,
                continues: None,
                title: "Fix a typo".into(),
                wait: Wait::After,
                reason: "Starts when 418 merges".into(),
                current: false,
            };
            NextRow::new("row", props)
                .on_open(move |_, _| o.set(o.get() + 1))
                .menu(Button::new("team", "The team"))
                .into_any_element()
        });
        let mut press = |name: &str| {
            let at = (nodes(cx).iter())
                .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
                .unwrap_or_else(|| panic!("a button named {name}"))
                .bounds
                .center();
            click(at, cx);
        };
        press("The team");
        assert_eq!(opened.get(), 0);
        press("Fix a typo");
        assert_eq!(opened.get(), 1);
    }
}
