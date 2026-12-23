//! `thread/SelectedWords`: words an agent said, selected in a conversation (`wordsSelected`): what can be done with
//! them, in a small sheet over them that grows from them. Quote, where the conversation has a composer to put them
//! in, and Ask in an aside, in the coordinator's. Pressed, the selection goes, and what was done with them shows where
//! it was done. Q quotes them from the keyboard.
//!
//! What is selected is the kit's ([`althar_kit::text::Selection`]), whose page [`selected`] reads as `selected.ts` reads
//! the browser's: [`Dom`] and [`Range`] stand for the part of the document it is read from, and [`words_selected`]
//! reads them (Markdown a reply can quote: a message's words only, blocks a blank line apart, code fenced, lists and
//! tables a line per item, cut to [`SELECTED_LENGTH`]). [`place`] is where the sheet stands over the words
//! (`sightOf`'s result against the words' own box) and [`quotes`] is whether a key quotes them.
//!
//! What the host gives it: the conversation drawn in [`althar_kit::text::selectable`], the box of what is selected
//! ([`althar_kit::text::Selection::bounds`]) and what shows of the conversation around it, as a [`Rect`] and a
//! [`Sight`]; and the keys, where a thread has the focus. The sheet is [`SelectedWords`], drawn at the point
//! [`place`] gives. A press on it must keep the selection, as the web's `preventDefault` does:
//! `window.prevent_default()` as it is pressed down.
//!
//! The sheet's `grow` animation (a scale from `--scale-pop` and a fade, over `--enter`) and its `fixed` place over
//! the window are the module's; `transform: translate(-50%, calc(-100% - 8px))` is a share of the sheet's own size
//! plus px, which the engine reads as its share alone, so it is drawn at the point as [`SelectedWords::at`] says it.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::IconName,
    primitives::{Button, ButtonSize, ButtonVariant},
    text::{Selection, selection::Said},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString, Window, div,
};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/SelectedWords/SelectedWords.module.css");

/// The key that quotes the words selected, while nothing is being typed: the same on every system.
pub const QUOTE_KEY: char = 'q';

/// How far under the top of what shows of the conversation the buttons stay, where the words selected start above it.
pub const ROOM: f32 = 40.;

/// How much of what is selected is kept: past it, the words are cut, with an ellipsis.
pub const SELECTED_LENGTH: usize = 600;

/// A box on the screen, in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// What shows of the conversation around the words, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub top: f32,
    pub bottom: f32,
}

impl Sight {
    /// What shows of a conversation `own` is the box of, inside each box that scrolls the words (`scrollers`, the
    /// nearest first). A conversation with no height of its own shows the window's (`window_height`).
    pub fn of(own: Rect, scrollers: &[Rect], window_height: f32) -> Sight {
        let (mut top, mut bottom) = if own.height > 0. {
            (own.top, own.bottom())
        } else {
            (0., window_height)
        };
        for rect in scrollers {
            top = top.max(rect.top);
            bottom = bottom.min(rect.bottom());
        }
        Sight { top, bottom }
    }
}

/// Where the sheet stands over the words `rect` is the box of: centred on them, under the top of what shows of the
/// conversation while they start above it; nowhere once they are out of sight.
pub fn place(rect: Rect, sight: Sight) -> Option<(f32, f32)> {
    if rect.bottom() < sight.top || rect.top > sight.bottom {
        return None;
    }
    Some((rect.left + rect.width / 2., rect.top.max(sight.top + ROOM)))
}

/// What a key press is, as far as quoting goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Press<'a> {
    pub key: &'a str,
    pub repeat: bool,
    pub default_prevented: bool,
    pub meta: bool,
    pub control: bool,
    pub alt: bool,
    pub composing: bool,
    /// The person is typing: in a field or anything written in, or a dialog or menu is open.
    pub typing: bool,
}

/// Whether a key quotes the words selected: Q, while nothing is being typed, with no modifier, not held.
pub fn quotes(press: Press) -> bool {
    press.key.to_lowercase() == QUOTE_KEY.to_string()
        && !press.repeat
        && !press.default_prevented
        && !press.meta
        && !press.control
        && !press.alt
        && !press.composing
        && !press.typing
}

/// The words selected, in the document they are read from: an arena of nodes, in document order.
#[derive(Clone, Debug, Default)]
pub struct Dom {
    nodes: Vec<Node>,
    leaves: usize,
}

#[derive(Clone, Debug)]
struct Node {
    parent: Option<usize>,
    children: Vec<usize>,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    Text { text: String, leaf: usize },
    Element(Element),
}

/// An element of the thread, as far as quoting reads it.
#[derive(Clone, Debug, Default)]
pub struct Element {
    /// Its tag, upper case: `P`, `LI`, `PRE`.
    pub tag: String,
    /// Said to no one, or only to a screen reader (`aria-hidden`, or visually hidden).
    pub unread: bool,
    /// Folded away: kept on the page as it folded (`inert`, `hidden`).
    pub folded: bool,
    /// An agent's turn (`[data-turn]`).
    pub turn: bool,
    /// What it said in a turn: a message (`[data-thread-preview]`).
    pub message: bool,
    /// An ordered list's first number (`start`).
    pub start: Option<f64>,
}

impl Element {
    pub fn new(tag: &str) -> Element {
        Element {
            tag: tag.to_uppercase(),
            ..Element::default()
        }
    }

    pub fn turn(mut self) -> Element {
        self.turn = true;
        self
    }

    pub fn message(mut self) -> Element {
        self.message = true;
        self
    }

    pub fn folded(mut self) -> Element {
        self.folded = true;
        self
    }

    pub fn unread(mut self) -> Element {
        self.unread = true;
        self
    }

    pub fn start(mut self, start: f64) -> Element {
        self.start = Some(start);
        self
    }
}

impl Dom {
    /// A document with a root element, the conversation: its id is 0.
    pub fn new(root: Element) -> Dom {
        Dom {
            nodes: vec![Node {
                parent: None,
                children: Vec::new(),
                kind: Kind::Element(root),
            }],
            leaves: 0,
        }
    }

    /// The conversation's own element.
    pub const ROOT: usize = 0;

    /// An element under `parent`, which must be made in document order.
    pub fn element(&mut self, parent: usize, element: Element) -> usize {
        self.push(parent, Kind::Element(element))
    }

    /// Words under `parent`.
    pub fn text(&mut self, parent: usize, text: &str) -> usize {
        let leaf = self.leaves;
        self.leaves += 1;
        self.push(
            parent,
            Kind::Text {
                text: text.to_owned(),
                leaf,
            },
        )
    }

    fn push(&mut self, parent: usize, kind: Kind) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            parent: Some(parent),
            children: Vec::new(),
            kind,
        });
        self.nodes[parent].children.push(id);
        id
    }

    fn element_of(&self, id: usize) -> Option<&Element> {
        match &self.nodes[id].kind {
            Kind::Element(element) => Some(element),
            Kind::Text { .. } => None,
        }
    }

    fn ancestors(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(id), |id| self.nodes[*id].parent)
    }

    fn contains(&self, outer: usize, inner: usize) -> bool {
        self.ancestors(inner).any(|one| one == outer)
    }

    /// The first and last text it holds, by their order.
    fn leaves_of(&self, id: usize) -> Option<(usize, usize)> {
        match &self.nodes[id].kind {
            Kind::Text { leaf, .. } => Some((*leaf, *leaf)),
            Kind::Element(_) => {
                let mut span: Option<(usize, usize)> = None;
                for child in &self.nodes[id].children {
                    if let Some((from, to)) = self.leaves_of(*child) {
                        span = Some(match span {
                            None => (from, to),
                            Some((first, last)) => (first.min(from), last.max(to)),
                        });
                    }
                }
                span
            }
        }
    }

    /// The nearest element up from `id` (itself included) that `is` says yes of.
    fn closest(&self, id: usize, is: impl Fn(&Element) -> bool) -> Option<usize> {
        self.ancestors(id)
            .find(|one| self.element_of(*one).is_some_and(&is))
    }

    fn folded_up(&self, id: usize) -> bool {
        self.closest(id, |element| element.folded).is_some()
    }
}

/// A selection: from a place in one text to a place in another, in the order they stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: usize,
    pub start_offset: usize,
    pub end: usize,
    pub end_offset: usize,
}

impl Range {
    pub fn new(start: usize, start_offset: usize, end: usize, end_offset: usize) -> Range {
        Range {
            start,
            start_offset,
            end,
            end_offset,
        }
    }

    /// The whole of one text.
    pub fn of(dom: &Dom, text: usize) -> Range {
        let length = match &dom.nodes[text].kind {
            Kind::Text { text, .. } => text.chars().count(),
            Kind::Element(_) => 0,
        };
        Range::new(text, 0, text, length)
    }

    fn leaves(&self, dom: &Dom) -> (usize, usize) {
        let leaf = |id: usize| match &dom.nodes[id].kind {
            Kind::Text { leaf, .. } => *leaf,
            Kind::Element(_) => 0,
        };
        (leaf(self.start), leaf(self.end))
    }

    fn collapsed(&self) -> bool {
        self.start == self.end && self.start_offset == self.end_offset
    }

    /// Whether any of the node is in the range (`intersectsNode`).
    fn intersects(&self, dom: &Dom, id: usize) -> bool {
        let (from, to) = self.leaves(dom);
        match dom.leaves_of(id) {
            Some((first, last)) => first <= to && last >= from,
            None => false,
        }
    }

    /// The nearest node that holds both ends.
    fn common(&self, dom: &Dom) -> usize {
        let up: Vec<usize> = dom.ancestors(self.start).collect();
        dom.ancestors(self.end)
            .find(|id| up.contains(id))
            .unwrap_or(Dom::ROOT)
    }
}

/// A part's words, and how far it stands from what is beside it (0 in the line, 1 a line, 2 a blank line).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Piece {
    text: String,
    apart: u8,
}

/// Parts one after another: in the line, or as far apart as the further of each two asks.
fn joined(pieces: &[Piece]) -> Piece {
    let mut text = String::new();
    let (mut last, mut apart) = (0u8, 0u8);
    for piece in pieces {
        apart = apart.max(piece.apart);
        let words = if piece.apart == 0 {
            piece.text.as_str()
        } else {
            piece.text.trim_matches('\n')
        };
        if words.is_empty() {
            continue;
        }
        let gap = last.max(piece.apart);
        text = if text.is_empty() {
            words.to_owned()
        } else if gap == 0 {
            format!("{text}{words}")
        } else {
            format!(
                "{}{}{words}",
                text.trim_end_matches([' ', '\t']),
                "\n".repeat(gap as usize)
            )
        };
        last = piece.apart;
    }
    Piece { text, apart }
}

/// The text of `id` the range holds, as it stands: code's own lines.
fn raw(dom: &Dom, id: usize, range: &Range) -> String {
    if !range.intersects(dom, id) {
        return String::new();
    }
    match &dom.nodes[id].kind {
        Kind::Text { text, .. } => {
            let chars: Vec<char> = text.chars().collect();
            let from = if id == range.start {
                range.start_offset
            } else {
                0
            };
            let to = if id == range.end {
                range.end_offset
            } else {
                chars.len()
            };
            chars[from.min(chars.len())..to.clamp(from.min(chars.len()), chars.len())]
                .iter()
                .collect()
        }
        Kind::Element(element) if element.unread || element.folded => String::new(),
        Kind::Element(_) => dom.nodes[id]
            .children
            .iter()
            .map(|child| raw(dom, *child, range))
            .collect(),
    }
}

/// Code as Markdown fences it, with a fence longer than any run of backticks starting one of its lines.
fn fenced(code: &str) -> String {
    let longest = code
        .lines()
        .map(|line| line.chars().take_while(|c| *c == '`').count())
        .fold(2, usize::max);
    let fence = "`".repeat(longest + 1);
    format!("{fence}\n{}\n{fence}", code.trim_end_matches('\n'))
}

/// Code in a line, in backticks: two, with a space inside, where it has one of its own.
fn ticked(code: &str) -> String {
    if code.contains('`') {
        format!("`` {code} ``")
    } else {
        format!("`{code}`")
    }
}

/// Each line after a prefix, the first after `first`.
fn prefixed(text: &str, first: &str, rest: &str) -> String {
    text.split('\n')
        .enumerate()
        .map(|(at, line)| {
            let prefix = if at == 0 {
                first
            } else if line.is_empty() {
                rest.trim_end()
            } else {
                rest
            };
            format!("{prefix}{line}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What starts a list's item: its number in a numbered list, else a dash.
fn marker(dom: &Dom, item: usize) -> String {
    let Some(list) = dom.nodes[item].parent else {
        return "- ".to_owned();
    };
    let Some(element) = dom.element_of(list).filter(|element| element.tag == "OL") else {
        return "- ".to_owned();
    };
    let start = element
        .start
        .filter(|start| start.is_finite())
        .unwrap_or(1.);
    let index = dom.nodes[list]
        .children
        .iter()
        .filter(|child| {
            dom.element_of(**child)
                .is_some_and(|child| child.tag == "LI")
        })
        .position(|child| *child == item)
        .unwrap_or(0);
    format!("{}. ", start as i64 + index as i64)
}

const BLOCKS: [&str; 14] = [
    "P",
    "DIV",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "UL",
    "OL",
    "TABLE",
    "BLOCKQUOTE",
    "FIGURE",
    "HR",
];
const LINES: [&str; 7] = ["LI", "TR", "THEAD", "TBODY", "TFOOT", "DT", "DD"];

/// The words of `id` the range holds, as Markdown.
fn said(dom: &Dom, id: usize, range: &Range) -> Piece {
    if !range.intersects(dom, id) {
        return Piece::default();
    }
    let element = match &dom.nodes[id].kind {
        Kind::Text { .. } => {
            return Piece {
                text: raw(dom, id, range),
                apart: 0,
            };
        }
        Kind::Element(element) if element.unread || element.folded => return Piece::default(),
        Kind::Element(element) => element,
    };
    let tag = element.tag.as_str();
    let children = &dom.nodes[id].children;
    match tag {
        "BR" => {
            return Piece {
                text: "\n".to_owned(),
                apart: 0,
            };
        }
        "PRE" => {
            let code = raw(dom, id, range);
            return if code.trim().is_empty() {
                Piece::default()
            } else {
                Piece {
                    text: fenced(&code),
                    apart: 2,
                }
            };
        }
        "CODE" => {
            let code = raw(dom, id, range);
            return if code.is_empty() {
                Piece::default()
            } else {
                Piece {
                    text: ticked(&code),
                    apart: 0,
                }
            };
        }
        "TR" => {
            let cells: Vec<String> = children
                .iter()
                .map(|cell| {
                    let said: Vec<Piece> = dom.nodes[*cell]
                        .children
                        .iter()
                        .map(|child| said(dom, *child, range))
                        .collect();
                    joined(&said).text.trim().to_owned()
                })
                .filter(|cell| !cell.is_empty())
                .collect();
            return Piece {
                text: cells.join(" | "),
                apart: 1,
            };
        }
        _ => {}
    }
    let inside = joined(
        &children
            .iter()
            .map(|child| said(dom, *child, range))
            .collect::<Vec<_>>(),
    );
    // An item or a quote the words are all inside is no item or quote of theirs: only one they reach past is marked.
    let marked = !inside.text.is_empty() && !dom.contains(id, range.common(dom));
    match tag {
        "LI" => {
            // What is under an item's first line stands as far in as its marker is wide, as Markdown nests it.
            let first = marker(dom, id);
            Piece {
                text: if marked {
                    prefixed(&inside.text, &first, &" ".repeat(first.len()))
                } else {
                    inside.text
                },
                apart: 1,
            }
        }
        "BLOCKQUOTE" => Piece {
            text: if marked {
                prefixed(&inside.text, "> ", "> ")
            } else {
                inside.text
            },
            apart: 2,
        },
        // A list inside a list's item stands a line under it.
        "UL" | "OL"
            if dom.nodes[id]
                .parent
                .and_then(|parent| dom.element_of(parent))
                .is_some_and(|parent| parent.tag == "LI") =>
        {
            Piece {
                text: inside.text,
                apart: 1,
            }
        }
        // `SECTION` is a block too.
        _ if BLOCKS.contains(&tag) || tag == "SECTION" => Piece {
            text: inside.text,
            apart: 2,
        },
        _ if LINES.contains(&tag) => Piece {
            text: inside.text,
            apart: inside.apart.max(1),
        },
        _ => inside,
    }
}

/// Cut at the length kept, with an ellipsis, and a fence left open by the cut closed again.
fn cut(words: &str) -> String {
    if words.chars().count() <= SELECTED_LENGTH {
        return words.to_owned();
    }
    let head: String = words.chars().take(SELECTED_LENGTH).collect();
    let kept = format!("{}…", head.trim_end());
    let fences: Vec<&str> = kept
        .lines()
        .filter(|line| line.starts_with("```"))
        .map(|line| line.split(|c| c != '`').next().unwrap_or(""))
        .collect();
    if fences.len() % 2 == 1 {
        format!("{kept}\n{}", fences.last().unwrap_or(&"```"))
    } else {
        kept
    }
}

/// The messages of an agent's turns in the conversation that a range holds, outermost: a message inside another is in
/// its words. One folded away isn't.
fn messages_in(dom: &Dom, range: &Range) -> Vec<usize> {
    let common = range.common(dom);
    let around = dom.closest(common, |element| element.message);
    let turn = around.and_then(|around| dom.closest(around, |element| element.turn));
    if let (Some(around), Some(turn)) = (around, turn)
        && dom.contains(Dom::ROOT, turn)
    {
        return if dom.folded_up(around) {
            Vec::new()
        } else {
            vec![around]
        };
    }
    (0..dom.nodes.len())
        .filter(|id| dom.contains(common, *id))
        .filter(|id| {
            dom.element_of(*id).is_some_and(|element| element.message)
                && dom.closest(*id, |element| element.turn).is_some()
                && range.intersects(dom, *id)
                && dom.nodes[*id]
                    .parent
                    .and_then(|parent| dom.closest(parent, |element| element.message))
                    .is_none()
                && !dom.folded_up(*id)
        })
        .collect()
}

/// What an agent said in the selection, in the conversation, as Markdown cut to [`SELECTED_LENGTH`]: none where
/// nothing is selected, the selection reaches out of the conversation, or it holds none of an agent's words.
pub fn words_selected(dom: &Dom, range: Option<Range>) -> Option<String> {
    let range = range.filter(|range| !range.collapsed())?;
    if !dom.contains(Dom::ROOT, range.common(dom)) {
        return None;
    }
    let parts: Vec<String> = messages_in(dom, &range)
        .into_iter()
        .map(|message| joined(&[said(dom, message, &range)]).text.trim().to_owned())
        .filter(|words| !words.is_empty())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(cut(&parts.join("\n\n")))
    }
}

/// What an agent said of what is selected, as [`words_selected`] reads it.
pub fn selected(selection: &Selection) -> Option<String> {
    let mut dom = Dom::new(Element::new("div"));
    let mut ends: Option<Range> = None;
    fn walk(all: &[Said], parent: usize, dom: &mut Dom, ends: &mut Option<Range>) {
        for said in all {
            match said {
                Said::Element { standing, children } => {
                    let folded =
                        standing.attr("inert").is_some() || standing.attr("hidden").is_some();
                    let element = Element {
                        unread: standing.attr("aria-hidden") == Some("true"),
                        folded,
                        turn: standing.attr("data-turn").is_some(),
                        message: standing.attr("data-thread-preview").is_some(),
                        start: standing.attr("start").and_then(|start| start.parse().ok()),
                        ..Element::new(&standing.tag)
                    };
                    let element = dom.element(parent, element);
                    walk(children, element, dom, ends);
                }
                Said::Words { text, selected, .. } => {
                    let words = dom.text(parent, text);
                    let Some(selected) = selected else {
                        continue;
                    };
                    // In letters, as the range counts them.
                    let at = |byte: usize| text[..byte].chars().count();
                    let (from, to) = (at(selected.start), at(selected.end));
                    *ends = Some(match ends.take() {
                        None => Range::new(words, from, words, to),
                        Some(first) => Range::new(first.start, first.start_offset, words, to),
                    });
                }
            }
        }
    }
    walk(&selection.page(), Dom::ROOT, &mut dom, &mut ends);
    words_selected(&dom, ends)
}

type OnWords = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What can be done with words selected: a small sheet over them, centred on them, that grows from them.
#[derive(IntoElement)]
pub struct SelectedWords {
    id: ElementId,
    at: (f32, f32),
    words: SharedString,
    on_quote: Option<OnWords>,
    on_ask: Option<OnWords>,
}

impl SelectedWords {
    /// The sheet over `words`, at `at` as [`place`] gives it.
    pub fn new(
        id: impl Into<ElementId>,
        at: (f32, f32),
        words: impl Into<SharedString>,
    ) -> SelectedWords {
        SelectedWords {
            id: id.into(),
            at,
            words: words.into(),
            on_quote: None,
            on_ask: None,
        }
    }

    /// Puts the words in the conversation's composer, quoted. Q does too, while they are selected. Without it, no
    /// Quote.
    pub fn on_quote(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> SelectedWords {
        self.on_quote = Some(Rc::new(on));
        self
    }

    /// Starts an aside about them, as the coordinator's conversation does. Without it, no Ask in an aside.
    pub fn on_ask(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> SelectedWords {
        self.on_ask = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for SelectedWords {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for SelectedWords {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.selected_words;
        let id = self.id;
        let mut sheet = el(&STYLES, "sheet")
            // Pressed, the selection stays until what it is pressed for takes the words, and the focus where it is.
            .on(div()
                .id((id.clone(), "keeps"))
                .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                }))
            .style("left", format!("{}px", self.at.0))
            .style("top", format!("{}px", self.at.1));
        if let Some(on) = self.on_quote {
            let said = self.words.clone();
            sheet = sheet.element(
                Button::new((id.clone(), "quote"), t.quote)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Quote)
                    .kbd(QUOTE_KEY.to_uppercase().to_string())
                    .aria_label(t.quote)
                    .aria_keyshortcuts(QUOTE_KEY.to_uppercase().to_string())
                    .on_click(move |_, window, cx| on(&said, window, cx)),
            );
        }
        if let Some(on) = self.on_ask {
            let said = self.words;
            sheet = sheet.element(
                Button::new((id, "ask"), t.ask)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Plus)
                    .on_click(move |_, window, cx| on(&said, window, cx)),
            );
        }
        sheet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conversation with one agent's turn holding the messages, each a paragraph of `words`.
    fn turn(messages: &[&str]) -> (Dom, Vec<usize>) {
        let mut dom = Dom::new(Element::new("div"));
        let turn = dom.element(Dom::ROOT, Element::new("div").turn());
        let texts = messages
            .iter()
            .map(|words| {
                let message = dom.element(turn, Element::new("div").message());
                let paragraph = dom.element(message, Element::new("p"));
                dom.text(paragraph, words)
            })
            .collect();
        (dom, texts)
    }

    /// What the window drew of a turn, selected and read back: the Markdown it was drawn from.
    #[test]
    fn what_is_selected_in_a_turn_reads_as_its_markdown() {
        use crate::harness::{app, frame, open};
        use althar_kit::text::selectable;
        use gpui_kit::AppContext as _;

        const SAID: &str = "Run `npm test` in **both**:\n\n- one, then\n- two\n\n```ts\nlet a = 1;\nlet b = 2;\n```\n\n2. Push it.";
        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let held = selection.clone();
        let cx = open(&mut app, move |_, _| {
            let turn = El::new()
                .id("turn")
                .attr("data-turn", "")
                .style("width", "400px")
                .child(El::new().text("Claude"))
                .element(althar_kit_reads::markdown::Markdown::new("said", SAID));
            selectable(&held, turn).into_any_element()
        });
        cx.update(|_, cx| {
            assert_eq!(selected(selection.read(cx)), None);
            selection.update(cx, |selection, cx| selection.select_all(cx));
        });
        frame(cx);
        cx.update(|_, cx| {
            let selection = selection.read(cx);
            assert!(selection.text().starts_with("Claude\n"), "{}", selection.text());
            assert_eq!(
                selected(selection).as_deref(),
                Some("Run `npm test` in both:\n\n- one, then\n- two\n\n```\nlet a = 1;\nlet b = 2;\n```\n\n2. Push it.")
            );
        });
    }

    #[test]
    fn it_is_the_words_selected_in_a_message() {
        let (dom, texts) = turn(&["It retries in two places."]);
        let range = Range::new(texts[0], 3, texts[0], 10);
        assert_eq!(
            words_selected(&dom, Some(range)).as_deref(),
            Some("retries")
        );
    }

    #[test]
    fn it_holds_each_message_it_spans_a_blank_line_apart_and_none_of_what_was_done_or_said_by_the_person()
     {
        let mut dom = Dom::new(Element::new("div"));
        let first = dom.element(Dom::ROOT, Element::new("div").turn());
        let one = dom.element(first, Element::new("div").message());
        let p1 = dom.element(one, Element::new("p"));
        let a = dom.text(p1, "First, I read the client.");
        let done = dom.element(first, Element::new("p"));
        let tool = dom.text(done, "Read client.ts");
        let two = dom.element(first, Element::new("div").message());
        let p2 = dom.element(two, Element::new("p"));
        let b = dom.text(p2, "It backs off already.");
        let you = dom.element(Dom::ROOT, Element::new("p"));
        let asked = dom.text(you, "And the queue?");
        let second = dom.element(Dom::ROOT, Element::new("div").turn());
        let three = dom.element(second, Element::new("div").message());
        let p3 = dom.element(three, Element::new("p"));
        let c = dom.text(p3, "The queue retries at once.");
        assert_eq!(
            words_selected(&dom, Some(Range::new(a, 0, c, 9))).as_deref(),
            Some("First, I read the client.\n\nIt backs off already.\n\nThe queue")
        );
        assert_eq!(words_selected(&dom, Some(Range::of(&dom, tool))), None);
        assert_eq!(words_selected(&dom, Some(Range::of(&dom, asked))), None);
        assert!(b > a);
    }

    #[test]
    fn it_keeps_a_block_of_code_one_fenced_and_code_in_a_line_in_its_backticks() {
        let mut dom = Dom::new(Element::new("div"));
        let turn = dom.element(Dom::ROOT, Element::new("div").turn());
        let message = dom.element(turn, Element::new("div").message());
        let p = dom.element(message, Element::new("p"));
        let lead = dom.text(p, "Add the column to ");
        let code = dom.element(p, Element::new("code"));
        let name = dom.text(code, "retries");
        let colon = dom.text(p, ":");
        let pre = dom.element(message, Element::new("pre"));
        let sql = dom.text(pre, "alter table retries\n  add column next_at integer;\n");
        assert_eq!(
            words_selected(&dom, Some(Range::of(&dom, sql))).as_deref(),
            Some("```\nalter table retries\n  add column next_at integer;\n```")
        );
        assert_eq!(
            words_selected(&dom, Some(Range::new(sql, 6, sql, 11))).as_deref(),
            Some("```\ntable\n```")
        );
        assert_eq!(
            words_selected(&dom, Some(Range::new(lead, 0, sql, 11))).as_deref(),
            Some("Add the column to `retries`:\n\n```\nalter table\n```")
        );
        assert_eq!(
            words_selected(&dom, Some(Range::of(&dom, name))).as_deref(),
            Some("`retries`")
        );
        assert!(colon > name);
    }

    #[test]
    fn it_fences_code_that_holds_a_longer_fence_and_ticks_code_that_holds_a_backtick_in_two() {
        assert_eq!(fenced("```\nnested\n```"), "````\n```\nnested\n```\n````");
        assert_eq!(fenced("plain\n"), "```\nplain\n```");
        assert_eq!(ticked("a`b"), "`` a`b ``");
        assert_eq!(ticked("a"), "`a`");
    }

    #[test]
    fn it_keeps_a_lists_items_a_line_each_numbered_as_the_list_numbers_them() {
        let mut dom = Dom::new(Element::new("div"));
        let turn = dom.element(Dom::ROOT, Element::new("div").turn());
        let message = dom.element(turn, Element::new("div").message());
        let list = dom.element(message, Element::new("ol").start(3.));
        let back = dom.element(list, Element::new("li"));
        let back_text = dom.text(back, "Back off.");
        let queue = dom.element(list, Element::new("li"));
        let queue_text = dom.text(queue, "Queue it:");
        let inner = dom.element(queue, Element::new("ul"));
        let worker = dom.element(inner, Element::new("li"));
        let worker_text = dom.text(worker, "from the worker");
        assert_eq!(
            words_selected(&dom, Some(Range::new(back_text, 0, worker_text, 15))).as_deref(),
            Some("3. Back off.\n4. Queue it:\n   - from the worker")
        );
        assert_eq!(
            words_selected(&dom, Some(Range::of(&dom, back_text))).as_deref(),
            Some("Back off.")
        );
        assert!(queue_text > back_text);
    }

    #[test]
    fn it_keeps_a_table_a_row_a_line_its_cells_apart() {
        let mut dom = Dom::new(Element::new("div"));
        let turn = dom.element(Dom::ROOT, Element::new("div").turn());
        let message = dom.element(turn, Element::new("div").message());
        let table = dom.element(message, Element::new("table"));
        let head = dom.element(table, Element::new("tr"));
        let (way, tries) = (
            dom.element(head, Element::new("th")),
            dom.element(head, Element::new("th")),
        );
        let way_text = dom.text(way, "Way");
        dom.text(tries, "Tries");
        let row = dom.element(table, Element::new("tr"));
        let (client, two) = (
            dom.element(row, Element::new("td")),
            dom.element(row, Element::new("td")),
        );
        let client_text = dom.text(client, "Client");
        dom.text(two, "2");
        assert_eq!(
            words_selected(&dom, Some(Range::new(way_text, 0, client_text, 6))).as_deref(),
            Some("Way | Tries\nClient")
        );
    }

    #[test]
    fn it_keeps_a_quote_a_quote() {
        let mut dom = Dom::new(Element::new("div"));
        let turn = dom.element(Dom::ROOT, Element::new("div").turn());
        let message = dom.element(turn, Element::new("div").message());
        let quote = dom.element(message, Element::new("blockquote"));
        let p = dom.element(quote, Element::new("p"));
        let said = dom.text(p, "The docs say twice.\nAt most.");
        let after = dom.element(message, Element::new("p"));
        let see = dom.text(after, "See the docs for more.");
        assert_eq!(
            words_selected(&dom, Some(Range::new(said, 0, see, 22))).as_deref(),
            Some("> The docs say twice.\n> At most.\n\nSee the docs for more.")
        );
    }

    #[test]
    fn it_leaves_out_what_only_a_screen_reader_hears_and_what_is_folded_away() {
        let mut dom = Dom::new(Element::new("div"));
        let turn = dom.element(Dom::ROOT, Element::new("div").turn());
        let one = dom.element(turn, Element::new("div").message());
        let p = dom.element(one, Element::new("p"));
        let first = dom.text(p, "It retries in two places.");
        let note = dom.element(p, Element::new("span").unread());
        dom.text(note, ", opens a page");
        let thinking = dom.element(turn, Element::new("div").message().folded());
        let tp = dom.element(thinking, Element::new("p"));
        let thought = dom.text(tp, "Maybe the queue retries as well, so twice.");
        let two = dom.element(turn, Element::new("div").message());
        let p2 = dom.element(two, Element::new("p"));
        let last = dom.text(p2, "The client backs off.");
        assert_eq!(
            words_selected(&dom, Some(Range::new(first, 0, last, 21))).as_deref(),
            Some("It retries in two places.\n\nThe client backs off.")
        );
        assert_eq!(words_selected(&dom, Some(Range::of(&dom, thought))), None);
    }

    #[test]
    fn it_is_nothing_where_nothing_is_selected_or_nothing_is_an_agents() {
        let (dom, texts) = turn(&["It retries in two places."]);
        assert_eq!(words_selected(&dom, None), None);
        assert_eq!(
            words_selected(&dom, Some(Range::new(texts[0], 3, texts[0], 3))),
            None
        );
        let mut other = Dom::new(Element::new("div"));
        let p = other.element(Dom::ROOT, Element::new("p"));
        let said = other.text(p, "What the person said");
        assert_eq!(words_selected(&other, Some(Range::of(&other, said))), None);
    }

    #[test]
    fn it_is_cut_at_its_length_with_an_ellipsis_a_fence_the_cut_left_open_closed_again() {
        let long = "A".repeat(SELECTED_LENGTH + 100);
        let (dom, texts) = turn(&[&long]);
        assert_eq!(
            words_selected(&dom, Some(Range::of(&dom, texts[0]))),
            Some(format!("{}…", "A".repeat(SELECTED_LENGTH)))
        );
        let code = format!("Run it:\n\n```\n{}\n```", "B".repeat(SELECTED_LENGTH + 100));
        let head = "Run it:\n\n```\n";
        assert_eq!(
            cut(&code),
            format!(
                "{head}{}…\n```",
                "B".repeat(SELECTED_LENGTH - head.chars().count())
            )
        );
    }

    #[test]
    fn the_sheet_stands_over_the_words_and_under_the_top_of_what_shows() {
        let sight = Sight::of(
            Rect {
                left: 0.,
                top: 100.,
                width: 600.,
                height: 400.,
            },
            &[],
            800.,
        );
        let words = |top, height| Rect {
            left: 50.,
            top,
            width: 100.,
            height,
        };
        assert_eq!(place(words(300., 20.), sight), Some((100., 300.)));
        // Started above the conversation's top, they keep the sheet under it.
        assert_eq!(place(words(60., 80.), sight), Some((100., 140.)));
        assert_eq!(place(words(40., 20.), sight), None);
        assert_eq!(place(words(520., 20.), sight), None);
    }

    #[test]
    fn what_shows_is_the_conversations_box_within_each_box_that_scrolls_it() {
        let own = Rect {
            left: 0.,
            top: -2000.,
            width: 600.,
            height: 4000.,
        };
        let scroller = Rect {
            left: 0.,
            top: 100.,
            width: 600.,
            height: 400.,
        };
        let sight = Sight::of(own, &[scroller], 800.);
        assert_eq!(
            sight,
            Sight {
                top: 100.,
                bottom: 500.
            }
        );
        let sight = Sight::of(
            Rect {
                left: 0.,
                top: 0.,
                width: 600.,
                height: 0.,
            },
            &[],
            800.,
        );
        assert_eq!(
            sight,
            Sight {
                top: 0.,
                bottom: 800.
            }
        );
    }

    #[test]
    fn q_quotes_unless_something_else_has_the_key() {
        let q = Press {
            key: "q",
            ..Press::default()
        };
        assert!(quotes(q));
        assert!(quotes(Press { key: "Q", ..q }));
        for held in [
            Press { repeat: true, ..q },
            Press {
                default_prevented: true,
                ..q
            },
            Press { meta: true, ..q },
            Press { control: true, ..q },
            Press { alt: true, ..q },
            Press {
                composing: true,
                ..q
            },
            Press { typing: true, ..q },
            Press { key: "w", ..q },
        ] {
            assert!(!quotes(held));
        }
    }
}

#[cfg(test)]
mod window_tests {
    //! The cases of the web's `SelectedWords.test.tsx` that draw the sheet. The ones about the words and where the sheet
    //! stands are in `tests` above (`words_selected`, `place`, `Sight`, `quotes`). Skipped, as the browser's own:
    //! "reads the words as the selection settles, and a scroll only moves the sheet" (it spies on `Range`'s
    //! `intersectsNode` and `getBoundingClientRect`), "stops watching once its conversation goes" (document
    //! listeners), and the selection's going once the quote takes it (the browser's `getSelection`): the host holds
    //! what is selected, and answers `on_quote`.

    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement as _, Role};

    use super::SelectedWords;
    use crate::flow_test::{app, named, names, open, press, texts};

    #[test]
    fn it_quotes_them_with_a_button_that_says_its_key() {
        let quoted: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let quoted = quoted.clone();
            move |_, _| {
                let quoted = quoted.clone();
                SelectedWords::new("sheet", (200., 100.), "It retries in two places.")
                    .on_quote(move |words, _, _| quoted.borrow_mut().push(words.to_owned()))
                    .into_any_element()
            }
        });
        assert!(named(Role::Button, "Quote", cx).is_some());
        assert!(named(Role::Button, "Ask in an aside", cx).is_none());
        assert!(texts(cx).iter().any(|line| line == "Q"));
        press(Role::Button, "Quote", cx);
        assert_eq!(
            *quoted.borrow(),
            vec!["It retries in two places.".to_owned()]
        );
    }

    #[test]
    fn it_offers_an_aside_beside_the_quote_or_alone_and_nothing_with_neither() {
        let asked: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let asked = asked.clone();
            move |_, _| {
                let asked = asked.clone();
                SelectedWords::new("sheet", (200., 100.), "It retries in two places.")
                    .on_ask(move |words, _, _| asked.borrow_mut().push(words.to_owned()))
                    .into_any_element()
            }
        });
        assert!(named(Role::Button, "Quote", cx).is_none());
        press(Role::Button, "Ask in an aside", cx);
        assert_eq!(
            *asked.borrow(),
            vec!["It retries in two places.".to_owned()]
        );

        let mut app = crate::flow_test::app();
        let cx = open(&mut app, |_, _| {
            SelectedWords::new("sheet", (200., 100.), "It retries in two places.")
                .into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());
    }
}
