//! `thread/Asides`: quick chats beside the coordinator's conversation, with its tools, kept off the board.
//!
//! [`AsidePill`] floats over the conversation's top edge and names the conversation open; it opens a search over every
//! conversation (by name or by what was said last; those left a week among them, cleared together there); while an
//! aside is open, the way back to the coordinator beside it; an open aside's ×, and + to start one. [`AsideMoves`] is an
//! open aside's move to the board, over its composer.
//!
//! The pill's chevron turns half over as the search opens and a new aside's name leans (`skewX`) on the web; the engine
//! draws no transform that rotates or skews, so here the chevron stays and the name stands upright. The search
//! keeps the row the keys are on in sight as they move on the web (`scrollIntoView`); here the list scrolls by the
//! wheel alone.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, Turning},
    motion::typed_title::typed_title,
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, Kbd, LiveDot,
        Popover, Pressable, Reveal, Revealed, over_page,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Focusable as _, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Subscription, Window,
    base::input::{Input, InputEditorStyle, InputEvent, InputState},
    canvas, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/Asides/Asides.module.css");

/// One quick chat.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Aside {
    pub id: SharedString,
    /// Its title; empty for one just started, whose heading says it is new until its first words name it.
    pub title: SharedString,
    /// The title an agent last gave it: while that is its title, a rename types itself in.
    pub by_agent: Option<SharedString>,
    /// What was said last, its first line: found by the search, and shown under its name there.
    pub said: Option<SharedString>,
    /// What was said in it, a passage each, the latest first: the search finds a conversation by any of them.
    pub words: Vec<SharedString>,
    /// How long ago it was last spoken in, as the search says it ("4m").
    pub ago: Option<SharedString>,
    /// Its agent is at it now.
    pub running: bool,
}

/// A stretch of a name or of what was said: the words that begin with what was typed are `hit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    pub hit: bool,
}

/// One row of the search.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// `None` for the coordinator's; `new` for the new aside at the foot.
    pub id: Option<String>,
    pub name: Vec<Part>,
    pub untitled: bool,
    pub running: bool,
    pub older: bool,
    pub ago: Option<String>,
    /// What was said that matched, where the name doesn't hold every word typed.
    pub said: Option<Vec<Part>>,
}

/// A row's key: the conversation it is of.
fn key_of(row: &Row) -> String {
    row.id.clone().unwrap_or_else(|| "coordinator".into())
}

/// The words of a text, as the span of each: letters and digits, joined by `'`, `’`, `.` or `-` between them.
fn words_of(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let alnum = |at: usize| chars.get(at).is_some_and(|(_, c)| c.is_alphanumeric());
    let mut spans = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if !alnum(at) {
            at += 1;
            continue;
        }
        let start = at;
        loop {
            while alnum(at) {
                at += 1;
            }
            let joins = chars
                .get(at)
                .is_some_and(|(_, c)| matches!(c, '\'' | '’' | '.' | '-'));
            if joins && alnum(at + 1) {
                at += 1;
            } else {
                break;
            }
        }
        let end = chars.get(at).map_or(text.len(), |(byte, _)| *byte);
        spans.push((chars[start].0, end));
    }
    spans
}

fn begins(word: &str, tokens: &[String]) -> bool {
    let word = word.to_lowercase();
    tokens.iter().any(|token| word.starts_with(token.as_str()))
}

fn holds(text: &str, token: &str) -> bool {
    let tokens = [token.to_owned()];
    words_of(text)
        .into_iter()
        .any(|(from, to)| begins(&text[from..to], &tokens))
}

/// A text in parts, the words that begin with one of the tokens marked.
pub fn parts_of(text: &str, tokens: &[String]) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut at = 0;
    for (from, to) in words_of(text) {
        if !begins(&text[from..to], tokens) {
            continue;
        }
        if from > at {
            parts.push(Part {
                text: text[at..from].into(),
                hit: false,
            });
        }
        parts.push(Part {
            text: text[from..to].into(),
            hit: true,
        });
        at = to;
    }
    if at < text.len() {
        parts.push(Part {
            text: text[at..].into(),
            hit: false,
        });
    }
    parts
}

/// A line from a few words before its first match, so the match is in sight.
fn around(line: &str, tokens: &[String]) -> Vec<Part> {
    let spans = words_of(line);
    let first = spans
        .iter()
        .position(|(from, to)| begins(&line[*from..*to], tokens));
    let from = match first {
        Some(first) if first > 4 => spans[first - 3].0,
        _ => 0,
    };
    match from > 0 {
        true => parts_of(&format!("…{}", &line[from..]), tokens),
        false => parts_of(line, tokens),
    }
}

/// Every conversation, as the search lists it: with nothing typed the coordinator's, the asides latest first, then
/// the older ones; with words typed, those whose name or last words hold every one, those by name first. The new
/// aside at the foot.
pub fn rows_of(
    asides: &[Aside],
    older: &[Aside],
    coordinator_words: &[SharedString],
    query: &str,
) -> Vec<Row> {
    let t = words().kit.thread.aside_pill;
    let tokens: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    struct One {
        id: Option<String>,
        title: String,
        said: Option<String>,
        words: Vec<String>,
        ago: Option<String>,
        running: bool,
        older: bool,
    }
    let from = |one: &Aside, older: bool| One {
        id: Some(one.id.to_string()),
        title: one.title.to_string(),
        said: one.said.as_ref().map(ToString::to_string),
        words: one.words.iter().map(ToString::to_string).collect(),
        ago: one.ago.as_ref().map(ToString::to_string),
        running: one.running,
        older,
    };
    let mut everyone = vec![One {
        id: None,
        title: t.coordinator.into(),
        said: coordinator_words.first().map(ToString::to_string),
        words: coordinator_words.iter().map(ToString::to_string).collect(),
        ago: None,
        running: false,
        older: false,
    }];
    everyone.extend(asides.iter().map(|one| from(one, false)));
    everyone.extend(older.iter().map(|one| from(one, true)));
    let mut found: Vec<(Row, bool)> = Vec::new();
    for one in everyone {
        let name = if one.title.is_empty() {
            t.new_aside.to_owned()
        } else {
            one.title.clone()
        };
        let missing: Vec<&String> = tokens.iter().filter(|token| !holds(&name, token)).collect();
        // What was said in it, the last line first, then the passages the window holds.
        let passages: Vec<&String> = one.said.iter().chain(one.words.iter()).collect();
        if missing
            .iter()
            .any(|token| !passages.iter().any(|passage| holds(passage, token)))
        {
            continue;
        }
        let line = match missing.is_empty() {
            true => None,
            false => passages
                .iter()
                .find(|passage| missing.iter().any(|token| holds(passage, token))),
        };
        let said = line.map(|line| around(line, &tokens));
        found.push((
            Row {
                id: one.id,
                name: parts_of(&name, &tokens),
                untitled: one.title.is_empty(),
                running: one.running,
                older: one.older,
                ago: one.ago,
                said,
            },
            missing.is_empty(),
        ));
    }
    if !tokens.is_empty() {
        // Those by name first, each group in its order.
        found.sort_by_key(|(_, by_name)| !*by_name);
    }
    let mut rows: Vec<Row> = found.into_iter().map(|(row, _)| row).collect();
    rows.push(Row {
        id: Some("new".into()),
        name: vec![Part {
            text: t.add.into(),
            hit: false,
        }],
        untitled: false,
        running: false,
        older: false,
        ago: None,
        said: None,
    });
    rows
}

type MakeMark = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnPick = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type OnClear = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type OnClearOlder = Rc<dyn Fn(Vec<SharedString>, &mut Window, &mut App)>;
type OnText = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type OnShown = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Who the conversation is with, floating over its top edge.
#[derive(IntoElement)]
pub struct AsidePill {
    id: ElementId,
    mark: MakeMark,
    asides: Vec<Aside>,
    older: Vec<Aside>,
    current: Option<SharedString>,
    on_pick: OnPick,
    on_new: Then,
    on_clear: Option<OnClear>,
    on_clear_older: Option<OnClearOlder>,
    coordinator_words: Vec<SharedString>,
    new_kbd: Option<SharedString>,
    search_kbd: Option<SharedString>,
    searching: Option<bool>,
    on_searching_change: Option<OnShown>,
    on_search: Option<OnText>,
    placed: Option<Placed>,
    style: StyleRefinement,
}

/// Where a part was last drawn, for who asks.
type Placed = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The open aside's name as its pill had it, for a copy of it to go elsewhere: as wide and as high as its room.
#[derive(IntoElement)]
pub struct AsideGhost {
    aside: Aside,
}

impl AsideGhost {
    pub fn new(aside: Aside) -> AsideGhost {
        AsideGhost { aside }
    }
}

impl RenderOnce for AsideGhost {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `.ghost`, over its own look (the renderer's Asides.module.css).
        el(&STYLES, "heading")
            .attr("aria-hidden", "true")
            .style("width", "100%")
            .style("max-width", "none")
            .style("background", "var(--n-0)")
            .style("box-shadow", "0 12px 30px rgb(0 0 0 / 0.2)")
            .child(el(&STYLES, "name").tag("span").text(self.aside.title))
            .child(
                el(&STYLES, "chev")
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(12.)),
            )
    }
}

impl AsidePill {
    /// Where its name is drawn, told each time it is.
    pub fn placed(mut self, placed: Rc<Cell<Option<Bounds<Pixels>>>>) -> AsidePill {
        self.placed = Some(placed);
        self
    }

    /// The coordinator's mark (made as often as it is drawn), the asides, the latest first, the one open by its id
    /// (`None` for the coordinator's conversation), and what picks one and starts one.
    pub fn new(
        id: impl Into<ElementId>,
        mark: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        asides: Vec<Aside>,
        current: Option<SharedString>,
        on_pick: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
        on_new: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AsidePill {
        AsidePill {
            id: id.into(),
            mark: Rc::new(mark),
            asides,
            older: Vec::new(),
            current,
            on_pick: Rc::new(on_pick),
            on_new: Rc::new(on_new),
            on_clear: None,
            on_clear_older: None,
            coordinator_words: Vec::new(),
            new_kbd: None,
            search_kbd: None,
            searching: None,
            on_searching_change: None,
            on_search: None,
            placed: None,
            style: StyleRefinement::default(),
        }
    }

    /// Those left untouched for a week: in the search, under their own heading.
    pub fn older(mut self, older: Vec<Aside>) -> AsidePill {
        self.older = older;
        self
    }

    /// Clears one, by its ×, or Delete on its name: it leaves at once. Without it, there is no ×.
    pub fn on_clear(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AsidePill {
        self.on_clear = Some(Rc::new(on));
        self
    }

    /// Settles the older ones together, from the search. Without it, they can only be opened.
    pub fn on_clear_older(
        mut self,
        on: impl Fn(Vec<SharedString>, &mut Window, &mut App) + 'static,
    ) -> AsidePill {
        self.on_clear_older = Some(Rc::new(on));
        self
    }

    /// What was said in the coordinator's conversation, a passage each, the latest first.
    pub fn coordinator_words(mut self, words: Vec<SharedString>) -> AsidePill {
        self.coordinator_words = words;
        self
    }

    /// The keys that start one, as +'s tooltip says them.
    pub fn new_kbd(mut self, keys: impl Into<SharedString>) -> AsidePill {
        self.new_kbd = Some(keys.into());
        self
    }

    /// The keys that open the search, as it says them.
    pub fn search_kbd(mut self, keys: impl Into<SharedString>) -> AsidePill {
        self.search_kbd = Some(keys.into());
        self
    }

    /// The search over every conversation is open; without it, the pill opens and shuts it on its own.
    pub fn searching(mut self, searching: bool) -> AsidePill {
        self.searching = Some(searching);
        self
    }

    pub fn on_searching_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> AsidePill {
        self.on_searching_change = Some(Rc::new(on));
        self
    }

    pub fn on_search(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AsidePill {
        self.on_search = Some(Rc::new(on));
        self
    }
}

impl Styled for AsidePill {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the pill keeps: whether its search is open, where nothing outside says, and how many times it has opened.
#[derive(Default)]
struct Kept {
    own: bool,
}

impl RenderOnce for AsidePill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for AsidePill {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.aside_pill;
        let id = self.id.clone();
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let own = kept.read(cx).own;
        let shown = self.searching.unwrap_or(own);
        let controlled = self.searching.is_some();
        let set_shown: OnShown = {
            let (kept, on_search, on_change) = (
                kept.downgrade(),
                self.on_search.clone(),
                self.on_searching_change.clone(),
            );
            Rc::new(move |next, window, cx| {
                if let Some(kept) = kept.upgrade() {
                    kept.update(cx, |kept, _| {
                        if !controlled {
                            kept.own = next;
                        }
                    });
                }
                if !next && let Some(on) = &on_search {
                    on(SharedString::default(), window, cx);
                }
                if let Some(on) = &on_change {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };
        let open: Option<Aside> = self
            .asides
            .iter()
            .chain(self.older.iter())
            .find(|one| Some(&one.id) == self.current.as_ref())
            .cloned();
        let name: SharedString = match &open {
            None => t.coordinator.into(),
            Some(open) if open.title.is_empty() => t.new_aside.into(),
            Some(open) => open.title.clone(),
        };
        let count = self.asides.len() + self.older.len();
        // At work, and not the one open: a dot in the count.
        let at_work = self
            .asides
            .iter()
            .chain(self.older.iter())
            .any(|one| one.running && Some(&one.id) != self.current.as_ref());

        let heading = Heading {
            id: (id.clone(), "heading").into(),
            open: open.clone(),
            name: name.clone(),
            mark: self.mark.clone(),
            count,
            at_work,
            on_clear: self.on_clear.clone(),
            expanded: shown,
            placed: self.placed.clone(),
        };
        let search = Search {
            id: (id.clone(), "search").into(),
            mark: self.mark.clone(),
            asides: self.asides.clone(),
            older: self.older.clone(),
            current: self.current.clone(),
            coordinator_words: self.coordinator_words.clone(),
            kbd: self.search_kbd.clone(),
            on_clear_older: self.on_clear_older.clone(),
            on_search: self.on_search.clone(),
            on_choose: {
                let (set_shown, on_pick, on_new) =
                    (set_shown.clone(), self.on_pick.clone(), self.on_new.clone());
                Rc::new(move |chosen: Option<String>, window, cx| {
                    set_shown(false, window, cx);
                    match chosen.as_deref() {
                        Some("new") => on_new(window, cx),
                        Some(chosen) => on_pick(Some(chosen.to_owned().into()), window, cx),
                        None => on_pick(None, window, cx),
                    }
                })
            },
        };
        let pop = Popover::new((id.clone(), "pop"), heading, t.search)
            .width(360.)
            .padded(false)
            .open(shown)
            .on_open_change({
                let set_shown = set_shown.clone();
                move |next, window, cx| set_shown(next, window, cx)
            })
            .child(search);

        let mut tabs = el(&STYLES, "tabs")
            .on(div()
                .id((id.clone(), "tabs"))
                .role(Role::TabList)
                .aria_label(t.label))
            .observed()
            // The strip floats over the conversation, so what passes under its buttons isn't pointed at with them.
            .element(over_page(pop));
        if open.is_some() {
            let on_pick = self.on_pick.clone();
            let back_id: ElementId = (id.clone(), "back").into();
            tabs = tabs.element(over_page(lazy(move |window, cx| {
                let t = words().kit.thread.aside_pill;
                let forced = forced::take(Kind::new("button"));
                let mut pressable = Pressable::new(back_id.clone(), t.coordinator.into(), forced);
                pressable.on_click = Some(Rc::new(move |_, window, cx| on_pick(None, window, cx)));
                let (root, pointer) = pressable.build(window, cx);
                el(&STYLES, "back")
                    .tag("button")
                    .id(back_id.clone())
                    .pointer(pointer)
                    .on(root.role(Role::Tab).aria_selected(false))
                    .observed()
                    .glyph(Icon::new(IconName::ChevronL).size(12.))
                    .text(t.coordinator)
            })));
        }
        let mut strip = el(&STYLES, "strip")
            .attr("data-conversation-bar", "true")
            .refine(&self.style)
            .child(tabs);
        if let (Some(open), Some(on_clear)) = (&open, self.on_clear.clone()) {
            let which = open.id.clone();
            strip = strip.element(over_page(
                IconButton::new((id.clone(), "clear"), IconName::Close, t.clear_one(&name))
                    .dressed(|button| button.class(&STYLES, "float"))
                    .size(IconButtonSize::Small)
                    .on_click(move |_, window, cx| on_clear(which.clone(), window, cx)),
            ));
        }
        let on_new = self.on_new.clone();
        let mut add = IconButton::new((id.clone(), "add"), IconName::Plus, t.add)
            .size(IconButtonSize::Small)
            .dressed(|button| button.class(&STYLES, "float"))
            .tooltip_align(Align::End)
            .on_click(move |_, window, cx| on_new(window, cx));
        if let Some(keys) = self.new_kbd.clone() {
            add = add.kbd(keys);
        }
        strip.element(over_page(add))
    }
}

/// The open conversation's name on the pill: it opens the search.
struct Heading {
    id: ElementId,
    open: Option<Aside>,
    name: SharedString,
    mark: MakeMark,
    count: usize,
    at_work: bool,
    on_clear: Option<OnClear>,
    expanded: bool,
    placed: Option<Placed>,
}

impl althar_kit::primitives::Opener for Heading {
    fn opening(self, opening: althar_kit::primitives::Opening) -> (AnyElement, bool) {
        (
            HeadingButton {
                heading: self,
                focus: opening.focus,
            }
            .into_any_element(),
            true,
        )
    }
}

#[derive(IntoElement)]
struct HeadingButton {
    heading: Heading,
    focus: gpui_kit::FocusHandle,
}

impl RenderOnce for HeadingButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.aside_pill;
        let Heading {
            id,
            open,
            name,
            mark,
            count,
            at_work,
            on_clear,
            expanded,
            placed,
        } = self.heading;
        let forced = forced::take(Kind::new("button"));
        let mut pressable = Pressable::new(id.clone(), name.clone(), forced);
        pressable.focus = Some(self.focus);
        pressable.expanded = Some(expanded);
        let (root, pointer) = pressable.build(window, cx);
        // Delete or Backspace on the name clears the open aside.
        let root = match (&open, on_clear) {
            (Some(open), Some(on_clear)) => {
                let which = open.id.clone();
                root.on_key_down(move |event, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
                        on_clear(which.clone(), window, cx);
                        cx.stop_propagation();
                    }
                })
            }
            _ => root,
        };
        let new = open.as_ref().is_some_and(|open| open.title.is_empty());
        let mut heading = el(&STYLES, "heading")
            .tag("button")
            .id(id.clone())
            .pointer(pointer)
            .attr("aria-expanded", if expanded { "true" } else { "false" })
            .on(root.role(Role::Tab).aria_selected(true))
            .finish(|host| {
                host.aria(Aria {
                    has_popup: Some(HasPopup::Listbox),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        if let Some(open) = &open {
            heading = heading.attr("data-aside", open.id.clone());
        }
        if new {
            heading = heading.attr("data-new", "true");
        }
        if let Some(placed) = placed {
            heading = heading.element(
                canvas(
                    move |bounds, _, _| placed.set(Some(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        match &open {
            None => heading = heading.element(mark(window, cx)),
            Some(open) if open.running => {
                heading = heading.element(LiveDot::new((id.clone(), "dot")).pulse(true));
            }
            Some(_) => {}
        }
        let shown: SharedString = match &open {
            Some(open) if !open.title.is_empty() => typed_title(
                (id.clone(), "title"),
                &name,
                open.by_agent.as_deref(),
                window,
                cx,
            ),
            _ => name,
        };
        heading = heading
            .child(el(&STYLES, "name").tag("span").text(shown))
            .child(
                el(&STYLES, "chev").tag("svg").styling(
                    Turning::over((id.clone(), "chev"), 12.)
                        .eased(althar_tokens::FAST, althar_tokens::EASE)
                        .named("chev")
                        .turned(expanded),
                ),
            );
        if count > 0 {
            let mut badge = el(&STYLES, "count")
                .tag("span")
                .attr("title", t.count(count as f64))
                .attr("aria-hidden", "true");
            if at_work {
                badge = badge.element(LiveDot::new((id.clone(), "count-dot")).pulse(true));
            }
            heading = heading.child(badge.text(count.to_string()));
        }
        heading
    }
}

/// What the search keeps: the row the keys are on, by the conversation it is of, and the field's changes it hears.
#[derive(Default)]
struct Searching {
    active: Option<String>,
    /// The row the list was last scrolled to, or the pointer chose (which is in sight already).
    scrolled: Option<String>,
    reveal: Reveal,
    subscription: Option<Subscription>,
}

type OnChoose = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

/// The finder's field and rows at a menu's size: ↑ ↓ move, Enter opens, Escape shuts (the popover's own).
#[derive(IntoElement)]
struct Search {
    id: ElementId,
    mark: MakeMark,
    asides: Vec<Aside>,
    older: Vec<Aside>,
    current: Option<SharedString>,
    coordinator_words: Vec<SharedString>,
    kbd: Option<SharedString>,
    on_clear_older: Option<OnClearOlder>,
    on_search: Option<OnText>,
    on_choose: OnChoose,
}

/// The same as a class-bearing span: `.rowName` and `.said` hold them.
fn holding(class: &'static str, parts: &[Part]) -> El {
    parts
        .iter()
        .fold(el(&STYLES, class).tag("span"), |span, part| {
            match part.hit {
                true => span.child(el(&STYLES, "hit").tag("mark").text(part.text.clone())),
                false => span.text(part.text.clone()),
            }
        })
}

impl RenderOnce for Search {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.aside_pill;
        let id = self.id.clone();
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Searching::default());
        // Its own, so what was typed goes once the list has closed and gone, as the web's does with its field.
        let field = window.use_keyed_state((id.clone(), "field"), cx, |window, cx| {
            InputState::new(window, cx).placeholder(t.search)
        });
        let theme = cx.theme().tokens;
        field.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: althar_kit::theme::colour(theme.t_1),
                muted_foreground: althar_kit::theme::colour(theme.t_3),
                caret: althar_kit::theme::colour(theme.t_1),
                selection: althar_kit::theme::colour(theme.selection),
                ..InputEditorStyle::default()
            })
        });
        if kept.read(cx).subscription.is_none() {
            let (kept_weak, on_search) = (kept.downgrade(), self.on_search.clone());
            let subscription = window.subscribe(&field, cx, move |input, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(kept) = kept_weak.upgrade() {
                        kept.update(cx, |kept, _| kept.active = None);
                    }
                    if let Some(on) = &on_search {
                        on(input.read(cx).value(), window, cx);
                    }
                    window.refresh();
                }
            });
            kept.update(cx, |kept, _| kept.subscription = Some(subscription));
        }
        let query = field.read(cx).value().to_string();
        let rows = rows_of(&self.asides, &self.older, &self.coordinator_words, &query);
        let typed = !query.trim().is_empty();
        // With nothing typed, the keys start on the conversation open; with words, on what they found first.
        let current = self.current.as_ref().map(ToString::to_string);
        let here = rows.iter().position(|row| row.id == current);
        let held = kept
            .read(cx)
            .active
            .as_ref()
            .and_then(|active| rows.iter().position(|row| &key_of(row) == active));
        let at = match (held, here) {
            (Some(held), _) => held,
            (None, Some(here)) if !typed => here,
            _ => 0,
        };

        // The row the keys are on is always in sight: as the search opens on a conversation far down the list, as
        // words filter it, and as the arrows move. Not for a row the pointer chose, which is under it already.
        let at_key = rows.get(at).map(key_of);
        let reveal = kept.read(cx).reveal.clone();
        if kept.read(cx).scrolled != at_key {
            reveal.ask();
            kept.update(cx, |kept, _| kept.scrolled = at_key.clone());
        }
        let move_to = {
            let (kept, keys) = (
                kept.downgrade(),
                rows.iter().map(key_of).collect::<Vec<_>>(),
            );
            Rc::new(move |to: usize, window: &mut Window, cx: &mut App| {
                if let (Some(kept), Some(key)) = (kept.upgrade(), keys.get(to)) {
                    kept.update(cx, |kept, _| {
                        kept.active = Some(key.clone());
                        kept.scrolled = None;
                    });
                    window.refresh();
                }
            })
        };
        let choose_ids: Vec<Option<String>> = rows.iter().map(|row| row.id.clone()).collect();
        let last = rows.len().saturating_sub(1);

        let mut line = el(&STYLES, "field")
            .glyph(Icon::new(IconName::Search).size(14.))
            .child(
                El::new()
                    .tag("input")
                    // Which row the keys are on.
                    .attr(
                        "aria-activedescendant",
                        at_key
                            .as_ref()
                            .map(|key| row_id(&id, key))
                            .unwrap_or_default(),
                    )
                    .on(div()
                        .id((id.clone(), "input"))
                        .track_focus(&field.read(cx).focus_handle(cx))
                        .role(Role::ComboBox)
                        .aria_label(t.search)
                        .aria_expanded(true)
                        .when(!query.is_empty(), |input| input.aria_value(query.clone()))
                        .on_key_down({
                            let (move_to, on_choose, ids) =
                                (move_to.clone(), self.on_choose.clone(), choose_ids.clone());
                            move |event, window, cx| match event.keystroke.key.as_str() {
                                "down" => {
                                    move_to((at + 1).min(last), window, cx);
                                    cx.stop_propagation();
                                }
                                "up" => {
                                    move_to(at.saturating_sub(1), window, cx);
                                    cx.stop_propagation();
                                }
                                "enter" => {
                                    if let Some(chosen) = ids.get(at) {
                                        on_choose(chosen.clone(), window, cx);
                                    }
                                    cx.stop_propagation();
                                }
                                _ => {}
                            }
                        }))
                    .finish(|field| {
                        field
                            .aria(Aria {
                                has_popup: Some(HasPopup::Listbox),
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                    })
                    .element(Input::new(&field)),
            );
        if let Some(kbd) = self.kbd.clone() {
            line = line.element(Kbd::new(kbd));
        }

        let mut list = el(&STYLES, "list")
            .on(div()
                .id((id.clone(), "list"))
                .role(Role::ListBox)
                .aria_label(t.label)
                .track_scroll(reveal.scroll()))
            .observed();
        for (index, row) in rows.iter().enumerate() {
            let key = key_of(row);
            if !typed && row.older && index > 0 && !rows[index - 1].older {
                let count = self.older.len();
                let mut group =
                    el(&STYLES, "group").child(El::new().tag("span").text(t.older(count as f64)));
                if let Some(on) = self.on_clear_older.clone() {
                    let (ids, group_id): (Vec<SharedString>, ElementId) = (
                        self.older.iter().map(|one| one.id.clone()).collect(),
                        (id.clone(), "clear-older").into(),
                    );
                    let label = SharedString::from(t.clear_older(count as f64));
                    group = group.element(lazy(move |window, cx| {
                        let forced = forced::take(Kind::new("button"));
                        let mut pressable = Pressable::new(group_id.clone(), label.clone(), forced);
                        pressable.on_click =
                            Some(Rc::new(move |_, window, cx| on(ids.clone(), window, cx)));
                        let (root, pointer) = pressable.build(window, cx);
                        El::new()
                            .tag("button")
                            .id(group_id.clone())
                            .pointer(pointer)
                            .on(root)
                            .observed()
                            .text(label.clone())
                    }));
                }
                list = list.child(group);
            }
            if row.id.as_deref() == Some("new") {
                if typed && index == 0 {
                    list = list.child(
                        el(&STYLES, "none")
                            .tag("p")
                            .text(t.none_found(query.trim())),
                    );
                }
                list = list.child(el(&STYLES, "rule").attr("aria-hidden", "true"));
            }
            let lead = match (&row.id, row.running) {
                (None, _) => Some((self.mark)(window, cx)),
                (Some(new), _) if new == "new" => {
                    Some(Icon::new(IconName::Plus).size(13.).into_any_element())
                }
                (Some(_), true) => Some(
                    LiveDot::new((id.clone(), format!("dot-{key}")))
                        .pulse(true)
                        .into_any_element(),
                ),
                _ => None,
            };
            let is_current = row.id == current;
            let (choose, on_move) = (
                {
                    let (on_choose, chosen) = (self.on_choose.clone(), row.id.clone());
                    move |window: &mut Window, cx: &mut App| on_choose(chosen.clone(), window, cx)
                },
                {
                    let (kept, key) = (kept.downgrade(), key.clone());
                    move |window: &mut Window, cx: &mut App| {
                        if index != at
                            && let Some(kept) = kept.upgrade()
                        {
                            kept.update(cx, |kept, _| {
                                kept.active = Some(key.clone());
                                kept.scrolled = Some(key.clone());
                            });
                            window.refresh();
                        }
                    }
                },
            );
            let mut text = el(&STYLES, "text").child({
                let mut name = holding("rowName", &row.name);
                if row.untitled {
                    name = name.attr("data-new", "true");
                }
                name
            });
            if let Some(said) = &row.said {
                text = text.child(holding("said", said));
            }
            let mut one = el(&STYLES, "row")
                .attr("id", row_id(&id, &key))
                .attr("aria-selected", if index == at { "true" } else { "false" })
                .on(div()
                    .id((id.clone(), format!("row-{key}")))
                    .role(Role::ListBoxOption)
                    .aria_label(row_name(row))
                    .aria_selected(index == at)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_move(move |_, window, cx| on_move(window, cx))
                    .on_click(move |_, window, cx| choose(window, cx)))
                .finish(move |row| {
                    row.aria(Aria {
                        active: index == at,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                });
            if is_current {
                one = one.attr("data-current", "true");
            }
            one = one
                .child(with(el(&STYLES, "lead").tag("span"), lead))
                .child(text);
            if let Some(ago) = &row.ago {
                one = one.child(el(&STYLES, "ago").tag("span").text(ago.clone()));
            }
            one = one.child(with(
                el(&STYLES, "check").tag("span"),
                is_current.then(|| Icon::new(IconName::Check).size(12.).into_any_element()),
            ));
            list = list.element(Revealed::new(one, index == at, &reveal));
        }
        div().flex().flex_col().child(line).child(list)
    }
}

/// `el` holding `element`, where there is one.
fn with(el: El, element: Option<AnyElement>) -> El {
    match element {
        Some(element) => el.element(element),
        None => el,
    }
}

/// A row's id, which the field names it by.
fn row_id(id: &ElementId, key: &str) -> SharedString {
    format!("{id}-{key}").into()
}

/// A row's name as the web gives it: what its blocks hold, a space between them.
fn row_name(row: &Row) -> SharedString {
    let text = |parts: &[Part]| {
        parts
            .iter()
            .map(|part| part.text.as_str())
            .collect::<String>()
    };
    let mut blocks = vec![text(&row.name)];
    if let Some(said) = &row.said {
        blocks.push(text(said));
    }
    if let Some(ago) = &row.ago {
        blocks.push(ago.clone());
    }
    blocks.join(" ").into()
}

/// An open aside's move to the board, over its composer.
#[derive(IntoElement)]
pub struct AsideMoves {
    id: ElementId,
    on_make_task: Then,
    note: Option<SharedString>,
    style: StyleRefinement,
}

impl AsideMoves {
    /// Moves it to the board, as work: it leaves the asides at once.
    pub fn new(
        id: impl Into<ElementId>,
        on_make_task: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AsideMoves {
        AsideMoves {
            id: id.into(),
            on_make_task: Rc::new(on_make_task),
            note: None,
            style: StyleRefinement::default(),
        }
    }

    /// A quiet word at the end: when it was asked, or what it quotes.
    pub fn note(mut self, note: impl Into<SharedString>) -> AsideMoves {
        self.note = Some(note.into());
        self
    }
}

impl Styled for AsideMoves {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AsideMoves {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for AsideMoves {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.aside_moves;
        let on = self.on_make_task.clone();
        let mut moves = el(&STYLES, "moves").refine(&self.style).element(
            Button::new((self.id.clone(), "make-task"), t.make_task)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Quiet)
                .icon(IconName::Work)
                .on_click(move |_, window, cx| on(window, cx)),
        );
        if let Some(note) = self.note {
            moves = moves.child(el(&STYLES, "note").tag("span").text(note));
        }
        moves
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(query: &str) -> Vec<String> {
        query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    fn aside(id: &str, title: &str, said: Option<&str>, words: &[&str]) -> Aside {
        Aside {
            id: id.into(),
            title: title.into(),
            said: said.map(Into::into),
            words: words.iter().map(|word| (*word).into()).collect(),
            ..Aside::default()
        }
    }

    #[test]
    fn words_join_across_marks_between_letters() {
        let text = "payments/client.ts isn't a file-name";
        let found: Vec<&str> = words_of(text)
            .into_iter()
            .map(|(from, to)| &text[from..to])
            .collect();
        assert_eq!(found, ["payments", "client.ts", "isn't", "a", "file-name"]);
    }

    #[test]
    fn the_words_that_begin_with_what_was_typed_are_marked() {
        let parts = parts_of("Stripe API version", &tokens("ver"));
        assert_eq!(
            parts,
            [
                Part {
                    text: "Stripe API ".into(),
                    hit: false
                },
                Part {
                    text: "version".into(),
                    hit: true
                },
            ]
        );
    }

    #[test]
    fn a_match_far_in_is_brought_into_sight() {
        let line = "one two three four five six seven eight webhook nine";
        let parts = around(line, &tokens("webhook"));
        assert!(parts[0].text.starts_with("…"));
        assert!(parts.iter().any(|part| part.hit && part.text == "webhook"));
    }

    #[test]
    fn with_nothing_typed_every_conversation_is_listed_with_a_new_aside_at_the_foot() {
        let rows = rows_of(
            &[aside("a1", "One", None, &[])],
            &[aside("a2", "Two", None, &[])],
            &[],
            "",
        );
        let ids: Vec<_> = rows.iter().map(|row| row.id.as_deref()).collect();
        assert_eq!(ids, [None, Some("a1"), Some("a2"), Some("new")]);
        assert!(rows[2].older && !rows[1].older);
    }

    #[test]
    fn words_typed_find_by_name_first_then_by_what_was_said() {
        let asides = [
            aside(
                "a1",
                "Stripe API version",
                Some("Done."),
                &["Which webhook handlers?"],
            ),
            aside("a2", "Is the webhook signature checked twice?", None, &[]),
            aside("a3", "Refunds", Some("Refund ledger"), &[]),
        ];
        let rows = rows_of(&asides, &[], &[], "webhook");
        let ids: Vec<_> = rows.iter().map(|row| row.id.as_deref()).collect();
        assert_eq!(ids, [Some("a2"), Some("a1"), Some("new")]);
        assert!(rows[0].said.is_none());
        assert!(rows[1].said.is_some());
    }

    #[test]
    fn the_coordinator_is_found_by_what_was_said_in_it() {
        let said: Vec<SharedString> = vec!["the nightly reconcile".into()];
        let rows = rows_of(&[], &[], &said, "reconcile");
        assert_eq!(rows[0].id, None);
        assert!(rows[0].said.is_some());
    }

    /// The strip floats over the conversation: pointed at one of its buttons, what passes under it isn't.
    #[test]
    fn the_strip_keeps_the_pointer_from_what_is_under_it() {
        use crate::harness::{app, frame, nodes, open};
        use gpui_kit::px;
        let under = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let under = under.clone();
            move |_, _| {
                let under = under.clone();
                let turn = div()
                    .id("turn")
                    .absolute()
                    .inset_0()
                    .on_hover(move |on, _, _| under.set(*on));
                let pill = AsidePill::new(
                    "asides",
                    |_, _| div().into_any_element(),
                    vec![aside("a", "Stripe API version", None, &[])],
                    Some("a".into()),
                    |_, _, _| {},
                    |_, _| {},
                );
                div()
                    .relative()
                    .w(px(600.))
                    .h(px(200.))
                    .child(turn)
                    .child(pill)
                    .into_any_element()
            }
        });
        frame(cx);
        let none = gpui_kit::Modifiers::none();
        let below = gpui_kit::point(px(300.), px(150.));
        let buttons: Vec<_> = (nodes(cx).into_iter())
            .filter(|node| matches!(node.node.role(), Role::Tab | Role::Button))
            .map(|node| node.bounds.center())
            .collect();
        assert_eq!(buttons.len(), 3, "the name, the way back and +");
        for button in buttons {
            cx.simulate_mouse_move(below, None, none);
            assert!(under.get());
            cx.simulate_mouse_move(button, None, none);
            assert!(!under.get(), "{button:?}");
        }
        // Its name still opens the search, though nothing round it is pointed at.
        let name = (nodes(cx).into_iter())
            .find(|node| {
                node.node.role() == Role::Tab && node.node.label() == Some("Stripe API version")
            })
            .expect("the name");
        cx.simulate_click(name.bounds.center(), none);
        frame(cx);
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::ListBox)
        );
    }
}
