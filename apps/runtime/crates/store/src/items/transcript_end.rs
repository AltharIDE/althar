//! The end of a thread as text (`transcriptEnd`, packages/runtime/src/store/threads/threads.ts): what a session that carries
//! it on is told, which the person waits on.

use althar_kit::js;
use rusqlite::{Connection, params};

use super::said_items::{ANSWERS, Read, SaidItem, said_items, silent_kinds};
use super::transcript::{GOES_ON, Saying, Transcript, said_in};
use crate::reads::{ReadError, rows};

/// At most so many items are read of a thread's end at a time.
const END_PAGE: i64 = 200;

/// The least room a line is cut to: in less, too little of it would be left to be worth reading.
const LEAST_ROOM: usize = 200;

/// A page of a thread's items, from its newest.
struct Page {
    items: Vec<SaidItem>,
    /// Where the last of them stands, whether or not this version knows its kind.
    last: Option<i64>,
    /// Whether none come before them.
    first: bool,
}

/// A thread's items from its newest, before `before`: as many as may fill `room` by the length of what is read of them, one
/// at least, and whether none come before them. What is read of each is worked out where it is read: only what its lines say,
/// each text and answer at most its last `budget` characters, and nothing of any other item more than twice as long. So what
/// comes back to be decoded is bounded, however long the thread or an item in it is.
fn end_page(
    connection: &Connection,
    thread_id: &str,
    before: i64,
    room: usize,
    budget: usize,
    waiting: bool,
) -> Result<Page, ReadError> {
    // JSON made in a subquery goes through json() into what holds it: SQLite may pass it on as plain text, by its version.
    let end = |path: &str| format!("substr(i.content ->> '{path}', -{budget})");
    let too_long = format!("length(i.content) > {}", budget * 2);
    let content = format!(
        "CASE i.kind
      WHEN 'user_message' THEN json_object('text', {text},
        'pictures', json((SELECT json_group_array(0) FROM json_each(i.content, '$.pictures'))),
        'files', json((SELECT json_group_array(json_object('path', f.value ->> '$.path')) FROM json_each(i.content, '$.files') f WHERE f.type = 'object')))
      WHEN 'agent_message' THEN json_object('text', {text}, 'brought', i.content -> '$.brought')
      WHEN 'tool_call' THEN json_object('title', {title}, 'status', i.content -> '$.status',
        'diagnostic', json_object('text', {printed}))
      WHEN 'notice' THEN json_object('title', {title}, 'description', {description}, 'role', i.content -> '$.role')
      WHEN 'step_result' THEN json_object('step', i.content -> '$.step', 'verdict', i.content -> '$.verdict', 'summary', {summary})
      ELSE CASE WHEN {too_long} THEN NULL ELSE i.content END END",
        text = end("$.text"),
        title = end("$.title"),
        printed = end("$.diagnostic.text"),
        description = end("$.description"),
        summary = end("$.summary"),
    );
    let answered = format!("CASE WHEN {too_long} THEN NULL ELSE substr({ANSWERS}, -{budget}) END");
    let read = Read {
        content: &content,
        answered: &answered,
    };
    let statement = format!(
        "WITH page AS ({items} AND i.kind NOT IN ({silent}) AND i.sequence < ?2 ORDER BY i.sequence DESC LIMIT {END_PAGE}),
        measured AS (SELECT *, coalesce(length(content), 0) + coalesce(length(answered), 0) AS size FROM page),
        sized AS (SELECT *, count(*) OVER () AS found, sum(size) OVER (ORDER BY sequence DESC) - size AS newer FROM measured)
      SELECT * FROM sized WHERE newer < ?3 OR newer = 0 ORDER BY sequence DESC",
        items = said_items(waiting, Some(read)),
        silent = silent_kinds(),
    );
    let room = i64::try_from(room).unwrap_or(i64::MAX);
    let read = rows(
        connection,
        &statement,
        params![thread_id, before, room],
        |row| {
            let (sequence, found): (i64, i64) = (row.get("sequence")?, row.get("found")?);
            Ok((sequence, found, SaidItem::of(row)?))
        },
    )?;
    let found = read.first().map_or(0, |(_, found, _)| *found);
    Ok(Page {
        last: read.last().map(|(sequence, ..)| *sequence),
        first: found < END_PAGE && i64::try_from(read.len()).is_ok_and(|kept| kept == found),
        items: read.into_iter().filter_map(|(.., item)| item).collect(),
    })
}

/// Who says a line, with what follows it: `[person] `; none of it where it says none.
fn label_of(line: &str) -> &str {
    let Some(said) = line.strip_prefix('[') else {
        return "";
    };
    let Some(ends) = said.find([']', '\n']) else {
        return "";
    };
    match said.get(ends..) {
        Some(rest) if rest.starts_with("] ") => line.get(..ends + 3).unwrap_or_default(),
        _ => "",
    }
}

/// The end of a line that doesn't fit, after who says it, in the room left: nothing where there is too little.
fn end_of(line: &str, room: usize) -> Option<String> {
    let label = format!("{}{GOES_ON}", label_of(line));
    let labelled = js::length(&label);
    if room < LEAST_ROOM || room <= labelled {
        return None;
    }
    let units: Vec<u16> = line.encode_utf16().collect();
    let from = units.len().saturating_sub(room - labelled);
    let end = units.get(from..).unwrap_or_default();
    Some(format!("{label}{}", String::from_utf16_lossy(end)))
}

/// The end of the thread as text, read from its newest item until the budget is full. The line that no longer fits is cut to
/// the room left, its end kept. `omitted` counts the thread's items up to the last one left out whole.
pub fn transcript_end(
    connection: &Connection,
    thread_id: &str,
    budget: usize,
    saying: Saying<'_>,
) -> Result<Transcript, ReadError> {
    let mut kept: Vec<String> = Vec::new();
    let (mut used, mut before) = (0, i64::MAX);
    let read = |mut kept: Vec<String>, omitted: i64| {
        kept.reverse();
        Transcript {
            text: kept.join("\n"),
            omitted: usize::try_from(omitted).unwrap_or(0),
        }
    };
    loop {
        // One line's end past the budget takes its separator with it: no room is left then, never less than none.
        let room = budget.saturating_sub(used);
        let page = end_page(connection, thread_id, before, room, budget, saying.waiting)?;
        for item in &page.items {
            let lines = match &item.content {
                Some(_) => said_in(item, saying.agent),
                None => {
                    let kind = item.kind.as_str().replace('_', " ");
                    vec![format!("[note] Too long to repeat here: {kind}.")]
                }
            };
            for (at, line) in lines.into_iter().rev().enumerate() {
                let (room, length) = (budget.saturating_sub(used), js::length(&line));
                if length <= room && used <= budget {
                    kept.push(line);
                    used += length + 1;
                    continue;
                }
                let end = end_of(&line, room);
                let whole = end.is_none() && at == 0;
                kept.extend(end);
                let omitted = if whole {
                    item.sequence
                } else {
                    item.sequence - 1
                };
                return Ok(read(kept, omitted));
            }
        }
        if page.first {
            return Ok(read(kept, 0));
        }
        before = page.last.unwrap_or(before);
    }
}
