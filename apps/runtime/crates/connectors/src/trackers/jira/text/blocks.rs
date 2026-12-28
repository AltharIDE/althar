//! Markdown's blocks, read.

use althar_kit::js::{is_space, trim};

use super::inline::{Inline, parse_inline};
use super::{DEEPEST, plain_breaks, without_trailing_breaks};
use crate::json::number_in;

/// A block of Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: usize,
        content: Vec<Inline>,
    },
    Code {
        language: String,
        text: String,
    },
    Quote(Vec<Block>),
    List {
        ordered: bool,
        start: u32,
        items: Vec<Vec<Block>>,
    },
    Rule,
}

althar_kit::js::patterns! {
    /// Code's fence, and its language.
    FENCE = new(r"^ {0,3}(`{3,}|~{3,})\s*([^`\s]*)");
    /// A heading's marks.
    HEADING = new(r"^ {0,3}(#{1,6})(?:[ \t]|$)");
    /// A quote's line.
    QUOTE = new(r"^ {0,3}> ?(.*)$");
    /// A list's item: its indent, its marker, the space after it, and its text.
    ITEM = new(r"^( *)([-*+]|\d{1,9}[.)])(?:([ \t]+)(.*))?$");
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `---`, `* * *` and the like.
fn is_rule(line: &str) -> bool {
    let marks = line.trim_start_matches(' ');
    let Some(mark) = marks.chars().next().filter(|c| "-*_".contains(*c)) else {
        return false;
    };
    let only = marks.chars().all(|c| c == mark || c == ' ' || c == '\t');
    only && indent_of(line) <= 3 && marks.matches(mark).count() >= 3
}

fn starts_block(line: &str) -> bool {
    [&FENCE, &HEADING, &QUOTE, &ITEM]
        .iter()
        .any(|block| block.test(line))
        || is_rule(line)
}

/// A heading's text: what follows its marks, without a closing run of them.
fn heading_text(line: &str, marks: usize) -> &str {
    let text = trim(trim(line).get(marks..).unwrap_or_default());
    let without = text.trim_end_matches('#');
    if without.is_empty() || without.ends_with([' ', '\t']) {
        without.trim_end_matches(is_space)
    } else {
        text
    }
}

struct Item<'a> {
    indent: usize,
    marker: &'a str,
    gap: usize,
    text: &'a str,
}

impl<'a> Item<'a> {
    fn of(line: &'a str) -> Option<Self> {
        let [_, indent, marker, gap, text] = ITEM.exec::<5>(line)?;
        Some(Self {
            indent: indent.map_or(0, str::len),
            marker: marker.unwrap_or_default(),
            gap: gap.map_or(1, str::len),
            text: text.unwrap_or_default(),
        })
    }

    fn ordered(&self) -> bool {
        self.marker.starts_with(|c: char| c.is_ascii_digit())
    }
}

/// A list from its first item on, and the line after it: its items' lines, without their markers and indents.
fn parse_list(lines: &[&str], from: usize, first: &Item<'_>, depth: usize) -> (Block, usize) {
    let line_at = |at: usize| lines.get(at).copied();
    let (indent, ordered) = (first.indent, first.ordered());
    let mut items: Vec<Vec<&str>> = Vec::new();
    let mut offset = 0;
    let mut at = from;
    while let Some(line) = line_at(at) {
        let item = Item::of(line).filter(|item| item.indent <= indent && !is_rule(line));
        let mut carry = |line| items.last_mut().map(|item| item.push(line));
        if let Some(item) = item {
            // A marker of the other kind starts another list.
            if item.ordered() != ordered {
                break;
            }
            offset = indent + item.marker.len() + item.gap.min(4);
            items.push(vec![item.text]);
        } else if trim(line).is_empty() {
            // Blank lines carry on the list only when what follows them belongs to it.
            let blank = lines
                .iter()
                .skip(at)
                .take_while(|line| trim(line).is_empty());
            let next = at + blank.count();
            let goes_on = |after: &&str| indent_of(after) > indent || ITEM.test(after);
            if line_at(next).filter(goes_on).is_none() {
                break;
            }
            for _ in at..next {
                carry("");
            }
            at = next;
            continue;
        } else if indent_of(line) > indent {
            carry(line.get(indent_of(line).min(offset)..).unwrap_or_default());
        } else if !starts_block(line)
            && at
                .checked_sub(1)
                .and_then(line_at)
                .is_some_and(|line| !trim(line).is_empty())
        {
            // A line that carries on the item's paragraph without its indent.
            carry(trim(line));
        } else {
            break;
        }
        at += 1;
    }
    let digits = first.marker.trim_end_matches(['.', ')']);
    let list = Block::List {
        ordered,
        // Nine digits at most; a bullet's is one.
        start: number_in(digits).map_or(1, |start| start as u32),
        items: items
            .iter()
            .map(|lines| parse_blocks(lines, depth + 1))
            .collect(),
    };
    (list, at)
}

fn parse_blocks(lines: &[&str], depth: usize) -> Vec<Block> {
    // Deeper than anything written by hand: the rest is text.
    if depth >= DEEPEST {
        let rest = lines.join("\n");
        let rest = trim(&rest);
        let there = !rest.is_empty();
        let text = there.then(|| Block::Paragraph(parse_inline(rest)));
        return text.into_iter().collect();
    }
    let mut blocks = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        if trim(line).is_empty() {
            at += 1;
        } else if let Some([_, Some(marker), language]) = FENCE.exec::<3>(line) {
            let mark = marker.get(..1).unwrap_or_default();
            let closes = |line: &&&str| {
                let line = trim(line);
                line.starts_with(marker) && line.replace(mark, "").is_empty()
            };
            let code = lines.get(at + 1..).unwrap_or_default();
            let end = code
                .iter()
                .position(|line| closes(&line))
                .unwrap_or(code.len());
            let text = code.get(..end).unwrap_or_default().join("\n");
            blocks.push(Block::Code {
                language: language.unwrap_or_default().to_owned(),
                text: without_trailing_breaks(&text).to_owned(),
            });
            at += end + 2;
        } else if let Some([_, Some(marks)]) = HEADING.exec::<2>(line) {
            let level = marks.len();
            blocks.push(Block::Heading {
                level,
                content: parse_inline(heading_text(line, level)),
            });
            at += 1;
        } else if is_rule(line) {
            blocks.push(Block::Rule);
            at += 1;
        } else if QUOTE.test(line) {
            let quote = |line: &&str| {
                QUOTE
                    .exec::<2>(line)
                    .map(|[_, text]| text.unwrap_or_default().to_owned())
            };
            let quoted: Vec<String> = lines.iter().skip(at).map_while(quote).collect();
            at += quoted.len();
            let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
            blocks.push(Block::Quote(parse_blocks(&quoted, depth + 1)));
        } else if let Some(first) = Item::of(line) {
            let (list, next) = parse_list(lines, at, &first, depth);
            blocks.push(list);
            at = next;
        } else {
            let rest = lines.iter().skip(at + 1);
            let own = rest.take_while(|line| !trim(line).is_empty() && !starts_block(line));
            let end = at + 1 + own.count();
            let own = lines.get(at..end).unwrap_or_default().iter();
            let own: Vec<&str> = own.map(|line| line.trim_start_matches(is_space)).collect();
            let text = own.join("\n");
            let text = text.trim_end_matches(is_space);
            blocks.push(Block::Paragraph(parse_inline(text)));
            at = end;
        }
    }
    blocks
}

/// Reads Markdown.
pub(super) fn parse_markdown(markdown: &str) -> Vec<Block> {
    let markdown = plain_breaks(markdown);
    parse_blocks(&markdown.split('\n').collect::<Vec<_>>(), 0)
}

/// What a quote or a list item can hold in both of Jira's forms: a heading is a paragraph there, and a quote or rule gives
/// way.
pub(super) fn nested(blocks: &[Block]) -> Vec<Block> {
    let one = |block: &Block| match block {
        Block::Heading { content, .. } => vec![Block::Paragraph(content.clone())],
        Block::Quote(blocks) => nested(blocks),
        Block::Rule => Vec::new(),
        other => vec![other.clone()],
    };
    blocks.iter().flat_map(one).collect()
}
