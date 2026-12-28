//! The Atlassian Document Format, to Markdown and from it.

use serde_json::{Value, json};

use super::DEEPEST;
use super::blocks::{Block, nested, parse_markdown};
use super::inline::{Inline, Style};
use super::written::{code_block, code_span, quoted, table, under, wrap};
use crate::dates::iso;
use crate::json::{Fields, Num, fields, number_in};
use crate::shape::shape;

shape! {
    /// What a node's text is marked as.
    pub struct AdfMark {
        kind("type"): String,
        attrs?: Fields,
    }

    /// A node of an ADF document: the document itself, a block, or a run of text.
    pub struct AdfNode {
        kind("type"): String,
        text?: String,
        attrs?: Fields,
        marks?: Vec<AdfMark>,
        content?: Vec<AdfNode>,
    }
}

impl AdfNode {
    /// Whether it sits in a line of text, rather than holding blocks.
    fn is_inline(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "text"
                | "hardBreak"
                | "mention"
                | "emoji"
                | "inlineCard"
                | "date"
                | "status"
                | "mediaInline"
        )
    }

    fn is_list(&self) -> bool {
        self.kind.ends_with("List")
    }

    fn attr(&self, name: &str) -> Option<String> {
        match self.attrs.as_ref()?.get(name)? {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(Num(number.as_f64()?).to_string()),
            _ => None,
        }
    }

    /// An attribute as a number, or 1 where it is none, or nothing.
    fn number(&self, name: &str) -> f64 {
        let said = self.attr(name).as_deref().and_then(number_in);
        said.filter(|number| *number != 0.0).unwrap_or(1.0)
    }

    fn within(&self) -> &[Self] {
        self.content.as_deref().unwrap_or_default()
    }

    /// Its own words: its text, its label, its link.
    fn own_text(&self) -> Option<String> {
        let named = || {
            let names = ["text", "shortName", "url", "alt"];
            names.into_iter().find_map(|name| self.attr(name))
        };
        self.text.clone().or_else(named)
    }

    /// What it has to say: its own words, or those under it, however deep they go.
    fn words(&self) -> String {
        let mut out = String::new();
        let mut left = vec![self];
        while let Some(node) = left.pop() {
            match node.own_text() {
                Some(own) => out.push_str(&own),
                None => left.extend(node.within().iter().rev()),
            }
        }
        out
    }
}

fn with_marks(text: &str, marks: &[AdfMark]) -> String {
    let has = |kind: &str| marks.iter().any(|mark| mark.kind == kind);
    let mut out = if has("code") {
        code_span(text)
    } else {
        text.to_owned()
    };
    for (kind, mark) in [("strike", "~~"), ("em", "*"), ("strong", "**")] {
        if has(kind) {
            out = wrap(&out, mark);
        }
    }
    let link = marks.iter().find(|mark| mark.kind == "link");
    let href = link.and_then(|link| link.attrs.as_ref()?.get("href")?.as_str());
    match href {
        None => out,
        Some(href) if out == href => format!("<{href}>"),
        Some(href) => format!("[{out}]({href})"),
    }
}

fn inline_of(nodes: &[AdfNode]) -> String {
    let one = |node: &AdfNode| match node.kind.as_str() {
        "text" => {
            let text = node.text.as_deref().unwrap_or_default();
            with_marks(text, node.marks.as_deref().unwrap_or_default())
        }
        "hardBreak" => "  \n".to_owned(),
        "mention" => {
            let who = node
                .attr("text")
                .or_else(|| node.attr("id"))
                .unwrap_or_default();
            format!("@{}", who.strip_prefix('@').unwrap_or(&who))
        }
        "date" => {
            let at = node.attr("timestamp").as_deref().and_then(number_in);
            let at = at.filter(|at| at.is_finite()).and_then(|at| iso(at as i64));
            at.map(|at| at.chars().take(10).collect())
                .unwrap_or_default()
        }
        _ => node.words(),
    };
    nodes.iter().map(one).collect()
}

/// A list item's blocks, a list within it close under its first line.
fn item_of(content: &[AdfNode], depth: usize) -> String {
    if content.iter().all(AdfNode::is_inline) {
        return inline_of(content);
    }
    let mut text = String::new();
    for node in content {
        let block = block_of(node, depth);
        if !block.is_empty() && !text.is_empty() {
            text.push_str(if node.is_list() { "\n" } else { "\n\n" });
        }
        text.push_str(&block);
    }
    text
}

fn list_of(items: &[AdfNode], depth: usize, marker: impl Fn(usize, &AdfNode) -> String) -> String {
    let item = |(index, item): (usize, &AdfNode)| {
        if item.is_list() {
            under("  ", &block_of(item, depth))
        } else {
            under(&marker(index, item), &item_of(item.within(), depth))
        }
    };
    let items: Vec<String> = items.iter().enumerate().map(item).collect();
    items.join("\n")
}

fn blocks_of(nodes: &[AdfNode], depth: usize) -> String {
    let blocks = nodes.iter().map(|node| block_of(node, depth));
    let blocks: Vec<String> = blocks.filter(|block| !block.is_empty()).collect();
    blocks.join("\n\n")
}

/// A block as Markdown; one nested deeper than anything written by hand is its words alone.
fn block_of(node: &AdfNode, depth: usize) -> String {
    let content = node.within();
    let deeper = depth + 1;
    if depth >= DEEPEST {
        return node.words();
    }
    match node.kind.as_str() {
        "paragraph" => inline_of(content),
        "heading" => {
            // Between one and six, whatever is said.
            let level = node.number("level").clamp(1.0, 6.0) as usize;
            format!("{} {}", "#".repeat(level), inline_of(content))
        }
        "codeBlock" => {
            let code = content.iter().filter_map(|child| child.text.as_deref());
            let language = node.attr("language").unwrap_or_default();
            code_block(&code.collect::<String>(), &language)
        }
        "blockquote" => quoted(&blocks_of(content, deeper)),
        "bulletList" => list_of(content, deeper, |_, _| "- ".to_owned()),
        "orderedList" => {
            let start = node.number("order");
            list_of(content, deeper, |index, _| {
                format!("{}. ", Num(start + Num::from(index).0))
            })
        }
        "taskList" | "decisionList" => list_of(content, deeper, |_, item| {
            let state = item.attr("state");
            let done = matches!(state.as_deref(), Some("DONE" | "DECIDED"));
            if done { "- [x] " } else { "- [ ] " }.to_owned()
        }),
        "rule" => "---".to_owned(),
        "table" => {
            let cell = |cell: &AdfNode| blocks_of(cell.within(), deeper);
            let row = |row: &AdfNode| row.within().iter().map(cell).collect();
            table(&content.iter().map(row).collect::<Vec<_>>())
        }
        _ if content.iter().all(AdfNode::is_inline) => node.words(),
        // A panel, an expand, a layout: its blocks, under its title when it has one.
        _ => {
            let title = node.attr("title").filter(|title| !title.is_empty());
            let title = title
                .map(|title| format!("**{title}**"))
                .unwrap_or_default();
            let mut parts = vec![title, blocks_of(content, deeper)];
            parts.retain(|part| !part.is_empty());
            parts.join("\n\n")
        }
    }
}

/// An ADF document as Markdown.
pub fn markdown_of_adf(doc: &AdfNode) -> String {
    block_of(doc, 0)
}

/// Marks with one more, where it isn't among them.
fn with_mark(marks: &[Value], mark: Value) -> Vec<Value> {
    let mut marks = marks.to_vec();
    if !marks.iter().any(|has| has["type"] == mark["type"]) {
        marks.push(mark);
    }
    marks
}

fn adf_inline(nodes: &[Inline], marks: &[Value]) -> Vec<Value> {
    let one = |node: &Inline| match node {
        Inline::Text(text) => vec![fields([
            ("type", Some(json!("text"))),
            ("text", Some(json!(text))),
            ("marks", (!marks.is_empty()).then(|| json!(marks))),
        ])],
        // Code takes no other mark but a link.
        Inline::Code(text) => {
            let links = marks.iter().filter(|mark| mark["type"] == "link").cloned();
            let marks: Vec<Value> = std::iter::once(json!({ "type": "code" }))
                .chain(links)
                .collect();
            vec![json!({ "type": "text", "text": text, "marks": marks })]
        }
        Inline::Break => vec![json!({ "type": "hardBreak" })],
        Inline::Link { href, content } => {
            let link = json!({ "type": "link", "attrs": { "href": href } });
            adf_inline(content, &with_mark(marks, link))
        }
        Inline::Styled(style, content) => {
            let kind = match style {
                Style::Strong => "strong",
                Style::Em => "em",
                Style::Strike => "strike",
            };
            adf_inline(content, &with_mark(marks, json!({ "type": kind })))
        }
    };
    nodes.iter().flat_map(one).collect()
}

fn adf_block(block: &Block) -> Value {
    match block {
        Block::Paragraph(content) => {
            json!({ "type": "paragraph", "content": adf_inline(content, &[]) })
        }
        Block::Heading { level, content } => json!({
            "type": "heading", "attrs": { "level": level }, "content": adf_inline(content, &[]),
        }),
        Block::Code { language, text } => {
            let text = (!text.is_empty()).then(|| json!({ "type": "text", "text": text }));
            fields([
                ("type", Some(json!("codeBlock"))),
                (
                    "attrs",
                    (!language.is_empty()).then(|| json!({ "language": language })),
                ),
                ("content", Some(text.into_iter().collect())),
            ])
        }
        Block::Quote(blocks) => {
            let content: Value = nested(blocks).iter().map(adf_block).collect();
            json!({ "type": "blockquote", "content": content })
        }
        Block::List {
            start,
            items,
            ordered,
        } => {
            let item = |item: &Vec<Block>| {
                // An item starts with a paragraph, even an empty one.
                let mut blocks = nested(item);
                if !matches!(
                    blocks.first(),
                    Some(Block::Paragraph(_) | Block::Code { .. })
                ) {
                    blocks.insert(0, Block::Paragraph(Vec::new()));
                }
                let content: Value = blocks.iter().map(adf_block).collect();
                json!({ "type": "listItem", "content": content })
            };
            let kind = if *ordered {
                "orderedList"
            } else {
                "bulletList"
            };
            fields([
                ("type", Some(json!(kind))),
                ("attrs", ordered.then(|| json!({ "order": start }))),
                ("content", Some(items.iter().map(item).collect())),
            ])
        }
        Block::Rule => json!({ "type": "rule" }),
    }
}

/// Markdown as an ADF document, for Jira Cloud.
pub fn adf_of(markdown: &str) -> Value {
    let content: Value = parse_markdown(markdown).iter().map(adf_block).collect();
    json!({ "type": "doc", "version": 1, "content": content })
}
