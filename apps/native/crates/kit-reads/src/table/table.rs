//! `thread/Table/Table.tsx`: a small table the agent wrote, results or a comparison, scrolling sideways rather than
//! squeezing.
//!
//! GPUI has no table layout, so the table's rows are each a grid on the same columns, and the columns are worked out
//! as Chromium's table layout works them out. A table with no widths (`table-layout: auto`) is first drawn with each
//! cell as wide as what it holds, then (where its cells wrap) as narrow as it can be, its cells measured as they are
//! drawn; from the next frame each column takes its share of the width there is, as Chromium shares it: each its
//! widest where that is all there is room for, more in proportion to its widest where there is room over, and between
//! its narrowest and its widest where there isn't room for every widest. A table of data's columns (`widths`, `fixed`)
//! need no measuring: their widths are the ones given. One of more rows than a screen or two holds is measured by those that
//! say the most, and drawn about what shows of it (`markdown/long.rs`). The caption, which the web hides but for a screen reader, names
//! the table and is not drawn.

use std::{cell::RefCell, collections::HashSet, hash::Hash, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    fonts::Family,
};
use althar_words::{types::TableText, words};
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement, IntoElement, RenderOnce, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, canvas, div,
    font, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::markdown::long::{self, Longs};

static STYLES: Module = Module::new("thread/Table/Table.module.css");

/// How a column's values sit, as markdown says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColumnAlign {
    Left,
    Center,
    Right,
}

impl ColumnAlign {
    fn css(self) -> &'static str {
        match self {
            ColumnAlign::Left => "left",
            ColumnAlign::Center => "center",
            ColumnAlign::Right => "right",
        }
    }
}

/// A cell: what it holds, and its words, which name it for a screen reader and show whole on hover where it is cut.
pub struct Cell {
    words: SharedString,
    /// Whether it is words alone, as a string is on the web: such a value says itself whole where it is cut short.
    plain: bool,
    fill: Box<dyn FnOnce(El) -> El>,
}

impl Cell {
    /// A cell of words.
    pub fn words(words: impl Into<SharedString>) -> Cell {
        let words = words.into();
        let shown = words.clone();
        Cell {
            words,
            plain: true,
            fill: Box::new(move |cell| {
                if shown.is_empty() {
                    cell
                } else {
                    cell.text(shown)
                }
            }),
        }
    }

    /// A cell whose words are drawn by `fill`, which adds them to the cell's element: inline elements among words.
    pub fn drawn(words: impl Into<SharedString>, fill: impl FnOnce(El) -> El + 'static) -> Cell {
        Cell {
            words: words.into(),
            plain: false,
            fill: Box::new(fill),
        }
    }
}

impl<S: Into<SharedString>> From<S> for Cell {
    fn from(words: S) -> Cell {
        Cell::words(words)
    }
}

/// What a story's JSON gives a table beside its cells.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TableProps {
    pub caption: Option<SharedString>,
    /// The first cell of each row names it, and is set in mono. On by default.
    pub row_headers: bool,
    /// How each column's values sit, as markdown says: left, center or right.
    pub align: Vec<Option<ColumnAlign>>,
    /// Cells wrap rather than keep to one line: for sentences in cells, as agents write.
    pub wrap: bool,
    /// Rows of words in what is said, with no box around them: for a table in a message.
    pub flat: bool,
    /// Each column's width, in characters, for rows of data: the columns keep it as rows come, and a value too long
    /// for its column is cut short with …, whole on hover.
    pub widths: Option<Vec<f32>>,
    /// The columns share the width there is, each in proportion to its width, rather than keep theirs: for a small
    /// preview.
    pub fit: bool,
    /// It fills its box and scrolls both ways, its head in sight: for a long table, as the side panel shows one.
    pub fill: bool,
}

impl Default for TableProps {
    fn default() -> TableProps {
        TableProps {
            caption: None,
            row_headers: true,
            align: Vec::new(),
            wrap: false,
            flat: false,
            widths: None,
            fit: false,
            fill: false,
        }
    }
}

/// A cell's room either side, 24 pixels, in characters, near enough.
const ROOM: f32 = 3.;

/// What a table without widths has measured of its columns, for the content it was measured with.
#[derive(Clone, Debug, Default, PartialEq)]
struct Measured {
    key: u64,
    /// 0: measuring each column's widest; 1: its narrowest; 2: measured.
    phase: u8,
    widest: Vec<f32>,
    narrowest: Vec<f32>,
    room: f32,
    /// How tall it was as last drawn: it takes no less while it is measured again, or what scrolls it would move.
    tall: f32,
}

/// A small table the agent wrote: results, a comparison. It scrolls sideways rather than squeezing.
#[derive(IntoElement)]
pub struct Table {
    id: ElementId,
    head: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
    props: TableProps,
    text: TableText,
    /// Its region's name where it has no caption, in place of the kit's: a panel's file name.
    label: Option<SharedString>,
    /// The least its head's and its rows' cells take, where a consumer's class sets them (`.preview .table th`).
    least: Option<(f32, f32)>,
    /// Its place in the Tab order (`tabIndex`): 0 unless a consumer takes it out.
    tab_index: isize,
    /// What its consumer follows its scroll by (the web's `ref` and `onScroll` on its box).
    scroll: Option<ScrollHandle>,
    style: StyleRefinement,
}

impl Table {
    pub fn new(id: impl Into<ElementId>, head: Vec<Cell>, rows: Vec<Vec<Cell>>) -> Table {
        Table {
            id: id.into(),
            head,
            rows,
            props: TableProps::default(),
            text: words().kit.thread.table,
            label: None,
            least: None,
            tab_index: 0,
            scroll: None,
            style: StyleRefinement::default(),
        }
    }

    /// The height of its head's cells and of its rows', as a consumer's class gives them over the table's own: a
    /// cell's height is set here as the least its row takes, which a class can't reach.
    pub fn heights(mut self, head: f32, rows: f32) -> Table {
        self.least = Some((head, rows));
        self
    }

    /// Its place in the Tab order, as `tabIndex` gives it: -1 for a preview something else opens.
    pub fn tab_index(mut self, index: isize) -> Table {
        self.tab_index = index;
        self
    }

    pub fn props(mut self, props: TableProps) -> Table {
        self.props = props;
        self
    }

    pub fn caption(mut self, caption: impl Into<SharedString>) -> Table {
        self.props.caption = Some(caption.into());
        self
    }

    pub fn row_headers(mut self, on: bool) -> Table {
        self.props.row_headers = on;
        self
    }

    pub fn align(mut self, align: Vec<Option<ColumnAlign>>) -> Table {
        self.props.align = align;
        self
    }

    pub fn wrap(mut self, on: bool) -> Table {
        self.props.wrap = on;
        self
    }

    pub fn flat(mut self, on: bool) -> Table {
        self.props.flat = on;
        self
    }

    pub fn text(mut self, text: TableText) -> Table {
        self.text = text;
        self
    }

    /// Its box scrolls on this handle, so its consumer reads how far it is scrolled and how much there is: the web's
    /// `ref` and `onScroll`. A scroll draws the window again, which is when the consumer reads it.
    pub fn track_scroll(mut self, scroll: &ScrollHandle) -> Table {
        self.scroll = Some(scroll.clone());
        self
    }

    /// Its region's name where it has no caption (`text={{ label }}`).
    pub fn label(mut self, label: impl Into<SharedString>) -> Table {
        self.label = Some(label.into());
        self
    }
}

impl Styled for Table {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Columns of these widths' share of all of them, as `fr`s: each by its width and its cell's room.
fn shares(widths: &[f32]) -> String {
    widths
        .iter()
        .map(|w| format!("minmax(0, {}fr)", w + ROOM))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The width of a `0` in the table's type: what `ch` is.
fn ch(window: &Window) -> f32 {
    let system = window.text_system();
    let id = system.resolve_font(&font(Family::Sans.name()));
    system
        .advance(id, px(12.5), '0')
        .map(|size| f32::from(size.width))
        .unwrap_or(12.5 * 0.6)
}

/// Each column's width as Chromium's automatic table layout shares `room` among columns with these narrowest and
/// widest: each its widest and more in proportion to it where there is room over; between its narrowest and its widest
/// where there isn't room for every widest; its narrowest, the table wider than its room, where there isn't room even
/// for those.
pub fn shared(narrowest: &[f32], widest: &[f32], room: f32) -> Vec<f32> {
    let least: f32 = narrowest.iter().sum();
    let most: f32 = widest.iter().sum();
    if room >= most {
        if most <= 0. {
            let each = room / widest.len().max(1) as f32;
            return widest.iter().map(|_| each).collect();
        }
        return widest.iter().map(|w| w * room / most).collect();
    }
    if room <= least || most <= least {
        return narrowest.to_vec();
    }
    let over = (room - least) / (most - least);
    narrowest
        .iter()
        .zip(widest)
        .map(|(n, w)| n + (w - n) * over)
        .collect()
}

/// The rows any of whose cells may be the widest of its column, by how much it says or by its longest word: those that say
/// the most of each, a few, as letters are not all as wide.
fn widest_rows(rows: &[Vec<Cell>], columns: usize) -> HashSet<usize> {
    const FEW: usize = 6;
    let mut found = HashSet::new();
    for j in 0..columns {
        let by = |long: &dyn Fn(&str) -> usize| {
            let mut most: Vec<(usize, usize)> = (rows.iter().enumerate())
                .filter_map(|(i, row)| Some((long(&row.get(j)?.words), i)))
                .collect();
            // The first of those alike.
            most.sort_unstable_by_key(|(long, i)| (std::cmp::Reverse(*long), *i));
            most.truncate(FEW);
            most
        };
        let whole = by(&|words| words.chars().count());
        let word = by(&|words| {
            let words = words.split_whitespace();
            words.map(|word| word.chars().count()).max().unwrap_or(0)
        });
        found.extend(whole.into_iter().chain(word).map(|(_, i)| i));
    }
    found
}

impl RenderOnce for Table {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Table {
            id,
            head,
            rows,
            props,
            text,
            label,
            least: heights,
            tab_index,
            scroll,
            style,
        } = self;
        let count = rows
            .iter()
            .map(Vec::len)
            .chain([head.len(), props.widths.as_ref().map_or(0, Vec::len)])
            .max()
            .unwrap_or(0);
        // What it was measured with: its words, and what changes how they are set.
        let key = {
            use std::hash::Hasher as _;
            let mut hasher = std::hash::DefaultHasher::new();
            for cell in head.iter().chain(rows.iter().flatten()) {
                cell.words.hash(&mut hasher);
            }
            rows.len().hash(&mut hasher);
            (props.wrap, props.flat, props.row_headers).hash(&mut hasher);
            hasher.finish()
        };
        let measured: Entity<Measured> = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "measured".into()),
            cx,
            |_, _| Measured::default(),
        );
        if measured.read(cx).key != key {
            measured.update(cx, |measured, _| {
                *measured = Measured {
                    key,
                    tall: measured.tall,
                    ..Measured::default()
                }
            });
        }
        let fixed = props.widths.is_some();
        // Its cells wrap: a column is as narrow as its longest word, and needs measuring so.
        let wraps = props.wrap || props.flat;
        let phase = if fixed { 2 } else { measured.read(cx).phase };
        let tracks = match &props.widths {
            Some(widths) if props.fit => shares(widths),
            Some(widths) => {
                let ch = ch(window);
                widths
                    .iter()
                    .map(|w| format!("minmax(0, {}fr)", w * ch + 24.))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            None => {
                let measured = measured.read(cx);
                let narrowest = if wraps {
                    &measured.narrowest
                } else {
                    &measured.widest
                };
                if phase == 0 {
                    format!("repeat({count}, max-content)")
                } else if phase == 1 || measured.widest.len() < count || narrowest.len() < count {
                    format!("repeat({count}, min-content)")
                } else {
                    shared(narrowest, &measured.widest, measured.room)
                        .iter()
                        .map(|w| format!("{w}px"))
                        .collect::<Vec<_>>()
                        .join(" ")
                }
            }
        };
        // A long one is drawn about what shows of it, and measured by the rows that may be its columns' widest.
        let long = !fixed && !props.fill && scroll.is_none() && long::is_long_table(rows.len());
        let all = althar_kit::text::selection::copying_all(cx);
        let measuring = (long && phase < 2 && !all).then(|| widest_rows(&rows, count));
        // How tall each of its rows is, kept while it is measured again.
        let longs = long.then(|| {
            let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), "longs".into());
            let longs = window.use_keyed_state(id, cx, |_, _| Longs::default());
            let longs = longs.read(cx).clone();
            longs.unmeasured.set(false);
            longs.all.set(all);
            longs
        });
        let row = if props.flat { 34. } else { 37. };
        let tall = match measured.read(cx).tall {
            0. if long => row * rows.len() as f32,
            tall => tall,
        };
        // What the cells measure as they are drawn, this frame.
        let widths: Rc<RefCell<Vec<f32>>> = Rc::new(RefCell::new(vec![0.; count]));
        let room: Rc<RefCell<f32>> = Rc::new(RefCell::new(0.));

        let cell_el = |cell: Cell, head: bool, first: bool, (row, j): (usize, usize)| -> El {
            let mut el = if first {
                el(&STYLES, "first").tag("th")
            } else if head {
                El::new().tag("th")
            } else {
                El::new().tag("td")
            };
            el = el
                .style("display", "flex")
                .style("flex-direction", "column");
            // A table cell's height is the least its row takes: what it holds may make the row taller (`.table td`'s
            // 36px, the head's 34px; a flat table's none).
            let least = match (props.flat, head) {
                (true, _) => 0.,
                (false, true) => heights.map_or(34., |(head, _)| head),
                (false, false) => heights.map_or(36., |(_, rows)| rows),
            };
            el = el
                .style("height", "auto")
                .style("min-height", format!("{least}px"));
            el = el.style(
                "justify-content",
                if wraps { "flex-start" } else { "center" },
            );
            if let Some(Some(align)) = props.align.get(j) {
                el = el.style("text-align", align.css());
                if *align == ColumnAlign::Right {
                    el = el.style("font-variant-numeric", "tabular-nums");
                }
            }
            // A cell's `max-width` bounds what it asks of its column (measured with it), not the column it is given.
            if phase == 2 {
                el = el.style("max-width", "none");
            }
            let mut host = div().id(ElementId::NamedChild(
                std::sync::Arc::new(id.clone()),
                // Its words are selected by it: no other cell of its column is it.
                SharedString::from(format!("cell-{row}-{j}")),
            ));
            if head {
                host = host.role(Role::ColumnHeader);
            } else if first {
                host = host.role(Role::RowHeader);
            } else {
                host = host.role(Role::Cell);
            }
            host = host.aria_label(cell.words.clone());
            // `title={whole(widths, c, j)}`: a value longer than its column's width in characters is cut short, and
            // says itself whole.
            if let Some(widths) = &props.widths
                && cell.plain
                && cell.words.encode_utf16().count() as f32 > widths.get(j).copied().unwrap_or(0.)
            {
                el = el.attr("title", cell.words.clone());
            }
            let mut inner = El::new().style("min-width", "0");
            if fixed {
                // It is cut at the cell's edge, past its padding, which a letter and its "…" may reach into.
                let padding = if props.flat { 18 } else { 12 };
                inner = inner
                    .style("overflow", "hidden")
                    .style("text-overflow", "ellipsis")
                    .style("padding-right", format!("{padding}px"))
                    .style("margin-right", format!("-{padding}px"));
            }
            el = el.on(host).observed().child((cell.fill)(inner));
            if phase < 2 {
                let widths = widths.clone();
                el = el.element(
                    canvas(
                        move |bounds, _, _| {
                            let mut widths = widths.borrow_mut();
                            if let Some(w) = widths.get_mut(j) {
                                *w = w.max(f32::from(bounds.size.width));
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            el
        };
        let row_el = |cells: Vec<El>, at: usize| -> El {
            let row = El::new().tag("tr").on(div()
                .id(ElementId::NamedChild(
                    std::sync::Arc::new(id.clone()),
                    SharedString::from(format!("row-{at}")),
                ))
                .role(Role::Row));
            row.style("display", "grid")
                .style("grid-template-columns", tracks.clone())
                .observed()
                .children(cells)
        };

        let head_row = row_el(
            head.into_iter()
                .enumerate()
                .map(|(j, cell)| cell_el(cell, true, false, (0, j)))
                .collect(),
            0,
        );
        let body_row = |row: Vec<Cell>, i: usize| -> El {
            let given = row.len();
            let mut cells: Vec<El> = row
                .into_iter()
                .enumerate()
                .map(|(j, cell)| cell_el(cell, false, props.row_headers && j == 0, (i + 1, j)))
                .collect();
            // Of columns of data, a cell for each column, empty past its own.
            if fixed {
                cells.extend((given..count).map(|j| {
                    cell_el(
                        Cell::words(""),
                        false,
                        props.row_headers && j == 0,
                        (i + 1, j),
                    )
                }));
            }
            row_el(cells, i + 1)
        };
        let body = El::new().tag("tbody");
        let body = if let Some(longs) = longs.filter(|_| phase == 2) {
            let child = |what: &'static str| {
                ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.into())
            };
            let mut rows: Vec<Option<Vec<Cell>>> = rows.into_iter().map(Some).collect();
            let host = div().id(child("rows"));
            let guess = |_| row;
            let body = longs.draw(
                child("rows"),
                body,
                host,
                (rows.len(), 0.),
                guess,
                |body, i| body.child(body_row(rows[i].take().unwrap_or_default(), i)),
            );
            if longs.unmeasured.get() {
                window.request_animation_frame();
            }
            body
        } else {
            body.children(
                (rows.into_iter().enumerate())
                    .filter(|(i, _)| (measuring.as_ref()).is_none_or(|rows| rows.contains(i)))
                    .map(|(i, row)| body_row(row, i))
                    .collect::<Vec<_>>(),
            )
        };

        let label: SharedString = props
            .caption
            .clone()
            .or(label)
            .unwrap_or_else(|| text.label.into());
        let mut table = el(&STYLES, "table")
            .tag("table")
            .when(props.wrap, |table| table.class(&STYLES, "wraps"))
            .when(fixed, |table| table.class(&STYLES, "fixed"))
            .style("display", "block")
            .on(div()
                .id(ElementId::NamedChild(
                    std::sync::Arc::new(id.clone()),
                    "table".into(),
                ))
                .role(Role::Table)
                .when_some(props.caption.clone(), |table, caption| {
                    table.aria_label(caption)
                }))
            .observed();
        if let (Some(widths), false) = (&props.widths, props.fit) {
            let ch = ch(window);
            let sum: f32 = widths.iter().sum();
            table = table.style(
                "width",
                format!("{}px", sum * ch + widths.len() as f32 * 24.),
            );
        }
        if phase < 2 {
            table = table.style("width", "max-content").style("opacity", "0");
        } else if !fixed {
            // Columns wider together than the room make the table wider, and it scrolls.
            let measured = measured.read(cx);
            let least: f32 = if wraps {
                &measured.narrowest
            } else {
                &measured.widest
            }
            .iter()
            .sum();
            if least > measured.room {
                table = table.style("width", format!("{least}px"));
            }
        }
        let table = table
            .child(El::new().tag("thead").child(head_row))
            .child(body);

        let focus = althar_kit::control::focus_handle(&id, window, cx);
        althar_kit::text::selection::words_in(&focus, cx);
        let mut wrap = el(&STYLES, "wrap")
            .when(props.flat, |wrap| wrap.class(&STYLES, "flat"))
            .when(props.fill, |wrap| wrap.class(&STYLES, "fill"))
            .id(id.clone())
            .attr("tabindex", tab_index.to_string())
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(label)
                .when(tab_index >= 0, |wrap| {
                    wrap.track_focus(&focus.clone().tab_stop(true).tab_index(tab_index))
                })
                // `tabIndex={-1}`: focusable, and no stop for Tab
                .when(tab_index < 0, |wrap| {
                    wrap.track_focus(&focus.clone().tab_stop(false))
                })
                .when(props.fill, |wrap| wrap.overflow_scroll())
                .when(!props.fill, |wrap| wrap.overflow_x_scroll())
                .when_some(scroll, |wrap, scroll| wrap.track_scroll(&scroll)))
            .observed()
            .refine(&style)
            .when(phase < 2 && tall > 0., |wrap| {
                wrap.style("min-height", format!("{tall}px"))
            })
            .child(table);
        if phase < 2 {
            let measured = measured.clone();
            let room_now = room.clone();
            wrap = wrap.element(
                canvas(
                    move |bounds, window, cx| {
                        *room_now.borrow_mut() = f32::from(bounds.size.width);
                        let found = widths.borrow().clone();
                        let room = *room_now.borrow();
                        measured.update(cx, |measured, _| {
                            if measured.phase == 0 {
                                measured.widest = found;
                                measured.room = room;
                                measured.phase = if wraps { 1 } else { 2 };
                            } else {
                                measured.narrowest = found;
                                measured.phase = 2;
                            }
                        });
                        // Unmeasured it is unseen, and as tall as its words make it: laid out by its columns before that shows.
                        window.refresh_before_shown();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        // Measured, its columns share the room there is as it changes: a window made narrower, a pane beside it.
        if phase == 2 && !fixed {
            wrap = wrap.element(
                canvas(
                    move |bounds, window, cx| {
                        let room = f32::from(bounds.size.width);
                        measured.update(cx, |measured, _| {
                            measured.tall = bounds.size.height.into();
                        });
                        if (measured.read(cx).room - room).abs() > 0.01 {
                            measured.update(cx, |measured, _| measured.room = room);
                            window.refresh_before_shown();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        wrap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_room_over_in_proportion_to_each_widest() {
        // Limits, as Chromium lays it out in the thread's 700 px.
        let widest = [133.36, 64.06, 68.36, 121.77];
        let got = shared(&widest, &widest, 700.);
        assert!((got[0] - 240.88).abs() < 0.05, "{got:?}");
        assert!((got[1] - 115.7).abs() < 0.05, "{got:?}");
    }

    #[test]
    fn shares_what_room_there_is_between_narrowest_and_widest() {
        let got = shared(&[50., 50.], &[150., 350.], 300.);
        assert_eq!(got, vec![50. + 100. * 0.5, 50. + 300. * 0.5]);
        // no room even for the narrowest: each its narrowest, wider than the room
        assert_eq!(shared(&[50., 50.], &[150., 350.], 80.), vec![50., 50.]);
    }

    #[test]
    fn a_column_of_data_shares_by_its_width_and_room() {
        assert_eq!(shares(&[1., 2.]), "minmax(0, 4fr) minmax(0, 5fr)");
    }

    /// A table that comes in, as one an answer reaches, stands in its first frame as it will: measured before it shows.
    #[test]
    fn is_as_tall_in_its_first_frame_as_it_stays() {
        use std::{cell::Cell as Shown, rc::Rc};

        use gpui_kit::{AnyElement, IntoElement as _, ParentElement as _};

        use crate::harness::{app, open};

        let there = Rc::new(Shown::new(false));
        let comes = there.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| -> AnyElement {
            let words =
                "A reason long enough to take a line and more of a room as narrow as this one";
            let table = Table::new(
                "refunds",
                vec!["id".into(), "reason".into()],
                vec![vec!["re_1".into(), words.into()]],
            );
            let table = comes.get().then(|| table.wrap(true));
            div().w(px(260.)).children(table).into_any_element()
        });
        there.set(true);
        // Read in the update that draws it, before the next frame is.
        let mut height = || {
            cx.update(|window, cx| {
                althar_kit::observe::begin_frame(window);
                window.refresh();
                window.draw(cx).clear(cx);
                let nodes = althar_kit::observe::nodes(window);
                // Each draw before the frame shows says its own: the last is what shows.
                let mut tables = (nodes.iter().rev()).filter(|one| one.node.role() == Role::Table);
                tables.next().map(|table| table.bounds.size)
            })
        };
        let first = height();
        assert!(first.is_some());
        assert_eq!(height(), first);
    }

    /// A table drawn already shares the room there is once that changes, in the frame that shows it.
    #[test]
    fn its_columns_share_the_room_as_it_changes() {
        use std::{cell::Cell as Shown, rc::Rc};

        use gpui_kit::{AnyElement, IntoElement as _, ParentElement as _};

        use crate::harness::{app, open};

        let room = Rc::new(Shown::new(466.));
        let given = room.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| -> AnyElement {
            let table = Table::new(
                "banks",
                vec!["Bank".into(), "Rounds".into(), "At".into()],
                vec![vec![
                    "Kite".into(),
                    "half to even".into(),
                    "each line".into(),
                ]],
            );
            let flat = table.flat(true);
            div().w(px(given.get())).child(flat).into_any_element()
        });
        // Read in the update that draws it: the last draw is what shows.
        let mut columns = || -> f32 {
            cx.update(|window, cx| {
                althar_kit::observe::begin_frame(window);
                window.refresh();
                window.draw(cx).clear(cx);
                (althar_kit::observe::nodes(window).iter().rev())
                    .filter(|one| one.node.role() == Role::ColumnHeader)
                    .take(3)
                    .map(|one| f32::from(one.bounds.size.width))
                    .sum()
            })
        };
        assert!((columns() - 466.).abs() < 0.1);
        for width in [306., 520.] {
            room.set(width);
            let shared = columns();
            assert!((shared - width).abs() < 0.1, "{shared} in {width}");
        }
    }

    /// Columns of data keep a cell for each, and a value longer than its column's width in characters says itself
    /// whole in its title; one that fits has none.
    #[test]
    fn a_value_cut_short_says_itself_whole() {
        use gpui_kit::IntoElement as _;

        use crate::harness::{app, open};

        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Table::new(
                "refunds",
                vec!["id".into(), "reason".into()],
                vec![
                    vec!["re_1".into()],
                    vec!["re_2".into(), "Duplicate charge, refunded in full".into()],
                ],
            )
            .props(TableProps {
                row_headers: false,
                widths: Some(vec![4., 12.]),
                ..TableProps::default()
            })
            .into_any_element()
        });
        let titles: Vec<String> = cx
            .update(|window, _| althar_kit::observe::dom(window))
            .into_iter()
            .filter(|element| matches!(&*element.tag, "td" | "th"))
            .flat_map(|element| element.attrs)
            .filter(|(name, _)| &**name == "title")
            .map(|(_, value)| value.to_string())
            .collect();
        assert_eq!(titles, ["Duplicate charge, refunded in full"]);
    }
    /// A table dragged over is copied as one: each cell once, a row's a tab apart, and as HTML beside that.
    #[test]
    fn what_is_copied_of_a_table_is_a_table() {
        use althar_kit::text::{Selection, selectable};
        use gpui_kit::{
            AppContext as _, IntoElement as _, Modifiers, MouseButton, Role, point, px,
        };

        use crate::harness::{app, frame, nodes, open};

        let mut app = app();
        let selection = app.new(|_| Selection::new());
        let held = selection.clone();
        let cx = open(&mut app, move |_, _| {
            let table = Table::new(
                "refunds",
                vec!["Endpoint".into(), "Budget".into()],
                vec![
                    vec!["charges".into(), "600".into()],
                    vec!["refunds".into(), "shared".into()],
                ],
            );
            selectable(&held, table).into_any_element()
        });
        // Its columns are measured first.
        for _ in 0..4 {
            frame(cx);
        }
        let all = nodes(cx);
        let table = all.iter().find(|node| node.node.role() == Role::Region);
        let bounds = table.expect("the table").bounds;
        let from = bounds.origin + point(px(1.), px(12.));
        let to = bounds.bottom_right() - point(px(1.), px(12.));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        frame(cx);
        selection.update(cx, |selection, cx| selection.copy(cx));
        let copied = cx.update(|_, cx| cx.read_from_clipboard()).expect("copied");
        assert_eq!(
            copied.text().as_deref(),
            Some("Endpoint\tBudget\ncharges\t600\nrefunds\tshared")
        );
        assert_eq!(
            copied.html(),
            Some(
                "<table><thead><tr><th>Endpoint</th><th>Budget</th></tr></thead>\
                 <tbody><tr><th>charges</th><td>600</td></tr>\
                 <tr><th>refunds</th><td>shared</td></tr></tbody></table>"
            )
        );
    }
}
