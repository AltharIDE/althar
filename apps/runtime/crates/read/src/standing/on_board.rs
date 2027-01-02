//! A task's card as its board shows it (`boardOf`, packages/runtime/src/read/queries/cards.ts): with what it changed and
//! what of it merges here.

use althar_rt_store::ReadError;
use serde_json::{Map, Value, json};

use super::branches::nothing_built;
use super::card::{card, put, put_true};
use super::facts::Facts;
use super::line::Places;
use super::links::said;
use super::on_git::OnTrees;
use super::trees::{Wants, on_git};
use crate::cards::BoardRow;
use crate::json::text;

/// A task as its board shows it, from its card: ready, what it changed and what of it merges here, from git. None where it
/// has no card.
pub fn on_board(
    facts: &Facts<'_>,
    places: &Places,
    row: &BoardRow,
) -> Result<Option<Map<String, Value>>, ReadError> {
    let Some(mut card) = card(facts, places, &row.id, false)? else {
        return Ok(None);
    };
    let null = Value::Null;
    let change = card.get("change").unwrap_or(&null);
    let (no_change, closed) = (change.is_null(), text(change, "state") == "closed");
    let phase = said(&card, "phase");
    let (ready, is_change) = (phase == "ready", said(&card, "kind") == "change");
    // Ready, what merges here is read from git; without a pull request, so is its size: its branch's. A change at work without
    // one shows its branch's size so far. A plain task with no branch yet has nothing of its own in git to size.
    let at_work = ["running", "stopped"].contains(&phase) && is_change && no_change;
    let branched = card.get("branch").is_some_and(Value::is_string);
    let on_git: Option<OnTrees> = if facts.details && (ready || at_work) && branched {
        Some(on_git(
            facts,
            &row.id,
            Wants {
                changed: no_change || closed,
                here: ready,
                fresh: false,
            },
        )?)
    } else {
        None
    };
    let changed = on_git.as_ref().filter(|_| no_change);
    let changed =
        changed.map(|said| json!({ "files": said.files.len(), "add": said.add, "del": said.del }));
    // A change ready with nothing on its branch and no pull request open or merged: nothing to accept, as Done would settle.
    let nothing = facts.details
        && ready
        && is_change
        && card.get("unshipped").is_none_or(Value::is_null)
        && (no_change || closed)
        && on_git.as_ref().is_none_or(OnTrees::is_nothing)
        && nothing_built(facts, &row.id)?;
    put_true(&mut card, "nothingBuilt", nothing);
    put(&mut card, "state", row.state.as_str());
    put(&mut card, "createdAt", row.created_at.as_str());
    put(&mut card, "settledAt", row.settled_at.as_deref());
    put(&mut card, "changed", changed.unwrap_or_default());
    put(
        &mut card,
        "here",
        on_git.map(|said| said.here).unwrap_or_default(),
    );
    Ok(Some(card))
}
