//! What the reviews of a task found, each placed in the task's change as it stands now
//! (packages/runtime/src/workspace/worktrees/taskFindings.ts). A reviewer reads a snapshot of the worktree
//! ([`super::review_copy`]), and names a file and a line as it read them; the lead's fixes since move what's above that
//! line, or change the line itself. So each finding's line is carried from the snapshot its review read to the worktree
//! now, through the hunks git gives between the two: the Changes view shows it under the line it means, and says when that
//! line changed since.
//!
//! Read from the store ([`findings_rows`]) and git ([`placed`]) when asked for, never kept.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_git::Git;
use althar_kit::js::{patterns, trim};
use althar_rt_store::reads::{ReadError, first, rows};
use althar_rules::paths::Paths;
use althar_wire::generated::{
    ReviewSeverity, TaskFinding, TaskFindingAt, TaskFindingState, TaskFindings,
};
use althar_wire::wire::Float;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::hunks::{Carried, Hunk, carried_line, hunks_of};
use super::on_disk;
use super::review_copy::review_copy_of;

patterns! {
    /// A line a reviewer wrote into the file's name: `src/a.ts:42`.
    NAMED = new(r"^(.*):(\d+)$");
    COMMIT = new(r"^[0-9a-f]{7,64}$");
}

/// A worktree of the task's, as the Changes view names its files, with what it changed from its base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindingsWorktree {
    pub slug: String,
    pub path: PathBuf,
    pub folder_id: String,
    /// The paths the task changed there, as the Changes view lists them.
    pub changed: HashSet<String>,
}

/// A finding as the record has it.
struct FindingRow {
    id: String,
    round: f64,
    attempt_id: String,
    severity: String,
    title: Option<String>,
    claim: String,
    location: String,
    state: String,
    response: Option<String>,
    fixed_by: Option<Value>,
}

/// What a run's reviews found, and the commit each review was given of each folder it read.
#[derive(Default)]
pub struct FindingsRows {
    rows: Vec<FindingRow>,
    snapshots: HashMap<(String, String), String>,
    /// The review asked about.
    review: Option<String>,
}

/// The review a report in the task's thread is of, by its attempt: as the report names it; or, for one from before reports
/// did, the review whose findings were the last kept by the time it was said. None for no review.
fn review_of(
    connection: &Connection,
    task_id: &str,
    item_id: &str,
) -> Result<Option<String>, ReadError> {
    let item = first(
        connection,
        "SELECT json_extract(i.content, '$.attemptId') AS attempt_id, i.created_at FROM thread_items i JOIN threads t ON t.id = i.thread_id
      WHERE i.id = ?1 AND t.task_id = ?2 AND i.kind = 'step_result'",
        [item_id, task_id],
        |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?)),
    )?;
    let Some((attempt_id, created_at)) = item else {
        return Ok(None);
    };
    if attempt_id.is_some() {
        return Ok(attempt_id);
    }
    first(
        connection,
        "SELECT f.review_attempt_id AS attempt_id FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id
      JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
      WHERE r.task_id = ?1 AND f.created_at <= ?2 ORDER BY f.created_at DESC, f.rowid DESC LIMIT 1",
        [task_id, &created_at],
        |row| row.get(0),
    )
}

/// One of the contract's words, as the record keeps it.
fn word<T: DeserializeOwned>(what: &str, word: String) -> Result<T, ReadError> {
    serde_json::from_value(Value::from(word)).map_err(|error| ReadError::unreadable(what, error))
}

/// What the reviews of one of a task's runs found: the run of the review whose report is `review`, a thread item; without
/// it, the latest run that found anything.
pub fn findings_rows(
    connection: &Connection,
    task_id: &str,
    review: Option<&str>,
) -> Result<FindingsRows, ReadError> {
    let asked = match review {
        Some(item) => review_of(connection, task_id, item)?,
        None => None,
    };
    // The run asked about, by its review; else the latest that found anything.
    let (sql, of) = match &asked {
        Some(attempt) => (
            "SELECT e.run_id AS id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            WHERE a.id = ?1",
            attempt.as_str(),
        ),
        None => (
            "SELECT r.id FROM runs r WHERE r.task_id = ?1 AND EXISTS (
              SELECT 1 FROM findings g JOIN node_attempts b ON b.id = g.review_attempt_id JOIN nodes m ON m.id = b.node_id
              JOIN workflow_executions x ON x.id = m.execution_id WHERE x.run_id = r.id)
            ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1",
            task_id,
        ),
    };
    let Some(ran) = first(connection, sql, [of], |row| row.get::<_, String>(0))? else {
        return Ok(FindingsRows::default());
    };
    let found = rows(
        connection,
        "SELECT f.id, n.iteration AS round, a.id AS attempt_id, f.severity, f.title, f.claim, f.location, f.state, f.response,
        (SELECT r.payload FROM record_events r
          WHERE r.aggregate_type = 'finding' AND r.aggregate_id = f.id AND r.type = 'finding.fixed' ORDER BY r.sequence DESC LIMIT 1) AS fixed_by
      FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id
      WHERE f.state <> 'dismissed' AND e.run_id = ?1
      ORDER BY n.iteration, f.created_at, f.rowid",
        [&ran],
        |row| {
            let fixed: Option<String> = row.get(9)?;
            Ok(FindingRow {
                id: row.get(0)?,
                round: row.get(1)?,
                attempt_id: row.get(2)?,
                severity: row.get(3)?,
                title: row.get(4)?,
                claim: row.get(5)?,
                location: row.get(6)?,
                state: row.get(7)?,
                response: row.get(8)?,
                fixed_by: fixed.and_then(|fixed| serde_json::from_str(&fixed).ok()),
            })
        },
    )?;
    if found.is_empty() {
        return Ok(FindingsRows {
            review: asked,
            ..FindingsRows::default()
        });
    }
    // What each review read in each repository: the first snapshot it was given.
    let taken = rows(
        connection,
        "SELECT s.node_attempt_id, s.folder_id, s.commit_sha FROM folder_snapshots s
      JOIN node_attempts a ON a.id = s.node_attempt_id JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ?1 ORDER BY s.taken_at",
        [&ran],
        |row| {
            let commit: Option<String> = row.get(2)?;
            Ok(((row.get(0)?, row.get(1)?), commit))
        },
    )?;
    let mut snapshots: HashMap<(String, String), Option<String>> = HashMap::new();
    for (of, commit) in taken {
        snapshots.entry(of).or_insert(commit);
    }
    let given = snapshots.into_iter();
    Ok(FindingsRows {
        rows: found,
        snapshots: given
            .filter_map(|(of, commit)| Some((of, commit?)))
            .collect(),
        review: asked,
    })
}

/// Where a finding said it was, as the reviewer kept it; anything unreadable as nowhere.
fn location_of(location: &str) -> (Option<String>, Option<i64>) {
    let Ok(read) = serde_json::from_str::<Value>(location) else {
        return (None, None);
    };
    let file = read["file"].as_str().map(trim);
    let mut file = file.filter(|file| !file.is_empty()).map(str::to_owned);
    let line = read["line"].as_f64().filter(|line| line.fract() == 0.0);
    let mut line = line.filter(|line| *line > 0.0).map(|line| line as i64);
    if let Some([_, Some(named), Some(at)]) = file.as_deref().and_then(|file| NAMED.exec(file)) {
        line = line.or_else(|| at.parse().ok());
        file = Some(named.to_owned());
    }
    (file, line)
}

/// How this system reads a path; every one asked about here is whole, so none is read from a working folder.
fn paths_here() -> Paths {
    if cfg!(windows) {
        Paths::windows("C:\\", Vec::new())
    } else {
        Paths::posix("/")
    }
}

/// Which worktree a reviewer's path is in, and where within it: as named from the repository's root; under its slug, for a
/// task of several; or whole, inside the review's copy of a worktree or the worktree itself. `there` says whether a path
/// is.
pub fn place_in(
    worktrees: &[(&str, &Path)],
    file: &str,
    there: impl Fn(&Path) -> bool,
) -> Option<(usize, String)> {
    let paths = paths_here();
    if paths.is_absolute(file) {
        let inside = |root: &Path| {
            let within = paths.relative(&root.to_string_lossy(), file);
            let inside =
                !within.is_empty() && !within.starts_with("..") && !paths.is_absolute(&within);
            inside.then(|| within.replace('\\', "/"))
        };
        return worktrees.iter().enumerate().find_map(|(at, (_, path))| {
            let found = inside(&review_copy_of(path)).or_else(|| inside(path))?;
            Some((at, found))
        });
    }
    let path = file.strip_prefix("./").unwrap_or(file);
    if path.is_empty() || path.split('/').any(|part| part == "..") {
        return None;
    }
    if worktrees.len() > 1
        && let Some((slug, inside)) = path.split_once('/')
        && !slug.is_empty()
        && let Some(named) = worktrees.iter().position(|(own, _)| *own == slug)
    {
        return Some((named, inside.to_owned()));
    }
    let found = worktrees
        .iter()
        .position(|(_, root)| there(&root.join(path)));
    found.map(|at| (at, path.to_owned()))
}

/// Each worktree's files as they are now, and what changed in each since a snapshot: one look at each, however many
/// findings name it.
struct Now<'a> {
    git: &'a Git,
    trees: HashMap<PathBuf, Option<String>>,
    changes: HashMap<(PathBuf, String, String), Option<Vec<Hunk>>>,
}

impl Now<'_> {
    /// A worktree's files as they are, new ones nobody has added yet among them, as its review's snapshot was taken.
    async fn tree(&mut self, worktree: &Path) -> Option<String> {
        if let Some(kept) = self.trees.get(worktree) {
            return kept.clone();
        }
        let tree = self.git.tree_of(worktree).await.ok();
        self.trees.insert(worktree.to_owned(), tree.clone());
        tree
    }

    /// Where a line of a file as a review read it is now.
    async fn carried(
        &mut self,
        worktree: &Path,
        snapshot: Option<&String>,
        path: &str,
        line: Option<i64>,
    ) -> (Option<i64>, bool) {
        let Some(snapshot) = snapshot else {
            return (line, false);
        };
        let Some(now) = self.tree(worktree).await else {
            return (line, false);
        };
        let key = (worktree.to_owned(), snapshot.clone(), path.to_owned());
        if !self.changes.contains_key(&key) {
            let args = [
                "--literal-pathspecs",
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "-U0",
                snapshot,
                &now,
                "--",
                path,
            ];
            // A snapshot git has since let go of: the line as the reviewer read it.
            let said = self.git.exactly(worktree, args).await;
            let hunks = said.ok().map(|diff| hunks_of(&diff));
            self.changes.insert(key.clone(), hunks);
        }
        match (line, self.changes.get(&key)) {
            (Some(line), Some(Some(hunks))) => {
                let Carried { line, changed } = carried_line(hunks, line);
                (Some(line), changed)
            }
            _ => (line, false),
        }
    }
}

/// What the reviews found, each where it is in the change now, and what became of it.
pub async fn placed(
    git: &Git,
    of: FindingsRows,
    worktrees: &[FindingsWorktree],
) -> Result<TaskFindings, ReadError> {
    let mut now = Now {
        git,
        trees: HashMap::new(),
        changes: HashMap::new(),
    };
    let mut findings = Vec::new();
    for row in of.rows {
        let (file, line) = location_of(&row.location);
        let places: Vec<(String, PathBuf)> = worktrees
            .iter()
            .map(|worktree| (worktree.slug.clone(), worktree.path.clone()))
            .collect();
        let named = file.clone();
        // Where it names, where a file is there now.
        let found = on_disk(move || {
            let of: Vec<(&str, &Path)> = places
                .iter()
                .map(|(slug, path)| (slug.as_str(), path.as_path()))
                .collect();
            let (at, inside) = place_in(&of, &named?, Path::exists)?;
            let (_, root) = places.get(at)?;
            root.join(&inside).exists().then_some((at, inside))
        });
        let mut at = None;
        if let Some((index, inside)) = found.await.flatten()
            && let Some(worktree) = worktrees.get(index)
        {
            let given = (row.attempt_id.clone(), worktree.folder_id.clone());
            let snapshot = of.snapshots.get(&given);
            let (line, changed) = now.carried(&worktree.path, snapshot, &inside, line).await;
            let untouched = !worktree.changed.contains(&inside);
            at = Some(TaskFindingAt {
                path: match worktrees.len() {
                    1 => inside,
                    _ => format!("{}/{inside}", worktree.slug),
                },
                line: line.map(|line| Float(line as f64)),
                changed,
                untouched,
                extra: Default::default(),
            });
        }
        // The commit a lead named, as a commit's name; anything else names nothing.
        let fixed = row
            .fixed_by
            .as_ref()
            .and_then(|fixed| fixed["commit"].as_str());
        let commit = fixed.filter(|named| COMMIT.test(named)).map(str::to_owned);
        let severity: ReviewSeverity = word("a finding's severity", row.severity)?;
        let state: TaskFindingState = word("a finding's state", row.state)?;
        findings.push(TaskFinding {
            id: row.id,
            review: row.attempt_id,
            round: Float(row.round),
            severity,
            title: row.title,
            claim: row.claim,
            file,
            line: line.map(|line| Float(line as f64)),
            at,
            commit: commit.filter(|_| state == TaskFindingState::Fixed),
            state,
            reason: row.response,
            extra: Default::default(),
        });
    }
    Ok(TaskFindings {
        findings,
        review: of.review,
        extra: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(file: &str) -> Option<(usize, String)> {
        let of = [
            ("web", Path::new("/w/task/web")),
            ("api", Path::new("/w/task/api")),
        ];
        place_in(&of, file, |path| path == Path::new("/w/task/api/only.ts"))
    }

    fn at(index: usize, inside: &str) -> Option<(usize, String)> {
        Some((index, inside.to_owned()))
    }

    #[test]
    fn a_path_is_in_the_repository_its_slug_names() {
        assert_eq!(placed("api/src/a.ts"), at(1, "src/a.ts"));
        assert_eq!(placed("./web/b.ts"), at(0, "b.ts"));
        assert_eq!(placed("only.ts"), at(1, "only.ts"));
        assert_eq!(placed("other/only.ts"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_whole_path_is_in_the_reviews_copy_or_the_worktree() {
        let copy = review_copy_of(Path::new("/w/task/api")).join("src/a.ts");
        assert_eq!(placed(&copy.to_string_lossy()), at(1, "src/a.ts"));
        assert_eq!(placed("/w/task/web/b.ts"), at(0, "b.ts"));
    }

    #[test]
    fn a_path_that_climbs_out_or_is_elsewhere_is_nowhere() {
        for file in [
            "../secrets",
            "web/../../secrets",
            "/etc/passwd",
            "",
            "./",
            "/w/task/web",
        ] {
            assert_eq!(placed(file), None, "{file}");
        }
    }

    #[test]
    fn a_line_written_into_the_name_is_read_from_it() {
        let read = |location: &str| {
            let (file, line) = location_of(location);
            (file.unwrap_or_default(), line)
        };
        let named = |file: &str, line| (file.to_owned(), line);
        assert_eq!(read(r#"{"file":" a.ts:42 "}"#), named("a.ts", Some(42)));
        assert_eq!(
            read(r#"{"file":"a.ts:42","line":7}"#),
            named("a.ts", Some(7))
        );
        assert_eq!(read(r#"{"file":"a.ts","line":0}"#), named("a.ts", None));
        assert_eq!(read(r#"{"file":"  ","line":3}"#), named("", Some(3)));
        for nowhere in ["", "7", "[]", "{", r#"{"file":3,"line":"4"}"#] {
            assert_eq!(read(nowhere), named("", None), "{nowhere}");
        }
    }
}
