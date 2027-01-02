//! What of a card of changes to issues is on their trackers, whatever its state says (packages/runtime/src/store/threads/
//! issueChangesSent.ts): a card that didn't all apply, whose answer was lost, or that Althar closed in the middle of applying,
//! may have changed some of it by the time the person discards it. Its receipts say which.

use althar_record::json::Json;
use althar_record::rusqlite::Connection;

use super::change_words::{Entry, change_words};
use crate::ReadError;
use crate::reads::rows;

/// A card: its id, its project's, and what it changes, as it keeps each.
#[derive(Clone, Copy, Debug)]
pub struct Card<'a> {
    pub id: &'a str,
    pub project_id: &'a str,
    pub entries: &'a [&'a Json],
}

/// A card's entries that went through, and those Althar can't tell of: their answer was lost, or never waited for.
#[derive(Debug)]
pub struct Sent<'a> {
    pub through: Vec<&'a Json>,
    pub unsure: Vec<&'a Json>,
}

/// The key of what applying one does: the pull request's link where it is shared (`receipt`), else the card's own for it.
pub fn receipt_of(changes_id: &str, entry: &Json, index: usize) -> String {
    let shared = entry.get("link").and_then(|_| entry.text_of("receipt"));
    shared.map_or_else(
        || format!("issue_change:{changes_id}:{index}"),
        str::to_owned,
    )
}

pub fn sent_of<'a>(connection: &Connection, card: Card<'a>) -> Result<Sent<'a>, ReadError> {
    let keys: Vec<String> = (card.entries.iter().enumerate())
        .map(|(index, entry)| receipt_of(card.id, entry, index))
        .collect();
    let receipts: Vec<(String, String)> = rows(
        connection,
        "SELECT idempotency_key, state FROM mutation_receipts
      WHERE project_id = ?1 AND idempotency_key IN (SELECT value FROM json_each(?2))",
        [card.project_id, Json::from(keys.clone()).text().as_str()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let stands = |key: &str, states: &[&str]| {
        let of = |(its, state): &(String, String)| its == key && states.contains(&state.as_str());
        receipts.iter().any(of)
    };
    let mut sent = Sent {
        through: Vec::new(),
        unsure: Vec::new(),
    };
    for (entry, key) in card.entries.iter().zip(&keys) {
        if entry.get("applied") == Some(&Json::Bool(true)) || stands(key, &["confirmed"]) {
            sent.through.push(entry);
        } else if stands(key, &["uncertain", "intended"]) {
            // Even where a later try failed plainly, an earlier one may have gone through.
            sent.unsure.push(entry);
        }
    }
    Ok(sent)
}

/// The trackers of some of a card's entries, each once.
pub fn trackers_of(entries: &[&Json]) -> String {
    let mut named: Vec<&str> = Vec::new();
    for tracker in entries.iter().filter_map(|entry| entry.text_of("tracker")) {
        if !named.contains(&tracker) {
            named.push(tracker);
        }
    }
    named.join(", ")
}

/// What of a discarded card is on its trackers all the same, or may be, in a sentence or two; nothing where none of it is.
pub fn still_there(connection: &Connection, card: Card<'_>) -> Result<String, ReadError> {
    let Sent { through, unsure } = sent_of(connection, card)?;
    let words = |entries: &[&Json]| {
        change_words(&entries.iter().map(|one| Entry::of(one)).collect::<Vec<_>>())
    };
    let mut there = String::new();
    if !through.is_empty() {
        there += &format!(" This went through before, and stays: {}.", words(&through));
    }
    if !unsure.is_empty() {
        there += &format!(
            " Althar can’t tell whether this went through: {}. Look on {} before you say it didn’t.",
            words(&unsure),
            trackers_of(&unsure)
        );
    }
    Ok(there)
}
