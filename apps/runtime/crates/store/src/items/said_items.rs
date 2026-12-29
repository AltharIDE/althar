//! A thread's items as their words are read from (`saidItems`, packages/runtime/src/store/threads/threads.ts): each one's
//! content, and what the records it stands for say, without what was undone or no agent will read.

use althar_domain::ThreadItemKind;
use rusqlite::Row;

/// Where a message is that no agent has read: one still waiting, for the next turn to say, or one that never will be, as the
/// person took it back or a later one took its place.
pub const UNREAD: &str = "('queued', 'noted', 'withdrawn', 'superseded')";

/// Where one is that no agent will read.
const NEVER_READ: &str = "('withdrawn', 'superseded')";

/// Items that say nothing to an agent reading the thread: they have no lines, and its end is read without them.
const SILENT: [ThreadItemKind; 11] = [
    ThreadItemKind::AgentThought,
    ThreadItemKind::Plan,
    ThreadItemKind::Arrival,
    ThreadItemKind::Run,
    ThreadItemKind::Setup,
    ThreadItemKind::Automation,
    ThreadItemKind::Setting,
    ThreadItemKind::SmallChange,
    ThreadItemKind::ModelMove,
    ThreadItemKind::Canvas,
    ThreadItemKind::MergeLine,
];

/// Whether an item says nothing to an agent reading the thread.
pub(super) fn silent(kind: ThreadItemKind) -> bool {
    SILENT.contains(&kind)
}

/// The kinds that say nothing, as a statement lists them.
pub(super) fn silent_kinds() -> String {
    let kinds: Vec<String> = SILENT
        .iter()
        .map(|kind| format!("'{}'", kind.as_str()))
        .collect();
    kinds.join(", ")
}

/// What the person answered a question (`i`, its call `a`), as `answer_words` says it, a part for each field: worked out
/// where it is read, so an answer of any length is cut there. An option picked over and over is said once, where it was
/// picked first: what is put together is never longer than the question and its answer as they are kept.
pub(super) const ANSWERS: &str = "(
  SELECT group_concat((f.value ->> '$.question') || ' ' || coalesce((
      SELECT nullif(concat_ws(', ',
        (SELECT group_concat((SELECT o.value ->> '$.label' FROM json_each(f.value, '$.options') o
            WHERE o.type = 'object' AND o.value ->> '$.value' = v.value ORDER BY o.key LIMIT 1), ', ' ORDER BY v.first)
          FROM (SELECT value, min(key) AS first FROM json_each(n.value, '$.values') GROUP BY value) v),
        nullif(trim(n.value ->> '$.words'), '')), '')
      FROM json_each(a.payload, '$.answers') n WHERE n.type = 'object' AND n.key = f.value ->> '$.id' LIMIT 1), '(no answer)'), ' / ' ORDER BY f.key)
  FROM json_each(i.content, '$.fields') f WHERE f.type = 'object')";

/// Whether what waits tells a question's answer: kept for a place, in the queue, or owed its telling, in this launch or the
/// next. Once in the queue, how its message stands says it alone.
const TOLD_BY_WHAT_WAITS: &str = "(
  a.payload ->> '$.waitsForPlace' IS NOT NULL
  OR CASE WHEN a.payload ->> '$.toldAs' IS NULL
    THEN EXISTS (SELECT 1 FROM work_items w WHERE w.id = a.payload ->> '$.telling' AND w.state = 'claimed')
    ELSE EXISTS (SELECT 1 FROM user_inputs u WHERE u.id = a.payload ->> '$.toldAs' AND u.state IN ('queued', 'noted')) END)";

/// What is read of each item's content, and of the answer to a question, where it isn't the whole of both.
pub(super) struct Read<'a> {
    pub content: &'a str,
    pub answered: &'a str,
}

/// The statement for the items of thread `?1`. An answer still to be told is left out where what waits is (`waiting` false):
/// its turn tells it.
pub(super) fn said_items(waiting: bool, read: Option<Read<'_>>) -> String {
    let (content, answered) =
        read.map_or(("i.content", ANSWERS), |read| (read.content, read.answered));
    let (told, unread) = if waiting {
        (String::new(), NEVER_READ)
    } else {
        (format!("WHEN {TOLD_BY_WHAT_WAITS} THEN NULL"), UNREAD)
    };
    format!(
        "SELECT i.sequence, i.kind, {content} AS content, s.agent_id,
        CASE i.kind
          WHEN 'task' THEN (SELECT k.slug || ': ' || k.title FROM tasks k WHERE k.id = i.subject_id)
          WHEN 'issue_draft' THEN (SELECT d.title || ' (' || d.state || CASE WHEN d.issue_key IS NULL THEN '' ELSE ', ' || d.issue_key || ' ' || d.issue_url END || ')'
            FROM issue_drafts d WHERE d.id = i.subject_id)
          WHEN 'review_draft' THEN (SELECT 'of #' || r.number || ', suggesting ' || r.suggested || ' (' || r.state || CASE WHEN r.review_url IS NULL THEN '' ELSE ', ' || r.review_url END || ')'
            FROM review_drafts r WHERE r.id = i.subject_id)
          WHEN 'issue_changes' THEN (SELECT c.state FROM issue_changes c WHERE c.id = i.subject_id)
        END AS record,
        CASE WHEN a.state IS NOT 'answered' OR json_type(a.payload, '$.answers') IS NOT 'object' THEN NULL
          {told}
          ELSE {answered} END AS answered, a.state AS asked_state
      FROM thread_items i
      LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
      LEFT JOIN attention_requests a ON i.kind = 'question' AND a.id = i.subject_id
      WHERE i.thread_id = ?1 AND i.undone_at IS NULL
        AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.id = i.user_input_id AND u.state IN {unread})"
    )
}

/// An item, with what stands beside it that its line says.
pub(super) struct SaidItem {
    pub sequence: i64,
    pub kind: ThreadItemKind,
    /// None where it is too long to be read at all, which its line says.
    pub content: Option<String>,
    pub agent_id: Option<String>,
    /// What its record says: a task, a draft, a review's draft, or where changes to issues stand.
    pub record: Option<String>,
    /// What the person answered a question, in words, field by field: none where they haven't, or where what waits tells it.
    pub answered: Option<String>,
    pub asked_state: Option<String>,
}

impl SaidItem {
    /// An item as [`said_items`] reads it; none of a kind this version doesn't know, which says nothing.
    pub fn of(row: &Row<'_>) -> rusqlite::Result<Option<Self>> {
        let kind: String = row.get(1)?;
        let Ok(kind) = kind.parse() else {
            return Ok(None);
        };
        Ok(Some(Self {
            sequence: row.get(0)?,
            kind,
            content: row.get(2)?,
            agent_id: row.get(3)?,
            record: row.get(4)?,
            answered: row.get(5)?,
            asked_state: row.get(6)?,
        }))
    }
}
