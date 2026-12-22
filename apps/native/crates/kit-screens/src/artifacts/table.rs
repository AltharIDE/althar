//! The artifacts as one table: each column's head sorts by it, and a row opens its artifact.
//!
//! The engine lays out no table, so each row is a line of cells shared out as a browser shares a table's width out: each
//! column its longest cell's, and what is left over between them by that.

use althar_kit::{
    css::{El, el},
    foundations::Icon,
    primitives::VisuallyHidden,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, Entity, FontWeight, InteractiveElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, px,
};

use super::{
    Asks, STYLES, State, button, marked,
    rows::{ArtifactRow, Sort, SortKey, glyph_of, kind_name},
};

const COLUMNS: [SortKey; 6] = [
    SortKey::Title,
    SortKey::Kind,
    SortKey::Versions,
    SortKey::Comments,
    SortKey::By,
    SortKey::Updated,
];

/// A cell's padding either side, and the arrow a head keeps room for with the space before it.
const INLINE: f32 = 20.;
const ARROW: f32 = 12.;

/// How a column's cells are classed: numbers to the right, and those that go where it is narrow.
fn class_of(key: SortKey) -> &'static str {
    match key {
        SortKey::Title => "",
        SortKey::Kind => "wide",
        SortKey::Versions => "num wide",
        SortKey::Comments => "num",
        SortKey::By => "by wide",
        SortKey::Updated => "num when",
    }
}

fn column_name(key: SortKey) -> &'static str {
    let columns = &words().kit.screens.artifacts.columns;
    match key {
        SortKey::Title => columns.title,
        SortKey::Kind => columns.kind,
        SortKey::Versions => columns.versions,
        SortKey::Comments => columns.comments,
        SortKey::By => columns.by,
        SortKey::Updated => columns.updated,
    }
}

/// What a cell says, but the title's.
fn says(row: &ArtifactRow, key: SortKey) -> SharedString {
    let t = &words().kit.screens.artifacts;
    match key {
        SortKey::Title => row.title.clone(),
        SortKey::Kind if row.drawing && row.stalled => t.undrawn.into(),
        SortKey::Kind if row.drawing => t.drawing.into(),
        SortKey::Kind => kind_name(row.kind).into(),
        SortKey::Versions if row.drawing => SharedString::default(),
        SortKey::Versions => row.version.to_string().into(),
        SortKey::Comments if row.open_comments == 0. => "—".into(),
        SortKey::Comments => row.open_comments.to_string().into(),
        SortKey::By => row.by.clone(),
        SortKey::Updated => row.when.clone(),
    }
}

/// Each column's longest cell, padding and all, in px.
fn widths(rows: &[ArtifactRow], window: &Window) -> [f32; 6] {
    let wide = |text: &str, size: f32, weight: f32| -> f32 {
        let mut run = window.text_style().to_run(text.len());
        run.font.weight = FontWeight(weight);
        let system = window.text_system();
        let line = system.shape_line(text.to_owned().into(), px(size), &[run], None);
        f32::from(line.width)
    };
    COLUMNS.map(|key| {
        let head = wide(column_name(key), 11., 550.) + ARROW;
        let longest = rows.iter().fold(head, |most, row| {
            let words = says(row, key);
            most.max(match key {
                // Its glyph and the gap after it, then its title over its name.
                SortKey::Title => {
                    38. + wide(&words, 13., 550.).max(row.name.len() as f32 * 11. * 0.6)
                }
                _ => wide(&words, 12.5, 400.),
            })
        });
        let longest = longest + INLINE;
        // `.by { max-width: 220px }`.
        if key == SortKey::By {
            longest.min(220.)
        } else {
            longest
        }
    })
}

/// A cell as wide as its share. Its padding is its words' own: a share is of the whole width, padding and all.
fn cell(tag: &'static str, class: &'static str, wide: f32) -> El {
    let cell = match class {
        "" => El::new(),
        class => el(&STYLES, class),
    };
    cell.tag(tag)
        .style("flex", format!("{wide} 1 0px"))
        .style("min-width", "0")
        .style("padding", "0")
}

/// What a cell says, inside its padding.
fn inside() -> El {
    El::new()
        .style("display", "flex")
        .style("align-items", "center")
        .style("flex", "1 1 0px")
        .style("min-width", "0")
        .style("height", "100%")
        .style("padding", "0 10px")
}

pub(super) fn table(
    id: &ElementId,
    rows: &[ArtifactRow],
    asks: &Asks,
    kept: &Entity<State>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.artifacts;
    let (typed, sort) = {
        let kept = kept.read(cx);
        (kept.typed.clone(), kept.sort)
    };
    let widths = widths(rows, window);
    let mut heads = El::new()
        .tag("tr")
        .style("display", "flex")
        .on(div().id((id.clone(), "heads")).role(Role::Row))
        .observed();
    for (key, wide) in COLUMNS.into_iter().zip(widths) {
        let on = sort.key == key;
        let class = match key {
            SortKey::Versions => "num wide",
            SortKey::Comments | SortKey::Updated => "num",
            SortKey::Kind | SortKey::By => "wide",
            SortKey::Title => "",
        };
        let sorts = kept.clone();
        let arrow = match (on, sort.descending) {
            (false, _) => "",
            (true, true) => "↓",
            (true, false) => "↑",
        };
        let said = match (on, sort.descending) {
            (false, _) => "none",
            (true, true) => "descending",
            (true, false) => "ascending",
        };
        heads = heads.child(
            cell("th", class, wide)
                // The line a head's button stands on is the table's own, taller than its words, and lower where the
                // button's first is an arrow that says nothing.
                .style(
                    "padding-top",
                    if class.starts_with("num") && !on {
                        "3.03px"
                    } else {
                        "1.52px"
                    },
                )
                .attr("scope", "col")
                .attr("aria-sort", said)
                .on(div()
                    .id((id.clone(), SharedString::from(format!("head-{}", key.id()))))
                    .role(Role::ColumnHeader)
                    .aria_label(column_name(key)))
                .observed()
                .child(
                    button(
                        el(&STYLES, if on { "sort sorted" } else { "sort" }),
                        (id.clone(), SharedString::from(format!("sort-{}", key.id()))).into(),
                        column_name(key).into(),
                        move |window, cx| {
                            sorts.update(cx, |kept, _| {
                                kept.sort = Sort {
                                    key,
                                    descending: match kept.sort.key == key {
                                        true => !kept.sort.descending,
                                        false => key.starts_descending(),
                                    },
                                }
                            });
                            window.refresh();
                        },
                        window,
                        cx,
                    )
                    .text(column_name(key))
                    .child(
                        el(&STYLES, "arrow")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(arrow),
                    ),
                ),
        );
    }
    let mut body = El::new().tag("tbody").style("display", "block");
    if rows.is_empty() {
        body = body.child(
            El::new()
                .tag("tr")
                .style("display", "flex")
                .on(div().id((id.clone(), "no-match")).role(Role::Row))
                .observed()
                .child(
                    cell("td", "noMatch", 1.)
                        .style("line-height", "52px")
                        .text(t.no_match(typed.trim())),
                ),
        );
    }
    for row in rows {
        let own = |part: &str| -> ElementId {
            (
                id.clone(),
                SharedString::from(format!("row-{}-{part}", row.id)),
            )
                .into()
        };
        let (opens, opened) = (asks.on_open.clone(), row.clone());
        let mut line = el(&STYLES, "row")
            .tag("tr")
            .style("display", "flex")
            .on(div()
                .id(own("row"))
                .role(Role::Row)
                .on_click(move |_, window, cx| opens(&opened, window, cx)))
            .observed();
        for (key, wide) in COLUMNS.into_iter().zip(widths) {
            let mut one = inside();
            if matches!(
                key,
                SortKey::Versions | SortKey::Comments | SortKey::Updated
            ) {
                one = one.style("justify-content", "flex-end");
            }
            let one = match key {
                SortKey::Title => one.child(named(row, &typed, asks, &own, window, cx)),
                SortKey::Comments if row.open_comments == 0. => one.child(
                    el(&STYLES, "zero")
                        .tag("span")
                        .on(div()
                            .id(own("none"))
                            .role(Role::GenericContainer)
                            .aria_label(t.none))
                        .observed()
                        .text("—"),
                ),
                SortKey::Comments => one.child(
                    el(&STYLES, "comments")
                        .tag("span")
                        .text(row.open_comments.to_string()),
                ),
                SortKey::By => one.child(
                    El::new()
                        .tag("span")
                        .style("min-width", "0")
                        .style("overflow", "hidden")
                        .style("text-overflow", "ellipsis")
                        .text(row.by.clone()),
                ),
                _ => one.text(says(row, key)),
            };
            line = line.child(cell("td", class_of(key), wide).child(one));
        }
        body = body.child(line);
    }
    el(&STYLES, "table")
        .tag("table")
        .style("display", "block")
        .on(div()
            .id((id.clone(), "table"))
            .role(Role::Table)
            .aria_label(t.table))
        .observed()
        .child(
            El::new()
                .tag("thead")
                .style("display", "block")
                .child(heads),
        )
        .child(body)
}

/// Its glyph, and its title over its name. The row opens it; the title is its way in from the keyboard, and its name to
/// assistive technology.
fn named(
    row: &ArtifactRow,
    typed: &str,
    asks: &Asks,
    own: &impl Fn(&str) -> ElementId,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.artifacts;
    let mut glyph = el(&STYLES, "glyph")
        .tag("span")
        .attr("aria-hidden", "true")
        .element(Icon::new(glyph_of(row.kind)).size(14.));
    if row.fresh {
        glyph = glyph.child(el(&STYLES, "glyphFresh").tag("span"));
    }
    let (opens, opened) = (asks.on_open.clone(), row.clone());
    let name: SharedString = match row.fresh {
        true => format!("{}{}", row.title, t.also_fresh(&t.fresh(row.version))).into(),
        false => row.title.clone(),
    };
    let mut open = marked(
        button(
            el(&STYLES, "open"),
            own("open"),
            name,
            move |window, cx| {
                cx.stop_propagation();
                opens(&opened, window, cx)
            },
            window,
            cx,
        ),
        &row.title,
        typed,
    );
    if row.fresh {
        open = open.element(VisuallyHidden::new(t.also_fresh(&t.fresh(row.version))));
    }
    el(&STYLES, "name").tag("span").child(glyph).child(
        el(&STYLES, "words")
            .tag("span")
            .child(open)
            .child(el(&STYLES, "slug").tag("span").text(row.name.clone())),
    )
}
