//! A row of the list dragged into another place: how far it has come, and where that puts it and the others.

use gpui_kit::SharedString;

/// A row being dragged: the rows as they stood when it was picked up, how far it has come, and where it would land.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    /// Which pointer picked it up.
    pub pointer: usize,
    /// The rows it was picked up among: a list that has changed since is another, where its places mean nothing.
    pub ids: Vec<SharedString>,
    pub from: usize,
    /// Where the pointer went down.
    pub y: f32,
    /// Where each row stood: its top and its height.
    pub rows: Vec<(f32, f32)>,
    pub dy: f32,
    pub to: usize,
    /// It has gone far enough to be a drag, not a press.
    pub lifted: bool,
}

/// How far a row dragged has come, the pointer at `y`, its edges within the list; and where it would land: past each
/// row whose middle its edge has reached.
pub fn follow(dragged: &Dragged, y: f32) -> (f32, usize) {
    let (Some(first), Some(last), Some(it)) = (
        dragged.rows.first(),
        dragged.rows.last(),
        dragged.rows.get(dragged.from),
    ) else {
        return (0., dragged.from);
    };
    let low = first.0 - it.0;
    let high = last.0 + last.1 - (it.0 + it.1);
    let dy = (y - dragged.y).max(low).min(high);
    let top = it.0 + dy;
    let from = dragged.from;
    let to = dragged
        .rows
        .iter()
        .enumerate()
        .filter(|(at, row)| {
            let middle = row.0 + row.1 / 2.;
            if *at < from {
                middle <= top
            } else {
                *at > from && middle <= top + it.1
            }
        })
        .count();
    (dy, to)
}

/// The ids, the one at `from` moved to `to`.
pub fn moved(ids: &[SharedString], from: usize, to: usize) -> Vec<SharedString> {
    let rest: Vec<SharedString> = ids
        .iter()
        .enumerate()
        .filter(|(at, _)| *at != from)
        .map(|(_, id)| id.clone())
        .collect();
    let to = to.min(rest.len());
    let mut next: Vec<SharedString> = rest[..to].to_vec();
    next.extend(ids.iter().skip(from).take(1).cloned());
    next.extend(rest[to..].iter().cloned());
    next
}

/// Where a row shows while another is dragged: that one where it would land, each it passed a place along.
pub fn place_of(at: usize, from: usize, to: usize) -> usize {
    if at == from {
        to
    } else if from < at && at <= to {
        at - 1
    } else if to <= at && at < from {
        at + 1
    } else {
        at
    }
}
