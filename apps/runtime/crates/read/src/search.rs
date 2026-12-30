//! Finding a task by what it was about (packages/runtime/src/workspace/tasks/search.ts; ADR-035), by its row in the store's
//! full-text index: the tasks holding every word typed, each as the start of a word, best first by bm25 with the title
//! counting most, recent first among equals; in one project, or in every one still in the window.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use althar_kit::js::{date_parse, is_space, trim};
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{FoundPart, FoundTask, FoundTasks, TaskPhase};
use regex::Regex;
use rusqlite::{Connection, Row, params_from_iter};
use unicode_normalization::UnicodeNormalization;

use crate::Reading;

/// The most words a search reads.
const WORDS: usize = 12;

/// Marks around a matched word, in what the index hands back; characters nobody types.
const OPEN: char = '\u{2}';
const CLOSE: char = '\u{3}';

/// How long a draft with no plan yet stays off the board (`DRAFTING_MS`, needsYou.ts).
const DRAFTING_MS: i64 = 5 * 60_000;

/// What isn't a letter or a digit, and what a letter carries: classes the regular expressions name, not Rust's own, which
/// take in more.
static WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{L}\p{N}]"));
static BETWEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^\p{L}\p{N}]+"));
static MARKS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\p{M}"));

pub(crate) fn pattern(text: &str) -> Regex {
    Regex::new(text).unwrap_or_else(|error| panic!("a pattern here that doesn't compile: {error}"))
}

/// What a person typed, as the index reads it: each word as the start of a word, every one of them needed. Each is quoted,
/// so nothing typed is read as the index's own syntax; a word with no letter or digit in it finds nothing and is left out.
/// None where nothing is left.
pub(crate) fn match_of(text: &str) -> Option<String> {
    let words = text.split(is_space).filter(|word| WORD.is_match(word));
    let quoted = |word: &str| format!("\"{}\"*", word.replace('"', "\"\""));
    let words: Vec<String> = words.take(WORDS).map(quoted).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Words as the index splits them: letters and digits, lower case, accents set aside.
fn tokens_of(text: &str) -> Vec<String> {
    let bare: String = text.nfd().collect();
    let bare = MARKS.replace_all(&bare, "").to_lowercase();
    let words = BETWEEN.split(&bare).filter(|word| !word.is_empty());
    words.map(ToOwned::to_owned).collect()
}

/// Whether a title holds every word typed, each as the start of one of its words.
fn in_title(text: &str, title: &str) -> bool {
    let words = tokens_of(title);
    let typed = tokens_of(text);
    typed
        .iter()
        .all(|typed| words.iter().any(|word| word.starts_with(&**typed)))
}

/// What the index marked, as parts: what matched is `hit`.
fn parts_of(marked: &str) -> Vec<FoundPart> {
    let part = |text: String, hit| FoundPart {
        text,
        hit,
        extra: Default::default(),
    };
    let mut pieces = marked.split(OPEN);
    let mut parts = vec![part(pieces.next().unwrap_or_default().to_owned(), false)];
    for piece in pieces {
        let (hit, rest) = piece.split_once(CLOSE).unwrap_or((piece, ""));
        parts.push(part(hit.to_owned(), true));
        parts.push(part(rest.replace(CLOSE, ""), false));
    }
    parts.retain(|part| !part.text.is_empty());
    parts
}

/// `replace(/\D/g, '')`.
fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// A task found: what is shown of it, where it stands, and what of it the index marked.
struct Found {
    row_id: i64,
    thread_id: String,
    task_id: String,
    project_id: String,
    title: String,
    slug: String,
    changed_at: String,
    standing: Standing,
    pull_request: Option<String>,
    /// What was asked, what was reported, its links, its files: the order a person reads what matched by.
    marked: [Option<String>; 4],
}

/// What tasks' phases are worked out as of: the moment, and the tasks an agent is at a turn on.
pub(crate) struct AsOf {
    now: i64,
    working: HashSet<String>,
}

impl AsOf {
    pub fn read(reading: &Reading) -> Self {
        let sessions = reading.minding.now().sessions().into_iter();
        Self {
            now: reading.clock.now_millis(),
            working: sessions
                .filter(|on| on.in_turn)
                .map(|on| on.agent.task_id)
                .collect(),
        }
    }
}

/// What a found task's phase is worked out from (`phaseRead`).
pub(crate) struct Standing {
    pub state: String,
    created_at: String,
    kept: bool,
    made_in_turn: bool,
    made_in_open_turn: bool,
    plan_state: Option<String>,
    starts: bool,
    waiting: i64,
    drafted: i64,
    run_state: Option<String>,
    held: i64,
}

impl Standing {
    pub fn read(row: &Row<'_>, from: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            state: row.get(from)?,
            created_at: row.get(from + 1)?,
            kept: row.get::<_, Option<String>>(from + 2)?.is_some(),
            made_in_turn: row.get(from + 3)?,
            made_in_open_turn: row.get(from + 4)?,
            plan_state: row.get(from + 5)?,
            starts: row.get::<_, Option<String>>(from + 6)?.is_some(),
            waiting: row.get(from + 7)?,
            drafted: row.get(from + 8)?,
            run_state: row.get(from + 9)?,
            held: row.get(from + 10)?,
        })
    }

    /// Where it stands, as its card's phase is worked out, from the store alone (`phaseOf`): what git would add isn't read
    /// for a search.
    pub fn phase(&self, task_id: &str, at: &AsOf) -> TaskPhase {
        let phase = self.ready_or_not(task_id, at);
        // Finished and kept for later by the person, as its card says.
        if phase == TaskPhase::Ready && self.kept {
            return TaskPhase::Kept;
        }
        phase
    }

    fn ready_or_not(&self, task_id: &str, at: &AsOf) -> TaskPhase {
        if self.state == "abandoned" {
            return TaskPhase::Settled;
        }
        if self.plan_state.as_deref() == Some("proposed") {
            return if self.starts {
                TaskPhase::Planned
            } else {
                TaskPhase::Held
            };
        }
        if self.waiting > 0 {
            return TaskPhase::Waiting;
        }
        if at.working.contains(task_id) {
            return TaskPhase::Running;
        }
        // Drafted with no plan yet, within its moment and not after the turn that made it ended: off the board, as its card is.
        let drafting = date_parse(&self.created_at).is_some_and(|made| at.now - made < DRAFTING_MS);
        if self.state == "draft"
            && self.run_state.is_none()
            && drafting
            && (self.made_in_open_turn || !self.made_in_turn)
        {
            return TaskPhase::Drafting;
        }
        // A review has no run: drafted, it is the person's to post, as its card says.
        if self.drafted > 0 && self.state == "open" {
            return TaskPhase::Ready;
        }
        match self.run_state.as_deref() {
            _ if self.state == "done" => TaskPhase::Settled,
            Some("succeeded") => TaskPhase::Ready,
            Some(state) if state != "running" => TaskPhase::Stopped,
            // Held for a reset, it carries on on its own.
            _ if self.held > 0 => TaskPhase::Running,
            _ => TaskPhase::Stopped,
        }
    }
}

/// What `sql/foundTasks.sql` reads of a task `k` beside it.
pub(crate) const PHASE_JOINS: &str = "LEFT JOIN threads ch ON ch.id = (SELECT h.id FROM threads h WHERE h.project_id = k.project_id AND h.kind = 'coordinator' LIMIT 1)
        LEFT JOIN task_plans p ON p.id = (SELECT id FROM task_plans WHERE task_id = k.id AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1)
        LEFT JOIN runs n ON n.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1)";

/// The tasks still in the window: the rest of a search is read only for those shown.
const LIVE: &str = "JOIN tasks k ON k.id = r.task_id JOIN projects o ON o.id = k.project_id AND o.archived_at IS NULL";
const RECENCY: &str = "max(r.changed_at, coalesce(k.settled_at, ''))";

/// The tasks that hold what was typed, best first; with nothing typed, the most recently changed.
pub fn tasks(
    connection: &Connection,
    reading: &Reading,
    text: &str,
    project_id: Option<&str>,
    limit: Option<i64>,
) -> Result<FoundTasks, ReadError> {
    let limit = limit.unwrap_or(20).clamp(1, 50);
    let typed = match_of(text);
    let ranked = match &typed {
        None if !trim(text).is_empty() => Vec::new(),
        None => most_recent(connection, project_id, limit)?,
        Some(typed) => best(connection, typed, project_id, limit)?,
    };
    let mut found = read(connection, typed.as_deref(), &ranked)?;
    let at = AsOf::read(reading);
    let found = ranked.iter().filter_map(|id| found.remove(id));
    Ok(FoundTasks {
        tasks: found.map(|task| shown(text, task, &at)).collect(),
        extra: Default::default(),
    })
}

fn most_recent(
    connection: &Connection,
    project_id: Option<&str>,
    limit: i64,
) -> Result<Vec<i64>, ReadError> {
    let sql = format!(
        "SELECT r.id FROM task_search_rows r {LIVE} WHERE (?1 IS NULL OR r.project_id = ?1) ORDER BY {RECENCY} DESC, r.id DESC LIMIT ?2"
    );
    rows(connection, &sql, (project_id, limit), |row| row.get(0))
}

fn best(
    connection: &Connection,
    typed: &str,
    project_id: Option<&str>,
    limit: i64,
) -> Result<Vec<i64>, ReadError> {
    // Each column's weight in the ranking, in the index's order: title, asked, summaries, refs, files.
    let sql = format!(
        "WITH hits AS (
            SELECT r.id, {RECENCY} AS changed_at,
              bm25(task_search, 10, 4, 3, 6, 2) AS score
            FROM task_search s JOIN task_search_rows r ON r.id = s.rowid {LIVE}
            WHERE task_search MATCH ?1 AND (?2 IS NULL OR r.project_id = ?2))
          -- How good each is beside the best, in tenths: equals, the most recently changed first.
          SELECT id FROM hits ORDER BY coalesce(round(score / nullif(min(score) OVER (), 0), 1), 1) DESC, changed_at DESC, id DESC
          LIMIT ?3"
    );
    let params = (typed, project_id, limit);
    rows(connection, &sql, params, |row| row.get(0))
}

/// Where each of these stands, read as its card does; its latest pull request; and what matched, marked.
fn read(
    connection: &Connection,
    typed: Option<&str>,
    ids: &[i64],
) -> Result<HashMap<i64, Found>, ReadError> {
    let marked = |column: usize| match typed {
        None => "NULL".to_owned(),
        // Where the index cut a column short, as the window shows it.
        Some(_) => format!("snippet(task_search, {column}, '\u{2}', '\u{3}', '\u{2026}', 12)"),
    };
    let from = match typed {
        None => "task_search_rows r".to_owned(),
        Some(_) => "task_search s JOIN task_search_rows r ON r.id = s.rowid".to_owned(),
    };
    let whose = match typed {
        None => "r.id IN (SELECT value FROM json_each(?1))",
        Some(_) => "s.rowid IN (SELECT value FROM json_each(?1)) AND task_search MATCH ?2",
    };
    let sql = format!(
        "SELECT r.id AS row_id, t.id AS thread_id, k.id AS task_id, k.project_id, k.title, k.slug, {RECENCY} AS changed_at,
          (SELECT l.key FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change' ORDER BY l.created_at DESC, l.rowid DESC LIMIT 1)
            AS pull_request,
          {} AS asked, {} AS summaries, {} AS refs, {} AS files,
        {}
        FROM {from}
        {LIVE}
        JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        {PHASE_JOINS}
        WHERE {whose}",
        marked(1),
        marked(2),
        marked(3),
        marked(4),
        include_str!("sql/foundTasks.sql"),
    );
    let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
    let ids = format!("[{}]", ids.join(","));
    let params = std::iter::once(ids.as_str()).chain(typed);
    let found = rows(connection, &sql, params_from_iter(params), |row| {
        Ok(Found {
            row_id: row.get(0)?,
            thread_id: row.get(1)?,
            task_id: row.get(2)?,
            project_id: row.get(3)?,
            title: row.get(4)?,
            slug: row.get(5)?,
            changed_at: row.get(6)?,
            pull_request: row.get(7)?,
            marked: [row.get(8)?, row.get(9)?, row.get(10)?, row.get(11)?],
            standing: Standing::read(row, 12)?,
        })
    })?;
    Ok(found.into_iter().map(|one| (one.row_id, one)).collect())
}

/// A found task as a search shows it, and what matched beside its title.
fn shown(typed: &str, task: Found, at: &AsOf) -> FoundTask {
    // Not where its title holds every word typed already: its branch, named after it, would only say it again.
    let matched = Some(())
        .filter(|()| !in_title(typed, &task.title))
        .and_then(|()| matched(&task.marked, task.pull_request.as_deref()));
    FoundTask {
        phase: task.standing.phase(&task.task_id, at),
        state: task.standing.state,
        task_id: task.task_id,
        thread_id: task.thread_id,
        project_id: task.project_id,
        title: task.title,
        slug: task.slug,
        pull_request: task.pull_request,
        changed_at: task.changed_at,
        matched,
        extra: Default::default(),
    }
}

/// The first of what was asked, what was reported, its links and its files that something matched in, as parts; none where
/// all that matched is the number of the pull request it shows.
fn matched(marked: &[Option<String>; 4], pull_request: Option<&str>) -> Option<Vec<FoundPart>> {
    let first = marked.iter().flatten().find(|one| one.contains(OPEN))?;
    let parts = parts_of(first);
    let said_already = pull_request.map(digits).is_some_and(|number| {
        let mut hits = parts.iter().filter(|part| part.hit);
        marked[2].as_ref() == Some(first) && hits.all(|part| digits(&part.text) == number)
    });
    (!said_already).then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_read_as_the_index_reads_it() {
        assert_eq!(match_of("  --  ").as_deref(), None);
        assert_eq!(
            match_of("Fix\u{a0}\"it\" - é").as_deref(),
            Some("\"Fix\"* \"\"\"it\"\"\"* \"é\"*")
        );
        assert_eq!(match_of(&"a ".repeat(20)).map(|all| all.len()), Some(59));
    }

    #[test]
    fn a_title_holds_words_whatever_their_case_and_accents() {
        assert!(in_title("cafe MENU", "The Café's menus"));
        assert!(!in_title("cafe bar", "The Café's menus"));
        assert!(in_title("", "anything"));
    }

    #[test]
    fn marks_are_parts() {
        let parts = |marked: &str| {
            let parts = parts_of(marked).into_iter();
            parts.map(|part| (part.text, part.hit)).collect::<Vec<_>>()
        };
        let text = |text: &str, hit| (text.to_owned(), hit);
        assert_eq!(
            parts("a \u{2}b\u{3} c\u{2}d\u{3}"),
            [
                text("a ", false),
                text("b", true),
                text(" c", false),
                text("d", true)
            ]
        );
        assert_eq!(parts("\u{2}b"), [text("b", true)]);
    }
}
