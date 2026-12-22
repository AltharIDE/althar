//! What is on its way into a branch, pinned on the composer's edge as a pill for each branch, so it stays in view while
//! the thread scrolls on (`MergingPill`), and why one came back, on the composer's notice line while its pill is folded
//! (the renderer's `shared/merges/pinnedMerges.tsx`). Once all of a branch's are in, its pill shows them so for a
//! moment, then goes; the thread holds the folded merge line where it was asked. Only what was seen moving goes so: a
//! thread opened after the merge shows none.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{MergeLineState, ThreadItem};

use super::merging::{MergingGroup, MergingRow, merging_in};
use crate::model::{Scope, State, Task};

/// How long a pill shows all in before it goes.
pub const HOLD: u64 = 1800;
/// How long a pill takes to leave, once it goes.
// kit: lib/MOTION once ported
pub const EXIT: u64 = 200;

/// Where a pill that saw its merges in stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Held,
    Going,
}

/// What a pill opens by on the edge: its card's item, so a fresh card on the same branch starts folded.
pub fn pill_of(group: &MergingGroup) -> String {
    format!("merging:{}", group.id)
}

/// A pill on the composer's edge.
// kit: composer/MergingPill once ported
#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    pub id: String,
    pub rows: Vec<MergingRow>,
    pub branch: Option<String>,
    pub open: bool,
    pub leaving: bool,
}

impl Pill {
    /// What it opens by on the edge.
    pub fn opens_by(&self) -> String {
        format!("merging:{}", self.id)
    }
}

#[derive(Default)]
struct Pinned {
    groups: Vec<MergingGroup>,
    /// Those seen moving that are all in now, held for a moment, then going: by their card's item, never their branch's,
    /// which a fresh card reuses.
    ending: HashMap<String, Ending>,
    timers: Vec<Task>,
}

/// What is on the composer's edge, open one at a time (`useEdge`), and the merges pinned there (`usePinnedMerges`).
pub struct PinnedMerges {
    scope: Scope,
    edge: State<Option<String>>,
    pinned: Rc<RefCell<Pinned>>,
    changes: State<u64>,
}

impl PinnedMerges {
    pub fn new(scope: &Scope) -> PinnedMerges {
        PinnedMerges {
            scope: scope.clone(),
            edge: State::new(None, scope),
            pinned: Rc::default(),
            changes: State::new(0, scope),
        }
    }

    /// What is open on the composer's edge.
    pub fn edge(&self) -> Option<String> {
        self.edge.get().clone()
    }

    /// Opens or closes what is on the edge by `which`: opening one folds the others; closing one closes only it.
    pub fn opens(&self, which: &str, next: bool) {
        self.edge.update(|edge| {
            if next {
                *edge = Some(which.to_owned());
            } else if edge.as_deref() == Some(which) {
                *edge = None;
            }
        });
    }

    /// The thread shows these items.
    pub fn show(&self, items: &[ThreadItem]) {
        let groups = merging_in(items);
        let mut pinned = self.pinned.borrow_mut();
        if pinned.groups == groups {
            return;
        }
        let was = std::mem::replace(&mut pinned.groups, groups);
        let moved: Vec<&str> = was
            .iter()
            .filter(|group| !group.done)
            .map(|group| group.id.as_str())
            .collect();
        let done: Vec<String> = pinned
            .groups
            .iter()
            .filter(|group| {
                group.done
                    && moved.contains(&group.id.as_str())
                    && !pinned.ending.contains_key(&group.id)
            })
            .map(|group| group.id.clone())
            .collect();
        for id in done {
            pinned.ending.insert(id.clone(), Ending::Held);
            let (state, scope) = (Rc::downgrade(&self.pinned), self.scope.clone());
            let told = self.changes.clone();
            let task = self.scope.spawn(async move {
                scope.sleep(HOLD).await;
                if let Some(pinned) = state.upgrade() {
                    pinned.borrow_mut().ending.insert(id.clone(), Ending::Going);
                    told.update(|count| *count += 1);
                }
                scope.sleep(EXIT).await;
                if let Some(pinned) = state.upgrade() {
                    pinned.borrow_mut().ending.remove(&id);
                    told.update(|count| *count += 1);
                }
            });
            pinned.timers.push(task);
        }
        drop(pinned);
        self.changes.update(|count| *count += 1);
    }

    fn shown(&self) -> Vec<MergingGroup> {
        let pinned = self.pinned.borrow();
        pinned
            .groups
            .iter()
            .filter(|group| !group.done || pinned.ending.contains_key(&group.id))
            .cloned()
            .collect()
    }

    /// A pill for each branch's merges on its way in, or just in.
    pub fn pills(&self) -> Vec<Pill> {
        let edge = self.edge();
        let pinned = self.pinned.borrow();
        self.shown()
            .into_iter()
            .map(|group| Pill {
                open: edge.as_deref() == Some(pill_of(&group).as_str()),
                leaving: pinned.ending.get(&group.id) == Some(&Ending::Going),
                id: group.id,
                rows: group.rows,
                branch: group.branch,
            })
            .collect()
    }

    /// Why one came back, while its pill is folded (the card says it under its row once opened): the rows to say it
    /// on the composer's notice line, none where nothing came back with a reason.
    pub fn back(&self) -> Option<Vec<MergingRow>> {
        let edge = self.edge();
        let folded: Vec<MergingRow> = self
            .shown()
            .into_iter()
            .filter(|group| edge.as_deref() != Some(pill_of(group).as_str()))
            .flat_map(|group| group.rows)
            .collect();
        let backed = folded.iter().any(|row| {
            matches!(
                row.state,
                MergeLineState::SentBack | MergeLineState::Conflict
            ) && row
                .reason
                .as_deref()
                .is_some_and(|reason| !reason.is_empty())
        });
        backed.then_some(folded)
    }
}
