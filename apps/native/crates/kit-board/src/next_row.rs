//! `board/NextRow`: one row of the queue up next. A task not started has no track yet: its steps are decided when it
//! starts. What it can say is where it is in line and what it waits for: another task, a free worker, or a call of
//! yours, in violet like every call. One under way says it continues, and with what. One that can start now turns its
//! line into Start while the row is pointed at or has focus; one that hasn't begun, into Hold beside it; and a menu of
//! what else it can do sits at the line's end, out of sight until then too.

use std::{cell::Cell, rc::Rc};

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
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, canvas_again,
    div, prelude::FluentBuilder as _,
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

/// A reason higher than this takes two lines.
const ONE_LINE: f32 = 26.;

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
        .glyph(Icon::new(icon).size(GLYPH))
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
        // As high as its reason was at rest, pointed at too: one of two lines gave way to a button of one, and the row went out
        // from under a pointer at its foot, came back under it, and so on in every frame.
        let rest = window.use_keyed_state((id.clone(), "rest"), cx, |_, _| Rc::new(Cell::new(0.)));
        let rest: Rc<Cell<f32>> = rest.read(cx).clone();
        let wraps = rest.get() > ONE_LINE;
        let measured = {
            let rest = rest.clone();
            canvas_again(
                move |bounds, _, _| rest.set(f32::from(bounds.size.height)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        };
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
                .child(el(&STYLES, "words").tag("span").text(props.reason))
                .when(rests, |reason| reason.element(measured)),
        )
        // Shown as the button is, which is where the reason's first line was.
        .when(rests && wraps, |line| {
            let strut = el(&STYLES, "start").tag("span").attr("aria-hidden", "true");
            let strut = strut.style("visibility", "hidden").style("width", "0px");
            let strut = strut
                .style("padding", "0px")
                .style("margin", "0px -6px 0px 0px");
            line.child(strut.style("height", format!("{}px", rest.get())))
        })
        .when_some(self.on_start, |line, on| {
            line.child(
                press(
                    (id.clone(), "start").into(),
                    IconName::Play,
                    (self.start_words.clone()).unwrap_or_else(|| text.start.into()),
                    on,
                    window,
                    cx,
                )
                .when(wraps, |press| press.style("align-self", "flex-start")),
            )
        })
        .when_some(self.on_hold, |line, on| {
            line.child(
                press(
                    (id.clone(), "hold").into(),
                    IconName::Hold,
                    text.hold.into(),
                    on,
                    window,
                    cx,
                )
                .when(wraps, |press| press.style("align-self", "flex-start")),
            )
        })
        .when_some(self.menu, |line, menu| {
            // Shown as the row is hovered or has the focus: a part that moves, named as the web's capture names it.
            line.child(
                el(&STYLES, "menu")
                    .tag("span")
                    .id((id.clone(), "menu"))
                    .when(wraps, |menu| menu.style("align-self", "flex-start"))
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
    use gpui_kit::{
        AppContext as _, IntoElement, Modifiers, ParentElement as _, Role, Styled as _, div, point,
        px,
    };

    use super::{NextRow, NextRowProps, Wait};
    use crate::harness::{app, click, frame, nodes, open};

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

    /// Sized a step at a time, a row is drawn of what it was built of at the first, whose reason took as many lines as it did
    /// then: at rest it is what it would be built anew, and it is as high as its reason once it is pointed at.
    #[test]
    #[cfg(target_os = "linux")]
    fn sized_it_is_as_high_as_its_reason_comes_to_be() {
        use gpui_kit::{TestAppContext, TestDispatcher, VisualTestContext};
        // With letters as wide as they are, which a test's own aren't.
        let letters = gpui_kit::platform::current_platform(true).text_system();
        let mut app = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, letters);
        app.update(althar_kit::init);
        let wide = app.update(|cx| cx.new(|_| 260_f32));
        let width = wide.clone();
        let cx = open(&mut app, move |_, cx| {
            let row = althar_kit::css::kept("sized", (), |_, _| {
                let props = NextRowProps {
                    place: 1,
                    task: "".into(),
                    kind: None,
                    continues: None,
                    title: "Fix a typo".into(),
                    wait: Wait::You,
                    reason: "Held. Starts when you say".into(),
                    current: false,
                };
                let row = NextRow::new("row", props);
                row.on_open(|_, _| {})
                    .on_start(|_, _| {})
                    .into_any_element()
            });
            div().w(px(*width.read(cx))).child(row).into_any_element()
        });
        let size_to = |now: f32, cx: &mut VisualTestContext| {
            wide.update(cx, |wide, cx| {
                *wide = now;
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let row = |cx: &mut VisualTestContext| {
            let article = |node: &althar_kit::observe::Node| node.node.role() == Role::Article;
            let row = nodes(cx).into_iter().find(article).expect("the row");
            row.bounds.size.height
        };
        let mut heights = Vec::new();
        for (from, to) in [(258, 130), (130, 258)] {
            for step in 0..32 {
                size_to((from + (to - from) * step / 32) as f32, cx);
                if step % 4 == 3 {
                    let stale = cx.update(|window, cx| window.stale_in_frame(cx));
                    assert_eq!(stale, None, "from {from} to {to}, {step}");
                }
            }
            let rests = row(cx);
            cx.simulate_mouse_move(point(px(40.), px(40.)), None, Modifiers::default());
            frame(cx);
            assert_eq!(row(cx), rests, "pointed at, {to} wide");
            heights.push(rests);
            cx.simulate_mouse_move(point(px(900.), px(700.)), None, Modifiers::default());
            frame(cx);
        }
        assert!(
            heights[0] > heights[1],
            "its reason took a line more: {heights:?}"
        );
        assert!(cx.update(|window, _| window.drawn_again()) > 30);
    }

    /// The pointer rests where a row ends whose reason takes two lines: the row stays as high as its button takes the
    /// reason's place, so it is under the pointer still, and the window comes to rest.
    #[test]
    fn it_keeps_its_height_as_it_is_pointed_at() {
        let drawn = Rc::new(Cell::new(0));
        let mut app = app();
        let counts = drawn.clone();
        let cx = open(&mut app, move |_, _| {
            counts.set(counts.get() + 1);
            assert!(counts.get() < 200, "it never comes to rest");
            let props = NextRowProps {
                place: 1,
                task: "".into(),
                kind: None,
                continues: None,
                title: "Fix a typo".into(),
                wait: Wait::You,
                reason: "Held. Starts when you say".into(),
                current: false,
            };
            let row = NextRow::new("row", props)
                .on_open(|_, _| {})
                .on_start(|_, _| {});
            div().w(px(157.)).child(row).into_any_element()
        });
        let row = |cx: &mut gpui_kit::VisualTestContext| {
            let article = |node: &althar_kit::observe::Node| node.node.role() == Role::Article;
            nodes(cx).into_iter().find(article).expect("the row").bounds
        };
        let starts = |cx: &mut gpui_kit::VisualTestContext| {
            (nodes(cx).iter())
                .any(|node| node.node.role() == Role::Button && node.node.label() == Some("Start"))
        };
        let at_rest = row(cx);
        assert!(!starts(cx));
        let foot = point(at_rest.center().x, at_rest.bottom() - px(2.));
        cx.simulate_mouse_move(foot, None, Modifiers::none());
        for _ in 0..4 {
            crate::harness::frame(cx);
            assert!(starts(cx), "it is pointed at");
            assert_eq!(row(cx), at_rest);
        }
    }
}
