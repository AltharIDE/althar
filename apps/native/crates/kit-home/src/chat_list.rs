//! `home/ChatList`: the person's chats on this computer, on no project, under the projects at the home's side and
//! drawn as their list's sibling: the same heading, the same column for a glyph and the same edge for the words. A row
//! is the chat's title, cut short, and at its end when it was last said to, or a still dot while its agent is at it,
//! violet when it waits on the person. A pinned chat has the pin for its glyph; the order is the consumer's. Hovered or
//! focused, a row shows Pin and Archive over its end. The chats put away fold into one line at the end, and a small
//! note set apart under them says when a chat goes there by itself.
//!
//! A chat pinned, unpinned or put away slides to where it goes, as a list moves as a whole (`ListMotion`).
//!
//! The web's `title` on a row's name (the whole title on hover, where it is cut) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    control::focus_handle,
    css::{self, Module, Near, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    motion::list_motion::{Lists, Options, list_motion},
    observe::Observe as _,
    primitives::{
        Caret, Disclosure, DisclosureTrigger, Fold, IconButton, IconButtonSize, LiveDot, OpenWith,
        Opening, Pressable, VisuallyHidden,
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("home/ChatList/ChatList.module.css");

/// Each glyph's size, as its `<Icon size={14}>` says it.
const GLYPH: f32 = 14.;

/// A chat, as its row is given it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatListItem {
    pub id: SharedString,
    pub title: SharedString,
    /// When it was last said to, already worded: just now, 9 Dec.
    pub when: SharedString,
    #[serde(default)]
    pub pinned: bool,
    /// Its agent is at it: a still dot in place of when.
    #[serde(default)]
    pub live: bool,
    /// It waits on the person: the violet dot, in place of when.
    #[serde(default)]
    pub waiting: bool,
}

/// What a story's JSON gives the list beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatListProps {
    /// The chats not put away, in the order shown: the consumer's, pinned first, then the latest.
    pub chats: Vec<ChatListItem>,
    /// The chats put away, folded into a line at the end.
    pub archived: Vec<ChatListItem>,
    /// The chat shown in the middle, by id: its row is the chosen one.
    pub open: Option<SharedString>,
}

type WithId = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Pin = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;

/// What a row does.
#[derive(Clone, Default)]
struct RowWays {
    on_open: Option<WithId>,
    on_pin: Option<Pin>,
    on_archive: Option<WithId>,
}

/// The person's chats.
#[derive(IntoElement)]
pub struct ChatList {
    id: ElementId,
    props: ChatListProps,
    ways: RowWays,
    on_new: Option<althar_kit::primitives::ClickHandler>,
    title: Option<SharedString>,
    empty: Option<SharedString>,
    style: StyleRefinement,
}

impl ChatList {
    pub fn new(id: impl Into<ElementId>, props: ChatListProps) -> ChatList {
        ChatList {
            id: id.into(),
            props,
            ways: RowWays::default(),
            on_new: None,
            title: None,
            empty: None,
            style: StyleRefinement::default(),
        }
    }

    /// Opens a chat, by id. Without it, a row is words.
    pub fn on_open(
        mut self,
        open: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ChatList {
        self.ways.on_open = Some(Rc::new(open));
        self
    }

    /// The + beside the heading. Without it, none.
    pub fn on_new(mut self, new: impl Fn(&mut Window, &mut App) + 'static) -> ChatList {
        self.on_new = Some(Rc::new(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| new(window, cx),
        ));
        self
    }

    /// Pins a chat, or takes its pin off (`true`: pinned). Without it, no Pin on the rows.
    pub fn on_pin(
        mut self,
        pin: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> ChatList {
        self.ways.on_pin = Some(Rc::new(pin));
        self
    }

    /// Puts a chat away. Without it, no Archive on the rows.
    pub fn on_archive(
        mut self,
        archive: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ChatList {
        self.ways.on_archive = Some(Rc::new(archive));
        self
    }

    /// The window's own words for the heading (`text.title`).
    pub fn title(mut self, title: impl Into<SharedString>) -> ChatList {
        self.title = Some(title.into());
        self
    }

    /// The window's own words for no chat at all (`text.empty`).
    pub fn empty(mut self, empty: impl Into<SharedString>) -> ChatList {
        self.empty = Some(empty.into());
        self
    }
}

impl Styled for ChatList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A chat's row: a `li`, its button (or words where it can't be opened) and, over its end, Pin and Archive.
fn row(
    list: &ElementId,
    chat: &ChatListItem,
    current: bool,
    ways: &RowWays,
    window: &mut Window,
    cx: &mut App,
) -> althar_kit::css::El {
    let text = &words().kit.home.chat_list;
    let id: ElementId = (list.clone(), chat.id.clone()).into();
    let forced = forced::take(Kind::new("li"));
    let within = focus_handle(&(id.clone(), "within").into(), window, cx);
    let in_focus = forced.focus_within || within.contains_focused(window, cx);
    let actions = ways.on_pin.is_some() || ways.on_archive.is_some();
    let dot = chat.waiting || chat.live;
    let state = text.parts(
        &[
            chat.pinned.then_some(text.pinned),
            chat.waiting.then_some(text.waiting),
            chat.live.then_some(text.live),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>(),
    );
    // Read whole, as it is seen: its title, how it stands, and when, where no dot stands for it.
    let said = text.parts(
        &[
            Some(chat.title.as_ref()),
            (!state.is_empty()).then_some(state.as_str()),
            (!dot).then_some(chat.when.as_ref()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>(),
    );
    let body = |row: althar_kit::css::El| {
        row.child(
            el(&STYLES, "glyph").tag("span").glyph(
                Icon::new(if chat.pinned {
                    IconName::Pin
                } else {
                    IconName::Chat
                })
                .size(GLYPH),
            ),
        )
        .child(
            el(&STYLES, "name")
                .attr("dir", "auto")
                .tag("span")
                .attr("title", chat.title.clone())
                .text(chat.title.clone()),
        )
        .map_if(!state.is_empty(), |row| {
            row.element(VisuallyHidden::new(text.after(&state)))
        })
        .child(
            el(&STYLES, "end")
                .tag("span")
                .when_dot(chat, (id.clone(), "dot").into()),
        )
    };
    let row_el = match &ways.on_open {
        Some(open) => {
            let (open, chat_id) = (open.clone(), chat.id.clone());
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        open(&chat_id, window, cx)
                    },
                )),
                ..Pressable::new(
                    (id.clone(), "open").into(),
                    said.into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            let button = el(&STYLES, "row")
                .tag("button")
                .attr("type", "button")
                .pointer(pointer)
                .on(root);
            let button = if current {
                button.attr("aria-current", "true").finish(|host| {
                    host.aria(Aria {
                        current: Some(AriaCurrent::True),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
            } else {
                button.observed()
            };
            body(button)
        }
        None => {
            let span = el(&STYLES, "row").tag("span");
            body(if current {
                span.attr("aria-current", "true")
            } else {
                span
            })
        }
    };
    let item = el(&STYLES, if actions { "item withActions" } else { "item" })
        .tag("li")
        .on(div()
            .id(id.clone())
            .role(Role::ListItem)
            .track_focus(&within.tab_stop(false)))
        .observed()
        .state(State::FocusWithin, in_focus)
        .when(forced.hover, |item| item.state(State::Hover, true))
        .child(row_el);
    if !actions {
        return item;
    }
    let mut buttons = el(&STYLES, "actions").tag("span");
    if let Some(pin) = &ways.on_pin {
        let (pin, chat_id, pinned) = (pin.clone(), chat.id.clone(), chat.pinned);
        buttons = buttons.element(
            IconButton::new(
                (id.clone(), "pin"),
                if pinned {
                    IconName::Unpin
                } else {
                    IconName::Pin
                },
                if pinned { text.unpin } else { text.pin },
            )
            .size(IconButtonSize::Small)
            .on_click(move |_, window, cx| {
                // Over the row's button, which mustn't hear it too.
                cx.stop_propagation();
                pin(&chat_id, !pinned, window, cx)
            }),
        );
    }
    if let Some(archive) = &ways.on_archive {
        let (archive, chat_id) = (archive.clone(), chat.id.clone());
        buttons = buttons.element(
            IconButton::new((id, "archive"), IconName::Archive, text.archive)
                .size(IconButtonSize::Small)
                .on_click(move |_, window, cx| {
                    // Over the row's button, which mustn't hear it too.
                    cx.stop_propagation();
                    archive(&chat_id, window, cx)
                }),
        );
    }
    item.child(buttons)
}

trait MapIf: Sized {
    fn map_if(self, on: bool, with: impl FnOnce(Self) -> Self) -> Self {
        if on { with(self) } else { self }
    }
}

impl MapIf for althar_kit::css::El {}

/// What stands at a row's end in place of when.
trait EndDot {
    fn when_dot(self, chat: &ChatListItem, id: ElementId) -> Self;
}

impl EndDot for althar_kit::css::El {
    fn when_dot(self, chat: &ChatListItem, id: ElementId) -> Self {
        if chat.waiting {
            self.element(LiveDot::new(id).signal(true))
        } else if chat.live {
            self.element(LiveDot::new(id))
        } else {
            self.child(el(&STYLES, "when").tag("span").text(chat.when.clone()))
        }
    }
}

/// How tall a row is, and what is between two (ChatList.module.css, `.row` and `.rows`).
const ROW: f32 = 34.;
const ROW_GAP: f32 = 1.;

/// A list of rows, those near the view.
fn rows(
    (list, name): (&ElementId, &'static str),
    chats: &[ChatListItem],
    open: Option<&SharedString>,
    ways: &RowWays,
    lists: &Lists,
    window: &mut Window,
    cx: &mut App,
) -> althar_kit::css::El {
    let near = Near::new(
        (ElementId::from((list.clone(), name)), "near").into(),
        chats.len(),
        (ROW, ROW_GAP),
        window,
        cx,
    );
    let items: Vec<_> = chats[near.rows()]
        .iter()
        .map(|chat| {
            let current = open == Some(&chat.id);
            // Drawn again only when what it reads changed, as a project's row is.
            let says = (
                chat.clone(),
                current,
                [
                    ways.on_open.is_some(),
                    ways.on_pin.is_some(),
                    ways.on_archive.is_some(),
                ],
            );
            let item = {
                let (list, chat, ways) = (list.clone(), chat.clone(), ways.clone());
                let kept_as = ElementId::from((list.clone(), chat.id.clone()));
                css::kept((kept_as, "kept"), says, move |window, cx| {
                    row(&list, &chat, current, &ways, window, cx)
                })
            };
            // As it fades where it stood, drawn with nothing to press.
            let (list, still) = (list.clone(), chat.clone());
            let copy = move |window: &mut Window, cx: &mut App| {
                row(&list, &still, current, &RowWays::default(), window, cx).into_any_element()
            };
            let item = div().w_full().child(item);
            lists.item(chat.id.clone(), item).copy(copy)
        })
        .collect();
    let rows = el(&STYLES, "rows")
        .tag("ul")
        .on(div().id((list.clone(), name)).role(Role::List))
        .observed();
    near.fill(rows, items)
}

/// The fold's line: its name with how many are put away, and a caret.
#[derive(IntoElement)]
struct ArchivedLine {
    id: ElementId,
    name: SharedString,
    count: usize,
    opening: Opening,
}

impl RenderOnce for ArchivedLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            slot: Slotted::from(&self.opening),
            ..Pressable::new(self.id, self.name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        el(&STYLES, "archivedLine")
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .observed()
            .text(words().kit.home.chat_list.archived)
            .child(
                el(&STYLES, "count")
                    .tag("span")
                    .text(self.count.to_string()),
            )
            .element(Caret::new())
    }
}

/// Whether the fold of the chats put away has ever been open, and whether the list has drawn it so.
struct Away {
    drawn: bool,
    told: bool,
}

impl RenderOnce for ChatList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.chat_list;
        let ChatListProps {
            chats,
            archived,
            open,
        } = self.props;
        let title: SharedString = self.title.unwrap_or(text.title.into());
        let none = chats.is_empty() && archived.is_empty();
        let head = el(&STYLES, "head")
            .tag("header")
            .child(
                el(&STYLES, "title")
                    .tag("h2")
                    .on(div()
                        .id((self.id.clone(), "title"))
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(title.clone()))
                    .observed()
                    .text(title.clone()),
            )
            .children(self.on_new.map(|on_new| {
                let add = IconButton::new((self.id.clone(), "new"), IconName::Plus, text.new_chat)
                    .size(IconButtonSize::Small)
                    .on_click(move |event, window, cx| on_new(event, window, cx));
                el(&STYLES, "add").tag("button").styling(add)
            }));
        let list = el(&STYLES, "list")
            .tag("section")
            .on(div()
                .id(self.id.clone())
                .role(Role::Region)
                .aria_label(title))
            .observed()
            .refine(&self.style)
            .child(head);
        if none {
            return list.child(
                el(&STYLES, "empty")
                    .tag("p")
                    .text(self.empty.unwrap_or(text.empty.into())),
            );
        }
        // Rows put away are drawn from when their fold first opens: until then a chat archived has gone, and as they come
        // they are the fold's to bring in.
        let within = archived.iter().any(|chat| Some(&chat.id) == open.as_ref());
        let away = window.use_keyed_state((self.id.clone(), "away"), cx, |_, _| Away {
            drawn: within,
            told: within,
        });
        let (drawn, opens) = away.update(cx, |away, _| {
            let told = std::mem::replace(&mut away.told, away.drawn);
            (away.drawn, away.drawn && !told)
        });
        let keys = |chats: &[ChatListItem]| chats.iter().map(|chat| chat.id.clone()).collect();
        let mut version = vec![("chats".into(), keys(&chats))];
        if drawn {
            version.push(("archived".into(), keys(&archived)));
        }
        let options = Options {
            still: opens,
            ..Options::default()
        };
        let motion = list_motion((self.id.clone(), "motion"), version, options, window, cx);
        let mut lists = el(&STYLES, "lists");
        if !chats.is_empty() {
            lists = lists.child(rows(
                (&self.id, "rows"),
                &chats,
                open.as_ref(),
                &self.ways,
                &motion,
                window,
                cx,
            ));
        }
        if !archived.is_empty() {
            let put_away = RowWays {
                on_open: self.ways.on_open.clone(),
                ..RowWays::default()
            };
            let inside = rows(
                (&self.id, "archived-rows"),
                &archived,
                open.as_ref(),
                &put_away,
                &motion,
                window,
                cx,
            );
            let (name, count, line_id) = (
                SharedString::from(text.archived_count(text.archived, archived.len() as f64)),
                archived.len(),
                (self.id.clone(), "fold"),
            );
            let line = OpenWith(Box::new(move |opening| {
                let line = ArchivedLine {
                    id: line_id.into(),
                    name,
                    count,
                    opening,
                };
                (line.into_any_element(), true)
            }));
            let fold = Disclosure::new((self.id.clone(), "archived"))
                .default_open(within)
                .on_open_change(move |_, _, cx| away.update(cx, |away, _| away.drawn = true))
                .child(DisclosureTrigger::new(line))
                .child(Fold::new().bleed(false).child(inside));
            lists = lists.child(el(&STYLES, "archived").holding().styling(fold));
        }
        list.element(motion.root(div().w_full().child(lists)))
            .child(el(&STYLES, "note").tag("p").text(text.note))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{ChatList, ChatListItem, ChatListProps};
    use crate::harness::{after, app, click, nodes, open};

    fn chat(id: &str, title: &str, when: &str) -> ChatListItem {
        ChatListItem {
            id: id.into(),
            title: title.into(),
            when: when.into(),
            ..ChatListItem::default()
        }
    }

    fn chats() -> Vec<ChatListItem> {
        vec![
            ChatListItem {
                pinned: true,
                ..chat("c-ports", "What’s on port 6196", "Mon")
            },
            ChatListItem {
                live: true,
                ..chat("c-space", "Free up space on this Mac", "just now")
            },
            ChatListItem {
                waiting: true,
                ..chat("c-slow", "Why is my Mac slow", "12 min ago")
            },
            chat(
                "c-crdt",
                "How CRDTs work, with a small example",
                "Yesterday",
            ),
            chat("c-scans", "Merge the scans into one PDF", "9 Dec"),
        ]
    }

    fn archived() -> Vec<ChatListItem> {
        vec![
            chat("c-lisbon", "Plan a weekend in Lisbon", "28 Nov"),
            chat("c-dotfiles", "Set up a new machine’s dotfiles", "21 Nov"),
            chat("c-regex", "A regex for UK postcodes", "14 Nov"),
        ]
    }

    fn props(
        chats: Vec<ChatListItem>,
        archived: Vec<ChatListItem>,
        open: Option<&str>,
    ) -> ChatListProps {
        ChatListProps {
            chats,
            archived,
            open: open.map(Into::into),
        }
    }

    /// The names of the buttons drawn, in order.
    fn buttons(cx: &mut VisualTestContext) -> Vec<String> {
        nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect()
    }

    /// The button named `name`, pressed.
    fn press(name: &str, cx: &mut VisualTestContext) {
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a button named {name}"))
            .bounds
            .center();
        click(at, cx);
    }

    /// The lines of text the window paints.
    fn texts(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        crate::harness::frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    #[test]
    fn shows_them_in_the_order_it_is_given_the_windows_own() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let order = vec![
                ChatListItem {
                    pinned: true,
                    ..chat("b", "Second, pinned", "Mon")
                },
                chat("a", "First", "just now"),
                ChatListItem {
                    pinned: true,
                    ..chat("c", "Third, pinned", "9 Dec")
                },
            ];
            ChatList::new("chats", props(order, vec![], None))
                .on_open(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(
            buttons(cx),
            [
                "Second, pinned, pinned, Mon",
                "First, just now",
                "Third, pinned, pinned, 9 Dec"
            ]
        );
    }

    #[test]
    fn reads_each_chats_title_with_how_it_stands_and_when_it_was_last_said_to() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(chats(), vec![], None))
                .on_open(|_, _, _| {})
                .into_any_element()
        });
        let names = buttons(cx);
        for name in [
            "What’s on port 6196, pinned, Mon",
            "Free up space on this Mac, at work",
            "Why is my Mac slow, needs you",
            "Merge the scans into one PDF, 9 Dec",
        ] {
            assert!(names.iter().any(|one| one == name), "{name} in {names:?}");
        }
    }

    #[test]
    fn opens_a_chat_and_chooses_the_row_of_the_one_open() {
        let opened: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let log = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            ChatList::new("chats", props(chats(), vec![], Some("c-crdt")))
                .on_open(move |id, _, _| log.borrow_mut().push(id.to_string()))
                .into_any_element()
        });
        let current: Vec<String> = nodes(cx)
            .iter()
            .filter(|node| {
                node.node.role() == Role::Button
                    && node.node.aria_current() == Some(gpui_kit::accesskit::AriaCurrent::True)
            })
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(current.len(), 1);
        assert!(current[0].starts_with("How CRDTs work"));
        press("Merge the scans into one PDF, 9 Dec", cx);
        assert_eq!(*opened.borrow(), ["c-scans"]);
    }

    #[test]
    fn pins_a_chat_takes_a_pin_off_and_puts_one_away_from_its_row() {
        let log: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let shared = log.clone();
        let cx = open(&mut app, move |_, _| {
            let (opens, pins, archives) = (shared.clone(), shared.clone(), shared.clone());
            ChatList::new("chats", props(chats()[..2].to_vec(), vec![], None))
                .on_open(move |id, _, _| opens.borrow_mut().push(format!("open {id}")))
                .on_pin(move |id, pinned, _, _| {
                    pins.borrow_mut().push(format!("pin {id} {pinned}"))
                })
                .on_archive(move |id, _, _| archives.borrow_mut().push(format!("archive {id}")))
                .into_any_element()
        });
        let at = |name: &str, nth: usize, cx: &mut VisualTestContext| {
            nodes(cx)
                .iter()
                .filter(|node| node.node.label() == Some(name))
                .nth(nth)
                .map(|node| node.bounds.center())
                .unwrap_or_else(|| panic!("{name} number {nth}"))
        };
        let unpin = at("Unpin", 0, cx);
        click(unpin, cx);
        let pin = at("Pin", 0, cx);
        click(pin, cx);
        let archive = at("Archive", 1, cx);
        click(archive, cx);
        assert_eq!(
            *log.borrow(),
            ["pin c-ports false", "pin c-space true", "archive c-space"]
        );
    }

    #[test]
    fn offers_no_pin_or_archive_it_cannot_do_and_reads_a_row_it_cannot_open() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(chats(), vec![], None)).into_any_element()
        });
        assert!(buttons(cx).is_empty());
        assert!(texts(cx).iter().any(|text| text == "What’s on port 6196"));
    }

    #[test]
    fn starts_a_chat_from_the_plus_beside_its_heading_only_where_it_can() {
        let started = Rc::new(std::cell::Cell::new(0));
        let mut app = app();
        let count = started.clone();
        let cx = open(&mut app, move |_, _| {
            let count = count.clone();
            ChatList::new("chats", props(chats(), vec![], None))
                .on_new(move |_, _| count.set(count.get() + 1))
                .into_any_element()
        });
        assert_eq!(buttons(cx), ["New chat"]);
        press("New chat", cx);
        assert_eq!(started.get(), 1);
        let mut app = crate::harness::app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(chats(), vec![], None)).into_any_element()
        });
        assert!(buttons(cx).is_empty());
    }

    fn expanded(cx: &mut VisualTestContext, name: &str) -> Option<bool> {
        nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .and_then(|node| node.node.is_expanded())
    }

    #[test]
    fn the_chats_put_away_fold_into_a_line_with_how_many_which_opens_to_them() {
        let opened: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let log = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            ChatList::new("chats", props(chats(), archived(), None))
                .on_open(move |id, _, _| log.borrow_mut().push(id.to_string()))
                .on_pin(|_, _, _, _| {})
                .on_archive(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(expanded(cx, "Archived 3"), Some(false));
        press("Archived 3", cx);
        crate::harness::after(std::time::Duration::from_secs(1), cx);
        assert_eq!(expanded(cx, "Archived 3"), Some(true));
        press("Plan a weekend in Lisbon, 28 Nov", cx);
        assert_eq!(*opened.borrow(), ["c-lisbon"]);
        // The chats put away have neither Pin nor Archive: one of each, for each chat not put away, and no more.
        let archives = buttons(cx).iter().filter(|name| *name == "Archive").count();
        assert_eq!(archives, chats().len());
    }

    #[test]
    fn the_chats_put_away_are_open_already_when_the_chat_open_is_among_them() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(chats(), archived(), Some("c-regex")))
                .on_open(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(expanded(cx, "Archived 3"), Some(true));
    }

    #[test]
    fn says_when_a_chat_goes_there_by_itself_under_the_list() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(chats(), vec![], None)).into_any_element()
        });
        assert!(
            texts(cx)
                .iter()
                .any(|text| text == "A chat quiet for a week is archived.")
        );
        assert!(!buttons(cx).iter().any(|name| name.starts_with("Archived")));
    }

    #[test]
    fn the_chats_put_away_stand_alone_when_nothing_else_is_left() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(vec![], archived(), None)).into_any_element()
        });
        assert_eq!(buttons(cx), ["Archived 3"]);
        assert!(!texts(cx).iter().any(|text| text.contains("kept here")));
    }

    #[test]
    fn with_no_chats_at_all_says_what_will_be_here_with_the_plus_still_beside_the_heading() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(vec![], vec![], None))
                .on_new(|_, _| {})
                .into_any_element()
        });
        let texts = texts(cx);
        assert!(texts.iter().any(|text| {
            text.contains("Ask with no project picked") || text.contains("the chat is kept here.")
        }));
        assert!(
            !texts
                .iter()
                .any(|text| text == "A chat quiet for a week is archived.")
        );
        assert_eq!(buttons(cx), ["New chat"]);
    }

    #[test]
    fn says_it_in_the_windows_own_words() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChatList::new("chats", props(vec![], vec![], None))
                .title("On this Mac")
                .empty("Nothing yet.")
                .into_any_element()
        });
        assert!(nodes(cx).iter().any(
            |node| node.node.role() == Role::Region && node.node.label() == Some("On this Mac")
        ));
        assert!(texts(cx).iter().any(|text| text == "Nothing yet."));
    }

    /// Where the line that says `words` is painted, from the top, where it is.
    fn top_of(words: &str, cx: &mut VisualTestContext) -> Option<f32> {
        crate::harness::read(cx);
        let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
        let line = lines.iter().find(|line| line.text.contains(words))?;
        Some(line.bounds.top().into())
    }

    #[test]
    fn a_chat_pinned_slides_to_where_it_goes_and_one_put_away_fades_where_it_stood() {
        let mut app = app();
        let given = Rc::new(RefCell::new((chats(), archived())));
        let shown = given.clone();
        let cx = open(&mut app, move |_, _| {
            let (chats, archived) = shown.borrow().clone();
            ChatList::new("chats", props(chats, archived, None))
                .on_open(|_, _, _| {})
                .on_archive(|_, _, _| {})
                .into_any_element()
        });
        let tops = |cx: &mut VisualTestContext| {
            [
                "port 6196",
                "Free up space",
                "my Mac slow",
                "Merge the scans",
            ]
            .map(|title| top_of(title, cx))
        };
        let [first, second, third, fourth] = tops(cx);
        let under = third
            .zip(second)
            .map(|(third, second)| third + third - second);
        let last = given.borrow_mut().0.pop().expect("the last");
        given.borrow_mut().0.insert(0, last);
        // From where each stood, in the frame its place changes.
        assert_eq!(tops(cx), [first, second, third, fourth]);
        after(Duration::from_secs(2), cx);
        assert_eq!(tops(cx), [second, third, under, first]);
        // Into the fold, never opened: it goes from where it stood, and those under it close up.
        let away = given.borrow_mut().0.remove(1);
        given.borrow_mut().1.insert(0, away);
        assert_eq!(tops(cx), [second, third, under, first]);
        after(Duration::from_secs(2), cx);
        assert_eq!(tops(cx), [None, second, third, first]);
        // Its fold opens with it, whole: none of what it holds comes in by itself.
        press("Archived 4", cx);
        after(Duration::from_secs(2), cx);
        assert!(top_of("port 6196", cx) > third);
    }
}
