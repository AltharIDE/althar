//! The HTML a markdown file is written with, as GitHub draws it (`Markdown/html.ts`): a README's centred banner, its
//! `<picture>`, its table of features. Read as a browser reads it, inertly, into the pieces to draw from an allow-list:
//! what makes a page's shape and a few attributes that set it out (align, width, spans), never a script, a style, a
//! handler or a frame. Its links and pictures are the markdown's own.

use html5ever::{
    ParseOpts, QualName, local_name, namespace_url, ns, parse_fragment, tendril::TendrilSink as _,
};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use super::draw::DEEPEST;

/// A piece of what the HTML draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// Words, their white space collapsed to single spaces; as written inside a `<pre>`.
    Text(String),
    Link {
        href: String,
        title: Option<String>,
        inside: Vec<Piece>,
    },
    Image {
        src: String,
        alt: String,
        title: Option<String>,
        width: Option<String>,
    },
    Heading {
        depth: u8,
        style: Style,
        inside: Vec<Piece>,
    },
    Tag(Tag),
}

/// A tag of the page's shape, drawn as itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tag {
    pub name: &'static str,
    pub style: Style,
    pub across: usize,
    pub down: usize,
    /// `<details open>`.
    pub open: bool,
    /// `<ol start>`.
    pub start: Option<u32>,
    /// `<abbr title>`.
    pub title: Option<String>,
    pub inside: Vec<Piece>,
}

/// What a tag's `align`, `valign` and `width` say, as CSS says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub align: Option<&'static str>,
    pub vertical: Option<&'static str>,
    pub width: Option<String>,
}

/// The page's shape, drawn as itself.
const KEPT: &[&str] = &[
    "p",
    "div",
    "span",
    "b",
    "strong",
    "i",
    "em",
    "u",
    "s",
    "del",
    "ins",
    "sub",
    "sup",
    "small",
    "mark",
    "kbd",
    "code",
    "pre",
    "br",
    "hr",
    "ul",
    "ol",
    "li",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "td",
    "th",
    "caption",
    "details",
    "summary",
    "blockquote",
    "dl",
    "dt",
    "dd",
    "figure",
    "figcaption",
    "abbr",
    "cite",
    "q",
    "var",
    "samp",
    "tt",
];
/// Never drawn, nor what is in them.
const DROPPED: &[&str] = &[
    "script", "style", "iframe", "object", "embed", "noscript", "template", "form", "input",
    "button", "select", "textarea", "link", "meta", "base", "svg", "math", "video", "audio",
    "canvas", "source", "track", "head", "title",
];
const VOID: &[&str] = &[
    "br", "hr", "img", "source", "wbr", "input", "meta", "link", "col", "area",
];
/// Where white space between tags is no text.
const NO_TEXT: &[&str] = &[
    "table", "thead", "tbody", "tfoot", "tr", "ul", "ol", "dl", "picture", "colgroup",
];

/// The pieces `html` draws, a `<picture>` by its dark source where the window is `dark`; none where it has nothing to
/// draw.
pub fn read(html: &str, dark: bool) -> Vec<Piece> {
    let body = QualName::new(None, ns!(html), local_name!("body"));
    let dom: RcDom =
        parse_fragment(RcDom::default(), ParseOpts::default(), body, Vec::new()).one(html);
    // The fragment's nodes are in the `<html>` the parser makes for them.
    let roots = dom.document.children.borrow();
    roots
        .iter()
        .flat_map(|root| pieces(root, "", dark, false, DEEPEST))
        .collect()
}

/// The pieces in `node`, `left` levels of them; what stands deeper is its words alone.
fn pieces(node: &Handle, parent: &str, dark: bool, pre: bool, left: usize) -> Vec<Piece> {
    if left == 0 {
        return vec![Piece::Text(text_in(node))];
    }
    (node.children.borrow().iter())
        .flat_map(|child| piece(child, parent, dark, pre, left))
        .collect()
}

/// The words in `node`, however deep, but those of what is dropped.
fn text_in(node: &Handle) -> String {
    let mut words = String::new();
    let mut rest = vec![node.clone()];
    while let Some(node) = rest.pop() {
        if let NodeData::Text { contents } = &node.data {
            words.push_str(&contents.borrow());
        }
        if !name_of(&node).is_some_and(|tag| DROPPED.contains(&tag)) {
            rest.extend(node.children.borrow().iter().rev().cloned());
        }
    }
    collapsed(&words)
}

fn attr(node: &Handle, name: &str) -> Option<String> {
    let NodeData::Element { attrs, .. } = &node.data else {
        return None;
    };
    (attrs.borrow().iter())
        .find(|attr| &*attr.name.local == name)
        .map(|attr| attr.value.to_string())
}

fn name_of(node: &Handle) -> Option<&str> {
    match &node.data {
        NodeData::Element { name, .. } => Some(&name.local),
        _ => None,
    }
}

fn piece(node: &Handle, parent: &str, dark: bool, pre: bool, left: usize) -> Vec<Piece> {
    if let NodeData::Text { contents } = &node.data {
        let text = contents.borrow().to_string();
        return match text {
            text if text.is_empty() => Vec::new(),
            text if pre => vec![Piece::Text(text)],
            text if NO_TEXT.contains(&parent) && text.trim().is_empty() => Vec::new(),
            text => vec![Piece::Text(collapsed(&text))],
        };
    }
    let Some(tag) = name_of(node) else {
        return Vec::new();
    };
    if DROPPED.contains(&tag) {
        return Vec::new();
    }
    let inside = || pieces(node, tag, dark, pre || tag == "pre", left - 1);
    match tag {
        "picture" => return picture(node, dark).into_iter().collect(),
        "img" => {
            let src = attr(node, "src").unwrap_or_default();
            return image(node, src).into_iter().collect();
        }
        "a" => {
            return match attr(node, "href").filter(|href| !href.is_empty()) {
                Some(href) => vec![Piece::Link {
                    href,
                    title: attr(node, "title"),
                    inside: inside(),
                }],
                None => inside(),
            };
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            return vec![Piece::Heading {
                depth: tag.as_bytes()[1] - b'0',
                style: style(node, tag),
                inside: inside(),
            }];
        }
        "center" => {
            return vec![Piece::Tag(Tag {
                name: "div",
                style: Style {
                    align: Some("center"),
                    ..Style::default()
                },
                inside: inside(),
                ..Tag::default()
            })];
        }
        _ => {}
    }
    // A tag the list doesn't know is dropped, and its words stay.
    let Some(name) = KEPT.iter().find(|kept| **kept == tag) else {
        return inside();
    };
    let cell = matches!(tag, "td" | "th");
    let span = |of: &str| attr(node, of).and_then(|value| span(&value));
    vec![Piece::Tag(Tag {
        name,
        style: style(node, tag),
        across: span("colspan").filter(|_| cell).unwrap_or(1) as usize,
        down: span("rowspan").filter(|_| cell).unwrap_or(1) as usize,
        open: tag == "details" && attr(node, "open").is_some(),
        start: span("start").filter(|_| tag == "ol"),
        title: attr(node, "title").filter(|_| tag == "abbr"),
        inside: inside(),
    })]
}

/// The `<img>` a `<picture>` shows: its dark source where the window is dark and it has one, else its own.
fn picture(node: &Handle, dark: bool) -> Option<Piece> {
    let img = find(node, "img").into_iter().next()?;
    let own = attr(&img, "src").unwrap_or_default();
    let night = find(node, "source")
        .into_iter()
        .filter(|_| dark)
        .find(|source| {
            let media = attr(source, "media")
                .unwrap_or_default()
                .to_ascii_lowercase();
            media
                .split_once("prefers-color-scheme:")
                .is_some_and(|(_, is)| is.trim_start().starts_with("dark"))
        })
        .and_then(|source| {
            let set = attr(&source, "srcset")?;
            let first = set.split(',').next()?.split_whitespace().next()?;
            Some(first.to_owned())
        });
    image(&img, night.unwrap_or(own))
}

/// Every `tag` inside `node`, in order.
fn find(node: &Handle, tag: &str) -> Vec<Handle> {
    let mut found = Vec::new();
    let mut rest: Vec<Handle> = node.children.borrow().iter().rev().cloned().collect();
    while let Some(child) = rest.pop() {
        rest.extend(child.children.borrow().iter().rev().cloned());
        if name_of(&child) == Some(tag) {
            found.push(child);
        }
    }
    found
}

fn image(img: &Handle, src: String) -> Option<Piece> {
    (!src.is_empty()).then(|| Piece::Image {
        src,
        alt: attr(img, "alt").unwrap_or_default(),
        title: attr(img, "title"),
        width: attr(img, "width").and_then(|width| size(&width)),
    })
}

fn collapsed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter.is_whitespace() {
            true if out.ends_with(' ') => {}
            true => out.push(' '),
            false => out.push(letter),
        }
    }
    out
}

/// A width as CSS says it: a bare number is px.
fn size(value: &str) -> Option<String> {
    let value = value.trim();
    let digits = value.trim_end_matches(|letter: char| !letter.is_ascii_digit());
    let number = digits.split('.').collect::<Vec<_>>();
    let whole = matches!(number.len(), 1 | 2)
        && (number.iter()).all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    match &value[digits.len()..] {
        "" if whole => Some(format!("{value}px")),
        "%" | "px" | "em" | "rem" if whole => Some(value.to_owned()),
        _ => None,
    }
}

fn style(node: &Handle, tag: &str) -> Style {
    let one_of = |name: &str, all: &[&'static str]| {
        let value = attr(node, name)?.to_ascii_lowercase();
        all.iter().find(|one| **one == value).copied()
    };
    Style {
        align: one_of("align", &["left", "right", "center", "justify"]),
        vertical: one_of("valign", &["top", "middle", "bottom"]),
        width: attr(node, "width")
            .filter(|_| matches!(tag, "td" | "th" | "table"))
            .and_then(|width| size(&width)),
    }
}

/// A count past one and short of a thousand, by the number it opens with, as `parseInt` reads it.
fn span(value: &str) -> Option<u32> {
    let value = value.trim_start();
    let digits = value.bytes().take_while(u8::is_ascii_digit).count();
    (value[..digits].parse().ok()).filter(|count| (2..1000).contains(count))
}

/// The words of what the pieces draw.
pub fn words(pieces: &[Piece]) -> String {
    (pieces.iter())
        .map(|piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Image { alt, .. } => alt.clone(),
            Piece::Link { inside, .. } | Piece::Heading { inside, .. } => words(inside),
            Piece::Tag(tag) if tag.name == "br" => " ".to_owned(),
            Piece::Tag(tag) => words(&tag.inside),
        })
        .collect()
}

/// How an inline HTML token stands: `<sub>` opens, `</sub>` closes, `<br />` stands alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Open,
    Close,
    Alone,
}

/// The tag an inline HTML token opens or closes, and how; `None` for what is no tag.
pub fn tag_of(raw: &str) -> Option<(String, Stands)> {
    let inside = raw.trim().strip_prefix('<')?.strip_suffix('>')?;
    if inside.contains('>') {
        return None;
    }
    let (closes, inside) = match inside.strip_prefix('/') {
        Some(inside) => (true, inside),
        None => (false, inside),
    };
    if !inside.starts_with(|letter: char| letter.is_ascii_alphabetic()) {
        return None;
    }
    let end = inside
        .find(|letter: char| !(letter.is_ascii_alphanumeric() || letter == '-'))
        .unwrap_or(inside.len());
    let name = inside[..end].to_ascii_lowercase();
    let stands = match closes {
        true => Stands::Close,
        false if inside.ends_with('/') || VOID.contains(&&*name) => Stands::Alone,
        false => Stands::Open,
    };
    Some((name, stands))
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/thread/Markdown/htmlEdges.test.tsx`, on the pieces drawn.

    use super::*;

    fn only(html: &str) -> Piece {
        let mut pieces = read(html, false);
        assert_eq!(pieces.len(), 1, "{pieces:?}");
        pieces.remove(0)
    }

    fn tag(html: &str) -> Tag {
        match only(html) {
            Piece::Tag(tag) => tag,
            piece => panic!("no tag: {piece:?}"),
        }
    }

    /// Every tag drawn, in order.
    fn tags(pieces: &[Piece]) -> Vec<&Tag> {
        (pieces.iter())
            .flat_map(|piece| match piece {
                Piece::Tag(tag) => [vec![tag], tags(&tag.inside)].concat(),
                Piece::Link { inside, .. } | Piece::Heading { inside, .. } => tags(inside),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn reads_a_tag_as_opening_closing_or_standing_alone_and_leaves_what_is_not_a_tag() {
        let is = |raw: &str, name: &str, stands| {
            assert_eq!(tag_of(raw), Some((name.to_owned(), stands)), "{raw}");
        };
        is("<div>", "div", Stands::Open);
        is("  </Div>  ", "div", Stands::Close);
        is("<br/>", "br", Stands::Alone);
        is("<img src=\"a.png\">", "img", Stands::Alone);
        is("<wbr>", "wbr", Stands::Alone);
        is("<custom-el>", "custom-el", Stands::Open);
        assert_eq!(tag_of("not a tag"), None);
        assert_eq!(tag_of("<"), None);
    }

    #[test]
    fn draws_the_allow_list_and_drops_a_comment_a_script_and_a_picture_with_nothing_to_show() {
        let html = "<!-- note --><script>no</script><picture></picture><img alt=\"none\">";
        assert_eq!(read(html, false), []);
        assert_eq!(read("", false), []);
    }

    #[test]
    fn keeps_the_shape_github_keeps() {
        assert_eq!(tag("<center>mid</center>").style.align, Some("center"));
        let Piece::Heading { depth, style, .. } = only("<h2 align=\"right\">Head</h2>") else {
            panic!("no heading");
        };
        assert_eq!((depth, style.align), (2, Some("right")));
        let p = tag("<p align=\"nope\" valign=\"bottom\">  many   spaces </p>");
        assert_eq!((p.style.align, p.style.vertical), (None, Some("bottom")));
        assert_eq!(p.inside, [Piece::Text(" many spaces ".into())]);
        assert!(tag("<details open><summary>More</summary></details>").open);
        assert_eq!(tag("<ol start=\"4\"><li>fourth</li></ol>").start, Some(4));
        assert_eq!(tag("<ol start=\"1\"><li>ignored</li></ol>").start, None);
        let abbr = tag("<abbr title=\"Integrated development environment\">IDE</abbr>");
        assert_eq!(
            abbr.title.as_deref(),
            Some("Integrated development environment")
        );
        assert_eq!(
            tag("<pre>keep   spaces</pre>").inside,
            [Piece::Text("keep   spaces".into())]
        );
        // A tag the allow-list doesn't know is dropped, and its words stay as words.
        assert_eq!(
            only("<blink>unwrapped</blink>"),
            Piece::Text("unwrapped".into())
        );
        assert_eq!(only("<a>no address</a>"), Piece::Text("no address".into()));
        assert_eq!(only("<a href=\"\">empty</a>"), Piece::Text("empty".into()));
    }

    #[test]
    fn keeps_a_tables_spans_and_how_its_cells_stand() {
        let html = "<table><tr>\
            <td colspan=\"2\" rowspan=\"3\" align=\"justify\" valign=\"middle\" width=\"10em\">A</td>\
            <th colspan=\"1\" rowspan=\"nope\" valign=\"nope\" align=\"nope\" width=\"wide\">B</th>\
            <td valign=\"top\" width=\"12\">C</td></tr></table>";
        let pieces = read(html, false);
        let all = tags(&pieces);
        let names: Vec<_> = all.iter().map(|tag| tag.name).collect();
        // The parser puts its rows in a body.
        assert_eq!(names, ["table", "tbody", "tr", "td", "th", "td"]);
        let (a, b, c) = (all[3], all[4], all[5]);
        assert_eq!((a.across, a.down), (2, 3));
        assert_eq!(a.style.align, Some("justify"));
        assert_eq!(a.style.vertical, Some("middle"));
        assert_eq!(a.style.width.as_deref(), Some("10em"));
        assert_eq!(
            (b.across, b.down, b.style.clone()),
            (1, 1, Style::default())
        );
        assert_eq!(c.style.width.as_deref(), Some("12px"));
    }

    #[test]
    fn uses_a_pictures_dark_source_when_the_window_is_dark_and_its_own_otherwise() {
        let shown = |html: &str, dark| match read(html, dark).remove(0) {
            Piece::Image { src, width, .. } => (src, width),
            piece => panic!("no image: {piece:?}"),
        };
        let html = "<picture><source media=\"(prefers-color-scheme: light)\" srcset=\"skip.png\" />\
            <source media=\"(prefers-color-scheme: dark)\" srcset=\"night.png 2x, other.png\" />\
            <img src=\"day.png\" alt=\"Banner\" title=\"mark\" width=\"2.5\" /></picture>";
        assert_eq!(
            shown(html, true),
            ("night.png".into(), Some("2.5px".into()))
        );
        assert_eq!(shown(html, false), ("day.png".into(), Some("2.5px".into())));
        let blank = "<picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"  \" />\
            <img src=\"day.png\" alt=\"Plain\" width=\"bogus\" /></picture>";
        assert_eq!(shown(blank, true), ("day.png".into(), None));
    }

    #[test]
    fn never_keeps_a_script_a_handler_a_style_or_a_frame() {
        let div = tag(
            "<div onclick=\"alert(1)\" style=\"color:red\"><script>alert(1)</script>\
             <iframe src=\"https://example.com\"></iframe>Kept</div>",
        );
        assert_eq!(div.style, Style::default());
        assert_eq!(words(&div.inside), "Kept");
    }
}
