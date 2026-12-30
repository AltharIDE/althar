//! A page of a task's thread (`pageOf`, packages/runtime/src/read/queries/thread.ts): its items, from the start of the
//! round of work the first is in, a small change's card before them all, and where the time went of the turns they came in.
//! And a page of a coordinator's conversation, within its view, with what is still open carried into one that was cleared.

use std::collections::BTreeSet;

use althar_rt_sessions::state::thread::Starting;
use althar_rt_sessions::turns::times::timings_from;
use althar_rt_store::ReadError;
use althar_rt_store::chat_view::View;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::ThreadItem;
use serde_json::{Value, json};

use super::small_change::card;
use crate::cards::Cards;
use crate::items::shown::shown;
use crate::items::{ItemRow, Where, item_rows};
use crate::standing::facts::Facts;

/// How many items a page has where its reader doesn't say.
const PAGE: i64 = 100;

/// How many open items, at most, a cleared view carries in from before its mark.
const CARRIED: i64 = 200;

/// How many items further back, at most, a page reaches for the start of its first round: one enormous round loads in pages.
const ROUND_REACH: i64 = 2_000;

/// The last item, at or before one, that starts a round of a task's thread: an ask the lead's work answers. What the
/// person said, once the lead has it; what Althar says that isn't its own housekeeping, such as what the coordinator passed
/// on, a conflict or failed checks; a review's verdict or what publishing found; and what arrived on a pull request.
const ROUND_ASK: &str = "SELECT i.sequence FROM thread_items i LEFT JOIN user_inputs u ON u.id = i.user_input_id
        WHERE i.thread_id = ?1 AND i.sequence <= ?2 AND ((i.kind = 'user_message' AND coalesce(u.state, 'delivered') = 'delivered')
  OR (i.kind = 'notice' AND json_extract(i.content, '$.source') = 'runtime' AND coalesce(json_extract(i.content, '$.role'), '') NOT IN ('aside', 'folder', 'skills')
    AND json_extract(i.content, '$.situation') IS NULL)
  OR (i.kind = 'step_result' AND i.step IN ('review', 'publish'))
  OR i.kind = 'arrival')
        ORDER BY i.sequence DESC LIMIT 1";

/// Which page: the items before one, at most so many.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asking {
    pub before: Option<i64>,
    pub limit: Option<i64>,
    /// The files it changed are read from git again, whatever is kept.
    pub fresh: bool,
}

pub struct Page {
    pub items: Vec<ThreadItem>,
    /// Whether anything comes before its first item.
    pub earlier: bool,
    pub turns: Vec<Value>,
}

/// A page of a task's thread.
pub fn page(
    facts: &Facts<'_>,
    cards: &Cards<'_>,
    thread_id: &str,
    asking: Asking,
) -> Result<Page, ReadError> {
    let which = Where {
        before: asking.before,
        limit: asking.limit.unwrap_or(PAGE),
        ..Where::default()
    };
    let read = item_rows(facts.connection, facts.instance, thread_id, &which)?;
    let (rows, earlier) = from_round(facts, thread_id, read)?;
    let mut items = Vec::new();
    // A small change's card opens its thread, where the person meets it first: read from the task, so it is current.
    if asking.before.is_none() {
        items.extend(card(facts, thread_id)?);
    }
    let turns = add_shown(cards, &rows, &mut items)?;
    let turns = turns_of(facts, thread_id, asking, &turns)?;
    Ok(Page {
        items,
        earlier,
        turns,
    })
}

/// A page of a coordinator's thread. A cleared view starts at its mark, with what is still open before it carried in at its
/// start, once the page reaches it; with the earlier conversation open, it ends before the mark.
pub fn conversation(
    facts: &Facts<'_>,
    cards: &Cards<'_>,
    thread_id: &str,
    view: View,
    asking: Asking,
) -> Result<Page, ReadError> {
    let (from, until) = match view.earlier_shown {
        true => (None, view.from),
        false => (view.from, None),
    };
    let read = |which| item_rows(facts.connection, facts.instance, thread_id, &which);
    let (mut rows, earlier) = read(Where {
        // A page ends before the mark, and before the one asked for, whichever is first.
        before: asking.before.into_iter().chain(until).min(),
        from,
        limit: asking.limit.unwrap_or(PAGE),
        ..Where::default()
    })?;
    if from.is_some() && !earlier {
        let (mut carried, _) = read(Where {
            before: from,
            limit: CARRIED,
            open: true,
            ..Where::default()
        })?;
        carried.append(&mut rows);
        rows = carried;
    }
    let mut items = Vec::new();
    let turns = add_shown(cards, &rows, &mut items)?;
    let turns = turns_of(facts, thread_id, asking, &turns)?;
    Ok(Page {
        items,
        earlier,
        turns,
    })
}

/// Adds each of these the thread shows: the turns they came in.
fn add_shown<'a>(
    cards: &Cards<'_>,
    rows: &'a [ItemRow],
    items: &mut Vec<ThreadItem>,
) -> Result<BTreeSet<&'a str>, ReadError> {
    let mut turns = BTreeSet::new();
    for row in rows {
        let Some(item) = shown(cards, row)? else {
            continue;
        };
        items.push(item);
        // A task's card says no turn.
        if row.kind != "task" {
            turns.extend(row.delivery_id.as_deref());
        }
    }
    Ok(turns)
}

/// Where the time went of the turns a page's items came in, or, read with no items, of the thread's newest.
fn turns_of(
    facts: &Facts<'_>,
    thread_id: &str,
    asking: Asking,
    turns: &BTreeSet<&str>,
) -> Result<Vec<Value>, ReadError> {
    match asking.limit {
        Some(0) => newest_turns(facts, thread_id),
        _ => times_of(facts, turns),
    }
}

/// A page reaching back to the start of the round its first item is in, so it never opens partway through the lead's work
/// on one ask: to the latest ask at or before that item, or to the thread's start where there is none, at most
/// [`ROUND_REACH`] items further.
fn from_round(
    facts: &Facts<'_>,
    thread_id: &str,
    page: (Vec<ItemRow>, bool),
) -> Result<(Vec<ItemRow>, bool), ReadError> {
    let (items, earlier) = page;
    let Some(starts) = items.first().map(|item| item.sequence).filter(|_| earlier) else {
        return Ok((items, earlier));
    };
    let ask: Option<i64> = first(facts.connection, ROUND_ASK, (thread_id, starts), |row| {
        row.get(0)
    })?;
    if ask == Some(starts) {
        return Ok((items, earlier));
    }
    let read = |which| item_rows(facts.connection, facts.instance, thread_id, &which);
    let (mut all, _) = read(Where {
        before: Some(starts),
        from: ask,
        limit: ROUND_REACH,
        ..Where::default()
    })?;
    all.extend(items);
    let (_, earlier) = read(Where {
        before: Some(all.first().map_or(starts, |item| item.sequence)),
        ..Where::default()
    })?;
    Ok((all, earlier))
}

/// A turn that kept where its time went, as its row has it.
fn time_of(id: &str, timings: Option<&str>) -> Option<Value> {
    let kept = timings_from(timings)?;
    let mut said = json!({
        "id": id,
        "place": kept.place,
        "session": kept.session,
        "starting": kept.starting.map(|starting| match starting {
            Starting::Start => "start",
            Starting::Handover => "handover",
        }),
        "work": kept.work,
        "tools": kept.tools,
    });
    for (key, one) in [
        ("ready", kept.ready),
        ("copies", kept.copies),
        ("first", kept.first),
    ] {
        if let Some(one) = one {
            said[key] = one.into();
        }
    }
    if let Some(changes) = kept.changes {
        let each = |(name, commits)| json!({ "name": name, "commits": commits });
        said["changes"] = changes.into_iter().map(each).collect();
    }
    Some(said)
}

type Timed = (String, Option<String>);

fn times(found: Vec<Timed>) -> Vec<Value> {
    let each = |(id, timings): Timed| time_of(&id, timings.as_deref());
    found.into_iter().filter_map(each).collect()
}

/// Where the time went of each of these turns that kept it.
fn times_of(facts: &Facts<'_>, turns: &BTreeSet<&str>) -> Result<Vec<Value>, ReadError> {
    if turns.is_empty() {
        return Ok(Vec::new());
    }
    let found = rows(
        facts.connection,
        "SELECT id, timings FROM turn_deliveries WHERE id IN (SELECT value FROM json_each(?1)) AND timings IS NOT NULL",
        [json!(turns).to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(times(found))
}

/// Of the thread's newest turns, for a read of its head alone: its items are what the client keeps of it.
fn newest_turns(facts: &Facts<'_>, thread_id: &str) -> Result<Vec<Value>, ReadError> {
    let found = rows(
        facts.connection,
        "SELECT id, timings FROM turn_deliveries WHERE thread_id = ?1 AND timings IS NOT NULL
        ORDER BY requested_at DESC, id DESC LIMIT ?2",
        (thread_id, PAGE),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(times(found))
}
