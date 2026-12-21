//! `files/Rows/RowsView`: a CSV or TSV as a table. The web reads its next rows as the person nears the end of those
//! there are; here the reader gives the rows it has, and they are all drawn.
//!
//! The engine has no table layout (`display: table`): each row is a grid whose columns share the width in
//! proportion to their own, as a fixed table's do.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_words::words;
use gpui_kit::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement as _, Role,
    StatefulInteractiveElement as _,
};

use crate::{bar::Viewed, readers::OpenTable};

static STYLES: Module = Module::new("files/Rows/Rows.module.css");
static TABLE: Module = Module::new("thread/Table/Table.module.css");

/// How many of the first rows lay out the columns, which keep those widths.
const LAID_OUT_BY: usize = 100;

/// A number as a table of data writes one: signed, grouped by commas, with a fraction, an exponent, a currency or a
/// percent.
pub fn is_number(value: &str) -> bool {
    let value = value.trim();
    if !value.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let value = value.strip_prefix(['-', '+']).unwrap_or(value);
    let value = value.strip_prefix(['$', '€', '£', '¥']).unwrap_or(value);
    let value = value.strip_suffix('%').unwrap_or(value);
    let (mantissa, exponent) = match value.find(['e', 'E']) {
        Some(at) => (&value[..at], Some(&value[at + 1..])),
        None => (value, None),
    };
    if let Some(exponent) = exponent {
        let digits = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    if let Some(fraction) = fraction
        && (fraction.is_empty() || !fraction.chars().all(|c| c.is_ascii_digit()))
    {
        return false;
    }
    let grouped = whole.split(',').collect::<Vec<_>>();
    match grouped.as_slice() {
        [one] => one.chars().all(|c| c.is_ascii_digit()),
        [first, rest @ ..] => {
            (1..=3).contains(&first.len())
                && first.chars().all(|c| c.is_ascii_digit())
                && rest
                    .iter()
                    .all(|group| group.len() == 3 && group.chars().all(|c| c.is_ascii_digit()))
        }
        [] => false,
    }
}

/// How a table of data's columns are laid out: each as wide as its longest value, in characters, within bounds, and
/// numbers to the right where every value a column holds is one.
pub fn columns_of(head: &[String], rows: &[Vec<String>]) -> (Vec<usize>, Vec<bool>) {
    let (least, most) = (4, 40);
    let count = rows
        .iter()
        .fold(head.len(), |widest, row| widest.max(row.len()));
    let mut widths = Vec::new();
    let mut right = Vec::new();
    for j in 0..count {
        let mut longest = head.get(j).map_or(0, |head| head.chars().count());
        let (mut numbers, mut word) = (0, 0);
        for row in rows {
            let value = row.get(j).map_or("", String::as_str);
            longest = longest.max(value.chars().count());
            if value.trim().is_empty() {
                continue;
            }
            if is_number(value) {
                numbers += 1;
            } else {
                word += 1;
            }
        }
        let figures = numbers > 0 && word == 0;
        widths.push(most.min(least.max(longest + usize::from(figures))));
        right.push(figures);
    }
    (widths, right)
}

/// A row, by its role.
pub fn row_el(id: impl Into<ElementId>) -> El {
    El::new()
        .tag("tr")
        .on(gpui_kit::div().id(id).role(Role::Row))
        .observed()
}

/// A table of data: its head and rows in a box that fills where it is.
pub fn data_table(
    id: &ElementId,
    name: &str,
    head: &[String],
    rows: &[Vec<String>],
    widths: &[usize],
    right: &[bool],
) -> El {
    // A column's share of the width, in characters and its cell's room either side.
    let tracks = widths
        .iter()
        .map(|w| format!("{}fr", *w as f32 * 7. + 24.))
        .collect::<Vec<_>>()
        .join(" ");
    let cell = |tag: &'static str, at: usize, text: &str| {
        // A cell's words stand in the middle of its height, as a table cell's do.
        let mut cell = El::new()
            .tag(tag)
            .style("display", "flex")
            .style("align-items", "center");
        if right.get(at).copied().unwrap_or(false) {
            cell = cell
                .style("justify-content", "flex-end")
                .style("text-align", "right")
                .style("font-variant-numeric", "tabular-nums");
        }
        let shown_whole = widths.get(at).is_some_and(|w| text.chars().count() > *w);
        if shown_whole {
            cell = cell.attr("title", text.to_owned());
        }
        cell.text(text.to_owned())
    };
    let mut headed = row_el((id.clone(), "row head"))
        .style("display", "grid")
        .style("grid-template-columns", tracks.clone());
    for (at, text) in head.iter().enumerate() {
        headed = headed.child(
            cell("th", at, text)
                .attr("scope", "col")
                .on(gpui_kit::div()
                    .id((id.clone(), format!("head {at}")))
                    .role(Role::ColumnHeader)
                    .aria_label(text.clone()))
                .observed(),
        );
    }
    let mut body = El::new().tag("tbody");
    for (n, row) in rows.iter().enumerate() {
        let mut one = row_el((id.clone(), format!("row {n}")))
            .style("display", "grid")
            .style("grid-template-columns", tracks.clone());
        for at in 0..widths.len() {
            let text = row.get(at).map_or("", String::as_str);
            one = one.child(cell("td", at, text));
        }
        body = body.child(one);
    }
    let table = el(&TABLE, "table fixed")
        .tag("table")
        .on(gpui_kit::div().id((id.clone(), "grid")).role(Role::Table))
        .observed()
        .child(El::new().tag("thead").child(headed))
        .child(body);
    el(&TABLE, "wrap fill")
        .class(&STYLES, "table")
        .on(gpui_kit::div()
            .id((id.clone(), "table"))
            .role(Role::Region)
            .aria_label(name.to_owned()))
        .observed()
        .child(table)
}

/// A CSV or TSV as a table.
pub struct RowsView {
    pub id: ElementId,
    pub table: Rc<OpenTable>,
    pub name: String,
}

impl RowsView {
    pub fn view(self) -> Viewed {
        let t = &words().kit.files.file_viewer;
        let laid = columns_of(
            &self.table.head,
            &self.table.rows[..self.table.rows.len().min(LAID_OUT_BY)],
        );
        let body: AnyElement = if self.table.head.is_empty() {
            el(&STYLES, "empty")
                .tag("p")
                .text(t.empty)
                .into_any_element()
        } else {
            data_table(
                &self.id,
                &self.name,
                &self.table.head,
                &self.table.rows,
                &laid.0,
                &laid.1,
            )
            .into_any_element()
        };
        Viewed {
            start: vec![
                el(&STYLES, "count")
                    .tag("span")
                    .text(t.rows(self.table.rows.len() as f64))
                    .into_any_element(),
            ],
            end: Vec::new(),
            body,
            tail: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::{IntoElement, Role};

    use super::{columns_of, is_number};
    use crate::{
        file_viewer::{FileViewer, FileViewerProps},
        harness::{all, app, open, painted, room, says},
        readers::{OpenTable, Readers, Reading, ViewedFile},
    };

    fn rows_in(
        table: OpenTable,
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let table = Rc::new(table);
        let readers = Readers {
            table: Rc::new(move |_, _| Reading::Ready(table.clone())),
            ..Readers::default()
        };
        move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    FileViewerProps {
                        file: Some(ViewedFile::new("a.csv", "a.csv")),
                        ..FileViewerProps::default()
                    },
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        }
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn shows_its_columns_and_rows_and_how_many_it_has() {
        let mut app = app();
        let cx = open(
            &mut app,
            rows_in(OpenTable {
                head: strings(&["partner", "refunds"]),
                rows: vec![strings(&["Globex", "3"]), strings(&["Initech", "10"])],
            }),
        );
        assert!(says(cx, "2 rows"));
        for text in ["partner", "refunds", "Globex", "Initech", "10"] {
            assert!(says(cx, text), "{text}: {:?}", painted(cx));
        }
        assert_eq!(all(cx, Role::ColumnHeader).len(), 2);
        assert_eq!(all(cx, Role::Row).len(), 3);
    }

    #[test]
    fn says_one_row_in_the_singular() {
        let mut app = app();
        let cx = open(
            &mut app,
            rows_in(OpenTable {
                head: strings(&["partner"]),
                rows: vec![strings(&["Globex"])],
            }),
        );
        assert!(says(cx, "1 row"));
        assert!(!says(cx, "1 rows"));
    }

    #[test]
    fn says_so_where_it_is_empty() {
        let mut app = app();
        let cx = open(&mut app, rows_in(OpenTable::default()));
        assert!(says(cx, "Nothing in this file."));
    }

    #[test]
    fn lays_its_columns_out_by_their_longest_value_and_sets_numbers_to_the_right() {
        let head = strings(&["day", "partner", "amount"]);
        let rows = vec![
            strings(&["2026-11-01", "Globex", "1,204.50"]),
            strings(&["2026-11-02", "Initech", "311.00"]),
        ];
        let (widths, right) = columns_of(&head, &rows);
        assert_eq!(widths, [10, 7, 9]);
        assert_eq!(right, [false, false, true]);
        assert!(is_number("-1,204.50") && is_number("$3") && is_number("4e5") && is_number("12%"));
        assert!(!is_number("1,20") && !is_number("Globex") && !is_number("") && !is_number("."));
    }
}
