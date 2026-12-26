//! `packages/ui/tests/thread/Markdown/MarkdownHtml.test.tsx`: a markdown file written with HTML, drawn in GPUI's test
//! window.

use std::{cell::RefCell, rc::Rc};

use althar_kit::observe::{Dom, dom, painted_text};
use gpui_kit::{
    InteractiveElement as _, IntoElement as _, Modifiers, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, VisualTestContext, accesskit::Role, div, px,
};

use super::{FileImage, Markdown, MarkdownFile};
use crate::harness::{app, frame, nodes, open};

/// What the file's host was asked: the files opened, and the pictures drawn.
#[derive(Clone, Default)]
struct Asked {
    opened: Rc<RefCell<Vec<String>>>,
    drawn: Rc<RefCell<Vec<FileImage>>>,
}

fn file(asked: &Asked) -> MarkdownFile {
    let (opened, drawn) = (asked.opened.clone(), asked.drawn.clone());
    MarkdownFile {
        open: Some(Rc::new(move |path: &str, _, _| {
            opened.borrow_mut().push(path.to_owned())
        })),
        image: Some(Rc::new(move |image: &FileImage, _, _| {
            if !drawn.borrow().contains(image) {
                drawn.borrow_mut().push(image.clone());
            }
            div().w(px(20.)).h(px(20.)).into_any_element()
        })),
        ..MarkdownFile::default()
    }
}

/// The text drawn in a window, in a file where `file` is given.
fn drawn(
    app: &mut gpui_kit::TestAppContext,
    source: impl Into<SharedString>,
    file: Option<MarkdownFile>,
) -> &mut VisualTestContext {
    let source = source.into();
    let cx = open(app, move |_, _| {
        let mut text = Markdown::new("text", source.clone());
        if let Some(file) = &file {
            text = text.file(file.clone());
        }
        div()
            .id("page")
            .w(px(600.))
            .h(px(760.))
            .overflow_y_scroll()
            .child(text)
            .into_any_element()
    });
    cx.update(|window, _| window.keep_painted_text(true));
    frame(cx);
    cx
}

fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    (cx.update(|window, _| painted_text(window)).into_iter())
        .map(|line| line.text.to_string())
        .collect()
}

fn elements(cx: &mut VisualTestContext) -> Vec<Dom> {
    cx.update(|window, _| dom(window))
}

/// The first part of a role whose name holds `name`, by its middle.
fn part(
    cx: &mut VisualTestContext,
    role: Role,
    name: &str,
) -> Option<gpui_kit::Point<gpui_kit::Pixels>> {
    (nodes(cx).into_iter())
        .find(|node| {
            node.node.role() == role && node.node.label().unwrap_or_default().contains(name)
        })
        .map(|node| node.bounds.center())
}

#[test]
fn draws_its_html_as_github_does_a_centred_line_a_picture_its_links() {
    let mut app = app();
    let asked = Asked::default();
    let source = [
        "<p align=\"center\">",
        "  An IDE for agents.<br />",
        "  <a href=\"https://example.com\"><b>Website</b></a> · <a href=\"CONTRIBUTING.md\">Contributing</a>",
        "</p>",
        "",
        "<p><picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"brand/ink.png\" /><img src=\"brand/light.png\" width=\"100%\" alt=\"Banner\" /></picture></p>",
    ]
    .join("\n");
    let cx = drawn(&mut app, source, Some(file(&asked)));
    let said = lines(cx);
    assert!(
        said.iter().any(|line| line == "An IDE for agents."),
        "{said:?}"
    );
    assert!(!said.iter().any(|line| line.contains('<')), "{said:?}");
    // In the middle of the 600px it has, 16px into the window.
    let first = cx
        .update(|window, _| painted_text(window))
        .into_iter()
        .find(|line| line.text.starts_with("An IDE"))
        .unwrap();
    let middle = f32::from(first.bounds.center().x);
    assert!((middle - 316.).abs() < 1., "{middle}");
    assert!(part(cx, Role::Link, "Website").is_some());
    let contributing = part(cx, Role::Button, "Contributing").expect("its link");
    cx.simulate_click(contributing, Modifiers::none());
    assert_eq!(*asked.opened.borrow(), ["CONTRIBUTING.md"]);
    let banner = &asked.drawn.borrow()[0];
    assert_eq!((&*banner.path, &*banner.alt), ("brand/light.png", "Banner"));
    assert_eq!(banner.width.as_deref(), Some("100%"));
}

#[test]
fn draws_a_table_of_html_cells_with_headings_and_pictures_sized_as_the_file_says() {
    let mut app = app();
    let asked = Asked::default();
    let source = "<table>\n  <tr>\n    <td width=\"20%\" align=\"center\"><img src=\"a.svg\" width=\"48\" alt=\"\" /><br /><b>Claude Code</b></td>\n    <td valign=\"top\"><h3>Tell it what.</h3><p>It picks the team.</p></td>\n  </tr>\n</table>";
    let cx = drawn(&mut app, source, Some(file(&asked)));
    let cells: Vec<_> = (nodes(cx).into_iter())
        .filter(|node| node.node.role() == Role::Cell)
        .map(|node| node.bounds)
        .collect();
    assert_eq!(cells.len(), 2);
    // A fifth of the 600px, the second beside it, their borders one, and both as tall as the row.
    assert_eq!(f32::from(cells[0].size.width), 120.);
    assert_eq!(cells[1].left(), cells[0].right() - px(1.));
    assert_eq!(cells[0].size.height, cells[1].size.height);
    assert!(part(cx, Role::Heading, "Tell it what.").is_some());
    assert_eq!(asked.drawn.borrow()[0].width.as_deref(), Some("48px"));
}

/// A link round a picture is read before it, as what holds it; and a title that says what the link does is no more said.
#[test]
fn reads_a_link_before_the_picture_in_it() {
    let mut app = app();
    let source = "Free [![Banner](a.svg)](https://althar.test) [notes.md](notes.md)";
    let cx = drawn(
        &mut app,
        source,
        Some(MarkdownFile {
            image: Some(Rc::new(|image: &FileImage, _, _| {
                (div()
                    .id("picture")
                    .role(Role::Image)
                    .aria_label(image.alt.clone()))
                .size(px(20.))
                .into_any_element()
            })),
            ..file(&Asked::default())
        }),
    );
    let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
    let tree: std::collections::HashMap<_, _> = tree.expect("the tree").nodes.into_iter().collect();
    let line = (tree.values())
        .find(|node| {
            node.children()
                .iter()
                .any(|id| tree[id].role() == Role::Link)
        })
        .expect("the line");
    let read: Vec<Role> = line.children().iter().map(|id| tree[id].role()).collect();
    let at = |role: Role| read.iter().position(|one| *one == role).expect("read");
    assert!(at(Role::Link) < at(Role::Image), "{read:?}");
    let notes = tree.values().find(|node| node.role() == Role::Button);
    assert_eq!(notes.expect("the file").description(), None);
}

/// As Chromium reads it: its caption names it, each row holds the cells that start in it, a header is of its row beside a
/// cell with something in it and else of its column, and a cell says how far it goes.
#[test]
fn reads_a_table_of_html_by_its_rows() {
    let mut app = app();
    let source = "<table><caption>Teams</caption>\
        <tr><th></th><th>Lead</th><th>Runs</th></tr>\
        <tr><th rowspan=\"2\">Checkout</th><td>One</td><td><h3>Two.</h3><p>Three</p></td></tr>\
        <tr><td colspan=\"2\">Four</td></tr></table>";
    let cx = drawn(&mut app, source, Some(file(&Asked::default())));
    let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
    let tree: std::collections::HashMap<_, _> = tree.expect("the tree").nodes.into_iter().collect();
    let table = (tree.values())
        .find(|node| node.role() == Role::Table)
        .expect("the table");
    assert_eq!(table.label(), Some("Teams"));
    let rows: Vec<Vec<_>> = (table.children().iter().map(|id| &tree[id]))
        .filter(|node| node.role() == Role::Row)
        .map(|row| {
            (row.children().iter().map(|id| &tree[id]))
                .map(|cell| {
                    let spans = (cell.row_span(), cell.column_span());
                    (cell.role(), cell.label().unwrap_or_default(), spans)
                })
                .collect()
        })
        .collect();
    let one = (None, None);
    assert_eq!(
        rows,
        [
            vec![
                (Role::ColumnHeader, "", one),
                (Role::ColumnHeader, "Lead", one),
                (Role::ColumnHeader, "Runs", one),
            ],
            vec![
                (Role::RowHeader, "Checkout", (Some(2), None)),
                (Role::Cell, "One", one),
                (Role::Cell, "Two. Three", one),
            ],
            vec![(Role::Cell, "Four", (None, Some(2)))],
        ]
    );
    // Each row goes across the columns, and the cells stand where the grid has them.
    let all = nodes(cx);
    let of =
        |role: Role| (all.iter().filter(move |one| one.node.role() == role)).map(|one| one.bounds);
    let (header, last) = (
        of(Role::RowHeader).next().unwrap(),
        of(Role::Cell).next_back().unwrap(),
    );
    let rows: Vec<_> = of(Role::Row).collect();
    assert!(
        (rows.iter()).all(|row| row.left() == header.left() && row.right() == last.right()),
        "{rows:?} {last:?}"
    );
    assert!(rows[1].top() >= rows[0].bottom() && rows[2].top() >= rows[1].bottom());
    assert!(
        (header.bottom() - rows[2].bottom()).abs() <= px(1.),
        "{header:?} {rows:?}"
    );
}

#[test]
fn keeps_markdown_inside_an_inline_tag_and_its_words_in_what_is_said() {
    let mut app = app();
    let cx = drawn(
        &mut app,
        "Free <sub>and **open**</sub> source",
        Some(file(&Asked::default())),
    );
    // Spans of the paragraph's one line.
    let all = elements(cx);
    let spans: Vec<_> = (all.iter().flat_map(|one| &one.spans))
        .map(|span| (&*span.tag, span.text.trim()))
        .collect();
    assert_eq!(spans, [("sub", "and"), ("strong", "open")]);
    assert_eq!(lines(cx), ["Free and open source"]);

    let mut app = crate::harness::app();
    let cx = drawn(
        &mut app,
        "Free <sub>and</sub> source\n\n<p align=\"center\">Hi</p>",
        None,
    );
    assert!(elements(cx).iter().all(|one| one.spans.is_empty()));
    let said = lines(cx).join("\n");
    assert!(said.contains("<sub>and</sub>"), "{said}");
    assert!(said.contains("<p align=\"center\">Hi</p>"), "{said}");
}

#[test]
fn ends_a_line_where_what_is_said_ends_one() {
    let mut app = app();
    let cx = drawn(
        &mut app,
        "One line\\\nand another  \nand **the last**",
        None,
    );
    assert_eq!(lines(cx), ["One line", "and another", "and the last"]);
}

#[test]
fn opens_and_shuts_what_a_details_holds() {
    let mut app = app();
    let source = "<details>\n<summary>More</summary>\n<p>Held back.</p>\n</details>";
    let cx = drawn(&mut app, source, Some(file(&Asked::default())));
    assert!(!lines(cx).iter().any(|line| line == "Held back."));
    let more = part(cx, Role::Button, "More").expect("its summary");
    cx.simulate_click(more, Modifiers::none());
    frame(cx);
    assert!(lines(cx).iter().any(|line| line == "Held back."));
    cx.simulate_click(more, Modifiers::none());
    frame(cx);
    assert!(!lines(cx).iter().any(|line| line == "Held back."));
}

#[test]
fn draws_the_repositorys_own_readme_with_none_of_its_html_left_as_text() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../README.md");
    let readme = std::fs::read_to_string(path).unwrap();
    let first = (readme.lines().find_map(|line| line.strip_prefix("## ")))
        .expect("a section")
        .to_owned();
    let mut app = app();
    let asked = Asked::default();
    let cx = drawn(&mut app, readme, Some(file(&asked)));
    let left = regex::Regex::new(r"</?(p|a|img|picture|source|table|tr|td|b|br|sub|h3)\b").unwrap();
    let all = elements(cx);
    let shown = lines(cx);
    let texts: Vec<&str> = (all.iter().map(|one| &*one.text))
        .chain(
            all.iter()
                .flat_map(|one| &one.spans)
                .map(|span| &*span.text),
        )
        .chain(shown.iter().map(String::as_str))
        .collect();
    assert!(shown.len() > 20, "{shown:?}");
    for text in texts {
        assert!(!left.is_match(text) && !text.contains("[!NOTE]"), "{text}");
    }
    assert!(
        all.iter()
            .any(|one| &*one.tag == "h4" && one.text.contains(&first))
    );
    assert!(part(cx, Role::Note, "Note").is_some());
    assert!(asked.drawn.borrow().len() > 10);
}

#[test]
fn draws_a_rule_two_pixels_tall_and_breaks_a_word_longer_than_its_line() {
    let mut app = app();
    let word = "a_name_with_no_place_to_break_it_".repeat(6);
    let cx = drawn(&mut app, format!("Before\n\n---\n\nIn {word}."), None);
    let rule = (elements(cx).into_iter())
        .find(|one| &*one.tag == "hr")
        .expect("a rule");
    assert_eq!(rule.bounds.size.height, px(2.));
    let said = lines(cx);
    assert!(
        said.iter().all(|line| line.len() < word.len()),
        "the word stays on one line: {said:?}"
    );
    assert!(said.concat().contains(&word), "{said:?}");
}

/// Drawn on a stack as large as the window's thread has, which a test's own is a quarter of.
#[test]
fn draws_a_text_that_nests_without_end_without_running_out_of_room() {
    let draws = || {
        for source in [
            format!("{}deep", ">".repeat(1000)),
            format!("{}deep", "- ".repeat(95)),
            (0..200)
                .map(|at| format!("{}- deep\n", "  ".repeat(at)))
                .collect(),
            format!("{}deep{}", "<div>".repeat(5000), "</div>".repeat(5000)),
            format!("A {}deep{}", "<sub>".repeat(300), "</sub>".repeat(300)),
            format!("{}deep{}", "**a ".repeat(300), " a**".repeat(300)),
        ] {
            let mut app = app();
            let cx = drawn(&mut app, source, Some(file(&Asked::default())));
            assert!(!lines(cx).is_empty());
        }
    };
    let thread = std::thread::Builder::new().stack_size(8 * 1024 * 1024);
    thread.spawn(draws).unwrap().join().unwrap();
}
