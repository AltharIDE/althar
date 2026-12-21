//! What the ranking worker holds of the entries, and what changed in them since (`features/finder/held.ts`). The catalog
//! is read again whenever anything changes, and its entries are made afresh each time, though few of them differ:
//! posting them all would copy every task, note and passage across on the window's thread at each change. So only those
//! that changed cross, each by its key, with the keys in order where any came, went or moved.

use std::collections::HashMap;

use indexmap::IndexMap;

use super::model::Entry;

/// Each entry by its key, and the keys in order.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Held {
    pub by_key: IndexMap<String, Entry>,
    pub order: Vec<String>,
}

/// What is held before anything is.
pub fn nothing_held() -> Held {
    Held::default()
}

/// What changed: the entries new or changed, by key; and every key in order, where any came, went or moved.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EntryChanges {
    pub put: Vec<(String, Entry)>,
    pub order: Option<Vec<String>>,
}

/// Each entry's key: its id, and which of that id it is where two share one.
fn keys_of(entries: &[Entry]) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    entries
        .iter()
        .map(|entry| {
            let n = seen.entry(entry.id.as_str()).or_insert(0);
            let at = *n;
            *n += 1;
            if at == 0 {
                entry.id.clone()
            } else {
                format!("{}\u{0}{at}", entry.id)
            }
        })
        .collect()
}

/// Whether two values read alike: the same values in arrays and plain objects, all the way down. (Where the renderer's
/// objects tell a field that is `undefined` from one that is missing, these don't: an absent field is none, always.)
pub fn same<T: PartialEq + ?Sized>(a: &T, b: &T) -> bool {
    a == b
}

/// What changed from what is held to these entries; none where nothing did.
pub fn changes_to(held: &Held, entries: &[Entry]) -> Option<EntryChanges> {
    let keys = keys_of(entries);
    let moved = keys.len() != held.order.len()
        || keys
            .iter()
            .enumerate()
            .any(|(at, key)| held.order.get(at) != Some(key));
    let mut put: Vec<(String, Entry)> = Vec::new();
    for (entry, key) in entries.iter().zip(&keys) {
        let was = held.by_key.get(key);
        if was.is_none_or(|was| !same(was, entry)) {
            put.push((key.clone(), entry.clone()));
        }
    }
    if put.is_empty() && !moved {
        return None;
    }
    Some(EntryChanges {
        put,
        order: moved.then_some(keys),
    })
}

/// What is held once the changes are in.
pub fn with_changes(held: &Held, changes: &EntryChanges) -> Held {
    let mut by_key = held.by_key.clone();
    for (key, entry) in &changes.put {
        by_key.insert(key.clone(), entry.clone());
    }
    let Some(order) = &changes.order else {
        return Held {
            by_key,
            order: held.order.clone(),
        };
    };
    by_key.retain(|key, _| order.contains(key));
    Held {
        by_key,
        order: order.clone(),
    }
}

/// All that is held, as changes: what a worker that holds nothing yet is sent.
pub fn all_of(held: &Held) -> EntryChanges {
    EntryChanges {
        put: held
            .by_key
            .iter()
            .map(|(key, entry)| (key.clone(), entry.clone()))
            .collect(),
        order: Some(held.order.clone()),
    }
}

/// The entries held, in order.
pub fn entries_of(held: &Held) -> Vec<Entry> {
    held.order
        .iter()
        .filter_map(|key| held.by_key.get(key).cloned())
        .collect()
}
