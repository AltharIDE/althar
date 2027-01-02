//! A thread's items as the store has them, a page at a time (`itemRows`, packages/runtime/src/read/queries/kit.ts).

use althar_rt_store::chat_view::OPEN_ITEM;
use althar_rt_store::reads::rows;
use althar_rt_store::{Instance, ReadError};
use rusqlite::{Connection, Row, ToSql};

/// An item with what its row alone doesn't say: its session's agent and model, how its input stands, what was decided of
/// a call, and its question's or draft's own row.
#[derive(Clone, Debug, Default)]
pub struct ItemRow {
    pub id: String,
    pub sequence: i64,
    pub kind: String,
    pub content: String,
    pub agent_id: Option<String>,
    /// The turn it came in, where an agent's turn wrote it.
    pub delivery_id: Option<String>,
    /// The model its turn ran on; none where no agent wrote it or it wasn't recorded.
    pub model: Option<String>,
    pub input_state: Option<String>,
    /// A queued message of the person's held for them, as its turn failed: it waits for their own word.
    pub input_held: bool,
    pub disposition: Option<String>,
    /// Some of what the person said was dictated.
    pub dictated: bool,
    pub created_at: String,
    pub input_claimed: bool,
    /// A queued message no agent is on its way to read.
    pub input_unsent: bool,
    /// For a tool call that asked: what was decided, last, by which rule, why, and by whom.
    pub decision: Option<String>,
    pub rule: Option<String>,
    pub reason: Option<String>,
    pub decided_by: Option<String>,
    /// Where the person answered a call that asked, or a question, as JSON.
    pub answered_from: Option<String>,
    /// For a question: its call's state and payload, where its answer is.
    pub question_state: Option<String>,
    pub question_payload: Option<String>,
    /// A draft's revision, from its row: what its card's Post or File sends.
    pub draft_revision: Option<i64>,
    /// A tool call that is the agent asking the person something, which its question stands for.
    pub asks: bool,
}

/// Which of a thread's items to read, and how many at most.
#[derive(Clone, Debug, Default)]
pub struct Where<'a> {
    /// Only those before this sequence.
    pub before: Option<i64>,
    /// The first sequence read, where the page starts at a given item.
    pub from: Option<i64>,
    /// Only one, by id: a message taken back too, which takes no place on a page.
    pub item_id: Option<&'a str>,
    /// Only steps' reports.
    pub reports: bool,
    /// Only what is still open, which stays in a cleared view.
    pub open: bool,
    pub limit: i64,
}

/// The items `which` finds, oldest first, and whether there are earlier ones.
pub fn item_rows(
    connection: &Connection,
    instance: &Instance,
    thread_id: &str,
    which: &Where<'_>,
) -> Result<(Vec<ItemRow>, bool), ReadError> {
    // One more than asked for says whether there are earlier ones.
    let limit = which.limit + 1;
    let mut sql = include_str!("../sql/threadItems.sql").to_owned();
    let mut params: Vec<&dyn ToSql> = vec![
        &thread_id,
        &instance.system_id,
        &instance.coordinator_id,
        &limit,
    ];
    for (condition, value) in [
        ("i.id =", which.item_id.as_ref().map(|id| id as &dyn ToSql)),
        (
            "i.sequence <",
            which.before.as_ref().map(|at| at as &dyn ToSql),
        ),
        (
            "i.sequence >=",
            which.from.as_ref().map(|at| at as &dyn ToSql),
        ),
    ] {
        if let Some(value) = value {
            params.push(value);
            sql.push_str(&format!("          AND {condition} ?{}\n", params.len()));
        }
    }
    // A message taken back takes no place on a page; read by id, it says it was taken back.
    if which.item_id.is_none() {
        sql.push_str("          AND (u.state IS NULL OR u.state <> 'withdrawn')\n");
    }
    if which.reports {
        sql.push_str("          AND i.kind = 'step_result'\n");
    }
    if which.open {
        sql.push_str(&format!("          AND {OPEN_ITEM}\n"));
    }
    sql.push_str("        ORDER BY i.sequence DESC LIMIT ?4");
    let mut items = rows(connection, &sql, params.as_slice(), read)?;
    let earlier = items.len() as i64 > which.limit;
    items.truncate(usize::try_from(which.limit).unwrap_or(0));
    items.reverse();
    Ok((items, earlier))
}

fn read(row: &Row<'_>) -> rusqlite::Result<ItemRow> {
    let flag = |at: usize| Ok::<_, rusqlite::Error>(row.get::<_, Option<i64>>(at)? == Some(1));
    Ok(ItemRow {
        id: row.get(0)?,
        sequence: row.get(1)?,
        kind: row.get(2)?,
        content: row.get(3)?,
        agent_id: row.get(4)?,
        delivery_id: row.get(5)?,
        model: row.get(6)?,
        input_state: row.get(7)?,
        input_held: flag(8)?,
        disposition: row.get(9)?,
        dictated: flag(10)?,
        created_at: row.get(11)?,
        input_claimed: flag(12)?,
        input_unsent: flag(13)?,
        decision: row.get(14)?,
        rule: row.get(15)?,
        reason: row.get(16)?,
        decided_by: row.get(17)?,
        answered_from: row.get(18)?,
        question_state: row.get(19)?,
        question_payload: row.get(20)?,
        draft_revision: row.get(21)?,
        asks: flag(22)?,
    })
}
