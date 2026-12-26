//! How the pieces of a markdown file's own HTML ([`super::html`]) are drawn among its blocks and its words.

use althar_kit::css::El;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div,
};
use markdown::mdast::Node;

use super::{
    draw::{Drawing, TAGS_DEEP, safe_href},
    html::{self, Piece, Stands, Tag, tag_of},
    rows::{self, Row},
};

/// Where what an inline tag holds stands in the tag drawn around it: a letter no text is written with.
const HOLDS: char = '\u{E000}';

/// Whether a piece stands in a line of words.
fn in_line(piece: &Piece) -> bool {
    match piece {
        Piece::Text(_) | Piece::Image { .. } | Piece::Link { .. } => true,
        Piece::Heading { .. } => false,
        Piece::Tag(tag) => matches!(
            tag.name,
            "span"
                | "b"
                | "strong"
                | "i"
                | "em"
                | "u"
                | "s"
                | "del"
                | "ins"
                | "sub"
                | "sup"
                | "small"
                | "mark"
                | "kbd"
                | "code"
                | "br"
                | "abbr"
                | "cite"
                | "q"
                | "var"
                | "samp"
                | "tt"
        ),
    }
}

/// Whether there is nothing to see in a line's pieces: white space alone.
fn blank(line: &[Piece]) -> bool {
    line.iter()
        .all(|piece| matches!(piece, Piece::Text(text) if text.trim().is_empty()))
}

/// What a cell says as its name: its words, a block's apart from what is beside it.
fn spoken(pieces: &[Piece]) -> String {
    let said: String = (pieces.iter())
        .map(|piece| match piece {
            Piece::Tag(Tag { name: "br", .. }) => " ".to_owned(),
            Piece::Tag(tag) if in_line(piece) => html::words(&tag.inside),
            Piece::Tag(Tag { inside, .. }) | Piece::Heading { inside, .. } => {
                format!(" {} ", spoken(inside))
            }
            _ => html::words(std::slice::from_ref(piece)),
        })
        .collect();
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a piece is nothing to read: white space, or tags round it.
fn empty(piece: &Piece) -> bool {
    match piece {
        Piece::Text(text) => text.trim().is_empty(),
        Piece::Tag(tag) => tag.inside.iter().all(empty),
        _ => false,
    }
}

/// The inline nodes from `at` that an inline tag opened there holds, to the tag that closes it: where that one is.
fn closed_by(nodes: &[Node], at: usize, name: &str) -> Option<usize> {
    let mut depth = 0;
    for (index, node) in nodes.iter().enumerate().skip(at + 1) {
        let Node::Html(html) = node else { continue };
        match tag_of(&html.value) {
            Some((other, Stands::Open)) if other == name => depth += 1,
            Some((other, Stands::Close)) if other == name => {
                if depth == 0 {
                    return Some(index);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

impl Drawing<'_> {
    /// A block of a file's HTML, in `parent` as the blocks beside it are.
    pub(super) fn html_block(&mut self, parent: El, html: &str) -> El {
        let pieces = html::read(html, self.dark);
        self.html_blocks(parent, &pieces, true)
    }

    /// Pieces where blocks may stand: each run of words among them in a line of its own.
    fn html_blocks(&mut self, mut parent: El, pieces: &[Piece], top: bool) -> El {
        if pieces.iter().all(in_line) && !top {
            return self.html_line(parent, pieces);
        }
        let mut rest = pieces;
        while !rest.is_empty() {
            let run = rest.iter().take_while(|piece| in_line(piece)).count();
            if run == 0 {
                parent = self.html_piece(parent, &rest[0]);
                rest = &rest[1..];
                continue;
            }
            let (line, after) = rest.split_at(run);
            if !blank(line) {
                // An anonymous block, which no margin is set on.
                let words = self.html_line(El::new().style("margin", "0"), line);
                parent = parent.child(words);
            }
            rest = after;
        }
        parent
    }

    /// Pieces of one line, the white space at its ends hanging.
    fn html_line(&mut self, mut parent: El, pieces: &[Piece]) -> El {
        let last = pieces.len().saturating_sub(1);
        for (at, piece) in pieces.iter().enumerate() {
            // White space at a line's start, its end or beside a break takes no room.
            let broken = |piece: Option<&Piece>| {
                piece.is_some_and(|piece| matches!(piece, Piece::Tag(tag) if tag.name == "br"))
            };
            let first = at == 0 || broken(pieces.get(at - 1));
            let ends = at == last || broken(pieces.get(at + 1));
            parent = match piece {
                Piece::Text(text) if first || ends => {
                    let text = if first {
                        text.trim_start_matches(' ')
                    } else {
                        text
                    };
                    let text = if ends {
                        text.trim_end_matches(' ')
                    } else {
                        text
                    };
                    self.html_words(parent, text)
                }
                piece => self.html_piece(parent, piece),
            };
        }
        parent
    }

    /// Words, with what an inline tag holds where it stands among them.
    fn html_words(&mut self, parent: El, text: &str) -> El {
        let Some((before, after)) = text.split_once(HOLDS) else {
            return match text.is_empty() {
                true => parent,
                false => parent.text(text.to_owned()),
            };
        };
        let held = self.held.take().unwrap_or_default();
        let parent = match before.is_empty() {
            true => parent,
            false => parent.text(before.to_owned()),
        };
        let parent = self.inline(parent, &held);
        match after.is_empty() {
            true => parent,
            false => parent.text(after.to_owned()),
        }
    }

    fn html_piece(&mut self, parent: El, piece: &Piece) -> El {
        match piece {
            Piece::Text(text) => self.html_words(parent, text),
            Piece::Image {
                src,
                alt,
                title,
                width,
            } => self.image(parent, src, alt, title.as_deref(), width.as_deref()),
            Piece::Link {
                href,
                title,
                inside,
            } => {
                let words = self.html_says(inside);
                let fill = |drawing: &mut Self, link: El| drawing.html_line(link, inside);
                match safe_href(href) {
                    true => self.out_link(parent, href, title.as_deref(), &words, fill),
                    false => self.file_link(parent, href, title.as_deref(), &words, fill),
                }
            }
            Piece::Heading {
                depth,
                style,
                inside,
            } => {
                let words = self.html_says(inside);
                let mut heading = self.heading(*depth, words.trim());
                if let Some(align) = style.align {
                    heading = heading.style("text-align", align);
                }
                parent.child(self.html_line(heading, inside))
            }
            Piece::Tag(tag) => self.html_tag(parent, tag),
        }
    }

    /// The words of some pieces, with those an inline tag holds.
    fn html_says(&self, pieces: &[Piece]) -> String {
        let words = html::words(pieces);
        match &self.held {
            Some(held) if words.contains(HOLDS) => {
                let held: String = held.iter().map(super::draw::words_of).collect();
                words.replace(HOLDS, &held)
            }
            _ => words,
        }
    }

    fn html_tag(&mut self, parent: El, tag: &Tag) -> El {
        let mut this = El::new().tag(tag.name);
        if let Some(align) = tag.style.align {
            this = this.style("text-align", align);
        }
        // What a browser's own sheet says of the tag, where the engine's doesn't.
        this = match tag.name {
            "br" => return parent.child(this),
            "table" => return self.html_table(parent, tag),
            "details" => return self.html_details(parent, tag),
            "b" | "strong" => this.style("font-weight", "700"),
            "i" | "em" | "cite" | "var" => this.style("font-style", "italic"),
            "u" | "ins" => this.style("text-decoration", "underline"),
            "s" | "del" => this.style("text-decoration", "line-through"),
            "small" => this.style("font-size", "0.8333em"),
            "sub" | "sup" => this
                .style("font-size", "0.8333em")
                .style("vertical-align", tag.name),
            "mark" => this
                .style("background", "#ffff00")
                .style("color", "#000000"),
            "kbd" | "code" | "samp" | "tt" => this
                .style("font-family", "monospace")
                .style("font-size", "0.8125em"),
            "pre" => this
                .style("font-family", "monospace")
                .style("font-size", "0.8125em")
                .style("white-space", "pre"),
            "p" => match self.nested {
                true => this.style("margin", "1em 0"),
                false => this,
            },
            "dd" => this.style("margin-left", "40px"),
            "figure" | "blockquote" => this
                .style("margin-left", "40px")
                .style("margin-right", "40px"),
            "hr" => super::draw::ruled(this),
            _ => this,
        };
        if let Some(title) = &tag.title {
            this = this.attr("title", title.clone());
        }
        match tag.name {
            "ul" | "ol" => {
                let id = self.next_id("list");
                this = this.on(div().id(id).role(Role::List)).observed();
                if let Some(start) = tag.start {
                    this = this.attr("start", start.to_string());
                }
            }
            "li" => {
                let id = self.next_id("item");
                this = this.on(div().id(id).role(Role::ListItem)).observed();
            }
            "q" => {
                let this = self.html_line(this.text("“"), &tag.inside).text("”");
                return parent.child(this);
            }
            _ => {}
        }
        let inline = in_line(&Piece::Tag(tag.clone())) || tag.name == "pre";
        let this = match inline {
            // Its white space is its line's.
            true => (tag.inside.iter()).fold(this, |this, piece| self.html_piece(this, piece)),
            false => {
                let nested = std::mem::replace(&mut self.nested, true);
                let this = self.html_blocks(this, &tag.inside, false);
                self.nested = nested;
                this
            }
        };
        parent.child(this)
    }

    /// A table, laid out as a grid of its cells: each column as wide as a cell says it is, or as it needs.
    fn html_table(&mut self, parent: El, table: &Tag) -> El {
        fn rows<'t>(inside: &'t [Piece], found: &mut Vec<&'t Tag>, caption: &mut Option<&'t Tag>) {
            for piece in inside {
                match piece {
                    Piece::Tag(tag) if tag.name == "tr" => found.push(tag),
                    Piece::Tag(tag) if tag.name == "caption" => *caption = Some(tag),
                    Piece::Tag(tag) if matches!(tag.name, "thead" | "tbody" | "tfoot") => {
                        rows(&tag.inside, found, caption);
                    }
                    _ => {}
                }
            }
        }
        let (mut all, mut caption) = (Vec::new(), None);
        rows(&table.inside, &mut all, &mut caption);
        let placed = placed(&all);
        let columns = (placed.iter())
            .map(|cell| cell.column + cell.tag.across)
            .max()
            .unwrap_or(0);
        if columns == 0 {
            return parent;
        }
        let mut widths = vec!["auto".to_owned(); columns];
        for cell in &placed {
            if let (Some(width), 1) = (&cell.tag.style.width, cell.tag.across) {
                widths[cell.column] = width.clone();
            }
        }
        let id = self.next_id("table");
        let name = caption.map(|caption| self.html_says(&caption.inside));
        let name = name.map(|name| name.trim().to_owned());
        let host = div().id(id).role(Role::Table);
        let host = match name.filter(|name| !name.is_empty()) {
            Some(name) => host.aria_label(name),
            None => host,
        };
        let mut out = El::new()
            .tag("table")
            .style("display", "grid")
            .style("grid-template-columns", widths.join(" "))
            .style("justify-content", "start")
            .on(host)
            .observed();
        if let Some(width) = &table.style.width {
            out = out.style("width", width.clone());
        }
        let nested = std::mem::replace(&mut self.nested, false);
        if let Some(caption) = caption {
            let words = El::new()
                .tag("caption")
                .style("grid-column", format!("1 / span {columns}"))
                .style("text-align", "center");
            out = out.child(self.html_blocks(words, &caption.inside, false));
        }
        let above = usize::from(caption.is_some());
        // A header is of its row where a cell with something in it stands in that row too, and else of its column, as
        // Chromium has it.
        let of_rows: Vec<bool> = (all.iter())
            .map(|tr| {
                (tr.inside.iter()).any(|piece| match piece {
                    Piece::Tag(tag) => tag.name == "td" && !tag.inside.iter().all(empty),
                    _ => false,
                })
            })
            .collect();
        let lines: Vec<Row> = (all.iter())
            .map(|_| Row::new(self.next_id("row")))
            .collect();
        let mut begun = 0;
        for cell in placed {
            while begun <= cell.row {
                out = out.child(lines[begun].part(begun + 1 + above));
                begun += 1;
            }
            let head = cell.tag.name == "th";
            let id = self.next_id("cell");
            let role = match (head, of_rows[cell.row]) {
                (true, true) => Role::RowHeader,
                (true, false) => Role::ColumnHeader,
                (false, _) => Role::Cell,
            };
            let mut host = div().id(id).role(role);
            let says = spoken(&cell.tag.inside);
            if !says.is_empty() {
                host = host.aria_label(says);
            }
            let td = El::new().tag(cell.tag.name).on(host);
            let mut td = rows::cell(td, cell.tag.down, cell.tag.across)
                .style("min-width", "0")
                .style(
                    "text-align",
                    cell.tag
                        .style
                        .align
                        .unwrap_or(if head { "center" } else { "left" }),
                )
                .style(
                    "grid-column",
                    format!("{} / span {}", cell.column + 1, cell.tag.across),
                )
                .style(
                    "grid-row",
                    format!("{} / span {}", cell.row + 1 + above, cell.tag.down),
                );
            // `border-collapse: collapse`: a cell's border is the one beside it too.
            if cell.column > 0 {
                td = td.style("margin-left", "-1px");
            }
            if cell.row > 0 {
                td = td.style("margin-top", "-1px");
            }
            match cell.tag.style.vertical {
                Some("middle") => td = td.style("align-content", "center"),
                Some("bottom") => td = td.style("align-content", "end"),
                _ => {}
            }
            let td = self.html_blocks(td, &cell.tag.inside, false);
            out = out.child(lines[cell.row].holds(td));
        }
        self.nested = nested;
        parent.child(out)
    }

    /// `<details>`: its summary, which a press opens and shuts the rest under.
    fn html_details(&mut self, parent: El, details: &Tag) -> El {
        let (summary, rest): (Vec<&Piece>, Vec<&Piece>) = (details.inside.iter())
            .partition(|piece| matches!(piece, Piece::Tag(tag) if tag.name == "summary"));
        let words = match summary.first() {
            Some(Piece::Tag(summary)) => summary.inside.clone(),
            _ => vec![Piece::Text("Details".into())],
        };
        let rest: Vec<Piece> = rest.into_iter().cloned().collect();
        let id = self.next_id("details");
        let name: SharedString = self.html_says(&words).trim().to_owned().into();
        let nested = std::mem::replace(&mut self.nested, true);
        let summary = self.html_line(El::new().tag("span"), &words);
        let held = self.html_blocks(El::new(), &rest, false);
        self.nested = nested;
        parent.element(Details {
            id,
            name,
            open: details.open,
            summary,
            held,
        })
    }

    /// Inline nodes from `at` where the one there is a tag of a file's HTML: what it draws in `parent`, and where the
    /// nodes go on after it. `None` where it is drawn as any other.
    pub(super) fn html_inline(
        &mut self,
        parent: El,
        nodes: &[Node],
        at: usize,
    ) -> (El, Option<usize>) {
        let Node::Html(token) = &nodes[at] else {
            return (parent, None);
        };
        if self.file.is_none() {
            return (parent, None);
        }
        let base = std::mem::replace(&mut self.base, 3);
        let end = match tag_of(&token.value) {
            Some((name, Stands::Open)) if self.tags < TAGS_DEEP => closed_by(nodes, at, &name),
            _ => None,
        };
        let drawn = match (end, &nodes[end.unwrap_or(at)]) {
            // The tag drawn around a mark, which what it holds takes the place of: what it holds stays markdown.
            (Some(end), Node::Html(close)) => {
                let shell =
                    html::read(&format!("{}{HOLDS}{}", token.value, close.value), self.dark);
                let before = self.held.replace(nodes[at + 1..end].to_vec());
                self.tags += 1;
                let parent =
                    (shell.iter()).fold(parent, |parent, piece| self.html_piece(parent, piece));
                self.tags -= 1;
                self.held = before;
                (parent, Some(end + 1))
            }
            _ => {
                let pieces = html::read(&token.value, self.dark);
                let parent =
                    (pieces.iter()).fold(parent, |parent, piece| self.html_piece(parent, piece));
                (parent, Some(at + 1))
            }
        };
        self.base = base;
        drawn
    }
}

/// A table's cell, by the row and column it starts at.
struct Placed<'t> {
    tag: &'t Tag,
    row: usize,
    column: usize,
}

/// Where each cell stands: in its row's first place that none from a row above goes down into.
fn placed<'t>(rows: &[&'t Tag]) -> Vec<Placed<'t>> {
    let mut placed: Vec<Placed<'t>> = Vec::new();
    for (row, tr) in rows.iter().enumerate() {
        let mut column = 0;
        for piece in &tr.inside {
            let Piece::Tag(tag) = piece else { continue };
            if !matches!(tag.name, "td" | "th") {
                continue;
            }
            while let Some(over) = placed.iter().find(|cell| {
                cell.row <= row
                    && row < cell.row + cell.tag.down
                    && cell.column < column + tag.across
                    && column < cell.column + cell.tag.across
            }) {
                column = over.column + over.tag.across;
            }
            placed.push(Placed { tag, row, column });
            column += tag.across;
        }
    }
    placed
}

/// A `<details>`, open or shut as it was last pressed.
#[derive(IntoElement)]
struct Details {
    id: ElementId,
    name: SharedString,
    open: bool,
    summary: El,
    held: El,
}

impl RenderOnce for Details {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first = self.open;
        let kept = window.use_keyed_state((self.id.clone(), "open"), cx, |_, _| first);
        let open = *kept.read(cx);
        let toggle = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, _| *kept = !open);
            window.refresh();
        };
        // Its marker is a triangle, right shut and down open, as a browser's own.
        let summary = El::new()
            .tag("summary")
            .on(div()
                .id((self.id.clone(), "summary"))
                .role(Role::Button)
                .aria_label(self.name)
                .aria_expanded(open)
                .tab_index(0)
                .on_click(toggle))
            .observed()
            .text(if open { "▾ " } else { "▸ " })
            .child(self.summary);
        let details = El::new().tag("details").child(summary);
        match open {
            true => details.child(self.held).into_any_element(),
            false => details.into_any_element(),
        }
    }
}
