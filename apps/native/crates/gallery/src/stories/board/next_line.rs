//! `board/NextLine`'s stories: their own `Line` (the line kept in the story's own state, as the board keeps it in the
//! runtime's, in a lane `height` pixels tall that scrolls when it is given) and `UpNext` (the board's Up next: what
//! continues, the line, and a plan under Planned, one order).

use althar_kit::{
    css::{El, el},
    foundations::vocabulary::Wait,
};
use althar_kit_board::{BOARD, NextLine, NextLineProps, NextLineRow, NextRow, NextRowProps};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use serde::Deserialize;

use crate::tree::{Props, Registry};

const STORIES: &str = "src/board/NextLine/NextLine.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component("src/board/NextLine/NextLine.tsx", "NextLine", busy_line);
    registry.local(STORIES, "Line", line);
    registry.local(STORIES, "UpNext", up_next);
}

/// What the line's stories give a row: `{ id, title, foot? }`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: SharedString,
    title: SharedString,
    #[serde(default)]
    foot: Option<SharedString>,
    #[serde(default)]
    group: Option<SharedString>,
    #[serde(default)]
    continues: Option<SharedString>,
    #[serde(default)]
    kind: Option<SharedString>,
}

/// Next in line, 2nd in line, 3rd, 4th, 11th, 12th, 13th, 21st…
fn in_line(place: usize) -> String {
    if place == 1 {
        return "Next in line".into();
    }
    let suffix = match (place % 10, place % 100) {
        (2, n) if n != 12 => "nd",
        (3, n) if n != 13 => "rd",
        _ => "th",
    };
    format!("{place}{suffix} in line")
}

/// `<NextRow … />` as the stories draw one: no window naming the task.
fn row(
    id: &ElementId,
    entry: &Entry,
    place: usize,
    kind: Option<&str>,
    reason: String,
    wait: Wait,
    opens: bool,
) -> AnyElement {
    let mut row = NextRow::new(
        (id.clone(), SharedString::from(format!("row-{}", entry.id))),
        NextRowProps {
            place: place as u32,
            task: entry.id.clone(),
            kind: kind.map(SharedString::from),
            continues: entry.continues.clone(),
            title: entry.title.clone(),
            wait,
            reason: reason.into(),
            current: false,
        },
    )
    .task_words(|_| String::new());
    if let Some(foot) = &entry.foot {
        row = row.foot(foot.clone());
    }
    if opens {
        row = row.on_open(|_, _| {});
    }
    row.into_any_element()
}

fn rows_of(entries: &[Entry]) -> NextLineProps {
    NextLineProps {
        rows: entries
            .iter()
            .map(|entry| NextLineRow {
                id: entry.id.clone(),
                title: entry.title.clone(),
                group: entry.group.clone(),
            })
            .collect(),
        split: None,
    }
}

/// `Line`: the story's order, kept in its own state.
fn line(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let entries: Vec<Entry> = props.get("rows").unwrap_or_default();
    let order = window.use_keyed_state((id.clone(), "order"), cx, {
        let entries = entries.clone();
        move |_, _| entries
    });
    let now = order.read(cx).clone();
    let on_move = props.handler("onMove");
    let scroll = props.f32("height").map(|height| {
        let handle = window
            .use_keyed_state((id.clone(), "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        (height, handle)
    });
    let drawn = now.clone();
    let ids = id.clone();
    let mut line = NextLine::new(id.clone(), rows_of(&now), move |row_id, place, _, _| {
        let Some(entry) = drawn.iter().find(|entry| *entry.id == *row_id) else {
            return div().into_any_element();
        };
        row(
            &ids,
            entry,
            place,
            None,
            in_line(place),
            Wait::Workers,
            false,
        )
    })
    .on_move({
        let order = order.clone();
        move |moved, to, cx| {
            if let Some(on_move) = &on_move {
                on_move.call((moved, to));
            }
            order.update(cx, |order, _| {
                let Some(at) = order.iter().position(|entry| *entry.id == *moved) else {
                    return;
                };
                let entry = order.remove(at);
                order.insert(to.min(order.len()), entry);
            });
            None
        }
    });
    match scroll {
        None => line.into_any_element(),
        Some((height, handle)) => {
            line = line.scroller(handle.clone());
            // The lane scrolls on its own, as the board's lanes do; the line itself is only the rows.
            // Its style as the web's, which the play finds it by.
            El::new()
                .tag("div")
                .style("height", format!("{height}px"))
                .style("padding-inline", "20px")
                .style("overflow-y", "auto")
                .on(div().id((id, "lane")).track_scroll(&handle))
                .element(line)
                .into_any_element()
        }
    }
}

/// The line as `Board.stories.tsx`' `BusyUpNext` draws it, after the two tasks that continue: its rows are data, and
/// each is drawn as the story's `render` draws it.
fn busy_line(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let order = window.use_keyed_state((id.clone(), "order"), cx, {
        let entries: Vec<Entry> = props.get("rows").unwrap_or_default();
        move |_, _| entries
    });
    let now = order.read(cx).clone();
    let on_move = props.handler("onMove");
    let drawn = now.clone();
    let ids = id.clone();
    NextLine::new(id, rows_of(&now), move |row_id, place, _, _| {
        let Some(entry) = drawn.iter().find(|entry| *entry.id == *row_id) else {
            return div().into_any_element();
        };
        let place = 2 + place;
        let suffix = if place == 3 { "rd" } else { "th" };
        row(
            &ids,
            entry,
            place,
            entry.kind.as_deref(),
            format!("{place}{suffix} in line"),
            Wait::Workers,
            true,
        )
    })
    .on_move(move |moved, to, cx| {
        if let Some(on_move) = &on_move {
            on_move.call((moved, to));
        }
        order.update(cx, |order, _| {
            let Some(at) = order.iter().position(|entry| *entry.id == *moved) else {
                return;
            };
            let entry = order.remove(at);
            order.insert(to.min(order.len()), entry);
        });
        None
    })
    .into_any_element()
}

/// The board's Up next, kept in the story's own state: a plan moved among what waits starts there, as the runtime
/// starts it.
fn up_next(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let order = window.use_keyed_state((id.clone(), "order"), cx, |_, _| up_next_rows());
    let now = order.read(cx).clone();
    let on_move = props.handler("onMove");
    let drawn = now.clone();
    let ids = id.clone();
    NextLine::new(id, rows_of(&now), move |row_id, place, _, _| {
        let Some(entry) = drawn.iter().find(|entry| *entry.id == *row_id) else {
            return div().into_any_element();
        };
        let waits = entry.group.as_deref() == Some("waiting");
        let reason = match (waits, &entry.continues) {
            (false, _) => "Starting".to_string(),
            (true, None) => in_line(place),
            (true, Some(_)) => "4 of 4 agents busy on this Mac".to_string(),
        };
        row(
            &ids,
            entry,
            place,
            Some("Change"),
            reason,
            Wait::Workers,
            false,
        )
    })
    .head("planned", |_, _| {
        el(&BOARD, "divider")
            .tag("p")
            .child(
                el(&BOARD, "dividerLead").tag("span").child(
                    el(&BOARD, "dividerLabel")
                        .tag("span")
                        .attr("title", "Planned")
                        .text("Planned"),
                ),
            )
            .into_any_element()
    })
    .on_move({
        move |moved, to, cx| {
            if let Some(on_move) = &on_move {
                on_move.call((moved, to));
            }
            order.update(cx, |order, _| {
                let Some(at) = order.iter().position(|entry| *entry.id == *moved) else {
                    return;
                };
                let mut entry = order.remove(at);
                let waiting = order
                    .iter()
                    .filter(|one| one.group.as_deref() == Some("waiting"))
                    .count();
                if entry.group.as_deref() == Some("planned") && to <= waiting {
                    entry.group = Some("waiting".into());
                }
                order.insert(to.min(order.len()), entry);
            });
            None
        }
    })
    .into_any_element()
}

/// The stories' `UP_NEXT`.
fn up_next_rows() -> Vec<Entry> {
    let entry = |id: &str, title: &str, group: &str, continues: Option<&str>| Entry {
        id: id.to_string().into(),
        title: title.to_string().into(),
        foot: None,
        group: Some(group.to_string().into()),
        continues: continues.map(|step| step.to_string().into()),
        kind: None,
    };
    vec![
        entry(
            "501",
            "Repeated PR check lines fold into one in the thread",
            "waiting",
            Some("Implement"),
        ),
        entry(
            "502",
            "The load trace has history before the peek opens",
            "waiting",
            Some("Review"),
        ),
        entry(
            "503",
            "Board cards’ activity line reads plainly, with no URLs",
            "waiting",
            None,
        ),
        entry(
            "504",
            "Merging main into a task’s branch starts no review round",
            "planned",
            None,
        ),
    ]
}
