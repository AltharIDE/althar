//! What Althar last saw of an external link, a pull request's, a review's or an issue's (`linkSnapshots.ts`;
//! docs/plans/refactor.md, 2.4): its snapshot, as its host said it, and its state beside it, the column queries find and
//! compare links by (0112). A pull request's state is what its host says, not a lifecycle of Althar's, so no write is
//! refused; but one merged never opens again, so a write that keeps it as anything else is said in the log.

use rusqlite::OptionalExtension;

use crate::json::Json;
use crate::ledger::{Set, WriteError, Writing};

/// What `keep_snapshot` is given.
#[derive(Clone, Debug)]
pub struct Seen {
    /// What was seen, whole, its fields in the TypeScript's order: it takes the place of what was kept.
    pub snapshot: Json,
    /// What else changes with it.
    pub set: Set,
    /// Whose write it is: the module and function that make it, as `Issues.attach`.
    pub by: &'static str,
}

/// A snapshot's state, where it says one: a pull request's or a review's, `open`, `merged` or `closed`.
fn state_of(snapshot: &Json) -> Option<String> {
    let Json::Fields(fields) = snapshot else {
        return None;
    };
    fields.iter().find_map(|(name, value)| match value {
        Json::Text(state) if name == "state" => Some(state.clone()),
        _ => None,
    })
}

/// A link's columns with its snapshot as the store keeps it, its JSON and its state beside it, for one made with one.
pub fn seen(columns: Set, snapshot: &Json) -> Set {
    columns
        .with("snapshot", snapshot.text())
        .with("state", state_of(snapshot))
}

/// Keeps what was seen of a link, with what else changes and its next revision, which it gives.
pub fn keep_snapshot(writing: &Writing<'_>, link_id: &str, seen: Seen) -> Result<i64, WriteError> {
    let was: Option<Option<String>> = writing
        .transaction
        .prepare_cached("SELECT state FROM external_links WHERE id = ?1")?
        .query_row([link_id], |row| row.get(0))
        .optional()?;
    let to = state_of(&seen.snapshot);
    let revision = writing.change_there(link_id, &self::seen(seen.set, &seen.snapshot))?;
    if was.flatten().as_deref() == Some("merged") && to.as_deref() != Some("merged") {
        tracing::warn!(
            link = link_id,
            to = to.as_deref().unwrap_or("none"),
            by = seen.by,
            "A merged pull request’s link was kept as no longer merged"
        );
    }
    Ok(revision)
}
