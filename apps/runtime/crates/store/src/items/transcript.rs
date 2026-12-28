//! The thread as text (`transcript`, packages/runtime/src/store/threads/threads.ts): what a new agent reads when it takes
//! over (ADR-005).

use std::collections::BTreeMap;

use althar_agents::connection::{FieldAnswer, QuestionField, answer_words};
use althar_domain::ThreadItemKind;
use althar_kit::js;
use althar_record::json::Json;
use rusqlite::Connection;
use serde::Deserialize;

use super::Content;
use super::change_words::kept_lines_words;
use crate::artifacts::diagnostics::diagnostic_in;
use crate::reads::{ReadError, rows};
use crate::tools::brought::brought_tool;

/// Where a line longer than the budget is cut, so each part of it fits: `[…]` says it goes on.
const CUT: &str = " […]";
const GOES_ON: &str = "[…] ";
/// How long the two are together, in JavaScript's units.
const MARKS: usize = 8;

/// A line in parts that each fit the budget, marked where it was cut; one that fits as it is.
pub fn pieces_of(line: &str, budget: usize) -> Vec<String> {
    if js::length(line) <= budget {
        return vec![line.to_owned()];
    }
    let units: Vec<u16> = line.encode_utf16().collect();
    let size = budget.saturating_sub(MARKS).max(1);
    let last = units.len().div_ceil(size) - 1;
    let piece = |(at, part): (usize, &[u16])| {
        let before = if at == 0 { "" } else { GOES_ON };
        let after = if at == last { "" } else { CUT };
        format!("{before}{}{after}", String::from_utf16_lossy(part))
    };
    units.chunks(size).enumerate().map(piece).collect()
}

/// A line of the thread as text, and the kind of item it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptLine {
    pub kind: ThreadItemKind,
    pub text: String,
}

/// How the thread is said as text: by whom, and with or without what still waits.
#[derive(Clone, Copy, Debug)]
pub struct Saying<'a> {
    /// What the thread's agent is called, in place of its agent's id.
    pub agent: Option<&'a str>,
    /// Without what still waits in the thread's queue: a brief's next turn says it itself, so it isn't said twice.
    pub waiting: bool,
}

impl Default for Saying<'_> {
    fn default() -> Self {
        Self {
            agent: None,
            waiting: true,
        }
    }
}

/// An item, with what stands beside it that its line says.
struct Item {
    kind: ThreadItemKind,
    content: String,
    agent_id: Option<String>,
    /// What its record says: a task, a draft, a review's draft, or where changes to issues stand.
    record: Option<String>,
    asked: Option<String>,
    asked_state: Option<String>,
}

/// The thread's lines as text, oldest first, each with the kind of item it says: what [`transcript`] keeps a part of.
pub fn transcript_lines(
    connection: &Connection,
    thread_id: &str,
    saying: Saying<'_>,
) -> Result<Vec<TranscriptLine>, ReadError> {
    let items = rows(
        connection,
        "SELECT i.kind, i.content, s.agent_id,
        CASE i.kind
          WHEN 'task' THEN (SELECT k.slug || ': ' || k.title FROM tasks k WHERE k.id = i.subject_id)
          WHEN 'issue_draft' THEN (SELECT d.title || ' (' || d.state || CASE WHEN d.issue_key IS NULL THEN '' ELSE ', ' || d.issue_key || ' ' || d.issue_url END || ')'
            FROM issue_drafts d WHERE d.id = i.subject_id)
          WHEN 'review_draft' THEN (SELECT 'of #' || r.number || ', suggesting ' || r.suggested || ' (' || r.state || CASE WHEN r.review_url IS NULL THEN '' ELSE ', ' || r.review_url END || ')'
            FROM review_drafts r WHERE r.id = i.subject_id)
          WHEN 'issue_changes' THEN (SELECT c.state FROM issue_changes c WHERE c.id = i.subject_id)
        END,
        a.payload, a.state
      FROM thread_items i
      LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
      LEFT JOIN attention_requests a ON i.kind = 'question' AND a.id = i.subject_id
      WHERE i.thread_id = ?1 AND i.undone_at IS NULL
        AND (?2 OR NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.id = i.user_input_id AND u.state IN ('queued', 'noted')))
      ORDER BY i.sequence",
        (thread_id, saying.waiting),
        |row| {
            let kind: String = row.get(0)?;
            let item = Item {
                // A kind this version doesn't know says nothing.
                kind: match kind.parse() {
                    Ok(kind) => kind,
                    Err(_) => return Ok(None),
                },
                content: row.get(1)?,
                agent_id: row.get(2)?,
                record: row.get(3)?,
                asked: row.get(4)?,
                asked_state: row.get(5)?,
            };
            Ok(Some(item))
        },
    )?;
    let line = |item: Item| {
        let kind = item.kind;
        let said = said(&item, saying.agent);
        said.into_iter()
            .map(move |text| TranscriptLine { kind, text })
    };
    Ok(items.into_iter().flatten().flat_map(line).collect())
}

/// Text a card kept; empty where it kept none or something else.
fn text_in<'a>(of: &'a Json, name: &str) -> &'a str {
    of.text_of(name).unwrap_or_default()
}

/// A list an item keeps; empty where it keeps none.
fn list_in<'a>(content: &'a Json, name: &str) -> &'a [Json] {
    match content.get(name) {
        Some(Json::List(kept)) => kept,
        _ => &[],
    }
}

/// What an item says, a line each. It is read through its kind's shape: a field of another shape reads as absent, as it
/// reads nothing here. A card Althar writes whole that doesn't read whole reads as it was kept, so what it says is read as
/// far as it goes.
fn said(item: &Item, agent: Option<&str>) -> Vec<String> {
    let read = Content::read(item.kind, &item.content);
    let nothing = Json::Fields(Vec::new());
    let content = read.as_ref().map_or(&nothing, Content::json);
    let text = |name: &str| text_in(content, name);
    // A message brought in from another tool was said by the agent there, in no session of Althar's.
    let agent_of = || {
        let brought = read
            .as_ref()
            .and_then(|read| match read.as_kept("brought") {
                Some(Json::Text(tool)) => brought_tool(tool),
                _ => None,
            });
        brought
            .map(|tool| tool.agent_id)
            .or(agent)
            .or(item.agent_id.as_deref())
            .unwrap_or("agent")
    };
    let of_record = |name: &str| match &item.record {
        Some(record) => vec![format!("[{name}] {record}")],
        None => Vec::new(),
    };
    match item.kind {
        ThreadItemKind::UserMessage => vec![person_said(content)],
        ThreadItemKind::AgentMessage => vec![format!("[{}] {}", agent_of(), text("text"))],
        ThreadItemKind::ToolCall => {
            // What a failed command printed, in short: what the tool reported, not why it failed.
            let printed = diagnostic_in(content.get("diagnostic"))
                .map(|printed| format!("\n[it printed] {}", printed.text));
            let printed = printed.unwrap_or_default();
            vec![format!(
                "[tool] {} ({}){printed}",
                text("title"),
                text("status")
            )]
        }
        // What an agent could see is the person's to read: its own agent finds what it finds.
        ThreadItemKind::Notice if text("role") == "skills" => Vec::new(),
        ThreadItemKind::Notice => {
            let more = match text("description") {
                "" => String::new(),
                description => format!(": {description}"),
            };
            vec![format!("[note] {}{more}", text("title"))]
        }
        // What the lead showed the person, by its captions: an agent that takes the thread over knows what they have seen.
        ThreadItemKind::Pictures => {
            let shown = list_in(content, "pictures").iter();
            let captions: Vec<&str> = shown.filter_map(|piece| piece.text_of("caption")).collect();
            let captions = captions.join(" / ");
            vec![format!("[{} showed the person] {captions}", agent_of())]
        }
        ThreadItemKind::StepResult => {
            let verdict = match text("verdict") {
                "" => String::new(),
                verdict => format!(", {verdict}"),
            };
            vec![format!("[{}{verdict}] {}", text("step"), text("summary"))]
        }
        ThreadItemKind::Task => of_record("task"),
        ThreadItemKind::IssueDraft => of_record("issue draft"),
        // The lead's review draft, and where it stands: an agent that takes the thread over doesn't draft again what was
        // posted.
        ThreadItemKind::ReviewDraft => of_record("review draft"),
        // Changes to issues, and where they stand: an agent that takes the thread over doesn't propose again what was
        // applied.
        ThreadItemKind::IssueChanges => {
            let Some(state) = &item.record else {
                return Vec::new();
            };
            let words = |issue: &Json| {
                let changes = kept_lines_words(issue.get("changes"));
                format!("{}: {changes}", text_in(issue, "key"))
            };
            let issues: Vec<String> = list_in(content, "issues").iter().map(words).collect();
            vec![format!("[issue changes] {} ({state})", issues.join("; "))]
        }
        ThreadItemKind::Question => question_said(item, content, agent_of()),
        ThreadItemKind::PushRequest => vec![push_said(content)],
        // What the coordinator asked the person to do to a task, and how they answered: one taking over doesn't ask again.
        ThreadItemKind::TaskAsk => {
            let stands = match text("state") {
                "open" => "not answered yet",
                "done" => "done",
                "declined" => "they said not now",
                _ => text("said"),
            };
            let (move_, slug) = (text("move").replace('_', " "), text("slug"));
            vec![format!("[asked the person] {move_} {slug}: {stands}")]
        }
        _ => Vec::new(),
    }
}

/// What the person said. Images they sent are said, though only the agent they went to saw them; files by where their copies
/// are, so an agent taking over can open them too.
fn person_said(content: &Json) -> String {
    let sent = match list_in(content, "pictures").len() {
        0 => String::new(),
        1 => " [sent an image]".to_owned(),
        count => format!(" [sent {count} images]"),
    };
    let files = list_in(content, "files").iter();
    let files: Vec<&str> = files.filter_map(|file| file.text_of("path")).collect();
    let filed = match files.len() {
        0 => String::new(),
        1 => format!(" [sent a file: {}]", files.join(", ")),
        count => format!(" [sent {count} files: {}]", files.join(", ")),
    };
    format!("[person] {}{sent}{filed}", text_in(content, "text"))
}

/// What was asked of the person, and what they answered: an agent that takes the thread over knows both.
fn question_said(item: &Item, content: &Json, agent: &str) -> Vec<String> {
    let kept = list_in(content, "fields");
    let asked = kept.iter().filter_map(|field| field.text_of("question"));
    let asked: Vec<&str> = asked.filter(|question| !question.is_empty()).collect();
    let asked = if asked.is_empty() {
        text_in(content, "message").to_owned()
    } else {
        asked.join(" / ")
    };
    let line = format!("[{agent} asked the person] {asked}");
    // The call's payload, which keeps the answers: not an item's.
    #[derive(Deserialize)]
    struct Payload {
        answers: Option<BTreeMap<String, FieldAnswer>>,
    }
    let payload = item.asked.as_deref().map(serde_json::from_str::<Payload>);
    let answers = payload
        .and_then(Result::ok)
        .and_then(|payload| payload.answers);
    match (item.asked_state.as_deref(), answers) {
        (Some("answered"), Some(answers)) => {
            let read = |field: &Json| serde_json::from_str::<QuestionField>(&field.text()).ok();
            let fields: Vec<QuestionField> = kept.iter().filter_map(read).collect();
            let words = answer_words(&fields, &answers).join(" / ");
            vec![line, format!("[person answered] {words}")]
        }
        (Some("withdrawn"), _) => vec![line, "[not answered]".to_owned()],
        _ => vec![line],
    }
}

/// What the lead asked the person to push, and how it stands: an agent that takes the thread over doesn't ask again for what
/// went.
fn push_said(content: &Json) -> String {
    let count = match content.get("count") {
        Some(Json::Number(count)) => *count,
        _ => 0.0,
    };
    let commits = if count == 1.0 {
        "1 commit".to_owned()
    } else {
        format!("{} commits", Json::Number(count).text())
    };
    let how = match (text_in(content, "state"), text_in(content, "blocked")) {
        ("pushed", _) => "pushed",
        ("replaced", _) => "asked again later",
        ("closed", _) => "not pushed: the pull request closed",
        (_, "rewritten") => "not pushed yet: the branch no longer has what the pull request has",
        (_, "behind") => "not pushed yet: the pull request has commits the branch doesn't",
        (_, "unknown") => "not pushed yet: Althar can't tell what the pull request has",
        _ => "not pushed yet",
    };
    let place = text_in(content, "where");
    format!("[the lead asked the person to push] {commits} to {place}: {how}")
}

/// Which of these lines, by how long each is, are the last that fit the budget, at most `last` of them: from where. What
/// doesn't fit is left out from the start.
pub fn last_within<'a>(
    lines: impl DoubleEndedIterator<Item = &'a str> + ExactSizeIterator,
    budget: usize,
    last: Option<usize>,
) -> usize {
    let mut from = lines.len();
    let (mut kept, mut used) = (0, 0);
    for line in lines.rev() {
        let length = js::length(line);
        if last == Some(kept) || used + length > budget {
            break;
        }
        kept += 1;
        used += length + 1;
        from -= 1;
    }
    from
}

/// Which part of the thread to read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Part<'a> {
    pub saying: Saying<'a>,
    /// Only the lines before this one, counting from the first: an earlier part.
    pub before: Option<usize>,
    /// Only items of these kinds.
    pub kinds: Option<&'a [ThreadItemKind]>,
    /// At most this many lines, the last.
    pub last: Option<usize>,
}

/// A part of the thread as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
    /// How many lines came before what is kept; read again with that as `before`, it gives the ones before.
    pub omitted: usize,
}

/// The thread as text, oldest first: its most recent part within the budget. A line longer than the budget comes in parts
/// ([`pieces_of`]), so none of it is out of reach.
pub fn transcript(
    connection: &Connection,
    thread_id: &str,
    budget: usize,
    part: Part<'_>,
) -> Result<Transcript, ReadError> {
    let lines = transcript_lines(connection, thread_id, part.saying)?;
    let wanted = |line: &TranscriptLine| part.kinds.is_none_or(|kinds| kinds.contains(&line.kind));
    let mut pieces: Vec<String> = (lines.iter())
        .filter(|line| wanted(line))
        .flat_map(|line| pieces_of(&line.text, budget))
        .collect();
    pieces.truncate(part.before.unwrap_or(usize::MAX));
    let omitted = last_within(pieces.iter().map(String::as_str), budget, part.last);
    Ok(Transcript {
        text: pieces.split_off(omitted).join("\n"),
        omitted,
    })
}
