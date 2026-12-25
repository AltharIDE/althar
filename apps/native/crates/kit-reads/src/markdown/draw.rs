//! Markdown's blocks and inline parts as `thread/Markdown/Markdown.tsx` draws them, each on Markdown.module.css: the
//! source read as GitHub-flavoured markdown (`markdown`'s parser in place of marked's lexer, the same blocks), and
//! drawn as the kit's own elements. Nothing is drawn as HTML: raw HTML shows as its text, and a link is a link only
//! when it is http or https.
//!
//! A ```mermaid block is drawn by `diagram.rs`.

use std::{
    ops::Range,
    rc::Rc,
    sync::{Arc, LazyLock},
};

use althar_kit::{
    css::{self, El, Module, el},
    observe::Observe as _,
    primitives::{CopyButton, VisuallyHidden},
};
use althar_words::types::MarkdownText;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use markdown::mdast::{AlignKind, Node};
use regex::Regex;

use super::{
    CarriedImage, DrawImage, FileImage, MarkdownFile, MarkdownMarks,
    anchors::Anchors,
    changes::decoded,
    changes::resolve_path,
    diagram::{Diagram, closed_fence, is_diagram},
    long::{self, Longs},
};
use crate::{
    code::{CodeRef, FoundCode, may_be_code, paths_in, plain_paths},
    shell::{CodeShell, FoundNames, Handler, LinkNote, ThreadShell},
    table::{Cell, ColumnAlign, Table},
};

static STYLES: Module = Module::new("thread/Markdown/Markdown.module.css");
static CODE: Module = Module::new("primitives/Code/Code.module.css");

/// How many levels of a text are drawn inside one another (a list and its item are two), and how many of a file's HTML.
/// Nobody writes as many; drawn without an end, a line of a few hundred `>` would take all of the window's stack, and the
/// app with it. A browser stops too, further down.
pub(super) const DEEPEST: usize = 64;

/// What a text's blocks are known by is this many bits apart, and what a long list's items are.
pub(super) const PLACES: u32 = 36;
const ITEM_PLACES: u32 = 12;

/// How many inline tags of a file's HTML are drawn around one another: each takes several times what a level does.
pub(super) const TAGS_DEEP: usize = 32;

/// How many quotes and lists one line may open, or be in by how far in it starts: reading more takes as long as their square,
/// and a text with such a line is shown as it is written.
const MOST_OPENED: usize = 100;

/// How many cells a table has, its short rows filled out; past it, its text shows as it is written (reader.ts).
const MOST_CELLS: usize = 20_000;

/// Whether a line of `source` opens more quotes and lists than are read.
fn opens_too_many(source: &str) -> bool {
    source.lines().any(|line| {
        let mut rest = line.trim_start();
        // A list in a list starts two columns further in at least.
        let mut opened = (line.len() - rest.len()) / 2;
        loop {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let after = &rest[digits..];
            let Some(mark) = after.chars().next() else {
                return false;
            };
            let marks = match digits {
                0 => matches!(mark, '>' | '-' | '*' | '+'),
                _ => matches!(mark, '.' | ')'),
            };
            let next = &after[mark.len_utf8()..];
            if !marks || (mark != '>' && !next.starts_with([' ', '\t'])) {
                return false;
            }
            opened += 1;
            if opened > MOST_OPENED {
                return true;
            }
            rest = next.trim_start();
        }
    })
}

fn plain(words: String) -> Node {
    Node::Text(markdown::mdast::Text {
        value: words,
        position: None,
    })
}

fn plain_paragraph(words: String) -> Node {
    Node::Paragraph(markdown::mdast::Paragraph {
        children: vec![plain(words)],
        position: None,
    })
}

/// Has nothing stand more than `left` levels inside `node`: what does is its words alone.
fn level(node: &mut Node, left: usize) {
    let holds_blocks = matches!(
        node,
        Node::Blockquote(_) | Node::ListItem(_) | Node::FootnoteDefinition(_)
    );
    // Rows and items are of what holds them: theirs is what is cut.
    let holds_parts = matches!(node, Node::List(_) | Node::Table(_) | Node::TableRow(_));
    if left == 0 && !holds_parts && node.children().is_some_and(|all| !all.is_empty()) {
        let words = words_of(node);
        if let Some(children) = node.children_mut() {
            *children = vec![match holds_blocks {
                true => plain_paragraph(words),
                false => plain(words),
            }];
        }
        return;
    }
    for child in node.children_mut().into_iter().flatten() {
        level(child, left.saturating_sub(1));
    }
}

/// Has each table of more cells than anyone reads be its text as it is written.
fn written_out(node: &mut Node, source: &str) {
    if let Node::Table(table) = &*node
        && table.align.len() * (table.children.len() + 1) > MOST_CELLS
    {
        let text = (table.position.as_ref())
            .and_then(|at| source.get(at.start.offset..at.end.offset))
            .unwrap_or_default();
        let mut paragraph = plain_paragraph(text.to_owned());
        if let Some(at) = node.position().cloned() {
            paragraph.position_set(Some(at));
        }
        *node = paragraph;
        return;
    }
    for child in node.children_mut().into_iter().flatten() {
        written_out(child, source);
    }
}

/// The source's top-level blocks, without the definitions links are read with.
pub fn blocks_of(source: &str) -> Vec<Node> {
    if opens_too_many(source) {
        return vec![plain_paragraph(source.to_owned())];
    }
    let mut blocks = read(source);
    for block in &mut blocks {
        level(block, DEEPEST);
        written_out(block, source);
    }
    blocks
}

fn read(source: &str) -> Vec<Node> {
    let options = markdown::ParseOptions::gfm();
    match markdown::to_mdast(source, &options) {
        Ok(Node::Root(root)) => root
            .children
            .into_iter()
            .filter(|node| !matches!(node, Node::Definition(_)))
            .collect(),
        _ => Vec::new(),
    }
}

/// A node's words, as a screen reader names what holds them.
pub fn words_of(node: &Node) -> String {
    match node {
        Node::Text(text) => text.value.clone(),
        Node::InlineCode(code) => code.value.clone(),
        Node::Html(html) => html.value.clone(),
        Node::Image(image) => image.alt.clone(),
        Node::Break(_) => " ".into(),
        node => node
            .children()
            .map(|children| children.iter().map(words_of).collect())
            .unwrap_or_default(),
    }
}

/// A node's words where its HTML is drawn as what it says, as in a repository's own file: a tag is none of them.
fn words_drawn(node: &Node) -> String {
    match node {
        Node::Html(_) => String::new(),
        node => (node.children()).map_or_else(
            || words_of(node),
            |children| children.iter().map(words_drawn).collect(),
        ),
    }
}

/// A block as drawn: an element of the tree, or a component.
pub enum Drawn {
    El(Box<El>),
    Any(AnyElement),
}

impl Drawn {
    /// Adds it to `parent`.
    pub fn add_to(self, parent: El) -> El {
        match self {
            Drawn::El(el) => parent.child(*el),
            Drawn::Any(element) => parent.element(element),
        }
    }
}

/// What every block of one text is drawn with.
pub struct Drawing<'a> {
    pub id: &'a ElementId,
    /// The markdown the blocks were read from, which their positions are in.
    pub source: &'a str,
    /// The rank a `#` heading takes.
    pub base: u8,
    pub text: &'a MarkdownText,
    /// How many elements that need an id it has made, for the next one's.
    pub made: usize,
    /// What the names in the text name, as the thread's host found them, and the host that opens them.
    pub found: Option<Rc<FoundNames>>,
    pub code: Option<Rc<CodeShell>>,
    /// The file the markdown is, whose images and links beside it the host draws and opens.
    pub file: Option<Rc<MarkdownFile>>,
    /// What the thread's host does with a link.
    pub link: LinkHost,
    /// Inside a link, where a name can't open a file.
    pub in_link: bool,
    /// Drawing inside a quote or a loose list's item, where a paragraph keeps the browser's own margins: the module
    /// sets those only of the text's own blocks.
    pub nested: bool,
    /// The words of a text still being written that came in lately, by where they stand in its source.
    pub fading: super::fresh::Fading,
    /// Whether the window is dark, for a `<picture>`'s dark source in a file's HTML.
    pub dark: bool,
    /// What an inline tag of a file's HTML holds, while the tag is drawn around it.
    pub held: Option<Vec<Node>>,
    /// How many of those tags are drawn around what is drawn now.
    pub tags: usize,
    /// Where a file's headings are drawn, for a link in it to one of them.
    pub anchors: Option<Anchors>,
    /// What of it is long itself, laid out about what shows.
    pub longs: Longs,
}

/// What a thread's host does with a web link: opens it as it chooses, and what the link says it does.
#[derive(Clone, Default)]
pub struct LinkHost {
    open: Option<Handler<SharedString>>,
    note: Option<LinkNote>,
}

impl LinkHost {
    pub fn of(shell: &ThreadShell) -> LinkHost {
        LinkHost {
            open: shell.open_link.clone(),
            note: shell.link_note.clone(),
        }
    }
}

/// An image the host draws, made as it is laid out.
#[derive(IntoElement)]
struct HostImage<Image: 'static> {
    image: Image,
    draw: DrawImage<Image>,
}

impl<Image: 'static> RenderOnce for HostImage<Image> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.draw)(&self.image, window, cx)
    }
}

impl Drawing<'_> {
    /// Blocks with what a change marks: runs of added blocks in one tint, and what was taken out, drawn before the
    /// block it stood at, as it was. Each run is a group with its name for a screen reader; the sign in its margin is
    /// for those who don't tell the tints apart.
    pub fn marked(
        &mut self,
        mut root: El,
        blocks: &[Node],
        shown: Range<usize>,
        marks: &MarkdownMarks,
    ) -> El {
        let end = shown.end;
        let mut run: Option<El> = None;
        for at in shown.start..=end {
            // Past the last block shown, only what was taken out at its end.
            if let Some(taken) = marks.removed.get(&at)
                && (at < end || end == blocks.len())
            {
                root = root.children(run.take());
                for text in taken {
                    let removed = self.changed("removed", self.text.removed);
                    root = root.child(self.removed(removed, text));
                }
            }
            let Some(block) = blocks.get(at).filter(|_| at < end) else {
                break;
            };
            if marks.added.contains(&at) {
                let added = match run.take() {
                    Some(run) => run,
                    None => self.changed("added", self.text.added),
                };
                run = Some(self.block_in(added, block));
            } else {
                root = self.block_in(root.children(run.take()), block);
            }
        }
        root.children(run)
    }

    /// A run of what a change added or took out.
    fn changed(&mut self, change: &'static str, name: &'static str) -> El {
        let id = self.next_id(change);
        el(&STYLES, change)
            .attr("data-change", change)
            .on(div().id(id).role(Role::Group).aria_label(name))
            .observed()
    }

    /// Text a change took out, as it was.
    fn removed(&mut self, mut group: El, text: &str) -> El {
        let id = self.next_id("removed-text");
        let mut drawing = Drawing {
            id: &id,
            source: text,
            file: self.file.clone(),
            link: self.link.clone(),
            base: self.base,
            text: self.text,
            made: 0,
            found: self.found.clone(),
            code: self.code.clone(),
            in_link: false,
            nested: false,
            fading: Vec::new(),
            dark: self.dark,
            held: None,
            tags: 0,
            anchors: self.anchors.clone(),
            longs: self.longs.clone(),
        };
        for block in &blocks_of(text) {
            group = drawing.block_in(group, block);
        }
        group
    }

    /// A link out: a plain press opens it as the thread's host chooses, or in the person's browser; with a modifier,
    /// always there.
    pub(super) fn out_link(
        &mut self,
        parent: El,
        url: &str,
        title: Option<&str>,
        words: &str,
        fill: impl FnOnce(&mut Self, El) -> El,
    ) -> El {
        let id = self.next_id("link");
        let more = title.filter(|title| title.trim() != words.trim());
        let href: SharedString = url.trim().to_owned().into();
        let note = match (&self.link.open, &self.link.note) {
            (Some(_), Some(note)) => note.of(&href),
            _ => self.text.new_tab.into(),
        };
        let open = self.link.open.clone();
        // What the words copied say of where it goes.
        let link = El::new().tag("a").attr("href", href.clone());
        let host = div()
            .id(id)
            .role(Role::Link)
            .aria_label(format!("{words} {note}"))
            // What the name says already is no description, as Chromium has it.
            .when_some(more.map(str::to_owned), |host, title| {
                host.aria_description(title)
            })
            .tab_index(0)
            .on_click(move |event, window, cx| {
                let held = event.modifiers();
                let plain = !(held.platform || held.control || held.shift || held.alt);
                match &open {
                    Some(open) if plain => open(href.clone(), window, cx),
                    _ => althar_kit::links::open(&href, cx),
                }
            });
        let in_link = std::mem::replace(&mut self.in_link, true);
        let link = fill(
            self,
            link.when_some(title.map(str::to_owned), |link, title| {
                link.attr("title", title)
            })
            .on(host)
            .observed(),
        );
        self.in_link = in_link;
        // The note is in its name alone: an element of its own among the words would make the link a box that never
        // breaks.
        parent.child(link)
    }

    /// A link to a file beside this one, where the host opens files; otherwise only its words.
    pub(super) fn file_link(
        &mut self,
        parent: El,
        url: &str,
        title: Option<&str>,
        words: &str,
        fill: impl FnOnce(&mut Self, El) -> El,
    ) -> El {
        let more = title.filter(|title| title.trim() != words.trim());
        if let (Some(anchors), Some(wanted)) = (&self.anchors, url.strip_prefix('#'))
            && !wanted.is_empty()
        {
            let (anchors, wanted) = (anchors.clone(), decoded(wanted));
            let host = div()
                .id(self.next_id("anchor"))
                .role(Role::Link)
                .aria_label(words.to_owned())
                .when_some(more.map(str::to_owned), |host, title| {
                    host.aria_description(title)
                })
                .tab_index(0)
                .on_click(move |event, window, cx| {
                    anchors.bring(&wanted, event.position(), window, cx)
                });
            let in_link = std::mem::replace(&mut self.in_link, true);
            let link = fill(
                self,
                El::new()
                    .tag("a")
                    .when_some(title.map(str::to_owned), |link, title| {
                        link.attr("title", title)
                    })
                    .on(host)
                    .observed(),
            );
            self.in_link = in_link;
            return parent.child(link);
        }
        let found = self.file.as_ref().and_then(|file| {
            let open = file.open.clone()?;
            Some((open, resolve_path(&file.folder, url)?))
        });
        let Some((open, path)) = found else {
            return fill(self, parent);
        };
        let id = self.next_id("file-link");
        let said = title.unwrap_or(&path).to_owned();
        let host = div()
            .id(id)
            .role(Role::Button)
            .aria_label(words.to_owned())
            .when(said.trim() != words.trim(), |host| {
                host.aria_description(said.clone())
            })
            .tab_index(0)
            .on_click(move |_, window, cx| open(&path, window, cx));
        let in_link = std::mem::replace(&mut self.in_link, true);
        // A `<button>` is a box in its line in Chromium, whatever `display: inline` says of it.
        let button = fill(
            self,
            el(&STYLES, "fileLink")
                .tag("button")
                .style("display", "inline-block")
                .attr("title", said)
                .on(host)
                .observed(),
        );
        self.in_link = in_link;
        parent.child(button)
    }

    /// An image the file names beside it, or its words carry whole, as the host draws it; otherwise its words.
    /// Nothing is ever fetched.
    pub(super) fn image(
        &self,
        parent: El,
        url: &str,
        alt: &str,
        title: Option<&str>,
        width: Option<&str>,
    ) -> El {
        let Some(file) = &self.file else {
            return parent.text(alt.to_owned());
        };
        let carried = url
            .get(..11)
            .is_some_and(|start| start.eq_ignore_ascii_case("data:image/"));
        if let Some(draw) = file.carried.clone().filter(|_| carried) {
            return parent.inline(HostImage {
                image: CarriedImage {
                    url: url.to_owned().into(),
                    alt: alt.to_owned().into(),
                },
                draw,
            });
        }
        match (&file.image, resolve_path(&file.folder, url)) {
            (Some(draw), Some(path)) => parent.inline(HostImage {
                image: FileImage {
                    path: path.into(),
                    alt: alt.to_owned().into(),
                    title: title.map(|title| title.to_owned().into()),
                    width: width.map(|width| width.to_owned().into()),
                },
                draw: draw.clone(),
            }),
            _ => parent.text(alt.to_owned()),
        }
    }

    pub(super) fn next_id(&mut self, what: &str) -> ElementId {
        self.made += 1;
        ElementId::NamedChild(
            Arc::new(self.id.clone()),
            SharedString::from(format!("{what}-{}", self.made)),
        )
    }

    /// A node's words, as they are drawn here.
    fn named_by(&self, node: &Node) -> String {
        match self.file.is_some() {
            true => words_drawn(node),
            false => words_of(node),
        }
    }

    /// A heading of so many `#`, named by its words, to put them in.
    pub(super) fn heading(&mut self, depth: u8, words: &str) -> El {
        let level = (self.base + depth).saturating_sub(1).clamp(1, 6);
        let tag = ["h1", "h2", "h3", "h4", "h5", "h6"][usize::from(level - 1)];
        let class = match depth {
            1 => "title",
            2 => "heading section",
            _ => "heading",
        };
        let id = self.next_id("heading");
        el(&STYLES, class)
            .tag(tag)
            .on(div()
                .id(id)
                .role(Role::Heading)
                .aria_level(usize::from(level))
                .aria_label(SharedString::from(words.to_owned())))
            .finish({
                let (anchors, words) = (self.anchors.clone(), words.to_owned());
                move |heading| match anchors {
                    Some(anchors) => anchors.stand(&words, heading.observe()).into_any_element(),
                    None => heading.observe().into_any_element(),
                }
            })
    }

    /// A block in `parent`: a file's HTML as what it draws, each piece beside the blocks around it.
    pub fn block_in(&mut self, parent: El, node: &Node) -> El {
        match node {
            Node::Html(html) if self.file.is_some() => self.html_block(parent, &html.value),
            node => self.block(node).add_to(parent),
        }
    }

    /// The text's block `at`, in its root: its parts are known by its place in the text, and so is it, however many of those
    /// before it are drawn, or words selected in it would be another's as it scrolls.
    pub fn top_block(&mut self, parent: El, at: usize, node: &Node) -> El {
        self.made = at << PLACES;
        if matches!(node, Node::Html(_)) && self.file.is_some() {
            return self.block_in(parent, node);
        }
        let id = ElementId::NamedChild(Arc::new(self.id.clone()), format!("block-{at}").into());
        match self.block(node) {
            Drawn::El(el) => parent.child(el.known_by(id)),
            drawn => drawn.add_to(parent),
        }
    }

    /// Adds a list's item to it, told which it is where those before it may not be drawn.
    fn item(&mut self, out: El, item: &Node, loose: bool, which: Option<usize>) -> El {
        let Node::ListItem(item) = item else {
            return out;
        };
        let id = self.next_id("item");
        let mut li = El::new()
            .tag("li")
            .on(div().id(id).role(Role::ListItem))
            .observed();
        if let Some(which) = which {
            li = li.attr("value", which.to_string());
        }
        if let Some(checked) = item.checked {
            li = li.class(&STYLES, "task");
            let said = if checked {
                self.text.done
            } else {
                self.text.not_done
            };
            let mut tick = el(&STYLES, "box").tag("span");
            if checked {
                tick = tick.attr("data-checked", "true");
            }
            li = li.child(tick.element(VisuallyHidden::new(format!("{said}: "))));
        }
        for child in &item.children {
            li = match child {
                // A tight list's items hold their words, not paragraphs.
                Node::Paragraph(paragraph) if !loose => {
                    li.child(self.inline(El::new().tag("span"), &paragraph.children))
                }
                child => {
                    let nested = std::mem::replace(&mut self.nested, true);
                    let li = self.block_in(li, child);
                    self.nested = nested;
                    li
                }
            };
        }
        out.child(li)
    }

    /// A block.
    pub fn block(&mut self, node: &Node) -> Drawn {
        Drawn::El(Box::new(match node {
            Node::Heading(heading) => {
                let el = self.heading(heading.depth, &self.named_by(node));
                self.inline(el, &heading.children)
            }
            Node::Paragraph(paragraph) => {
                let p = El::new().tag("p");
                let p = if self.nested {
                    p.style("margin", "1em 0")
                } else {
                    p
                };
                self.inline(p, &paragraph.children)
            }
            Node::List(list) => {
                let loose = list.spread
                    || list
                        .children
                        .iter()
                        .any(|item| matches!(item, Node::ListItem(item) if item.spread));
                let id = self.next_id("list");
                let mut out = El::new()
                    .tag(if list.ordered { "ol" } else { "ul" })
                    .observed();
                let start = (list.ordered.then_some(list.start).flatten()).unwrap_or(1);
                if start != 1 {
                    out = out.attr("start", start.to_string());
                }
                let host = div().id(id.clone()).role(Role::List);
                let count = list.children.len();
                if !long::is_long_list(count) {
                    let mut out = out.on(host);
                    for item in &list.children {
                        out = self.item(out, item, loose, None);
                    }
                    return Drawn::El(Box::new(out));
                }
                let (longs, place) = (self.longs.clone(), self.made);
                let guess = |at: usize| tall(&list.children[at]);
                let out = longs.draw(
                    id,
                    out,
                    host,
                    (count, long::ITEM_MARGIN),
                    guess,
                    |out, at| {
                        // Its parts are known by the item they are in, whichever are drawn.
                        self.made = place + ((at + 1) << ITEM_PLACES);
                        self.item(out, &list.children[at], loose, Some(start as usize + at))
                    },
                );
                self.made = place + ((count + 1) << ITEM_PLACES);
                out
            }
            Node::Code(code) if is_diagram(code.lang.as_deref()) => {
                let raw = code
                    .position
                    .as_ref()
                    .and_then(|at| self.source.get(at.start.offset..at.end.offset));
                return Drawn::Any(
                    Diagram {
                        id: self.next_id("diagram"),
                        source: code.value.clone().into(),
                        done: raw.is_some_and(closed_fence),
                    }
                    .into_any_element(),
                );
            }
            Node::Code(code) => {
                let id = self.next_id("copy");
                code_block(id, &code.value, Some(&self.longs))
            }
            Node::Blockquote(quote) => {
                if let Some((kind, rest)) = alert_of(&quote.children) {
                    let name: SharedString = alert_name(kind, self.text).into();
                    let id = self.next_id("alert");
                    let mut alert = el(&STYLES, "alert")
                        .attr("data-alert", kind)
                        .on(div().id(id).role(Role::Note).aria_label(name.clone()))
                        .observed()
                        .child(el(&STYLES, "alertName").tag("p").text(name));
                    let nested = std::mem::replace(&mut self.nested, false);
                    for child in &rest {
                        alert = self.block_in(alert, child);
                    }
                    self.nested = nested;
                    return Drawn::El(Box::new(alert));
                }
                let mut out = El::new().tag("blockquote");
                let nested = std::mem::replace(&mut self.nested, true);
                for child in &quote.children {
                    out = self.block_in(out, child);
                }
                self.nested = nested;
                out
            }
            Node::Table(table) => {
                // Before its cells' parts, each of which takes some: as a row is added, it is the same table.
                let id = self.next_id("table");
                let mut rows = table.children.iter().filter_map(|row| match row {
                    Node::TableRow(row) => Some(&row.children),
                    _ => None,
                });
                let head = rows
                    .next()
                    .map(|cells| self.cells(cells))
                    .unwrap_or_default();
                let body: Vec<Vec<Cell>> = rows.map(|cells| self.cells(cells)).collect();
                let align = table
                    .align
                    .iter()
                    .map(|align| match align {
                        AlignKind::Left => Some(ColumnAlign::Left),
                        AlignKind::Center => Some(ColumnAlign::Center),
                        AlignKind::Right => Some(ColumnAlign::Right),
                        AlignKind::None => None,
                    })
                    .collect();
                return Drawn::Any(
                    Table::new(id, head, body)
                        .align(align)
                        .row_headers(false)
                        .wrap(true)
                        .flat(true)
                        .into_any_element(),
                );
            }
            Node::ThematicBreak(_) => ruled(El::new().tag("hr")),
            // HTML in what is said is shown, never run.
            Node::Html(html) => El::new().tag("p").text(html.value.clone()),
            node => self.inline(El::new().tag("p"), std::slice::from_ref(node)),
        }))
    }

    fn cells(&mut self, cells: &[Node]) -> Vec<Cell> {
        cells
            .iter()
            .map(|cell| {
                let children = cell.children().cloned().unwrap_or_default();
                let (id, base, text, made) = (self.id.clone(), self.base, *self.text, self.made);
                let (found, code) = (self.found.clone(), self.code.clone());
                let (file, link, dark) = (self.file.clone(), self.link.clone(), self.dark);
                let anchors = self.anchors.clone();
                // the ids a cell's parts take, apart from the rest
                self.made += 1000;
                Cell::drawn(self.named_by(cell), move |el| {
                    Drawing {
                        id: &id,
                        source: "",
                        file: file.clone(),
                        link: link.clone(),
                        base,
                        text: &text,
                        made,
                        found: found.clone(),
                        code: code.clone(),
                        in_link: false,
                        nested: false,
                        // A table's cells aren't placed, on the web either.
                        fading: Vec::new(),
                        dark,
                        held: None,
                        tags: 0,
                        anchors: anchors.clone(),
                        longs: Longs::default(),
                    }
                    .inline(el, &children)
                })
            })
            .collect()
    }

    /// Inline parts, added to `parent`.
    pub fn inline(&mut self, mut parent: El, nodes: &[Node]) -> El {
        let mut at = 0;
        while let Some(node) = nodes.get(at) {
            let (drawn, next) = self.html_inline(parent, nodes, at);
            parent = drawn;
            if let Some(next) = next {
                at = next;
                continue;
            }
            at += 1;
            parent = match node {
                Node::Text(text) => {
                    let at = text.position.as_ref().map(|it| it.start.offset);
                    self.words(parent, &text.value, at)
                }
                Node::Strong(strong) => {
                    parent.child(self.inline(El::new().tag("strong"), &strong.children))
                }
                Node::Emphasis(em) => parent.child(self.inline(
                    El::new().tag("em").style("font-style", "italic"),
                    &em.children,
                )),
                Node::Delete(del) => parent.child(
                    self.inline(
                        El::new()
                            .tag("del")
                            .style("text-decoration", "line-through"),
                        &del.children,
                    ),
                ),
                Node::InlineCode(code) => match self.named(&code.value) {
                    Some(found) => {
                        let id = self.next_id("ref");
                        parent.inline(CodeRef {
                            id,
                            found,
                            plain: false,
                            code: self.code.clone(),
                        })
                    }
                    None => {
                        let start = code.position.as_ref().map(|it| it.start.offset);
                        let bright = (self.fading.iter())
                            .find(|(words, _)| start.is_some_and(|at| words.contains(&at)));
                        let mut chip = el(&CODE, "code").tag("code").text(code.value.clone());
                        // It fades in as one.
                        if let Some((_, bright)) = bright {
                            chip = chip.style("opacity", bright.to_string());
                        }
                        parent.child(chip)
                    }
                },
                Node::Break(_) => parent.child(El::new().tag("br")),
                Node::Link(link) => {
                    let words: String = link
                        .children
                        .iter()
                        .map(|child| self.named_by(child))
                        .collect();
                    let title = link.title.as_deref();
                    let fill =
                        |drawing: &mut Self, link_: El| drawing.inline(link_, &link.children);
                    match safe_href(&link.url) {
                        true => self.out_link(parent, &link.url, title, &words, fill),
                        false => self.file_link(parent, &link.url, title, &words, fill),
                    }
                }
                Node::LinkReference(link) => self.inline(parent, &link.children),
                Node::Image(image) => {
                    self.image(parent, &image.url, &image.alt, image.title.as_deref(), None)
                }
                Node::ImageReference(image) => parent.text(image.alt.clone()),
                Node::Html(html) => parent.text(html.value.clone()),
                node => match node.children() {
                    Some(children) => self.inline(parent, children),
                    None => parent.text(node.to_string()),
                },
            };
        }
        parent
    }
}

impl Drawing<'_> {
    /// What a name names, where the host found it and it isn't inside a link.
    fn named(&self, name: &str) -> Option<FoundCode> {
        if self.in_link {
            return None;
        }
        self.found.as_ref()?.get(name).cloned()
    }

    /// Words, with the paths written into them that name code as the files they name.
    fn words(&mut self, mut parent: El, text: &str, from: Option<usize>) -> El {
        if self.found.is_none() || self.in_link {
            return self.said(parent, text, from);
        }
        let mut at = 0;
        for found in paths_in(text) {
            let Some(named) = self.named(&text[found.clone()]) else {
                continue;
            };
            if found.start > at {
                parent = self.said(parent, &text[at..found.start], from.map(|from| from + at));
            }
            let id = self.next_id("ref");
            parent = parent.inline(CodeRef {
                id,
                found: named,
                plain: true,
                code: self.code.clone(),
            });
            at = found.end;
        }
        if at < text.len() {
            parent = self.said(parent, &text[at..], from.map(|from| from + at));
        }
        parent
    }

    /// Words as they are, from where they stand in the source: what came in lately fading in.
    fn said(&self, parent: El, text: &str, from: Option<usize>) -> El {
        let Some(from) = from.filter(|_| !self.fading.is_empty()) else {
            return parent.text(text.to_owned());
        };
        super::fresh::pieces(text, from, &self.fading)
            .into_iter()
            .fold(parent, |parent, (piece, bright)| match bright {
                None => parent.text(piece.to_owned()),
                Some(bright) => parent.child(
                    El::new()
                        .tag("span")
                        .style("opacity", bright.to_string())
                        .text(piece.to_owned()),
                ),
            })
    }
}

/// How tall a list's item may be, from how much of the text it is.
fn tall(item: &Node) -> f32 {
    let bytes = (item.position()).map_or(0, |at| at.end.offset - at.start.offset);
    (bytes / 90 + 1) as f32 * 13. * 1.6
}

/// A fenced block's text, as code, with its copy waiting in the corner over a band the code keeps clear of; beside a
/// single line instead.
pub(super) fn code_block(copy: ElementId, text: &str, longs: Option<&Longs>) -> El {
    let words = SharedString::from(text.to_owned());
    let mut block = el(&STYLES, "block");
    if !text.contains('\n') {
        block = block.class(&STYLES, "oneLine");
    }
    let code = |text: &str| El::new().tag("code").text(text.to_owned());
    let pre = El::new().tag("pre");
    let parts = match longs {
        Some(_) => long::parts_of(text),
        None => Vec::new(),
    };
    let pre = match longs.filter(|_| !parts.is_empty()) {
        None => pre.child(code(text)),
        Some(longs) => {
            let host = div().id((copy.clone(), "lines"));
            // As many lines as it has, each as many as it wraps to.
            let guess = |at: usize| {
                let part = &text[parts[at].clone()];
                let rows = part.split('\n').map(|line| line.len() / 95 + 1);
                rows.sum::<usize>() as f32 * 11.5 * 1.6
            };
            longs.draw(
                copy.clone(),
                pre,
                host,
                (parts.len(), 0.),
                guess,
                |pre, at| {
                    let part = code(&text[parts[at].clone()]).style("display", "block");
                    pre.child(part.id((copy.clone(), format!("part-{at}"))))
                },
            )
        }
    };
    block
        .child(pre)
        // Drawn alone as it comes and goes with the pointer over the block, and not all that the text says with it.
        .element_like(
            el(&STYLES, "copy").tag("span"),
            css::kept((copy.clone(), "copy-kept"), words.clone(), move |_, _| {
                el(&STYLES, "copy")
                    .tag("span")
                    .id((copy.clone(), "code"))
                    .element(CopyButton::new(copy.clone(), words.clone()).ghost(true))
                    // the web's CopyButton says what it did in a span beside it, which the corner's gap spaces
                    .child(El::new().tag("span").attr("aria-live", "polite"))
            }),
        )
}

/// The names a text's blocks may name code by, in order: what is in backticks, and paths written into its words; none
/// in a link, a code block or HTML.
pub fn code_names_in(nodes: &[Node]) -> Vec<SharedString> {
    fn walk(nodes: &[Node], names: &mut Vec<SharedString>) {
        for node in nodes {
            match node {
                Node::Link(_) | Node::LinkReference(_) | Node::Code(_) | Node::Html(_) => {}
                Node::InlineCode(code) => {
                    if may_be_code(&code.value) {
                        names.push(code.value.clone().into());
                    }
                }
                Node::Text(text) => names.extend(
                    plain_paths(&text.value)
                        .into_iter()
                        .map(|path| SharedString::from(path.to_owned())),
                ),
                node => {
                    if let Some(children) = node.children() {
                        walk(children, names);
                    }
                }
            }
        }
    }
    let mut names = Vec::new();
    walk(nodes, &mut names);
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(name.clone()));
    names
}

/// Whether a link may be one: http or https.
pub fn safe_href(href: &str) -> bool {
    let lower = href.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// A GitHub alert (`> [!NOTE]` and what follows it): its kind, and the blocks in it.
fn alert_of(children: &[Node]) -> Option<(&'static str, Vec<Node>)> {
    static ALERT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\[!(note|tip|important|warning|caution)\][ \t]*(?:\n|$)")
            .expect("an alert's pattern")
    });
    let Some(Node::Paragraph(first)) = children.first() else {
        return None;
    };
    let Some(Node::Text(text)) = first.children.first() else {
        return None;
    };
    let found = ALERT.captures(&text.value)?;
    let kind = match found[1].to_ascii_lowercase().as_str() {
        "note" => "note",
        "tip" => "tip",
        "important" => "important",
        "warning" => "warning",
        _ => "caution",
    };
    let mut first = first.clone();
    let rest_text = text.value[found[0].len()..].to_owned();
    if rest_text.is_empty() {
        first.children.remove(0);
    } else if let Some(Node::Text(text)) = first.children.first_mut() {
        text.value = rest_text;
    }
    let mut rest = Vec::new();
    if !first.children.is_empty() {
        rest.push(Node::Paragraph(first));
    }
    rest.extend(children[1..].iter().cloned());
    Some((kind, rest))
}

fn alert_name(kind: &str, _text: &MarkdownText) -> String {
    let alerts = althar_words::words().kit.thread.markdown_alerts;
    match kind {
        "note" => alerts.note,
        "tip" => alerts.tip,
        "important" => alerts.important,
        "warning" => alerts.warning,
        _ => alerts.caution,
    }
    .to_owned()
}

/// A rule as the web draws an `<hr>` with no style of its own (`border: 1px inset gray` round nothing): a dark line over a
/// light one, in either theme.
pub(super) fn ruled(rule: El) -> El {
    rule.style("height", "2px")
        .style("border-top-width", "1px")
        .style("border-color", "#9a9a9a")
        .style("background", "#eeeeee")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a repository's file a tag is drawn as what it says, so it is no word of the heading it is in.
    #[test]
    fn a_tag_drawn_is_no_word_of_what_holds_it() {
        let blocks = blocks_of("##### Workers <sup><kbd>early access</kbd></sup> `now`");
        assert_eq!(words_drawn(&blocks[0]), "Workers early access now");
    }

    #[test]
    fn reads_blocks_without_their_definitions() {
        let blocks = blocks_of("# A\n\nWords [x][1].\n\n[1]: https://example.com\n\n- one\n- two");
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks[0], Node::Heading(_)));
        assert!(matches!(blocks[2], Node::List(_)));
    }

    #[test]
    fn what_stands_too_deep_is_its_words_alone_and_a_line_that_opens_too_much_is_as_written() {
        fn depth(node: &Node) -> usize {
            1 + (node.children().into_iter().flatten().map(depth).max()).unwrap_or(0)
        }
        for source in [
            format!("{} deep", ">".repeat(90)),
            format!("{}deep", "- ".repeat(90)),
            format!("{}deep{}", "**a ".repeat(200), " a**".repeat(200)),
        ] {
            let blocks = blocks_of(&source);
            assert!(depth(&blocks[0]) <= DEEPEST + 4, "{}", depth(&blocks[0]));
            assert!(words_of(&blocks[0]).contains("deep"));
        }
        // As many as anyone writes stand as they are.
        assert_eq!(depth(&blocks_of("> > > - > deep")[0]), 8);
        for line in ["> ".repeat(5000), "1. ".repeat(5000), "* + ".repeat(5000)] {
            let source = format!("Words.\n\n{line}deep");
            let blocks = blocks_of(&source);
            assert_eq!(blocks.len(), 1);
            assert_eq!(words_of(&blocks[0]), source);
        }
        assert!(!opens_too_many(&"-".repeat(500)));
        assert!(!opens_too_many(&"* ".repeat(40)));
    }

    #[test]
    fn a_link_is_one_only_when_http() {
        assert!(safe_href("https://docs.example.com"));
        assert!(!safe_href("javascript:alert(1)"));
        assert!(!safe_href("./notes.md"));
    }

    #[test]
    fn reads_an_alert() {
        let blocks = blocks_of("> [!WARNING]\n> Mind the budget.");
        let Node::Blockquote(quote) = &blocks[0] else {
            panic!("a blockquote")
        };
        let (kind, rest) = alert_of(&quote.children).expect("an alert");
        assert_eq!(kind, "warning");
        assert_eq!(words_of(&rest[0]), "Mind the budget.");
    }

    #[test]
    fn names_a_block_by_its_words() {
        let blocks = blocks_of("## Over the `limit`");
        assert_eq!(words_of(&blocks[0]), "Over the limit");
    }

    #[test]
    fn counts_the_blocks_without_the_blank_space_between_them_or_their_definitions() {
        let blocks = blocks_of("One.\n\n\n\nTwo.\n\n[ref]: https://example.com\n\nThree.");
        assert_eq!(blocks.len(), 3);
        assert_eq!(
            blocks.iter().map(words_of).collect::<Vec<_>>(),
            vec!["One.", "Two.", "Three."]
        );
    }

    #[test]
    fn reads_a_heading_of_each_rank() {
        let blocks = blocks_of("# Plan\n\n## Steps\n\n#### Detail\n\n###### Footnote");
        let ranks: Vec<u8> = blocks
            .iter()
            .map(|block| match block {
                Node::Heading(heading) => heading.depth,
                _ => 0,
            })
            .collect();
        assert_eq!(ranks, vec![1, 2, 4, 6]);
    }

    #[test]
    fn a_list_as_deep_by_its_indents_and_a_table_of_a_million_cells_show_as_they_are_written() {
        let nested = |deep: usize| {
            let lines = (0..deep).map(|at| format!("{}- item {at}", "  ".repeat(at)));
            lines.collect::<Vec<_>>().join("\n")
        };
        assert!(matches!(blocks_of(&nested(40))[0], Node::List(_)));
        let deep = nested(400);
        let blocks = blocks_of(&deep);
        assert!(matches!(blocks[..], [Node::Paragraph(_)]));
        assert_eq!(words_of(&blocks[0]), deep);
        // Code as far in is code.
        let code = format!("```\n{}x\n```", " ".repeat(300));
        assert!(matches!(blocks_of(&code)[0], Node::Code(_)));

        let table = |columns: usize, rows: usize| {
            let row = |cell: &str| format!("|{}\n", cell.repeat(columns));
            format!("{}{}{}", row("a|"), row("-|"), "|x|\n".repeat(rows))
        };
        assert!(matches!(blocks_of(&table(10, 1_000))[0], Node::Table(_)));
        let wide = format!("Before.\n\n{}", table(1_000, 1_000));
        let blocks = blocks_of(&wide);
        assert!(matches!(blocks[1], Node::Paragraph(_)));
        assert_eq!(words_of(&blocks[1]), wide["Before.\n\n".len()..].trim_end());
    }

    #[test]
    fn numbers_an_ordered_list_from_where_it_starts() {
        let blocks = blocks_of("3. Third\n4. Fourth\n\n---\n\n1. First\n2. Second");
        assert_eq!(blocks.len(), 3);
        let (Node::List(later), Node::ThematicBreak(_), Node::List(first)) =
            (&blocks[0], &blocks[1], &blocks[2])
        else {
            panic!("two lists round a rule")
        };
        assert!(later.ordered && first.ordered);
        assert_eq!(later.start, Some(3));
        assert_eq!(first.start, Some(1));
        assert_eq!(
            later.children.iter().map(words_of).collect::<Vec<_>>(),
            vec!["Third", "Fourth"]
        );
    }

    #[test]
    fn tells_which_of_a_task_lists_items_are_done() {
        let blocks = blocks_of("- [x] Write the test\n- [ ] Ship it");
        let Node::List(list) = &blocks[0] else {
            panic!("a list")
        };
        let done: Vec<Option<bool>> = list
            .children
            .iter()
            .map(|item| match item {
                Node::ListItem(item) => item.checked,
                _ => None,
            })
            .collect();
        assert_eq!(done, vec![Some(true), Some(false)]);
    }

    #[test]
    fn reads_a_loose_items_paragraphs_and_a_nested_list_inside_it() {
        let blocks = blocks_of("- One\n\n  More of one\n- Two\n  - Under two");
        let Node::List(list) = &blocks[0] else {
            panic!("a list")
        };
        let (Node::ListItem(one), Node::ListItem(two)) = (&list.children[0], &list.children[1])
        else {
            panic!("two items")
        };
        assert_eq!(one.children.len(), 2);
        assert!(one.children.iter().all(|c| matches!(c, Node::Paragraph(_))));
        assert!(matches!(two.children[1], Node::List(_)));
        assert_eq!(words_of(&two.children[1]), "Under two");
    }

    #[test]
    fn reads_the_words_of_emphasis_strong_struck_out_and_code_as_themselves() {
        let blocks = blocks_of("Some *care*, **force**, ~~old~~ and `a < b`.");
        assert_eq!(words_of(&blocks[0]), "Some care, force, old and a < b.");
        let Node::Paragraph(paragraph) = &blocks[0] else {
            panic!("a paragraph")
        };
        assert!(
            paragraph
                .children
                .iter()
                .any(|n| matches!(n, Node::Emphasis(_)))
        );
        assert!(
            paragraph
                .children
                .iter()
                .any(|n| matches!(n, Node::Strong(_)))
        );
        assert!(
            paragraph
                .children
                .iter()
                .any(|n| matches!(n, Node::Delete(_)))
        );
        assert!(
            paragraph
                .children
                .iter()
                .any(|n| matches!(n, Node::InlineCode(_)))
        );
    }

    #[test]
    fn keeps_a_hard_line_break_and_reads_escaped_characters_as_the_characters() {
        let blocks = blocks_of("First line  \nSecond \\*line\\* &amp; more");
        let Node::Paragraph(paragraph) = &blocks[0] else {
            panic!("a paragraph")
        };
        assert!(
            paragraph
                .children
                .iter()
                .any(|n| matches!(n, Node::Break(_)))
        );
        assert_eq!(words_of(&blocks[0]), "First line Second *line* & more");
    }

    #[test]
    fn links_only_to_the_web() {
        let blocks = blocks_of(
            "[The docs](https://example.com/docs \"Read them\") and [a script](javascript:alert(1))",
        );
        let Node::Paragraph(paragraph) = &blocks[0] else {
            panic!("a paragraph")
        };
        let links: Vec<(&str, bool)> = paragraph
            .children
            .iter()
            .filter_map(|n| match n {
                Node::Link(link) => Some((link.url.as_str(), safe_href(&link.url))),
                _ => None,
            })
            .collect();
        assert_eq!(
            links,
            vec![
                ("https://example.com/docs", true),
                ("javascript:alert(1)", false)
            ]
        );
        assert!(safe_href("HTTP://example.com"));
        assert!(!safe_href("mailto:a@example.com"));
        assert!(!safe_href("//example.com"));
    }

    #[test]
    fn reads_an_image_as_its_words() {
        let blocks = blocks_of("See ![the chart of builds](https://example.com/chart.png).");
        assert_eq!(words_of(&blocks[0]), "See the chart of builds.");
    }

    #[test]
    fn reads_raw_html_as_html_nodes_to_show_as_text() {
        let blocks = blocks_of("<div onclick=\"x()\">Block</div>\n\nAn <b>inline</b> tag.");
        assert!(matches!(blocks[0], Node::Html(_)));
        assert_eq!(words_of(&blocks[0]), "<div onclick=\"x()\">Block</div>");
        assert_eq!(words_of(&blocks[1]), "An <b>inline</b> tag.");
    }

    #[test]
    fn reads_a_quote_a_rule_and_a_table() {
        let blocks = blocks_of(
            "> Quoted **words**\n\n***\n\n| Step | State |\n| :-- | --: |\n| Build | *done* |",
        );
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks[0], Node::Blockquote(_)));
        assert!(matches!(blocks[1], Node::ThematicBreak(_)));
        let Node::Table(table) = &blocks[2] else {
            panic!("a table")
        };
        assert_eq!(table.align, vec![AlignKind::Left, AlignKind::Right]);
        assert_eq!(table.children.len(), 2);
        assert_eq!(words_of(&table.children[0]), "StepState");
        assert_eq!(words_of(&table.children[1]), "Builddone");
    }

    #[test]
    fn reads_a_fenced_block_with_its_exact_text_and_no_trailing_newline() {
        let code = "Refund the charge.\n\n  Keep the key:  `idem-1`\n<tag>";
        let blocks = blocks_of(&format!("```text\n{code}\n```\n\n```\none\n```"));
        assert_eq!(blocks.len(), 2);
        let Node::Code(first) = &blocks[0] else {
            panic!("code")
        };
        assert_eq!(first.value, code);
        assert_eq!(first.lang.as_deref(), Some("text"));
        assert!(matches!(blocks[1], Node::Code(_)));
    }

    #[test]
    fn names_code_by_backticks_and_paths_but_not_in_links_code_blocks_or_html() {
        let blocks = blocks_of(
            "Open `src/a.ts` and src/b.ts, not [`src/c.ts`](https://x.com) or <i>`src/d.ts`</i>.\n\n```\nsrc/e.ts\n```\n\nAgain `src/a.ts`.",
        );
        let names: Vec<String> = code_names_in(&blocks)
            .into_iter()
            .map(|name| name.to_string())
            .collect();
        assert!(names.contains(&"src/a.ts".to_owned()), "{names:?}");
        assert!(
            !names.iter().any(|n| n == "src/c.ts" || n == "src/e.ts"),
            "{names:?}"
        );
        // each once
        assert_eq!(names.iter().filter(|n| *n == "src/a.ts").count(), 1);
    }
}
