//! What is on its way into a branch, as the pill on the composer's edge shows it (the renderer's
//! `shared/merges/merging.ts`): each branch's newest merge card, and every merge kept for later whose pull request isn't
//! on one, kept current while the thread scrolls on. The lines an errand that merges says as it moves on fold into it; a
//! card all in stands folded where it was asked, in the thread.

use std::collections::{BTreeMap, HashMap, HashSet};

use althar_contract::{MergeLineItemContent, MergeLineState, NoticeItemContentErrand, ThreadItem};

/// One pull request, or one merge kept for later, on a pill.
// kit: composer/MergingRow once ported
#[derive(Clone, Debug, PartialEq)]
pub struct MergingRow {
    pub key: String,
    pub label: String,
    pub title: String,
    pub url: Option<String>,
    pub state: MergeLineState,
    pub reason: Option<String>,
    pub once: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MergingGroup {
    /// Its card, by its item: a fresh card on the same branch is another pill, with its own life on the edge.
    pub id: String,
    pub key: String,
    /// Every one in: the pill shows it so for a moment, where it saw them move, then goes.
    pub done: bool,
    /// The branch they go into, where it isn't the repository's default.
    pub branch: Option<String>,
    pub rows: Vec<MergingRow>,
}

/// A card with every pull request in: what happened, which stands where it was asked.
pub fn all_in(line: &MergeLineItemContent) -> bool {
    line.rows
        .iter()
        .all(|row| row.state == MergeLineState::Merged)
}

/// Each repository and branch's newest card, by its item: the one Althar keeps current, which the pill holds while it
/// moves.
pub fn newest_cards(items: &[ThreadItem]) -> HashSet<String> {
    let mut newest: BTreeMap<&str, &str> = BTreeMap::new();
    for item in items {
        if let ThreadItem::MergeLineItem(line) = item {
            newest.insert(&line.content.key, &line.id);
        }
    }
    newest.values().map(|id| (*id).to_owned()).collect()
}

/// Each card's rows as they stand, all in or not, and what merges kept for later still wait for, by the newest line each
/// errand said, under the default branch's card while it moves (or one of their own). A card left with nothing on it, as
/// once its last one was called off, is none. `seen` is every pull request on a card of the thread, by its address.
pub fn merging_of(
    cards: &[(String, MergeLineItemContent)],
    errands: &[(String, NoticeItemContentErrand)],
    seen: &HashSet<String>,
) -> Vec<MergingGroup> {
    let mut groups: Vec<MergingGroup> = cards
        .iter()
        .filter(|(_, card)| !card.rows.is_empty())
        .map(|(id, card)| MergingGroup {
            id: id.clone(),
            key: card.key.clone(),
            branch: card.branch.clone(),
            done: all_in(card),
            rows: card
                .rows
                .iter()
                .map(|row| MergingRow {
                    key: row.url.clone(),
                    label: format!("#{}", row.number.get()),
                    title: row.title.clone(),
                    url: Some(row.url.clone()),
                    state: row.state,
                    reason: row.reason.clone(),
                    once: None,
                })
                .collect(),
        })
        .collect();
    // A pull request on a card is there already, moving or in, by its address, which tells #42 of one repository from
    // another's; a kept merge stands for it only until it is. Kept merges are told apart the same way, or by their task
    // while they have no pull request, never by the name they show.
    let mut kept: Vec<MergingRow> = Vec::new();
    let mut keys: HashSet<String> = HashSet::new();
    for (id, errand) in errands {
        for (index, merge) in errand.merges.iter().enumerate() {
            let key = match (&merge.url, &merge.task) {
                (Some(url), _) => url.clone(),
                (None, None) => format!("{id} {index}"),
                (None, Some(task)) => format!("task {task}"),
            };
            if merge.url.as_ref().is_some_and(|url| seen.contains(url)) || keys.contains(&key) {
                continue;
            }
            keys.insert(key.clone());
            kept.push(MergingRow {
                key,
                label: merge.label.clone(),
                title: String::new(),
                url: merge.url.clone(),
                state: MergeLineState::Waiting,
                reason: None,
                once: (!merge.once.is_empty()).then(|| merge.once.clone()),
            });
        }
    }
    if !kept.is_empty() {
        // A card all in is what happened, not where what waits goes: those wait in a line of their own then.
        match groups
            .iter()
            .position(|group| group.branch.is_none() && !group.done)
        {
            None => groups.push(MergingGroup {
                id: "kept".into(),
                key: "kept".into(),
                branch: None,
                done: false,
                rows: kept,
            }),
            Some(home) => groups[home].rows.extend(kept),
        }
    }
    groups
}

/// What is on its way in by a thread's items: each branch's newest card, all in or not, and the merges kept for later.
pub fn merging_in(items: &[ThreadItem]) -> Vec<MergingGroup> {
    let newest = newest_cards(items);
    let mut cards: Vec<(String, MergeLineItemContent)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    // By id, in the order each errand was first said, the newest line of it standing (a `Map` set again keeps its place).
    let mut errands: Vec<(String, NoticeItemContentErrand)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for item in items {
        match item {
            ThreadItem::MergeLineItem(line) => {
                for row in &line.content.rows {
                    seen.insert(row.url.clone());
                }
                if newest.contains(&line.id) {
                    cards.push((line.id.clone(), line.content.clone()));
                }
            }
            ThreadItem::NoticeItem(notice) => {
                if let Some(errand) = &notice.content.errand {
                    match at.get(&errand.id) {
                        Some(place) => errands[*place].1 = errand.clone(),
                        None => {
                            at.insert(errand.id.clone(), errands.len());
                            errands.push((errand.id.clone(), errand.clone()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    merging_of(&cards, &errands, &seen)
}
