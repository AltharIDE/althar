//! `board/ScratchShelf`: Scratch, the chats the coordinator started, off the board's lanes, behind one chip at the
//! head of Up next. Opened in place, never a sidebar, it lists them by their latest exchange, the latest first: each by
//! its title, what was said last and by whom, and when, with a still live dot while its lead is at it. A press on one
//! opens it; Clear settles it, and ⌘K still finds it.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    forced::{self, Kind},
    foundations::IconName,
    primitives::{
        ClickHandler, IconButton, IconButtonSize, LinkButton, LiveDot, OpenWith, Popover,
        Pressable, Tipped as _,
    },
    slot::{Slottable as _, Slotted},
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StyleRefinement, Styled, Window, div, prelude::*,
};
use serde::Deserialize;

static STYLES: Module = Module::new("board/ScratchShelf/ScratchShelf.module.css");

/// Who said it last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaidBy {
    Person,
    Lead,
}

/// What was said last, its first line.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub by: SaidBy,
    pub text: SharedString,
}

/// One chat on Scratch.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScratchChat {
    pub id: SharedString,
    pub title: SharedString,
    #[serde(default)]
    pub said: Option<Said>,
    /// When, in a word or two: 4m, yesterday.
    #[serde(default)]
    pub at: Option<SharedString>,
    /// Its lead is at it now.
    #[serde(default)]
    pub running: bool,
}

/// What a story's JSON gives the shelf beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScratchShelfProps {
    /// The latest exchange first.
    pub chats: Vec<ScratchChat>,
    /// Open at first: for a story, or a test.
    pub default_open: Option<bool>,
}

/// What the consumer calls the chats: the chip, by how many, and the name of what it opens.
type Called = (fn(f64) -> String, &'static str);
type OnChat = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The chip at the head of Up next, and the chats it opens.
#[derive(IntoElement)]
pub struct ScratchShelf {
    id: ElementId,
    props: ScratchShelfProps,
    on_open: Option<OnChat>,
    on_clear: Option<OnChat>,
    called: Option<Called>,
    style: StyleRefinement,
}

impl ScratchShelf {
    pub fn new(id: impl Into<ElementId>, props: ScratchShelfProps) -> ScratchShelf {
        ScratchShelf {
            id: id.into(),
            props,
            on_open: None,
            on_clear: None,
            called: None,
            style: StyleRefinement::default(),
        }
    }

    /// What the consumer calls these chats: the chip, by how many, and the name of what it opens.
    pub fn called(mut self, chip: fn(f64) -> String, label: &'static str) -> ScratchShelf {
        self.called = Some((chip, label));
        self
    }

    /// Opens a chat, by its id.
    pub fn on_open(mut self, open: impl Fn(&str, &mut Window, &mut App) + 'static) -> ScratchShelf {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// Settles a chat: it leaves Scratch, and ⌘K still finds it. Without it, no Clear.
    pub fn on_clear(
        mut self,
        clear: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> ScratchShelf {
        self.on_clear = Some(Rc::new(clear));
        self
    }
}

impl Styled for ScratchShelf {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ScratchShelf {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.scratch_shelf;
        let id = self.id;
        let chats = self.props.chats;
        if chats.is_empty() {
            return div().into_any_element();
        }
        let count = chats.len();
        let chip_id: ElementId = (id.clone(), "chip").into();
        let chip_label: SharedString = match self.called {
            Some((chip, _)) => chip(count as f64).into(),
            None => text.chip(count as f64).into(),
        };
        let label = self.called.map_or(text.label, |(_, label)| label);
        let trigger = OpenWith(Box::new(move |opening| {
            LinkButton::new(chip_id, chip_label).slotted(Slotted::from(&opening))
        }));
        let mut rows = Vec::new();
        for chat in chats {
            let row_id: ElementId = (id.clone(), format!("chat-{}", chat.id)).into();
            let said = chat.said.filter(|said| !said.text.is_empty());
            let name = [
                Some(chat.title.to_string()),
                chat.at.as_ref().map(ToString::to_string),
                said.as_ref().map(|said| match said.by {
                    SaidBy::Person => format!("{}{}", text.by(text.you), said.text),
                    SaidBy::Lead => said.text.to_string(),
                }),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            let (open_id, open_on) = ((row_id.clone(), "open"), self.on_open.clone());
            let chat_id = chat.id.clone();
            let (root, pointer) = Pressable {
                on_click: open_on.map(|open| {
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        open(&chat_id, window, cx)
                    }) as ClickHandler
                }),
                ..Pressable::new(
                    open_id.into(),
                    name.into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            let top = el(&STYLES, "top")
                .tag("span")
                .child(el(&STYLES, "title").tag("span").text(chat.title.clone()))
                .when(chat.running, |top| {
                    top.element(LiveDot::new((row_id.clone(), "live")))
                })
                .when_some(chat.at, |top, at| {
                    top.child(el(&STYLES, "at").tag("span").text(at))
                });
            let open = el(&STYLES, "open")
                .tag("button")
                .attr("type", "button")
                .pointer(pointer)
                .on(root)
                .observed()
                .child(top)
                .when_some(said, |open, said| {
                    open.child(
                        el(&STYLES, "said")
                            .tag("span")
                            .when(said.by == SaidBy::Person, |line| {
                                line.child(el(&STYLES, "you").tag("span").text(text.by(text.you)))
                            })
                            .text(said.text),
                    )
                });
            let clear = self.on_clear.clone().map(|clear| {
                let chat_id = chat.id.clone();
                el(&STYLES, "clear").styling(
                    IconButton::new(
                        (row_id.clone(), "clear"),
                        IconName::Close,
                        text.clear(&chat.title),
                    )
                    .size(IconButtonSize::Small)
                    .tipped((row_id.clone(), "clear-tip"), window, cx)
                    .on_click(move |_, window, cx| clear(&chat_id, window, cx)),
                )
            });
            rows.push(
                el(&STYLES, "chat")
                    .tag("li")
                    .on(div().id(row_id.clone()).role(Role::ListItem))
                    .observed()
                    .child(open)
                    .when_some(clear, |chat, clear| chat.child(clear)),
            );
        }
        let list = el(&STYLES, "list")
            .tag("ul")
            .on(div()
                .id((id.clone(), "list"))
                .role(Role::List)
                .aria_label(label))
            .observed()
            .children(rows);
        let popover = Popover::new((id.clone(), "popover"), trigger, label)
            .width(360.)
            .padded(false)
            .default_open(self.props.default_open.unwrap_or(false))
            .child(list.into_any_element());
        el(&STYLES, "shelf")
            .refine(&self.style)
            .inline(popover)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use crate::harness::{app, click, nodes, open};
    use std::cell::RefCell;

    use super::{Said, SaidBy, ScratchChat, ScratchShelf, ScratchShelfProps};

    fn press(name: &str, cx: &mut VisualTestContext) {
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a button named {name}"))
            .bounds
            .center();
        click(at, cx);
    }

    fn shelf(log: Rc<RefCell<Vec<String>>>) -> impl Fn() -> gpui_kit::AnyElement {
        move || {
            let (open_log, clear_log) = (log.clone(), log.clone());
            ScratchShelf::new(
                "scratch",
                ScratchShelfProps {
                    chats: vec![ScratchChat {
                        id: "c1".into(),
                        title: "How does the retry loop back off?".into(),
                        said: Some(Said {
                            by: SaidBy::Lead,
                            text: "It doubles the wait.".into(),
                        }),
                        at: Some("2m".into()),
                        running: true,
                    }],
                    default_open: Some(true),
                },
            )
            .on_open(move |id, _, _| open_log.borrow_mut().push(format!("open {id}")))
            .on_clear(move |id, _, _| clear_log.borrow_mut().push(format!("clear {id}")))
            .into_any_element()
        }
    }

    #[test]
    fn opened_it_lists_a_chat_that_opens_and_clears() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let make = shelf(log.clone());
        let cx = open(&mut app, move |_, _| make());
        press(
            "How does the retry loop back off? 2m It doubles the wait.",
            cx,
        );
        press("Clear “How does the retry loop back off?”", cx);
        assert_eq!(*log.borrow(), ["open c1", "clear c1"]);
    }

    #[test]
    fn is_called_what_its_consumer_calls_these_chats() {
        let mut app = app();
        let make = shelf(Rc::default());
        let cx = open(&mut app, move |_, _| make());
        assert!(
            nodes(cx)
                .iter()
                .any(|one| one.node.label() == Some("Scratch · 1"))
        );
        let cx = open(&mut app, move |_, _| {
            let props = ScratchShelfProps {
                chats: vec![ScratchChat {
                    id: "c1".into(),
                    title: "Why?".into(),
                    said: None,
                    at: None,
                    running: false,
                }],
                default_open: Some(true),
            };
            ScratchShelf::new("scratch", props)
                .called(|count| format!("Asides · {count}"), "Asides")
                .into_any_element()
        });
        let named: Vec<_> = nodes(cx)
            .iter()
            .filter_map(|one| one.node.label().map(str::to_owned))
            .collect();
        assert!(named.iter().any(|one| one == "Asides · 1"), "{named:?}");
        assert!(named.iter().any(|one| one == "Asides"), "{named:?}");
        assert!(
            !named.iter().any(|one| one.contains("Scratch")),
            "{named:?}"
        );
    }
}
