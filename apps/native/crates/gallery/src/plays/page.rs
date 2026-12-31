//! What a frame shows a play, as Testing Library would find it in the DOM: the nodes of the accessibility tree GPUI
//! published (the same tree `case.json`'s nodes come from), each with what the kit recorded of it (its box, its
//! layer, the states the tree's JSON leaves out, the lines painted inside it); the text painted, in blocks as an
//! element holds its words (a line wrapped is one block), each in the part it was painted in; and focus.

use std::{collections::HashMap, ops::Range};

use althar_kit::observe;
use anyhow::{Context as _, Result};
use gpui_kit::{Bounds, PaintedText, Pixels, accesskit, point, px, size};
use serde_json::Value;

use super::{
    host::{Published, tree_of},
    script::collapse,
};
use althar_case::roles;

/// A node of the tree, as a play reads it.
#[derive(Clone, Debug, Default)]
pub struct Node {
    /// Its id in the AccessKit tree: stable from frame to frame while its part is drawn.
    pub id: u64,
    pub parent: Option<u64>,
    /// Its ARIA role (`button`), where it has one the README names.
    pub role: Option<&'static str>,
    pub name: String,
    pub description: String,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    /// What a pointer resting on it shows: the web's `title`.
    pub tooltip: Option<String>,
    pub level: Option<u64>,
    /// `aria-checked` (or `aria-pressed` on a button): `"true"`, `"false"` or `"mixed"`.
    pub toggled: Option<&'static str>,
    pub pressable: bool,
    pub expanded: Option<bool>,
    pub selected: Option<bool>,
    pub disabled: bool,
    pub required: bool,
    pub invalid: bool,
    pub busy: bool,
    pub modal: bool,
    /// Painted at no opacity at all, its own times what it stands in.
    pub transparent: bool,
    pub readonly: bool,
    pub current: Option<String>,
    pub haspopup: Option<String>,
    pub live: Option<String>,
    pub url: Option<String>,
    pub shortcut: Option<String>,
    pub orientation: Option<String>,
    pub numbers: [Option<f64>; 3],
    /// Its words selected, or its caret, as places in its value; where native publishes them.
    pub selection: Option<(usize, usize)>,
    /// The attributes the kit's CSS engine drew it with (`aria-busy`, `data-status`), as the web's element has them.
    pub attrs: Vec<(String, String)>,
    pub bounds: Bounds<Pixels>,
    pub layer: usize,
    /// The lines painted inside it, as indices into [`Page::lines`].
    pub lines: Range<usize>,
}

/// A line of text painted.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    /// From its first glyph to its last, its font's ascent to its descent, as `case.json` gives a line's box.
    pub bounds: Bounds<Pixels>,
    pub opacity: f32,
    /// The part it was painted in, the innermost.
    pub node: Option<u64>,
    pub layer: usize,
    pub mask: Bounds<Pixels>,
    height: Pixels,
}

#[cfg(test)]
impl Line {
    /// One painted at an opacity, for a test.
    pub fn painted(bounds: Bounds<Pixels>, opacity: f32) -> Line {
        Line {
            text: "words".to_owned(),
            bounds,
            opacity,
            node: None,
            layer: 0,
            mask: bounds,
            height: bounds.size.height,
        }
    }
}

/// Text as an element holds it: the lines of one wrapped run of words.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub text: String,
    pub lines: Range<usize>,
    pub bounds: Bounds<Pixels>,
    pub opacity: f32,
    pub node: Option<u64>,
    pub layer: usize,
    /// Cut with "…": the element holds more than shows.
    pub cut: bool,
}

/// A frame as a play reads it.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// In the document's order: the page's, then each overlay's, as the web's portals come at the end of the body.
    pub nodes: Vec<Node>,
    by_id: HashMap<u64, usize>,
    pub lines: Vec<Line>,
    pub blocks: Vec<Block>,
    /// The node GPUI says has focus, and the descendant a focused container says is active.
    pub focus: Option<u64>,
    pub active: Option<u64>,
    /// The element of the CSS engine's that has focus, which may be no node; and whether focus shows, as the last
    /// input was the keyboard's (`:focus-visible`).
    pub focus_dom: Option<usize>,
    pub focus_shows: bool,
    /// How many of the display's pixels a pixel is.
    pub scale: f32,
    /// The layer of the lowest modal dialog, where one is open.
    pub modal: Option<usize>,
    /// The story's root (`#storybook-root`) and the viewport.
    pub root: Bounds<Pixels>,
    pub viewport: Bounds<Pixels>,
    /// The elements the kit's CSS engine drew, each after what it stands in: what a selector finds.
    pub dom: Vec<observe::Dom>,
    /// The elements by where they are in their trees, and those drawn at each place of another's; the lines painted
    /// at one.
    places: HashMap<observe::Place, usize>,
    drawn: HashMap<observe::Place, Vec<usize>>,
    slots: HashMap<observe::Place, Range<usize>>,
    /// The element that is each node, where the engine drew it.
    dom_by_node: HashMap<u64, usize>,
}

impl Page {
    pub fn read(
        published: &Published,
        root: Bounds<Pixels>,
        viewport: Bounds<Pixels>,
    ) -> Result<Page> {
        let tree: Value =
            serde_json::from_str(tree_of(published)?).context("the accessibility tree is JSON")?;
        let all = tree["nodes"].as_object().context("the tree has nodes")?;
        // What is under a modal dialog is hidden, as Testing Library's queries pass over what `aria-hidden` hides.
        let modal = observe::modal_layer(&published.nodes);
        let recorded: HashMap<u64, &observe::Node> =
            published.nodes.iter().map(|node| (node.id, node)).collect();
        let id_of =
            |key: &str| -> Option<u64> { all.get(key)?["accesskit_id"].as_str()?.parse().ok() };

        let mut nodes = Vec::new();
        // Depth first from the root, each with the nearest node above it that the kit recorded.
        let mut stack: Vec<(String, Option<u64>)> = tree["root"]
            .as_str()
            .map(|root| vec![(root.to_owned(), None)])
            .unwrap_or_default();
        while let Some((key, parent)) = stack.pop() {
            let Some(json) = all.get(&key) else { continue };
            let id = id_of(&key);
            let mut holds = parent;
            if let Some(record) = id
                .and_then(|id| recorded.get(&id))
                .filter(|record| modal.is_none_or(|modal| record.layer >= modal))
            {
                let mut node = node_of(&json["aria"], record, parent);
                node.selection = selection_of(json, all);
                nodes.push(node);
                holds = id;
            }
            if let Some(children) = json["children"].as_array() {
                for child in children.iter().rev().filter_map(Value::as_str) {
                    stack.push((child.to_owned(), holds));
                }
            }
        }
        // The page first, then each overlay in the order it opened; the tree's order within each.
        nodes.sort_by_key(|node| node.layer);
        let by_id = nodes
            .iter()
            .enumerate()
            .map(|(at, node)| (node.id, at))
            .collect();

        let mut page = Page {
            modal,
            nodes,
            by_id,
            lines: Vec::new(),
            blocks: Vec::new(),
            // Where GPUI's focus is on a part with no node, the part that says that focus is its own.
            focus: tree["gpui_focus"].as_str().and_then(id_of).or_else(|| {
                published
                    .nodes
                    .iter()
                    .find(|node| node.focused)
                    .map(|node| node.id)
            }),
            active: tree["active_descendant_focus"].as_str().and_then(id_of),
            focus_dom: None,
            focus_shows: published.keyboard,
            scale: published.scale,
            root,
            viewport,
            dom: with_spans(&published.dom),
            places: HashMap::new(),
            drawn: HashMap::new(),
            slots: published.slots.clone(),
            dom_by_node: HashMap::new(),
        };
        page.know_dom();
        page.focus_dom = (page.dom.iter()).position(|element| {
            published.focused.is_some()
                && (element.interactive.as_ref())
                    .is_some_and(|kept| kept.focus == published.focused)
        });
        page.lines = published
            .lines
            .iter()
            .enumerate()
            .map(|(at, line)| page.line_of(at, line))
            .collect();
        page.blocks = blocks(&page.lines);
        Ok(page)
    }

    pub fn node(&self, id: u64) -> Option<&Node> {
        self.by_id.get(&id).map(|&at| &self.nodes[at])
    }

    /// Whether `inner` is `outer` or inside it, in the same layer: a part of an overlay opened from inside another
    /// floats over the page as the web's portal does, outside what opened it.
    pub fn holds(&self, outer: u64, inner: u64) -> bool {
        let (Some(outside), Some(mut at)) = (self.node(outer), self.node(inner)) else {
            return false;
        };
        if at.layer != outside.layer {
            return false;
        }
        loop {
            if at.id == outer {
                return true;
            }
            match at.parent.and_then(|parent| self.node(parent)) {
                Some(parent) => at = parent,
                None => return false,
            }
        }
    }

    /// Whether the middle of a part of an overlay is drawn past the edge of the dialog that holds it.
    pub fn past_its_panel(&self, id: u64) -> bool {
        let Some(node) = self.node(id) else {
            return false;
        };
        let mut at = node;
        while let Some(parent) = at.parent.and_then(|parent| self.node(parent)) {
            if parent.layer != node.layer {
                return false;
            }
            if parent.role == Some("dialog") {
                return !parent.bounds.contains(&node.bounds.center());
            }
            at = parent;
        }
        false
    }

    /// The nodes a node holds, itself first.
    pub fn within(&self, outer: u64) -> impl Iterator<Item = &Node> {
        self.nodes
            .iter()
            .filter(move |node| self.holds(outer, node.id))
    }

    /// Which element is at each place, and which is each node.
    fn know_dom(&mut self) {
        for (at, element) in self.dom.iter().enumerate() {
            self.places.insert(element.place, at);
            if let Some(place) = element.within {
                self.drawn.entry(place).or_default().push(at);
            }
            if let Some(node) = element.node {
                self.dom_by_node.insert(node, at);
            }
        }
    }

    /// The element of the CSS engine's that is a node, where one is.
    pub fn dom_of_node(&self, id: u64) -> Option<usize> {
        self.dom_by_node.get(&id).copied()
    }

    /// What an element says, in the document's order, as `textContent` reads it.
    fn says(&self, at: usize, out: &mut String) {
        let element = &self.dom[at];
        // Recorded round a component's own part, in no tree of the engine's (a popover's panel, for its inline width):
        // it says what is drawn in it.
        if element.says.is_empty() && element.place == observe::Place::default() {
            let inner: Vec<usize> = (0..self.dom.len())
                .filter(|&one| self.dom[one].parent == Some(at) && !self.is_span(one))
                .collect();
            return self.slot_says(&inner, &element.lines, out);
        }
        for said in &element.says {
            match said {
                observe::Says::Words(words) => out.push_str(words),
                observe::Says::Element(place) => {
                    if let Some(&inner) = self.places.get(place) {
                        self.says(inner, out);
                    }
                }
                observe::Says::Slot(place) => {
                    match (self.drawn.get(place), self.slots.get(place)) {
                        (Some(inner), Some(lines)) => self.slot_says(inner, lines, out),
                        (Some(inner), None) => {
                            inner.iter().for_each(|&inner| self.says(inner, out));
                        }
                        // Drawn by GPUI alone: what it painted there.
                        (None, Some(lines)) => out.push_str(&self.painted_in(lines, None)),
                        (None, None) => {}
                    }
                }
            }
        }
    }

    /// What a foreign element says that holds elements of the engine's beside words GPUI drew for it alone (an answered
    /// ask's line, and its Undo): each in the order it was painted.
    fn slot_says(&self, inner: &[usize], lines: &Range<usize>, out: &mut String) {
        let mut at = lines.start;
        // The words painted between two of its elements, apart from what is before them.
        let between = |lines: Range<usize>, out: &mut String| {
            let words = self.painted_in(&lines, None);
            if !words.is_empty() && !out.is_empty() && !out.ends_with(char::is_whitespace) {
                out.push(' ');
            }
            out.push_str(&words);
            !words.is_empty()
        };
        for &element in inner {
            let own = &self.dom[element].lines;
            let apart = own.start > at && between(at..own.start, out);
            if apart && !own.is_empty() && !out.ends_with(char::is_whitespace) {
                out.push(' ');
            }
            self.says(element, out);
            at = at.max(own.end);
        }
        if at < lines.end {
            between(at..lines.end, out);
        }
    }

    /// The words of a node, as its text content has them: what its element says, or, where the engine drew none for
    /// it, each block inside it, in the order they were painted.
    pub fn text_of(&self, id: u64) -> String {
        // An element a component made by hand, for what a play reads of it, says none of what is in it: a popover's panel.
        let said = (self.dom_of_node(id)).filter(|&at| !self.dom[at].says.is_empty());
        if let Some(at) = said {
            return self.dom_text(at);
        }
        let Some(node) = self.node(id) else {
            return String::new();
        };
        // An inline element with a role, set as a span in a line of another's words (`<output>` in a headline): the
        // line is that element's, and the span has its own words.
        let role = |at: usize| match self.dom[at].tag.as_ref() {
            "output" => Some("status"),
            _ => (self.dom[at].attrs.iter())
                .find(|(name, _)| name.as_ref() == "role")
                .map(|(_, role)| role.as_ref()),
        };
        if node.lines.is_empty()
            && let Some(span) = (0..self.dom.len()).find(|&at| {
                self.is_span(at)
                    && self.dom[at].layer == node.layer
                    && self.dom[at].bounds.contains(&node.bounds.center())
                    && role(at).is_some()
                    && role(at) == node.role
            })
        {
            return self.dom[span].text.to_string();
        }
        self.painted_in(&node.lines, Some(node.layer))
    }

    /// The words painted among `lines`, on one layer where one is given.
    fn painted_in(&self, lines: &Range<usize>, layer: Option<usize>) -> String {
        self.blocks
            .iter()
            .filter(|block| {
                block.lines.start >= lines.start
                    && block.lines.end <= lines.end
                    && layer.is_none_or(|layer| block.layer == layer)
            })
            .fold(
                (String::new(), None::<&Block>),
                |(mut words, before), block| {
                    // Words set apart on one line (a name in another face between two words) were the web's words
                    // with a space between: a gap where nothing was painted, as wide as a space or more. Not
                    // between two elements of the CSS engine's, which holds the document's own words and spaces:
                    // a gap there is the layout's (a flex row's `gap`), and the web's text content has none.
                    if let Some(before) = before {
                        let on_one_line = (block.bounds.center().y - before.bounds.center().y)
                            .abs()
                            < before.bounds.size.height.min(block.bounds.size.height) / 2.;
                        let gap = block.bounds.left() - before.bounds.right();
                        if on_one_line
                            && gap >= px(2.)
                            && !(self.in_engine(before) && self.in_engine(block))
                            && !words.ends_with(char::is_whitespace)
                            && !block.text.starts_with(char::is_whitespace)
                        {
                            words.push(' ');
                        }
                    }
                    words.push_str(&block.text);
                    (words, Some(block))
                },
            )
            .0
    }

    /// Whether a block of text was painted by an element of the kit's CSS engine.
    fn in_engine(&self, block: &Block) -> bool {
        self.dom.iter().any(|element| {
            element.layer == block.layer
                && element.lines.start <= block.lines.start
                && block.lines.end <= element.lines.end
                && !element.lines.is_empty()
        })
    }

    /// The words an element of the CSS engine's holds, as [`Page::text_of`] reads a node's.
    pub fn dom_text(&self, at: usize) -> String {
        let mut said = String::new();
        if at < self.dom.len() {
            self.says(at, &mut said);
        }
        said
    }

    /// The element a component is drawn as, where it is a component's own root: what its consumer made with nothing but
    /// the component in it, in the same box.
    pub fn worn(&self, at: usize) -> Option<usize> {
        let outer = self.dom[at].parent?;
        let alone = (0..self.dom.len()).all(|one| one == at || self.dom[one].parent != Some(outer));
        (alone && self.dom[outer].bounds == self.dom[at].bounds && self.dom[outer].text.is_empty())
            .then_some(outer)
    }

    /// Whether an element of the CSS engine's is a span set in another's line of text ([`with_spans`]).
    pub fn is_span(&self, at: usize) -> bool {
        self.dom
            .get(at)
            .is_some_and(|element| element.attrs.iter().any(|(name, _)| name == SPAN))
    }

    /// Whether the CSS engine's element `outer` holds `inner`, or is it.
    pub fn dom_holds(&self, outer: usize, inner: usize) -> bool {
        let mut at = Some(inner);
        while let Some(index) = at {
            if index == outer {
                return true;
            }
            at = self.dom.get(index).and_then(|element| element.parent);
        }
        false
    }

    fn line_of(&self, at: usize, line: &PaintedText) -> Line {
        // The innermost part it was painted in: the narrowest whose lines hold it.
        let node = self
            .nodes
            .iter()
            .filter(|node| node.lines.contains(&at))
            .min_by_key(|node| node.lines.len())
            .map(|node| (node.id, node.layer));
        let (ascent, descent) = (line.ascent.round(), line.descent.round());
        let glyphs = Bounds::new(
            point(
                line.bounds.origin.x,
                line.bounds.origin.y + line.baseline - ascent,
            ),
            size(line.bounds.size.width, ascent + descent),
        );
        Line {
            text: line.text.to_string(),
            bounds: line.paint_scale.map_bounds(glyphs),
            opacity: line.opacity,
            node: node.map(|(id, _)| id),
            // Text outside every part is the page's, but where an element drawn over the page holds it.
            layer: node.map_or_else(
                || {
                    (self.dom.iter())
                        .filter(|element| element.lines.contains(&at))
                        .min_by_key(|element| element.lines.len())
                        .map_or(0, |element| element.layer)
                },
                |(_, layer)| layer,
            ),
            mask: line.content_mask,
            height: line.paint_scale.map_bounds(line.bounds).size.height,
        }
    }
}

/// The lines grouped as their elements hold them: a line that wraps on from the one before, in the same part and the
/// same clip, right under it at the same height, is one block with it.
fn blocks(lines: &[Line]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let wraps_on = at > 0 && blocks.last().is_some_and(|block| block.lines.end == at) && {
            let before = &lines[at - 1];
            before.node == line.node
                && before.mask == line.mask
                && (before.height - line.height).abs() < px(0.5)
                && (line.bounds.top() - before.bounds.top() - before.height).abs() < px(0.5)
        };
        match blocks.last_mut() {
            Some(block) if wraps_on => {
                block.text = format!("{} {}", block.text, line.text.trim());
                block.lines.end = at + 1;
                block.bounds = block.bounds.union(&line.bounds);
                block.opacity = block.opacity.max(line.opacity);
                block.cut = line.text.trim_end().ends_with('…');
            }
            _ => blocks.push(Block {
                text: collapse(&line.text),
                lines: at..at + 1,
                bounds: line.bounds,
                opacity: line.opacity,
                node: line.node,
                layer: line.layer,
                cut: line.text.trim_end().ends_with('…'),
            }),
        }
    }
    for block in &mut blocks {
        block.text = collapse(&block.text);
    }
    blocks
}

/// What is selected of a field's text, from where it was begun to where it was brought, in UTF-16 units from the start
/// as a page counts them: read off the runs its text is published in.
fn selection_of(field: &Value, all: &serde_json::Map<String, Value>) -> Option<(usize, usize)> {
    let Some(selected) = field["aria"]["text_selection"].as_array() else {
        // Said by what the field is made of, where it isn't the one that holds the text.
        let inside = field["children"].as_array()?.iter();
        return inside
            .filter_map(|child| all.get(child.as_str()?))
            .find_map(|child| selection_of(child, all));
    };
    let place = |end: &Value| {
        let (run, characters) = (end[0].as_str()?, end[1].as_u64()? as usize);
        let mut before = 0;
        for child in field["children"].as_array()? {
            let child = all.get(child.as_str()?)?;
            let text = child["aria"]["value"].as_str().unwrap_or_default();
            if child["accesskit_id"].as_str() != Some(run) {
                before += text.encode_utf16().count();
                continue;
            }
            // An empty line's run says no lengths: the caret is at its start.
            let lengths = child["aria"]["character_lengths"].as_array();
            let bytes: usize = (lengths.into_iter().flatten())
                .take(characters)
                .filter_map(Value::as_u64)
                .sum::<u64>() as usize;
            return Some(before + text.get(..bytes)?.encode_utf16().count());
        }
        None
    };
    Some((place(selected.first()?)?, place(selected.get(1)?)?))
}

fn node_of(aria: &Value, record: &observe::Node, parent: Option<u64>) -> Node {
    let text = |key: &str| aria[key].as_str().map(collapse);
    let raw = aria["role"].as_str().unwrap_or_default();
    let node: &accesskit::Node = &record.node;
    let pressable = raw == "ToggleButton" || raw == "Button";
    Node {
        id: record.id,
        parent,
        // A table's cells, which a capture leaves out and a query finds.
        role: roles::aria(raw).or_else(|| (raw == "Cell").then_some("cell")),
        name: text("label").unwrap_or_default(),
        description: text("description").unwrap_or_default(),
        // A field of several lines keeps its lines, as a browser gives its value.
        value: aria["value"].as_str().map(|value| match raw {
            "MultilineTextInput" => value.to_owned(),
            _ => collapse(value),
        }),
        placeholder: text("placeholder"),
        tooltip: text("tooltip"),
        level: aria["level"].as_u64(),
        toggled: match aria["toggled"].as_str() {
            Some("True") => Some("true"),
            Some("False") => Some("false"),
            Some("Mixed") => Some("mixed"),
            _ => None,
        },
        pressable,
        expanded: aria["expanded"].as_bool(),
        selected: aria["selected"].as_bool(),
        disabled: node.is_disabled(),
        required: node.is_required(),
        invalid: node.invalid().is_some(),
        busy: node.is_busy(),
        modal: node.is_modal(),
        readonly: node.is_read_only(),
        current: node
            .aria_current()
            .map(|current| format!("{current:?}").to_lowercase()),
        haspopup: node
            .has_popup()
            .map(|popup| format!("{popup:?}").to_lowercase()),
        live: node.live().map(|live| format!("{live:?}").to_lowercase()),
        url: node.url().map(str::to_owned),
        shortcut: node.keyboard_shortcut().map(str::to_owned),
        orientation: aria["orientation"].as_str().map(str::to_lowercase),
        attrs: record
            .said
            .iter()
            .flat_map(|said| &said.attrs)
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        selection: None,
        numbers: [
            aria["numeric_value"].as_f64(),
            aria["min_numeric_value"].as_f64(),
            aria["max_numeric_value"].as_f64(),
        ],
        bounds: record.bounds,
        layer: record.layer,
        transparent: record.opacity == 0.,
        lines: record.lines.clone(),
    }
}

/// A number as JavaScript writes it: `352`, not `352.0`.
pub fn number_text(number: f64) -> String {
    if number.fract() == 0. && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

impl Node {
    /// The attribute an element of the web would carry for what this node publishes, where it publishes it: what a
    /// play's `toHaveAttribute` reads. `None` for an attribute the node doesn't have, and for one native never
    /// publishes (a class, or a `data-*` the kit's CSS engine didn't draw it with), which the check says.
    pub fn attribute(&self, name: &str) -> Option<String> {
        if let Some((_, value)) = self.attrs.iter().find(|(attr, _)| attr == name) {
            return Some(value.clone());
        }
        let flag = |set: bool| set.then(|| "true".to_owned());
        let [now, min, max] = self.numbers;
        match name {
            "aria-checked" if !self.pressable => self.toggled.map(str::to_owned),
            "aria-pressed" if self.pressable => self.toggled.map(str::to_owned),
            "aria-expanded" => self.expanded.map(|expanded| expanded.to_string()),
            "aria-selected" => self.selected.map(|selected| selected.to_string()),
            "aria-disabled" => flag(self.disabled),
            "disabled" => self.disabled.then(String::new),
            "aria-busy" => flag(self.busy),
            "aria-invalid" => flag(self.invalid),
            "aria-required" => flag(self.required),
            "required" => self.required.then(String::new),
            "aria-readonly" => flag(self.readonly),
            "readonly" => self.readonly.then(String::new),
            "aria-modal" => flag(self.modal),
            "aria-current" => self.current.clone(),
            "aria-haspopup" => self.haspopup.clone(),
            "aria-live" => self.live.clone(),
            "aria-level" => self.level.map(|level| level.to_string()),
            "aria-label" => (!self.name.is_empty()).then(|| self.name.clone()),
            "aria-description" => (!self.description.is_empty()).then(|| self.description.clone()),
            "aria-valuenow" => now.map(number_text),
            "aria-valuemin" => min.map(number_text),
            "aria-valuemax" => max.map(number_text),
            "aria-valuetext" => self.value.clone(),
            "aria-keyshortcuts" => self.shortcut.clone(),
            "aria-orientation" => self.orientation.clone(),
            "role" => self.role.map(str::to_owned),
            "placeholder" => self.placeholder.clone(),
            "title" => self.tooltip.clone(),
            "href" => self.url.clone(),
            "value" => self.value.clone(),
            _ => None,
        }
    }

    /// Whether native publishes the attribute at all, so a check of it says what native can't, rather than that it's
    /// missing.
    pub fn publishes(name: &str) -> bool {
        name.starts_with("aria-")
            || matches!(
                name,
                "disabled"
                    | "required"
                    | "readonly"
                    | "role"
                    | "placeholder"
                    | "title"
                    | "href"
                    | "value"
            )
    }
}

/// The attribute a span's record carries, which no element of the web's has: what marks it a span.
const SPAN: &str = "\u{0}span";

/// The CSS engine's elements with the spans set in their lines of text ([`observe::DomSpan`]) as elements of their
/// own, each after the element it is in and in the order it was set, as the web's document has them: in the same box,
/// lines and layer as that element, and its words all that it holds.
pub(crate) fn with_spans(dom: &[observe::Dom]) -> Vec<observe::Dom> {
    let mut moved = Vec::with_capacity(dom.len());
    let mut out: Vec<observe::Dom> = Vec::with_capacity(dom.len());
    for element in dom {
        let at = out.len();
        moved.push(at);
        let mut own = element.clone();
        own.parent = element.parent.map(|parent| moved[parent]);
        own.spans = Vec::new();
        out.push(own);
        for span in &element.spans {
            let mut attrs = span.attrs.clone();
            attrs.push((SPAN.into(), "".into()));
            out.push(observe::Dom {
                tag: span.tag.clone(),
                classes: span.classes.clone(),
                attrs,
                bounds: match span.hidden {
                    true => Default::default(),
                    false => element.bounds,
                },
                parent: Some(span.parent.map_or(at, |parent| at + 1 + parent)),
                layer: element.layer,
                lines: element.lines.clone(),
                visible: element.visible && !span.hidden,
                text: span.text.clone(),
                says: span.says.clone(),
                place: span.place,
                within: None,
                kept: None,
                node: None,
                interactive: None,
                spans: Vec::new(),
                style: Vec::new(),
                computed: element.computed.clone(),
                over: false,
                carried: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use althar_kit::observe::{Dom, DomSpan, Says};
    use gpui_kit::Bounds;

    use serde_json::json;

    use super::{Block, Page, selection_of, with_spans};

    #[test]
    fn a_caret_on_an_empty_last_line_is_after_all_there_is() {
        let run = |id: &str, aria: serde_json::Value| json!({ "accesskit_id": id, "aria": aria });
        let all = json!({
            "one": run("1", json!({ "value": "né\n", "character_lengths": [1, 2, 1] })),
            "two": run("2", json!({ "value": "" })),
        });
        let field = |from: u32, to: &str, at: u32| {
            json!({
                "aria": { "text_selection": [["1", from], [to, at]] },
                "children": ["one", "two"],
            })
        };
        let all = all.as_object().expect("a map");
        assert_eq!(selection_of(&field(1, "2", 0), all), Some((1, 3)));
        assert_eq!(selection_of(&field(0, "1", 2), all), Some((0, 2)));
    }

    fn element(place: u32, says: Vec<Says>, parent: Option<usize>) -> Dom {
        Dom {
            tag: "div".into(),
            classes: Vec::new(),
            attrs: Vec::new(),
            bounds: Bounds::default(),
            parent,
            layer: 0,
            lines: 0..0,
            visible: true,
            text: Default::default(),
            says,
            place: (1, place),
            within: None,
            kept: None,
            node: None,
            interactive: None,
            spans: Vec::new(),
            style: Vec::new(),
            computed: Vec::new(),
            over: false,
            carried: None,
        }
    }

    /// `<div>Reviewed by <b>GPT</b> and <Mark/></div>`: an element's text is its words and its children's in the
    /// document's order, a span's and a component's drawn in its place among them, whatever order they were painted
    /// in and however they were cut.
    #[test]
    fn an_element_says_its_words_in_the_documents_order() {
        let mut line = element(
            0,
            vec![
                Says::Words("Reviewed by ".into()),
                Says::Element((1, 1)),
                Says::Words(" and ".into()),
                Says::Slot((1, 2)),
            ],
            None,
        );
        line.spans = vec![DomSpan {
            tag: "b".into(),
            text: "GPT".into(),
            says: vec![Says::Words("GPT".into())],
            place: (1, 1),
            ..Default::default()
        }];
        let mut mark = element(0, vec![Says::Words("Claude".into())], Some(0));
        (mark.place, mark.within) = ((2, 0), Some((1, 2)));
        let mut page = Page {
            dom: with_spans(&[line, mark]),
            ..Default::default()
        };
        page.know_dom();
        assert_eq!(page.dom_text(0), "Reviewed by GPT and Claude");
        assert_eq!(page.dom_text(1), "GPT");
    }

    /// `<div><Answered>Abandoned<button>Undo</button></Answered></div>`, the line drawn by GPUI and its button by the
    /// engine: both are its text.
    #[test]
    fn a_component_says_the_words_gpui_drew_beside_the_engines_elements() {
        let card = element(0, vec![Says::Slot((1, 1))], None);
        let mut undo = element(0, vec![Says::Words("Undo".into())], Some(0));
        (undo.place, undo.within, undo.lines) = ((2, 0), Some((1, 1)), 1..2);
        let block = |at: usize, text: &str| Block {
            text: text.into(),
            lines: at..at + 1,
            ..Default::default()
        };
        let mut page = Page {
            dom: with_spans(&[card, undo]),
            blocks: vec![block(0, "Abandoned"), block(1, "Undo"), block(2, "Later")],
            slots: [((1, 1), 0..3)].into_iter().collect(),
            ..Default::default()
        };
        page.know_dom();
        assert_eq!(page.dom_text(0), "Abandoned Undo Later");
    }

    /// A popover's panel is recorded for its inline width alone, and says nothing itself: its text is what it holds,
    /// the engine's elements and what GPUI drew beside them.
    #[test]
    fn a_part_recorded_for_its_style_alone_says_what_is_drawn_in_it() {
        let mut panel = element(0, Vec::new(), None);
        (panel.place, panel.lines) = (Default::default(), 0..3);
        let mut why = element(0, vec![Says::Words("It stops it.".into())], Some(0));
        (why.place, why.lines) = ((2, 0), 0..2);
        // An element of the engine's that holds nothing has no text, whatever its pseudo-elements paint.
        let mut mark = element(0, Vec::new(), None);
        (mark.place, mark.lines) = ((3, 0), 3..4);
        let block = |lines: std::ops::Range<usize>, text: &str| Block {
            text: text.into(),
            lines,
            ..Default::default()
        };
        let mut page = Page {
            dom: with_spans(&[panel, why, mark]),
            blocks: vec![
                block(0..2, "It stops it."),
                block(2..3, "Keep"),
                block(3..4, "•"),
            ],
            ..Default::default()
        };
        page.know_dom();
        assert_eq!(page.dom_text(0), "It stops it. Keep");
        assert_eq!(page.dom_text(2), "");
    }
}
