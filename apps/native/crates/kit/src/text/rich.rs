//! Words selected written as HTML, which goes on the clipboard beside them ([`super::selection::Selection::copied`]): pasted
//! in a mail or a document they keep their bold, links, lists and tables, as words copied from a page do.
//!
//! It is what the elements are and not how they look here: a browser writes each one's computed style too, which brings
//! the app's colours and sizes into someone's document. What only shapes the page, a `div` or a `span`, goes, its words
//! staying as far apart as they stood; what a person can do nothing with elsewhere, a button, is its words.

use std::ops::Range;

use super::selection::{Said, Standing};

/// What is kept of a page, as it is. The rest gives only what it holds.
const KEPT: [&str; 32] = [
    "a",
    "b",
    "blockquote",
    "caption",
    "code",
    "del",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "i",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "pre",
    "s",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
];
/// Kept among words, in a line.
const INLINE: [&str; 13] = [
    "a", "b", "code", "del", "em", "i", "ins", "kbd", "mark", "s", "strong", "sub", "sup",
];
/// What stands in a line with no meaning of its own.
const PLAIN: [&str; 7] = ["button", "label", "small", "span", "svg", "time", "u"];

/// What is selected of `page` as HTML; empty where nothing is.
pub fn html(page: &[Said]) -> String {
    let mut out = Writer::default();
    let chosen: Vec<&Said> = page.iter().filter(|said| has_chosen(said)).collect();
    out.all(&within_one(chosen), false);
    out.html
}

/// Down through what holds all that is selected and says nothing of it: some words of a paragraph are words, not a
/// paragraph, and one item is no list. All of a heading is that heading.
fn within_one(mut chosen: Vec<&Said>) -> Vec<&Said> {
    while let [Said::Element { standing, children }] = chosen[..] {
        let tag = standing.tag.as_ref();
        let whole = tag.starts_with('h') && tag.len() == 2 && children.iter().all(is_whole);
        if whole || matches!(tag, "pre" | "table" | "blockquote") || INLINE.contains(&tag) {
            break;
        }
        let inside: Vec<&Said> = children.iter().filter(|said| has_chosen(said)).collect();
        if matches!(tag, "ul" | "ol") && inside.len() > 1 {
            break;
        }
        chosen = inside;
    }
    chosen
}

/// What an element of the document's holds, past boxes that only shape it: a cell's words are in the cell.
fn through(mut chosen: Vec<&Said>) -> Vec<&Said> {
    while let [Said::Element { standing, children }] = chosen[..] {
        if KEPT.contains(&standing.tag.as_ref()) {
            break;
        }
        chosen = children.iter().filter(|said| has_chosen(said)).collect();
    }
    chosen
}

fn has_chosen(said: &Said) -> bool {
    match said {
        Said::Element { children, .. } => children.iter().any(has_chosen),
        Said::Words { selected, .. } => selected.is_some(),
    }
}

fn is_whole(said: &Said) -> bool {
    match said {
        Said::Element { children, .. } => children.iter().all(is_whole),
        Said::Words { text, selected, .. } => text.is_empty() || *selected == Some(0..text.len()),
    }
}

#[derive(Default)]
struct Writer {
    html: String,
    /// The run last written in what keeps its line ends, where each is a line.
    line: Option<usize>,
}

impl Writer {
    /// Writes them; `exact` where spaces and line ends are said as they are, in a `pre`.
    fn all(&mut self, chosen: &[&Said], exact: bool) {
        for said in chosen {
            match said {
                Said::Words {
                    text,
                    selected: Some(selected),
                    run,
                } => self.words(text, selected.clone(), *run, exact),
                Said::Words { .. } => {}
                Said::Element { standing, children } => self.element(standing, children, exact),
            }
        }
    }

    fn element(&mut self, standing: &Standing, children: &[Said], exact: bool) {
        let chosen: Vec<&Said> = children.iter().filter(|said| has_chosen(said)).collect();
        if chosen.is_empty() {
            return;
        }
        let tag = standing.tag.as_ref();
        // A link with nowhere to go elsewhere is its words.
        let kept = KEPT.contains(&tag) && (tag != "a" || address(standing).is_some());
        if !kept {
            // Words of their own line stay on it.
            let line = !exact
                && !PLAIN.contains(&tag)
                && !INLINE.contains(&tag)
                && chosen.iter().any(|said| in_line(said));
            if line {
                self.html.push_str("<div>");
            }
            self.all(&chosen, exact);
            if line {
                self.html.push_str("</div>");
            }
            return;
        }
        self.html.push('<');
        self.html.push_str(tag);
        if tag == "a" {
            self.attribute("href", address(standing).unwrap_or_default());
        }
        for name in ["start", "colspan", "rowspan"] {
            let number = standing.attr(name);
            if let Some(number) = number.filter(|number| number.parse::<u32>().is_ok()) {
                self.attribute(name, number);
            }
        }
        self.html.push('>');
        if tag == "pre" {
            self.line = None;
        }
        self.all(&through(chosen), exact || tag == "pre");
        self.html.push_str("</");
        self.html.push_str(tag);
        self.html.push('>');
    }

    fn attribute(&mut self, name: &str, value: &str) {
        self.html.push(' ');
        self.html.push_str(name);
        self.html.push_str("=\"");
        self.escaped(value);
        self.html.push('"');
    }

    fn words(&mut self, text: &str, selected: Range<usize>, run: usize, exact: bool) {
        let words = text.get(selected).unwrap_or_default();
        if exact {
            if self.line.replace(run).is_some_and(|last| last != run) {
                self.html.push('\n');
            }
            return self.escaped(words);
        }
        // Lines and spaces the page kept, which HTML would run into one: `white-space: pre-wrap`.
        for (index, line) in words.split('\n').enumerate() {
            if index > 0 {
                self.html.push_str("<br>");
            }
            let mut rest = line;
            while let Some(at) = rest.find("  ") {
                self.escaped(&rest[..at]);
                self.html.push_str("&nbsp;");
                rest = &rest[at + 1..];
            }
            self.escaped(rest);
        }
    }

    fn escaped(&mut self, words: &str) {
        for letter in words.chars() {
            match letter {
                '&' => self.html.push_str("&amp;"),
                '<' => self.html.push_str("&lt;"),
                '>' => self.html.push_str("&gt;"),
                '"' => self.html.push_str("&quot;"),
                // Where a box stands in a line.
                '\u{fffc}' | '\0' => {}
                letter => self.html.push(letter),
            }
        }
    }
}

/// Whether it stands in a line with words, rather than on lines of its own.
fn in_line(said: &Said) -> bool {
    match said {
        Said::Words { .. } => true,
        Said::Element { standing, .. } => {
            let tag = standing.tag.as_ref();
            INLINE.contains(&tag) || PLAIN.contains(&tag)
        }
    }
}

/// Where a link goes, for one that goes anywhere from another program.
fn address(standing: &Standing) -> Option<&str> {
    let href = standing.attr("href")?;
    let scheme = href.split_once(':')?.0.to_ascii_lowercase();
    matches!(scheme.as_str(), "http" | "https" | "mailto").then_some(href)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(tag: &'static str, children: Vec<Said>) -> Said {
        with(tag, &[], children)
    }

    fn with(
        tag: &'static str,
        attrs: &[(&'static str, &'static str)],
        children: Vec<Said>,
    ) -> Said {
        let attrs = attrs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()));
        Said::Element {
            standing: Standing {
                key: (0, 0),
                tag: tag.into(),
                attrs: attrs.collect(),
            },
            children,
        }
    }

    fn said(text: &'static str, selected: Option<Range<usize>>, run: usize) -> Said {
        Said::Words {
            text: text.into(),
            selected,
            run,
        }
    }

    fn all(text: &'static str) -> Said {
        said(text, Some(0..text.len()), 0)
    }

    #[test]
    fn bold_links_lists_and_tables_are_kept_and_the_page_s_own_boxes_are_not() {
        let page = [with(
            "article",
            &[("data-turn", "")],
            vec![
                element("h2", vec![all("What changed")]),
                element(
                    "p",
                    vec![
                        all("Retries "),
                        element("strong", vec![all("once")]),
                        all(", see "),
                        with(
                            "a",
                            &[("href", "https://a.example/?b=1&c=\"2\"")],
                            vec![all("the issue")],
                        ),
                        all(" and "),
                        element("button", vec![element("code", vec![all("a<b>.ts")])]),
                        all("."),
                    ],
                ),
                with(
                    "ol",
                    &[("start", "3")],
                    vec![
                        element("li", vec![element("span", vec![all("One")])]),
                        element("li", vec![element("p", vec![all("Two")])]),
                    ],
                ),
                element(
                    "div",
                    vec![element(
                        "table",
                        vec![
                            element(
                                "thead",
                                vec![element("tr", vec![element("th", vec![all("Day")])])],
                            ),
                            element(
                                "tbody",
                                vec![element(
                                    "tr",
                                    vec![element("td", vec![element("div", vec![all("Mon")])])],
                                )],
                            ),
                        ],
                    )],
                ),
            ],
        )];
        assert_eq!(
            html(&page),
            "<h2>What changed</h2><p>Retries <strong>once</strong>, see \
             <a href=\"https://a.example/?b=1&amp;c=&quot;2&quot;\">the issue</a> and <code>a&lt;b&gt;.ts</code>.</p>\
             <ol start=\"3\"><li>One</li><li><p>Two</p></li></ol>\
             <table><thead><tr><th>Day</th></tr></thead><tbody><tr><td>Mon</td></tr></tbody></table>"
        );
    }

    #[test]
    fn some_words_of_a_block_are_words_and_all_of_a_heading_is_one() {
        let list = |selected| {
            [element(
                "ul",
                vec![
                    element("li", vec![said("First one", selected, 0)]),
                    element("li", vec![said("Second", None, 1)]),
                ],
            )]
        };
        assert_eq!(html(&list(Some(6..9))), "one");
        assert_eq!(html(&list(None)), "");
        let heading = |selected| {
            [element(
                "div",
                vec![element("h1", vec![said("A title", Some(selected), 0)])],
            )]
        };
        assert_eq!(html(&heading(0..7)), "<h1>A title</h1>");
        assert_eq!(html(&heading(2..7)), "title");
        let bold = [element("p", vec![element("strong", vec![all("once")])])];
        assert_eq!(html(&bold), "<strong>once</strong>");
    }

    #[test]
    fn code_keeps_its_lines_and_a_message_its_own() {
        let line = |text, run| {
            element(
                "span",
                vec![element("span", vec![said(text, Some(0..text.len()), run)])],
            )
        };
        let code = [element("pre", vec![line("if a  &&", 0), line("  b", 1)])];
        assert_eq!(html(&code), "<pre>if a  &amp;&amp;\n  b</pre>");
        let message = [
            element("div", vec![all("Two  spaces\nand a line")]),
            element("div", vec![all("Next")]),
        ];
        assert_eq!(
            html(&message),
            "<div>Two&nbsp; spaces<br>and a line</div><div>Next</div>"
        );
    }

    #[test]
    fn a_link_that_goes_nowhere_from_another_program_is_its_words() {
        let page = [element(
            "p",
            vec![
                with("a", &[("href", "javascript:alert(1)")], vec![all("Run")]),
                with("a", &[("href", "#part")], vec![all(" or go")]),
                element("a", vec![all(" there")]),
            ],
        )];
        assert_eq!(html(&page), "Run or go there");
    }
}
