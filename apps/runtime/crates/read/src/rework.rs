//! A task's card brought up to what moved since it was written, without git, its run or its sessions, which the layers
//! that work it out whole read (packages/runtime/src/read/queries/standing.ts): what a rename, a task kept for later, a
//! reply seen and a preset change of it is read again from the store, and the rest stands as it was, git's word as last looked at
//! among it. Done again it comes out the same, so a read does it for itself, whether the watcher wrote it yet or not.

use althar_record::json::Json;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::replied::replied_at;
use rusqlite::Connection;

use crate::cards::BoardRow;
use crate::presets;

/// What follows a card's `keptAt`, of which it always has the last: the order a card is written in is its text's, which
/// either runtime compares.
const AFTER_KEPT: [&str; 3] = ["discarded", "unplanned", "automation"];

/// What follows a card's offer of a preset.
const AFTER_OFFER: [&str; 2] = ["nothingBuilt", "state"];

/// A task's card as its board has it, `view` being the one last written: none where what changed can't be told from what
/// is kept.
pub fn reworked(
    connection: &Connection,
    row: &BoardRow,
    view: &str,
) -> Result<Option<String>, ReadError> {
    let Ok(Json::List(mut cards)) = Json::parse(view) else {
        return Ok(None);
    };
    for card in &mut cards {
        if !bring_up(connection, row, card)? {
            return Ok(None);
        }
    }
    Ok(Some(Json::List(cards).text()))
}

/// Whether the card could be.
fn bring_up(connection: &Connection, row: &BoardRow, card: &mut Json) -> Result<bool, ReadError> {
    let title: Option<String> = first(
        connection,
        "SELECT title FROM tasks WHERE id = ?1",
        [&row.id],
        |row| row.get(0),
    )?;
    let Some(title) = title else {
        return Ok(false);
    };
    card.set_before("title", title, &[]);
    linked_titles(connection, card)?;
    said_of_presets(connection, row, card)?;
    match (&row.kept_at, card.get("keptAt")) {
        (Some(at), _) => {
            card.set_before("keptAt", at, &AFTER_KEPT);
            // One with a pull request of its own open waits on the person there, kept or not.
            let ready = card.text_of("phase") == Some("ready") && !pull_open(card);
            if ready && !leaves_ready(card, "kept") {
                return Ok(false);
            }
        }
        // Brought back, it stands as its lead does.
        (None, Some(Json::Text(_))) => return Ok(false),
        (None, _) => {}
    }
    seen(connection, row, card)
}

/// The preset its plan is, by the name it has now, and the offer to keep its parts as one.
fn said_of_presets(
    connection: &Connection,
    row: &BoardRow,
    card: &mut Json,
) -> Result<(), ReadError> {
    if let Some(plan) = card.get_mut("plan")
        && let Some(id) = plan.text_of("id").map(str::to_owned)
        && let Some(name) = presets::of_a_plan(connection, &id)?
    {
        plan.set_before("preset", name, &["worksIn"]);
    }
    match presets::offer_on(connection, &row.id)? {
        Some(offer) => card.set_before("presetOffer", offer, &AFTER_OFFER),
        None => card.remove("presetOffer"),
    }
    Ok(())
}

/// The titles of the tasks it waits for and that wait for it.
fn linked_titles(connection: &Connection, card: &mut Json) -> Result<(), ReadError> {
    for list in ["waitsFor", "waitedBy"] {
        let Some(Json::List(others)) = card.get_mut(list) else {
            continue;
        };
        for other in others {
            let Some(id) = other.text_of("taskId").map(str::to_owned) else {
                continue;
            };
            let title: Vec<String> = rows(
                connection,
                "SELECT title FROM tasks WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?;
            for title in title {
                other.set_before("title", title, &[]);
            }
        }
    }
    Ok(())
}

fn pull_open(card: &Json) -> bool {
    let open = |change: &Json| change.text_of("state") == Some("open");
    let earlier = match card.get("earlier") {
        Some(Json::List(earlier)) => earlier.iter().any(open),
        _ => false,
    };
    earlier || card.get("change").is_some_and(open)
}

/// A ready card said otherwise, without what only a ready one says; false where its errands' line, worded by whether it is
/// ready, would be worded again.
fn leaves_ready(card: &mut Json, phase: &str) -> bool {
    if !matches!(card.get("errands"), Some(Json::List(errands)) if errands.is_empty()) {
        return false;
    }
    card.set_before("phase", phase, &[]);
    for only in ["handedBack", "checksBack", "nothingBuilt"] {
        card.remove(only);
    }
    card.set_before("changed", Json::Null, &[]);
    card.set_before("here", Json::List(Vec::new()), &[]);
    true
}

/// Its lead's reply the person hasn't seen: once they have, a merged task it kept in Needs you is settled again.
fn seen(connection: &Connection, row: &BoardRow, card: &mut Json) -> Result<bool, ReadError> {
    let replied = replied_at(connection, &row.id)?;
    match (card.text_of("replied"), &replied) {
        (None, None) => return Ok(true),
        (Some(before), Some(now)) if before == now => return Ok(true),
        (Some(_), None) => {}
        // A reply since is a turn's, which moves more than this.
        _ => return Ok(false),
    }
    card.remove("replied");
    let waits = matches!(card.get("unshipped"), Some(Json::Fields(_)))
        || card.get("held").is_some()
        || card
            .get("afterMerge")
            .and_then(|review| review.text_of("state"))
            == Some("found");
    if row.state == "done" && card.text_of("phase") == Some("ready") && !waits {
        return Ok(leaves_ready(card, "settled"));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMED: &str = r#""id":"task_a","title":"As it was""#;

    /// A store of two tasks, with only what a card is brought up from.
    fn store() -> Connection {
        let store = Connection::open_in_memory().unwrap();
        store
            .execute_batch(
                "CREATE TABLE tasks (id TEXT, project_id TEXT, title TEXT, seen_at TEXT, settled_at TEXT);
                CREATE TABLE threads (id TEXT, task_id TEXT, kind TEXT);
                CREATE TABLE turn_deliveries (id TEXT, thread_id TEXT, state TEXT, delivered_at TEXT, ended_at TEXT, heads TEXT);
                CREATE TABLE thread_items (delivery_id TEXT, kind TEXT);
                CREATE TABLE record_events (aggregate_type TEXT, aggregate_id TEXT, type TEXT, payload TEXT);
                CREATE TABLE presets (id TEXT, name TEXT, from_task_id TEXT, builtin INTEGER, created_at TEXT);
                INSERT INTO tasks (id, title) VALUES ('task_a', 'As it is'), ('task_b', 'The other, as it is');
                INSERT INTO threads VALUES ('thr_a', 'task_a', 'task');",
            )
            .unwrap();
        store
    }

    /// A turn of the lead's, begun at 1 and over at 2, that said something.
    fn replied(store: &Connection) {
        store
            .execute_batch(
                "INSERT INTO turn_deliveries VALUES ('dlv_a', 'thr_a', 'completed', '1', '2', '[]');
                INSERT INTO thread_items VALUES ('dlv_a', 'agent_message');",
            )
            .unwrap();
    }

    fn row(state: &str, kept_at: Option<&str>) -> BoardRow {
        BoardRow {
            id: "task_a".to_owned(),
            state: state.to_owned(),
            created_at: "0".to_owned(),
            settled_at: None,
            kept_at: kept_at.map(str::to_owned),
            view: None,
        }
    }

    /// The card of `more`'s fields, after its id and title, brought up; none where it is owed.
    fn brought(store: &Connection, row: &BoardRow, more: &str) -> Option<String> {
        let view = format!("[{{{NAMED},{more}}}]");
        let text = reworked(store, row, &view).unwrap()?;
        let own = r#"[{"id":"task_a","title":"As it is","#;
        Some(
            text.strip_prefix(own)
                .unwrap()
                .trim_end_matches("}]")
                .to_owned(),
        )
    }

    #[test]
    fn a_card_takes_its_title_and_those_of_the_tasks_it_is_linked_with() {
        let more = r#""phase":"running","waitsFor":[{"taskId":"task_b","title":"Before","state":"open"}],"waitedBy":[]"#;
        assert_eq!(
            brought(&store(), &row("open", None), more).unwrap(),
            r#""phase":"running","waitsFor":[{"taskId":"task_b","title":"The other, as it is","state":"open"}],"waitedBy":[]"#
        );
        let gone = BoardRow {
            id: "task_c".to_owned(),
            ..row("open", None)
        };
        assert_eq!(brought(&store(), &gone, more), None);
        assert_eq!(reworked(&store(), &row("open", None), "{").unwrap(), None);
    }

    #[test]
    fn a_ready_card_kept_for_later_leaves_needs_you_but_for_one_whose_pull_request_is_open() {
        let kept = row("open", Some("5"));
        let ready = r#""phase":"ready","changed":{"files":1},"here":["a"],"errands":[],"handedBack":true,"automation":null"#;
        assert_eq!(
            brought(&store(), &kept, ready).unwrap(),
            r#""phase":"kept","changed":null,"here":[],"errands":[],"keptAt":"5","automation":null"#
        );
        // At work, it only says when it was kept.
        assert_eq!(
            brought(&store(), &kept, r#""phase":"stopped","errands":[]"#).unwrap(),
            r#""phase":"stopped","errands":[],"keptAt":"5""#
        );
        for open in [
            r#""change":{"state":"open"}"#,
            r#""earlier":[{"state":"merged"},{"state":"open"}]"#,
        ] {
            let waits = format!(r#""phase":"ready","errands":[],{open}"#);
            assert_eq!(
                brought(&store(), &kept, &waits).unwrap(),
                format!(r#"{waits},"keptAt":"5""#)
            );
        }
        // What an errand's line says goes by whether it is ready; and one brought back stands as its lead does.
        assert_eq!(
            brought(&store(), &kept, r#""phase":"ready","errands":[{}]"#),
            None
        );
        assert_eq!(
            brought(
                &store(),
                &row("open", None),
                r#""phase":"kept","errands":[],"keptAt":"5""#
            ),
            None
        );
    }

    #[test]
    fn a_reply_seen_is_said_no_more_and_settles_a_merged_task_it_kept() {
        let store = store();
        let ready = r#""phase":"ready","errands":[],"replied":"2""#;
        assert_eq!(
            brought(&store, &row("open", None), ready).unwrap(),
            r#""phase":"ready","errands":[]"#
        );
        assert_eq!(
            brought(&store, &row("done", None), ready).unwrap(),
            r#""phase":"settled","errands":[],"changed":null,"here":[]"#
        );
        // Commits not shipped keep it there.
        let unshipped = format!(r#"{ready},"unshipped":{{"commits":1}}"#);
        assert_eq!(
            brought(&store, &row("done", None), &unshipped).unwrap(),
            r#""phase":"ready","errands":[],"unshipped":{"commits":1}"#
        );
        replied(&store);
        assert_eq!(brought(&store, &row("open", None), ready).unwrap(), ready);
        // One since the card was written moved more than that.
        assert_eq!(
            brought(
                &store,
                &row("open", None),
                r#""phase":"ready","errands":[]"#
            ),
            None
        );
    }
}
