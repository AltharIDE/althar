//! `files/Sheet/SheetView`: a workbook, a tab for each sheet under its grid, and the cell the person is on, whole, in
//! its bar. The grid is drawn here from the cells a sheet holds, as the web draws it onto a canvas of its own.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_words::words;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement as _, Role,
    StatefulInteractiveElement as _, Window, div,
};

use crate::{
    bar::{Find, Finding, Viewed, Zoom},
    pages::OnLink,
    readers::Workbook,
};

static STYLES: Module = Module::new("files/Sheet/Sheet.module.css");

/// A column's width and a row's height, in the grid's own units.
const COLUMN: f32 = 110.;
const ROW: f32 = 22.;

/// The name of the cell at a row and column, as a sheet names it: B2.
pub fn cell_name(row: usize, col: usize) -> String {
    let mut name = String::new();
    let mut at = col + 1;
    while at > 0 {
        at -= 1;
        name.insert(0, (b'A' + (at % 26) as u8) as char);
        at /= 26;
    }
    format!("{name}{}", row + 1)
}

/// What the view keeps across frames.
struct Kept {
    chosen: usize,
    zoom: f32,
    cell: Option<(usize, usize)>,
    finding: bool,
    words: String,
    at: usize,
}

/// A workbook: a tab for each sheet under its grid.
pub struct SheetView {
    pub id: ElementId,
    pub workbook: Rc<Workbook>,
    pub on_link: OnLink,
}

impl SheetView {
    pub fn view(self, window: &mut Window, cx: &mut App) -> Viewed {
        let t = &words().kit.files.file_viewer;
        let id = self.id.clone();
        let workbook = self.workbook.clone();
        let kept: Entity<Kept> = window.use_keyed_state((id.clone(), "kept"), cx, {
            let workbook = workbook.clone();
            move |_, _| Kept {
                chosen: 0,
                zoom: 1.,
                // The cell the grid reports it is on as it is mounted.
                cell: workbook
                    .sheets
                    .first()
                    .filter(|sheet| sheet.rows.len() > 1 && sheet.rows[1].len() > 1)
                    .map(|_| (1, 1)),
                finding: false,
                words: String::new(),
                at: 0,
            }
        });
        let room: Entity<(f32, f32)> =
            window.use_keyed_state((id.clone(), "room"), cx, |_, _| (0., 0.));
        let (chosen, zoom, cell, finding, typed, at) = {
            let kept = kept.read(cx);
            (
                kept.chosen,
                kept.zoom,
                kept.cell,
                kept.finding,
                kept.words.clone(),
                kept.at,
            )
        };
        let sheet = workbook.sheets.get(chosen);
        let found: Vec<(usize, usize, usize)> = if typed.trim().is_empty() {
            Vec::new()
        } else {
            let words = typed.trim().to_lowercase();
            workbook
                .sheets
                .iter()
                .enumerate()
                .flat_map(|(s, sheet)| {
                    let words = words.clone();
                    sheet.rows.iter().enumerate().flat_map(move |(r, row)| {
                        let words = words.clone();
                        row.iter()
                            .enumerate()
                            .filter(move |(_, text)| text.to_lowercase().contains(&words))
                            .map(move |(c, _)| (s, r, c))
                    })
                })
                .collect()
        };
        let on_text = cell.and_then(|(row, col)| {
            sheet.and_then(|sheet| sheet.rows.get(row).and_then(|r| r.get(col)).cloned())
        });
        let start = vec![
            el(&STYLES, "name")
                .tag("span")
                .text(cell.map(|(r, c)| cell_name(r, c)).unwrap_or_default())
                .into_any_element(),
            el(&STYLES, "value")
                .tag("span")
                .text(on_text.clone().unwrap_or_default())
                .into_any_element(),
        ];
        let zooming = {
            let (a, b) = (kept.clone(), kept.clone());
            Zoom::new((id.clone(), "zoom"), zoom, move |to, window, cx| {
                a.update(cx, |kept, _| kept.zoom = to);
                window.refresh();
            })
            .fit(zoom == 1., move |window, cx| {
                b.update(cx, |kept, _| kept.zoom = 1.);
                window.refresh();
            })
        };
        let find = {
            let (open, close, step, edit) =
                (kept.clone(), kept.clone(), kept.clone(), kept.clone());
            let count = found.len();
            Find::new(
                (id.clone(), "find"),
                finding,
                Finding {
                    words: typed.clone(),
                    at,
                    count,
                    looking: false,
                    more: false,
                },
                move |window, cx| {
                    open.update(cx, |kept, _| kept.finding = true);
                    window.refresh();
                },
                move |by, window, cx| {
                    step.update(cx, |kept, _| {
                        if count > 0 {
                            kept.at = (kept.at as i32 + by + count as i32) as usize % count;
                        }
                    });
                    window.refresh();
                },
                move |window, cx| {
                    close.update(cx, |kept, _| kept.finding = false);
                    window.refresh();
                },
            )
            .on_words(move |words, window, cx| {
                edit.update(cx, |kept, _| {
                    kept.words = words.to_owned();
                    kept.at = 0;
                });
                window.refresh();
            })
        };

        let body = match sheet {
            None => el(&STYLES, "none")
                .tag("p")
                .text(t.no_sheets)
                .into_any_element(),
            Some(sheet) => {
                let mut grid = crate::a11y::said(
                    el(&STYLES, "grid").attr("dir", "ltr"),
                    div()
                        .id((id.clone(), "grid"))
                        .role(Role::Grid)
                        .aria_label(sheet.name.clone()),
                    althar_kit::aria::Aria {
                        read_only: true,
                        ..Default::default()
                    },
                );
                // The cells are drawn, not laid out: as the web draws them onto a canvas.
                // As wide and tall as the grid is: what it draws is as large as the canvas it is drawn on.
                let (wide, high) = *room.read(cx);
                let (wide, high) = (wide.max(1.), high.max(1.));
                let scale = window.scale_factor();
                let mut svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{wide}\" height=\"{high}\">"
                );
                for (r, row) in sheet.rows.iter().enumerate() {
                    for (c, text) in row.iter().enumerate() {
                        svg.push_str(&format!(
                            "<text x=\"{}\" y=\"{}\" font-family=\"Liberation Sans, Arial, sans-serif\" font-size=\"{}\" fill=\"#26231f\" dominant-baseline=\"central\">{}</text>",
                            (c as f32 * COLUMN + 8.) * zoom,
                            middle(r, zoom, scale),
                            13. * zoom,
                            text.replace('&', "&amp;").replace('<', "&lt;")
                        ));
                    }
                    svg.push_str(&format!(
                        "<rect x=\"0\" y=\"{}\" width=\"{wide}\" height=\"1\" fill=\"#e4dfd6\"/>",
                        (r as f32 + 1.) * ROW * zoom
                    ));
                }
                svg.push_str("</svg>");
                let space = El::new()
                    .style("position", "absolute")
                    .style("top", "0px")
                    .style("left", "0px")
                    .style("width", format!("{wide}px"))
                    .style("height", format!("{high}px"))
                    .element(althar_kit::foundations::picture::Picture::new(svg).image());
                let measure = {
                    let room = room.clone();
                    canvas(
                        move |bounds, _, cx| {
                            let now = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                            if *room.read(cx) != now {
                                room.update(cx, |room, _| *room = now);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                };
                grid = grid
                    .element(measure)
                    // The web's canvas is as large as the box, stays there and draws what the box is scrolled to; here the
                    // sheet is drawn whole, and scrolls.
                    .child(
                        el(&STYLES, "pinned")
                            .style("position", "relative")
                            .child(space),
                    );
                // The cell the person is on, said to assistive technology, out of sight.
                if let (Some((row, col)), Some(text)) = (cell, on_text.clone()) {
                    grid = grid.child(
                        El::new()
                            .style("position", "absolute")
                            .style("width", "1px")
                            .style("height", "1px")
                            .style("margin", "-1px")
                            .style("overflow", "hidden")
                            .style("line-height", "16px")
                            // Half of what the web's 18px line has over its words.
                            .style("padding-top", "1px")
                            .child(
                                // A block, so the cell is in its row for a screen reader: of two spans set in a line,
                                // neither holds the other's node. It is out of sight either way.
                                El::new()
                                    .tag("span")
                                    .style("display", "block")
                                    // As wide as the cell's words, as the web's inline row is, not the box of 1px
                                    // that hides it.
                                    .style("width", "max-content")
                                    .on(div()
                                        .id((id.clone(), format!("row {row}")))
                                        .role(Role::Row)
                                        .aria_label(text.clone()))
                                    .observed()
                                    .child(
                                        crate::a11y::said(
                                            El::new().tag("span"),
                                            div()
                                                .id((id.clone(), format!("cell {row} {col}")))
                                                .role(Role::GridCell)
                                                .aria_label(text.clone()),
                                            althar_kit::aria::Aria {
                                                read_only: true,
                                                ..Default::default()
                                            },
                                        )
                                        .text(text),
                                    ),
                            ),
                    );
                }
                el(&STYLES, "sheet").child(grid).into_any_element()
            }
        };
        let tabs = if workbook.sheets.is_empty() {
            None
        } else {
            let mut tabs = el(&STYLES, "tabs")
                .on(div()
                    .id((id.clone(), "tabs"))
                    .role(Role::TabList)
                    .aria_label(t.sheets))
                .observed();
            for (index, one) in workbook.sheets.iter().enumerate() {
                let (pick, book) = (kept.clone(), workbook.clone());
                tabs = tabs.child(
                    el(&STYLES, "tab")
                        .tag("button")
                        .attr("type", "button")
                        .attr(
                            "aria-selected",
                            if index == chosen { "true" } else { "false" },
                        )
                        .style("display", "flex")
                        .style("align-items", "center")
                        .style("justify-content", "center")
                        .on(div()
                            .id((id.clone(), format!("tab {index}")))
                            .role(Role::Tab)
                            .aria_label(one.name.clone())
                            .aria_selected(index == chosen)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                pick.update(cx, |kept, _| {
                                    kept.chosen = index;
                                    // As a sheet is shown, the grid reports the cell it is on.
                                    kept.cell = book.sheets[index]
                                        .rows
                                        .get(1)
                                        .filter(|row| row.len() > 1)
                                        .map(|_| (1, 1));
                                });
                                window.refresh();
                            }))
                        .observed()
                        .text(one.name.clone()),
                );
            }
            Some(tabs)
        };
        let _ = &self.on_link;
        Viewed {
            start,
            end: vec![zooming.into_any_element(), find.into_any_element()],
            body,
            tail: tabs
                .map(|tabs| vec![tabs.into_any_element()])
                .unwrap_or_default(),
        }
    }
}

use gpui_kit::{Styled as _, canvas};

/// Where the words of row `r` have their middle: their baseline on a whole pixel of the screen's, as Chromium's canvas
/// puts it, and a hair up, as one on a pixel's edge is on the pixel above it.
fn middle(r: usize, zoom: f32, scale: f32) -> f32 {
    // From an em's middle to its baseline in Liberation Sans.
    let above = 0.3465 * 13. * zoom;
    let baseline = (r as f32 + 0.5) * ROW * zoom - 1. + above;
    (baseline * scale).round() / scale - above - 0.02
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::{IntoElement, Role};

    use super::{cell_name, middle};
    use crate::{
        file_viewer::{FileViewer, FileViewerProps},
        harness::{all, app, find, open, painted, press, room, says},
        readers::{Readers, Reading, Sheet, ViewedFile, Workbook},
    };

    /// A row's words stand on a whole pixel of the screen's, as the web's canvas has them: 15 px down its 22 at one pixel
    /// a point, and 14.5 at two.
    #[test]
    fn a_rows_words_stand_on_a_whole_pixel() {
        let baseline = |r, scale| middle(r, 1., scale) + 0.02 + 0.3465 * 13.;
        for (r, scale, at) in [(0, 1., 15.), (0, 2., 14.5), (3, 1., 81.), (3, 2., 80.5)] {
            assert!((baseline(r, scale) - at).abs() < 0.001, "{r} at {scale}");
        }
    }

    fn rows(words: &[&[&str]]) -> Vec<Vec<String>> {
        words
            .iter()
            .map(|row| row.iter().map(|word| (*word).to_owned()).collect())
            .collect()
    }

    fn book_in(
        names: &[&str],
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let book = Rc::new(Workbook {
            sheets: names
                .iter()
                .map(|name| Sheet {
                    name: (*name).to_owned(),
                    rows: rows(&[
                        &["day", "partner"],
                        &["2026-11-01", "Globex"],
                        &["2026-11-02", "Initech"],
                    ]),
                })
                .collect(),
        });
        let readers = Readers {
            sheet: Rc::new(move |_, _| Reading::Ready(book.clone())),
            ..Readers::default()
        };
        move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    FileViewerProps {
                        file: Some(ViewedFile::new("a.xlsx", "a.xlsx")),
                        ..FileViewerProps::default()
                    },
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        }
    }

    #[test]
    fn has_a_tab_for_each_sheet_chosen_at_once_as_it_is_pressed() {
        let mut app = app();
        let cx = open(&mut app, book_in(&["Refunds", "Partners", "Limits"]));
        assert_eq!(all(cx, Role::Tab).len(), 3);
        let selected = |cx: &mut gpui_kit::VisualTestContext, name: &str| {
            find(cx, Role::Tab, name).is_some_and(|tab| tab.node.is_selected() == Some(true))
        };
        assert!(selected(cx, "Refunds"));
        assert!(press(cx, Role::Tab, "Partners"));
        assert!(selected(cx, "Partners") && !selected(cx, "Refunds"));
        assert!(find(cx, Role::Grid, "Partners").is_some());
    }

    #[test]
    fn says_the_cell_the_person_is_on_whole() {
        let mut app = app();
        let cx = open(&mut app, book_in(&["Refunds"]));
        assert!(says(cx, "B2"), "{:?}", painted(cx));
        assert!(find(cx, Role::GridCell, "Globex").is_some());
    }

    #[test]
    fn names_a_cell_as_a_sheet_does() {
        assert_eq!(cell_name(0, 0), "A1");
        assert_eq!(cell_name(1, 1), "B2");
        assert_eq!(cell_name(9, 25), "Z10");
        assert_eq!(cell_name(0, 26), "AA1");
    }

    #[test]
    fn zooms_the_grid_and_the_next_sheet_as_large() {
        let mut app = app();
        let cx = open(&mut app, book_in(&["Refunds", "Partners"]));
        assert!(find(cx, Role::Button, "Fit the width, 100%").is_some());
        assert!(press(cx, Role::Button, "Zoom in"));
        assert!(find(cx, Role::Button, "Fit the width, 110%").is_some());
        assert!(press(cx, Role::Tab, "Partners"));
        assert!(find(cx, Role::Button, "Fit the width, 110%").is_some());
        assert!(press(cx, Role::Button, "Fit the width, 110%"));
        assert!(find(cx, Role::Button, "Fit the width, 100%").is_some());
    }

    #[test]
    fn says_so_where_it_has_no_sheet_to_show() {
        let mut app = app();
        let cx = open(&mut app, book_in(&[]));
        assert!(says(cx, "This workbook has no sheets to show."));
        assert!(all(cx, Role::Tab).is_empty());
    }

    #[test]
    fn finds_in_a_workbook_and_says_how_many() {
        let mut app = app();
        let cx = open(&mut app, book_in(&["Refunds", "Partners"]));
        assert!(press(cx, Role::Button, "Find"));
        assert!(press(cx, Role::TextInput, "Find in this file"));
        cx.simulate_input("globex");
        crate::harness::frame(cx);
        assert!(says(cx, "1 of 2"), "{:?}", painted(cx));
        assert!(press(cx, Role::Button, "Next match"));
        assert!(says(cx, "2 of 2"));
        assert!(press(cx, Role::TextInput, "Find in this file"));
        crate::harness::keys("cmd-a ctrl-a", cx);
        cx.simulate_input("nothing");
        crate::harness::frame(cx);
        assert!(says(cx, "None"));
    }
}
