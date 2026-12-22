//! `thread/Markdown/changes.ts`: a markdown file's change, for drawing it rendered: what the file is now, with the
//! blocks that are new marked and the text taken out put back where it was, drawn as what it was. Read from a file's
//! whole-file diff, which holds every line of it, so nothing more is asked for. And the paths a file names beside it.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use gpui_kit::SharedString;
use markdown::mdast::Node;
use regex::Regex;

use super::{MarkdownMarks, draw::blocks_of};
use crate::diff::DiffLine;

/// A file as it is now, and what its change marks in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkedMarkdown {
    pub source: SharedString,
    pub marks: MarkdownMarks,
}

impl MarkedMarkdown {
    /// Whether anything is marked: a file that is new, or didn't change, has nothing.
    pub fn has_marks(&self) -> bool {
        !self.marks.added.is_empty() || !self.marks.removed.is_empty()
    }
}

/// Where a diff holds its file whole: every line, from the first, so a block can be told from where it stands.
fn whole(lines: &[DiffLine]) -> bool {
    let (mut before, mut now) = (0, 0);
    lines.iter().all(|line| {
        let (old, new) = (line.old(), line.new());
        let follows =
            old.is_none_or(|old| old == before + 1) && new.is_none_or(|new| new == now + 1);
        before = old.unwrap_or(before);
        now = new.unwrap_or(now);
        follows
    })
}

fn un_carriage(text: &str) -> &str {
    text.strip_suffix('\r').unwrap_or(text)
}

/// A reference definition's line: `[label]: target`; its label as a link names it.
fn definition_in(line: &str) -> Option<String> {
    static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^ {0,3}\[((?:[^\]\\]|\\.)+)\]:\s*\S").expect("a definition's pattern")
    });
    DEFINITION
        .captures(line)
        .map(|found| flat(&found[1]).trim().to_owned())
}

/// Words with their spaces run together, in lower case, as a label is matched.
fn flat(text: &str) -> String {
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("spaces"));
    SPACES.replace_all(text, " ").to_lowercase()
}

/// Whether a block's text names a definition's label as a link: `[words][label]`, `[label][]` or `[label]`.
fn refers_to(block: &str, label: &str) -> bool {
    let block = flat(block);
    let name = format!("[{label}]");
    block.match_indices(&name).any(|(at, _)| {
        let before = block[..at].strip_suffix(' ').unwrap_or(&block[..at]);
        before.ends_with(']') || !block[at + name.len()..].starts_with('(')
    })
}

/// A fence that opens or closes a block of code: its character, and how many.
fn fence_in(line: &str) -> Option<(char, usize)> {
    let start = line.trim_start_matches(' ');
    if line.len() - start.len() > 3 {
        return None;
    }
    let mark = start.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let size = start.chars().take_while(|c| *c == mark).count();
    (size >= 3).then_some((mark, size))
}

/// A removed run as markdown that can be read: a definition is no block of its own, so each is shown as the line it
/// was. What is inside a fenced block is code, whatever it looks like.
fn showing_definitions(lines: &[&str]) -> String {
    let mut fence: Option<(char, usize)> = None;
    let shown: Vec<String> = lines
        .iter()
        .map(|line| {
            let edge = fence_in(line);
            if let Some((mark, size)) = fence {
                if let Some((edge_mark, edge_size)) = edge
                    && edge_mark == mark
                    && edge_size >= size
                    && line.trim().chars().all(|c| c == mark)
                {
                    fence = None;
                }
                return (*line).to_owned();
            }
            if edge.is_some() {
                fence = edge;
                return (*line).to_owned();
            }
            if definition_in(line).is_none() {
                return (*line).to_owned();
            }
            match line.contains('`') {
                true => format!("`` {} ``", line.trim()),
                false => format!("`{}`", line.trim()),
            }
        })
        .collect();
    shown.join("\n")
}

/// Whether removed lines hold HTML that can't be drawn as it was: a piece of a tag's inside (`<source …>` of a
/// `<picture>`), or tags opened and never closed, or closed and never opened. Text with no tags, or whole balanced
/// HTML, can.
fn fragmentary(lines: &[&str]) -> bool {
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"<(/?)([a-zA-Z][a-zA-Z0-9-]*)\b[^>]*?(/?)>").expect("a tag's pattern")
    });
    /// Tags that stand alone.
    const ALONE: [&str; 9] = [
        "img", "br", "hr", "input", "wbr", "col", "area", "embed", "track",
    ];
    let text = lines.join("\n");
    let mut open = Vec::new();
    for found in TAG.captures_iter(&text) {
        let name = found[2].to_ascii_lowercase();
        if name == "source" || name == "track" {
            return true;
        }
        if ALONE.contains(&name.as_str()) || &found[3] == "/" {
            continue;
        }
        if &found[1] == "/" {
            if open.pop() != Some(name) {
                return true;
            }
        } else {
            open.push(name);
        }
    }
    !open.is_empty()
}

/// Lines as code, as they were: a fence longer than any run of backticks in them.
fn as_code(lines: &[&str]) -> String {
    let text = lines.join("\n");
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(3.max(longest + 1));
    format!("{fence}html\n{text}\n{fence}")
}

/// The file as it is now, from a diff of the whole of it: its context and added lines.
pub fn new_text_of(lines: &[DiffLine]) -> String {
    let now: Vec<&str> = lines
        .iter()
        .filter_map(|line| match line {
            DiffLine::Context { text, .. } | DiffLine::Added { text, .. } => {
                Some(un_carriage(text))
            }
            _ => None,
        })
        .collect();
    now.join("\n")
}

/// A block of the file: the lines it is on, and its text.
struct Block<'a> {
    from: usize,
    to: usize,
    html: bool,
    raw: &'a str,
}

fn laid_out(source: &str) -> Vec<Block<'_>> {
    let lines: Vec<&str> = source.split('\n').collect();
    blocks_of(source)
        .iter()
        .filter_map(|node| {
            let at = node.position()?;
            let mut to = at.end.line;
            // the blank lines after a heading, a rule or HTML are read as its own, as marked reads them
            if matches!(
                node,
                Node::Heading(_) | Node::ThematicBreak(_) | Node::Html(_)
            ) {
                while lines.get(to).is_some_and(|line| line.trim().is_empty()) {
                    to += 1;
                }
            }
            Some(Block {
                from: at.start.line,
                to,
                html: matches!(node, Node::Html(_)),
                raw: source.get(at.start.offset..at.end.offset)?,
            })
        })
        .collect()
}

/// A whole-file diff as the file now and its marks (none for a file that is new, which is all added): the blocks with
/// an added line, and each run of removed lines at the block it stood before. `None` for a diff cut into hunks, whose
/// lines don't say where a block stands.
pub fn mark_changes(lines: &[DiffLine]) -> Option<MarkedMarkdown> {
    if !whole(lines) {
        return None;
    }
    let source = new_text_of(lines);
    let mut runs: Vec<(usize, Vec<&str>)> = Vec::new();
    let mut in_run = false;
    let mut latest = 0;
    let mut added_lines = BTreeSet::new();
    // The labels of the definitions an edit touched: a link through one reads another page now, though its own words
    // stand.
    let mut touched = BTreeSet::new();
    for line in lines {
        match line {
            DiffLine::Hunk { .. } => {}
            DiffLine::Removed { text, .. } => {
                if !in_run {
                    runs.push((latest, Vec::new()));
                    in_run = true;
                }
                if let Some((_, run)) = runs.last_mut() {
                    run.push(un_carriage(text));
                }
                touched.extend(definition_in(text));
            }
            DiffLine::Context { new, .. } => {
                in_run = false;
                latest = *new as usize;
            }
            DiffLine::Added { new, text, .. } => {
                in_run = false;
                latest = *new as usize;
                added_lines.insert(latest);
                touched.extend(definition_in(text));
            }
        }
    }
    // A file that is new has nothing to tell its change from: the list says it is new, and the page reads as a page.
    let new_file = runs.is_empty()
        && !lines
            .iter()
            .any(|line| matches!(line, DiffLine::Context { .. }));
    if new_file || (runs.is_empty() && added_lines.is_empty()) {
        return Some(MarkedMarkdown {
            source: source.into(),
            marks: MarkdownMarks::default(),
        });
    }
    let blocks = laid_out(&source);
    let mut added: BTreeSet<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| {
            added_lines
                .range(block.from..=block.to)
                .next()
                .is_some()
                // a block that links through a definition the edit touched is marked, so the change reaches the page
                // where the link is
                || touched.iter().any(|label| refers_to(block.raw, label))
        })
        .map(|(index, _)| index)
        .collect();
    let mut removed: BTreeMap<usize, Vec<SharedString>> = BTreeMap::new();
    for (after, text) in runs {
        // Lines taken out of the middle of an HTML block (a `<source>` of a `<picture>`) change what it draws: it is
        // marked, and they are shown as the code they were, since no piece of a tag draws on its own.
        let inside = blocks
            .iter()
            .position(|block| block.html && block.from <= after && after < block.to);
        added.extend(inside);
        // Before the first block that starts past the line it follows; after the block it is in the middle of.
        let index = inside.unwrap_or_else(|| {
            blocks
                .iter()
                .position(|block| block.from > after)
                .unwrap_or(blocks.len())
        });
        let shown = if inside.is_some() || fragmentary(&text) {
            as_code(&text)
        } else {
            showing_definitions(&text)
        };
        removed.entry(index).or_default().push(shown.into());
    }
    Some(MarkedMarkdown {
        source: source.into(),
        marks: MarkdownMarks { added, removed },
    })
}

/// Whether a link or an image names a path beside the file: not an address, not the page's own anchor, nor from the
/// root.
pub fn is_relative(href: &str) -> bool {
    static SCHEME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*:").expect("a scheme's pattern"));
    !href.is_empty() && !href.starts_with(['#', '/', '\\']) && !SCHEME.is_match(href)
}

/// A path as an address writes it, its `%20`s read; as written where a stray `%` is part of the name.
pub(super) fn decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let Some(byte) = path
                .get(at + 1..at + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            else {
                return path.to_owned();
            };
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_owned())
}

/// The path a link or an image in a file names, from the top of its repository: the file's folder and the link's own
/// path, its `./` and `../` followed, its query and anchor cut off. `None` where it climbs above the top, or names
/// none.
pub fn resolve_path(folder: &str, href: &str) -> Option<String> {
    if !is_relative(href) {
        return None;
    }
    let bare = href.split(['?', '#']).next().unwrap_or_default();
    let named = decoded(bare);
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in named.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A whole-file diff from its lines as git prints them, each after its sign, as the web's `diffOf` reads them.
    fn diff_of(text: &str) -> Vec<DiffLine> {
        let (mut old, mut new) = (0, 0);
        text.strip_prefix('\n')
            .unwrap_or(text)
            .trim_end_matches('\n')
            .split('\n')
            .map(|line| {
                let text = line.get(1..).unwrap_or_default().to_owned();
                let changed = Vec::new();
                match line.chars().next() {
                    Some('+') => {
                        new += 1;
                        DiffLine::Added { new, text, changed }
                    }
                    Some('-') => {
                        old += 1;
                        DiffLine::Removed { old, text, changed }
                    }
                    _ => {
                        old += 1;
                        new += 1;
                        DiffLine::Context { old, new, text }
                    }
                }
            })
            .collect()
    }

    fn marked(text: &str) -> MarkedMarkdown {
        mark_changes(&diff_of(text)).expect("a whole file")
    }

    fn added(marked: &MarkedMarkdown) -> Vec<usize> {
        marked.marks.added.iter().copied().collect()
    }

    fn removed(marked: &MarkedMarkdown) -> Vec<(usize, Vec<String>)> {
        marked
            .marks
            .removed
            .iter()
            .map(|(at, texts)| (*at, texts.iter().map(ToString::to_string).collect()))
            .collect()
    }

    #[test]
    fn it_is_the_file_now_with_the_blocks_that_gained_a_line_and_each_run_taken_out_where_it_stood()
    {
        let marked =
            marked("\n # Title\n\n-Old words.\n+New words.\n\n Same.\n\n-Gone.\n\n Last.\n");
        assert_eq!(marked.source, "# Title\n\nNew words.\n\nSame.\n\n\nLast.");
        assert_eq!(added(&marked), [1]);
        assert_eq!(
            removed(&marked),
            [
                (1, vec!["Old words.".to_owned()]),
                (3, vec!["Gone.".to_owned()])
            ]
        );
    }

    #[test]
    fn text_taken_out_from_the_end_stands_at_the_end_and_a_deleted_file_before_nothing() {
        let ending = marked("\n # Title\n\n Body.\n-\n-Tail.\n");
        assert_eq!(removed(&ending), [(2, vec!["\nTail.".to_owned()])]);
        let gone = marked("-# Hosting\n-\n-It is gone now.");
        assert_eq!(gone.source, "");
        assert_eq!(
            removed(&gone),
            [(0, vec!["# Hosting\n\nIt is gone now.".to_owned()])]
        );
    }

    #[test]
    fn a_new_file_and_one_that_did_not_change_mark_nothing() {
        assert!(!marked("+# Retries\n+\n+Words.").has_marks());
        assert!(!marked("\n # Title\n\n Body.\n").has_marks());
    }

    #[test]
    fn the_blocks_that_link_through_a_definition_changed_are_marked_and_the_target_it_had_shows() {
        let marked = marked(
            "\n # Title\n\n See the [Guide][guide] and [more].\n\n Plain words.\n\n-[guide]: https://old.example\n+[guide]: https://new.example\n [more]: https://same.example\n",
        );
        assert_eq!(added(&marked), [1]);
        assert_eq!(
            removed(&marked),
            [(3, vec!["`[guide]: https://old.example`".to_owned()])]
        );
    }

    #[test]
    fn a_definition_beside_a_fence_shows_and_what_is_inside_the_fence_stays_as_it_was() {
        let marked = marked(
            "\n # Title\n\n See the [Guide][guide].\n\n-[guide]: https://old.example\n-```md\n-[inside]: https://in.example\n-```\n+[guide]: https://new.example\n+```md\n+[inside]: https://in.example\n+```\n",
        );
        let gone: String = removed(&marked)
            .into_iter()
            .flat_map(|(_, texts)| texts)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(gone.contains("`[guide]: https://old.example`"), "{gone}");
        assert!(gone.contains("```md\n[inside]: https://in.example\n```"));
        assert!(!gone.contains("`[inside]"));
        assert!(added(&marked).contains(&1));
    }

    #[test]
    fn the_links_through_a_definition_taken_out_or_new_are_marked() {
        let gone = marked("\n # Title\n\n A [link][a] here.\n\n-[a]: https://a.example\n");
        assert_eq!(added(&gone), [1]);
        assert_eq!(
            removed(&gone),
            [(2, vec!["`[a]: https://a.example`".to_owned()])]
        );
        let made = marked("\n # Title\n\n A [link][a] here.\n\n+[a]: https://a.example\n");
        assert_eq!(added(&made), [1]);
    }

    #[test]
    fn a_diff_in_hunks_gives_nothing() {
        let lines = [
            DiffLine::Hunk {
                text: "@@ -40,2 +40,2 @@".into(),
            },
            DiffLine::Context {
                old: 40,
                new: 40,
                text: "x".into(),
            },
            DiffLine::Added {
                new: 41,
                text: "y".into(),
                changed: Vec::new(),
            },
        ];
        assert_eq!(mark_changes(&lines), None);
    }

    #[test]
    fn a_windows_file_s_carriage_returns_are_dropped() {
        assert_eq!(
            new_text_of(&diff_of("\n # Title\r\n+More.\r\n")),
            "# Title\nMore."
        );
    }

    #[test]
    fn a_path_goes_from_the_file_s_folder_without_a_query_or_an_anchor() {
        let from = |folder, href| resolve_path(folder, href).expect("a path");
        assert_eq!(from("docs/decisions", "012.md"), "docs/decisions/012.md");
        assert_eq!(
            from("docs/decisions", "./img/a%20b.png?raw=1#top"),
            "docs/decisions/img/a b.png"
        );
        assert_eq!(from("docs/decisions", "../flow.svg"), "docs/flow.svg");
        assert_eq!(from("", "docs/flow.svg"), "docs/flow.svg");
        assert_eq!(from("docs", "%E0%A4.png"), "docs/%E0%A4.png");
    }

    #[test]
    fn an_address_an_anchor_a_root_path_or_one_that_climbs_out_names_none() {
        for href in [
            "https://example.com/a.png",
            "mailto:a@b.c",
            "#section",
            "/abs/a.png",
            "../../out.png",
            "",
        ] {
            assert_eq!(resolve_path("docs", href), None, "{href}");
        }
    }

    #[test]
    fn html_taken_out_of_the_middle_of_a_block_marks_it_and_is_kept_as_code() {
        let marked = marked(
            " # Logo\n \n <picture>\n-  <source media=\"(prefers-color-scheme: dark)\" srcset=\"dark.png\">\n   <img src=\"light.png\" alt=\"Logo\">\n </picture>\n \n Last.",
        );
        assert_eq!(added(&marked), [1]);
        let gone = &marked.marks.removed[&1][0];
        assert!(gone.starts_with("```html\n"));
        assert!(
            gone.contains("<source media=\"(prefers-color-scheme: dark)\" srcset=\"dark.png\">")
        );
    }

    #[test]
    fn tags_left_open_show_as_code_and_balanced_html_as_what_it_drew() {
        let open = marked(" # T\n \n-<div align=\"center\">\n- Words.\n \n Body.\n");
        assert!(open.marks.removed[&1][0].contains("```html"));
        let balanced = marked(" # T\n \n-<p align=\"center\">Words.</p>\n \n Body.\n");
        assert_eq!(
            balanced.marks.removed[&1][0],
            "<p align=\"center\">Words.</p>"
        );
    }
}
