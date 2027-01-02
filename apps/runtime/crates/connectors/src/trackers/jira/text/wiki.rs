//! Wiki markup, Jira Data Center's text: its blocks as Markdown, and Markdown as it.

use std::collections::HashSet;

use althar_kit::js::trim;

use super::blocks::{Block, nested, parse_markdown};
use super::inline::{Inline, Style};
use super::plain_breaks;
use super::wiki_line::{Stash, is_kept, wiki_line};
use super::written::{code_block, quoted, table};

althar_kit::js::patterns! {
    /// A heading.
    HEADING = new(r"^h([1-6])\.\s*(.*)$");
    /// A list's item.
    ITEM = new(r"^([*#]+|-)\s+(.*)$");
    /// A rule.
    RULE = new(r"^-{4,}$");
    /// A paragraph quoted.
    QUOTED = new(r"^bq\.\s");
    /// Where code starts, and its parameters.
    CODE = new(r"\{(code|noformat)(?::([^{}]*))?\}");
}

/// A code macro's language: its first parameter that isn't `key=value` (`{code:java}`, not `{code:title=Bar.java}`).
fn language_of(params: &str) -> &str {
    let mut parts = params.split('|').map(trim);
    let language = parts.find(|part| !part.is_empty() && !part.contains('='));
    language.unwrap_or_default()
}

/// A block, an item or a paragraph, as far as it is read.
enum Chunk {
    Text(String),
    /// With how a line that carries it on lines up.
    Item(String, String),
    Block(String),
    /// A table's rows, made into one when all are in.
    Table(Vec<Vec<String>>),
}

/// A table row's cells: `||a header||cell||` or `|a|row|`.
fn cells_of(line: &str) -> Vec<String> {
    // Two bars together are one.
    let line = line.replace("||", "|");
    let mut cells: Vec<&str> = line.split('|').skip(1).map(trim).collect();
    if cells.last().is_some_and(|last| last.is_empty()) {
        cells.pop();
    }
    cells.into_iter().map(str::to_owned).collect()
}

/// Quotes set aside, each its own blocks.
fn without_quotes(text: &str, stash: &mut Stash) -> String {
    let mark = "{quote}";
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, (inner, after))) = rest
        .split_once(mark)
        .and_then(|(before, inner)| Some((before, inner.split_once(mark)?)))
    {
        let blocks = wiki_blocks(inner, stash);
        let quote = quoted(&stash.restore(&blocks));
        out.push_str(before);
        out.push_str(&format!("\n{}\n", stash.keep(quote)));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Wiki markup's blocks, with code already set aside.
fn wiki_blocks(text: &str, stash: &mut Stash) -> String {
    let text = without_quotes(text, stash);
    let mut chunks: Vec<Chunk> = Vec::new();
    // Whether the next line may carry on the last paragraph, item or table.
    let mut open = false;
    for line in text.split('\n').map(trim) {
        if line.is_empty() {
            open = false;
        } else if let Some([_, Some(level), said]) = HEADING.exec::<3>(line) {
            let marks = "#".repeat(level.parse().unwrap_or(1));
            let said = wiki_line(said.unwrap_or_default(), stash);
            chunks.push(Chunk::Block(format!("{marks} {said}")));
            open = false;
        } else if RULE.test(line) {
            chunks.push(Chunk::Block("---".to_owned()));
            open = false;
        } else if QUOTED.test(line) {
            let said = trim(line.get(3..).unwrap_or_default());
            chunks.push(Chunk::Block(quoted(&wiki_line(said, stash))));
            open = false;
        } else if is_kept(line) {
            chunks.push(Chunk::Block(line.to_owned()));
            open = false;
        } else if line.starts_with('|') {
            // A cell's links and code are set aside before it is split.
            let cells = cells_of(&wiki_line(line, stash));
            match chunks.last_mut() {
                Some(Chunk::Table(rows)) if open => rows.push(cells),
                _ => chunks.push(Chunk::Table(vec![cells])),
            }
            open = true;
        } else if let Some([_, Some(markers), said]) = ITEM.exec::<3>(line) {
            let markers = if markers == "-" { "*" } else { markers };
            // Nested under the item before it; with none (a quote came between), as deep as a list can start.
            let within = matches!(chunks.last(), Some(Chunk::Item(..)));
            let above = markers.get(..markers.len() - 1).filter(|_| within);
            let above = above.unwrap_or_default().chars();
            let indent: String = above.map(|c| if c == '#' { "   " } else { "  " }).collect();
            let bullet = if markers.ends_with('#') { "1. " } else { "- " };
            let said = wiki_line(said.unwrap_or_default(), stash);
            let carried = format!("{indent}{}", " ".repeat(bullet.len()));
            chunks.push(Chunk::Item(format!("{indent}{bullet}{said}"), carried));
            open = true;
        } else {
            // A line on its own is a line of its own, as Jira shows it.
            let said = wiki_line(line, stash);
            let said = trim(&said);
            if said.is_empty() {
                open = false;
                continue;
            }
            match chunks.last_mut().filter(|_| open) {
                Some(Chunk::Item(text, indent)) => text.push_str(&format!("  \n{indent}{said}")),
                Some(Chunk::Text(text)) => text.push_str(&format!("  \n{said}")),
                _ => chunks.push(Chunk::Text(said.to_owned())),
            }
            open = true;
        }
    }
    joined(&chunks)
}

fn joined(chunks: &[Chunk]) -> String {
    let mut out = String::new();
    let mut before: Option<&Chunk> = None;
    for chunk in chunks {
        let blocks = matches!(before, Some(Chunk::Block(_) | Chunk::Table(_)));
        out.push_str(match (before, chunk) {
            (None, _) => "",
            (_, Chunk::Item(..)) if !blocks => "\n",
            _ => "\n\n",
        });
        match chunk {
            Chunk::Text(text) | Chunk::Item(text, _) | Chunk::Block(text) => out.push_str(text),
            Chunk::Table(rows) => out.push_str(&table(rows)),
        }
        before = Some(chunk);
    }
    out
}

/// Code and noformat macros set aside as code blocks, each up to its own closing tag; one nothing closes stays as it is.
fn without_code(text: &str, stash: &mut Stash) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut unclosed: HashSet<&str> = HashSet::new();
    while let (Some((start, end)), Some([_, name, params])) =
        (CODE.find(rest), CODE.exec::<3>(rest))
    {
        let name = name.unwrap_or("code");
        let after = rest.get(end..).unwrap_or_default();
        let closing = format!("{{{name}}}");
        let closed = (!unclosed.contains(name)).then(|| after.split_once(closing.as_str()));
        let Some((code, left)) = closed.flatten() else {
            unclosed.insert(name);
            out.push_str(rest.get(..end).unwrap_or_default());
            rest = after;
            continue;
        };
        let code = code.strip_prefix('\n').unwrap_or(code);
        let code = code.strip_suffix('\n').unwrap_or(code);
        let block = code_block(code, language_of(params.unwrap_or_default()));
        out.push_str(rest.get(..start).unwrap_or_default());
        out.push_str(&format!("\n{}\n", stash.keep(block)));
        rest = left;
    }
    out.push_str(rest);
    out
}

/// Wiki markup, Jira Data Center's text, as Markdown.
pub fn markdown_of_wiki(wiki: &str) -> String {
    // The marks a stash leaves are its own: one a text brought would be read as what was set aside, and one inside itself
    // would be read for ever.
    let wiki = plain_breaks(wiki).replace(['\u{E000}', '\u{E001}'], "");
    let mut stash = Stash::default();
    let text = without_code(&wiki, &mut stash);
    let blocks = wiki_blocks(&text, &mut stash);
    stash.restore(&blocks)
}

/// The languages Jira's code macro colours, by the names Markdown's fences use for them; any other is plain text.
fn colours(language: &str) -> Option<String> {
    let named = "actionscript ada applescript bash c c# c++ css erlang go groovy haskell html java javascript json lua objc perl php python r ruby scala sql swift xml yaml";
    let language = language.to_lowercase();
    let known = match language.as_str() {
        "sh" | "shell" => "bash",
        "js" => "javascript",
        "py" => "python",
        "rb" => "ruby",
        "yml" => "yaml",
        "cpp" => "c++",
        "cs" | "csharp" => "c#",
        same => named.split(' ').find(|name| *name == same)?,
    };
    Some(known.to_owned())
}

/// Text as it is, where wiki markup would read a mark, an effect, a macro or a link: `~/a and ~/b` would be subscript,
/// `--force` struck through, `a^b^` superscript. Each is escaped wherever it is, since `\~` shows as `~`. In a link's label,
/// a `|` would end it, too.
fn escaped(text: &str, label: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\{}[]*_-+^~?".contains(c) || (label && c == '|') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Inline nodes as wiki markup, their text escaped, as a link's label or not.
fn wiki_inline(nodes: &[Inline], in_label: bool) -> String {
    let one = |node: &Inline| match node {
        Inline::Text(text) => escaped(text, in_label),
        Inline::Code(text) => format!("{{{{{}}}}}", escaped(text, in_label)),
        Inline::Break => "\n".to_owned(),
        Inline::Styled(style, content) => {
            let mark = match style {
                Style::Strong => '*',
                Style::Em => '_',
                Style::Strike => '-',
            };
            format!("{mark}{}{mark}", wiki_inline(content, in_label))
        }
        Inline::Link { href, content } => {
            let label = wiki_inline(content, true);
            if label == escaped(href, false) {
                format!("[{href}]")
            } else {
                format!("[{label}|{href}]")
            }
        }
    };
    nodes.iter().map(one).collect()
}

fn wiki_list(ordered: bool, items: &[Vec<Block>], prefix: &str) -> String {
    let marker = format!("{prefix}{}", if ordered { '#' } else { '*' });
    let item = |item: &Vec<Block>| {
        let blocks = nested(item);
        let (head, after) = match blocks.split_first() {
            Some((Block::Paragraph(content), rest)) => (wiki_inline(content, false), rest),
            _ => (String::new(), blocks.as_slice()),
        };
        let mut lines = vec![format!("{marker} {head}")];
        lines.extend(after.iter().map(|block| match block {
            Block::List { ordered, items, .. } => wiki_list(*ordered, items, &marker),
            other => wiki_block(other),
        }));
        lines.join("\n")
    };
    items.iter().map(item).collect::<Vec<_>>().join("\n")
}

fn wiki_block(block: &Block) -> String {
    match block {
        Block::Paragraph(content) => wiki_inline(content, false),
        Block::Heading { level, content } => format!("h{level}. {}", wiki_inline(content, false)),
        Block::Code { language, text } => match colours(language) {
            Some(language) => format!("{{code:{language}}}\n{text}\n{{code}}"),
            None => format!("{{noformat}}\n{text}\n{{noformat}}"),
        },
        Block::Quote(blocks) => {
            // Wiki markup's quotes don't nest: a quote within one is its text.
            let plain = |inner: &Block| match inner {
                Block::Quote(blocks) => nested(blocks),
                other => vec![other.clone()],
            };
            let blocks = blocks.iter().flat_map(plain);
            let blocks: Vec<String> = blocks.map(|block| wiki_block(&block)).collect();
            format!("{{quote}}\n{}\n{{quote}}", blocks.join("\n\n"))
        }
        Block::List { ordered, items, .. } => wiki_list(*ordered, items, ""),
        Block::Rule => "----".to_owned(),
    }
}

/// Markdown as wiki markup, for Jira Data Center.
pub fn wiki_of(markdown: &str) -> String {
    let blocks = parse_markdown(markdown);
    blocks
        .iter()
        .map(wiki_block)
        .collect::<Vec<_>>()
        .join("\n\n")
}
