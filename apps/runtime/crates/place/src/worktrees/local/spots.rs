//! A task's folders as Local reads them: where each works, and who holds a repository's checkout here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_domain::ChangeTarget;
use althar_kit::files::real_path;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::{Connection, Params, Row};

/// Where a folder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A worktree of Althar's own.
    Worktree,
    /// Local: the person's checkout.
    Checkout,
    /// A folder another tool made, which Althar never moves, rewinds or removes.
    Adopted,
}

/// Where a running task is moving, while something holds the move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Worktree,
    Checkout,
}

impl To {
    /// Its word, as the record has it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worktree => "worktree",
            Self::Checkout => "checkout",
        }
    }

    fn read(word: Option<String>) -> Option<Self> {
        match word.as_deref()? {
            "worktree" => Some(Self::Worktree),
            "checkout" => Some(Self::Checkout),
            _ => None,
        }
    }
}

/// A task's folder in one of its repositories.
#[derive(Clone, Debug)]
pub struct Spot {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub thread_id: String,
    pub binding_id: String,
    /// Its repository, by the name the person knows it by.
    pub name: String,
    pub binding_slug: String,
    pub project_slug: String,
    pub task_slug: String,
    pub title: String,
    pub task_state: String,
    /// Its project was removed: its task is over here, as a settled one is.
    pub removed: bool,
    pub kind: Kind,
    pub state: String,
    pub path: PathBuf,
    pub branch: String,
    /// Whether it has its branch already: a quick task's worktree has none until its lead first changes the repository.
    pub branched: bool,
    pub base_commit: Option<String>,
    pub returns_to: Option<String>,
    pub returned: bool,
    /// The repository's own checkout here.
    pub repository: PathBuf,
    pub base: Option<String>,
    pub change_target: Option<ChangeTarget>,
    /// Where it started from, as git names it: `origin/main`, `upstream/release/0.8.0`.
    pub base_ref: String,
    /// The branch its work goes into (ADR-093); none for the default branch.
    pub toward: Option<String>,
    pub moving_to: Option<To>,
    /// The change it is, by name, where the task has several; none for its first.
    pub change: Option<String>,
}

impl Spot {
    /// Whether its task is over: settled, or its project removed.
    pub fn is_over(&self) -> bool {
        self.removed || matches!(self.task_state.as_str(), "done" | "abandoned")
    }

    /// The person's checkout, taken: the task's still, or given back.
    fn was_checkout(&self) -> bool {
        self.kind == Kind::Checkout && self.state == "ready"
    }

    /// The person's checkout, taken and not given back.
    pub(super) fn holds(&self) -> bool {
        self.was_checkout() && !self.returned
    }

    /// The person's checkout, given back while its task goes on: as its project was removed, or as a move out of it was cut
    /// short.
    pub(super) fn gave_back(&self) -> bool {
        self.was_checkout() && self.returned && !self.is_over()
    }

    /// The branch it goes back to where the one it was on is gone.
    pub(super) fn default_base(&self) -> &str {
        self.base.as_deref().unwrap_or("main")
    }
}

const SPOT: &str = "SELECT w.id, w.project_id, w.task_id, h.id AS thread_id, w.binding_id, b.display_name AS name, b.slug AS binding_slug,
    p.slug AS project_slug, k.slug AS task_slug, k.title, k.state AS task_state, p.archived_at IS NOT NULL AS removed,
    CASE WHEN w.made_by IS NULL THEN w.kind ELSE 'adopted' END AS kind, w.state, w.path, w.branch, w.branched_at IS NOT NULL AS branched,
    w.base_commit, w.returns_to, w.returned_at IS NOT NULL AS returned, l.path AS repository, b.default_base_ref AS base, b.change_target,
    w.base_ref, w.toward, w.moving_to, w.name AS change
  FROM folders w
  JOIN repository_bindings b ON b.id = w.binding_id
  JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = w.device_id
  JOIN tasks k ON k.id = w.task_id
  JOIN projects p ON p.id = w.project_id
  JOIN threads h ON h.task_id = w.task_id AND h.kind = 'task'";

fn read(row: &Row<'_>) -> rusqlite::Result<Spot> {
    let target: Option<String> = row.get("change_target")?;
    let kind: Option<String> = row.get("kind")?;
    let path = |name: &str| row.get::<_, String>(name).map(PathBuf::from);
    Ok(Spot {
        id: row.get("id")?,
        project_id: row.get("project_id")?,
        task_id: row.get("task_id")?,
        thread_id: row.get("thread_id")?,
        binding_id: row.get("binding_id")?,
        name: row.get("name")?,
        binding_slug: row.get("binding_slug")?,
        project_slug: row.get("project_slug")?,
        task_slug: row.get("task_slug")?,
        title: row.get("title")?,
        task_state: row.get("task_state")?,
        removed: row.get("removed")?,
        kind: match kind.as_deref() {
            None => Kind::Worktree,
            Some("checkout") => Kind::Checkout,
            // One Althar doesn't know is none of its own to move.
            Some(_) => Kind::Adopted,
        },
        state: row.get("state")?,
        path: path("path")?,
        branch: row.get("branch")?,
        branched: row.get("branched")?,
        base_commit: row.get("base_commit")?,
        returns_to: row.get("returns_to")?,
        returned: row.get("returned")?,
        repository: path("repository")?,
        base: row.get("base")?,
        change_target: target.and_then(|target| target.parse().ok()),
        base_ref: row.get("base_ref")?,
        toward: row.get("toward")?,
        moving_to: To::read(row.get("moving_to")?),
        change: row.get("change")?,
    })
}

fn found(
    connection: &Connection,
    which: &str,
    params: impl Params,
) -> Result<Vec<Spot>, ReadError> {
    rows(connection, &format!("{SPOT} {which}"), params, read)
}

/// A task's folders here that it writes in, in its project's order of repositories.
pub fn spots_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Spot>, ReadError> {
    found(
        connection,
        "WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
    )
}

/// A folder as it stands now, by its id.
pub fn spot_by_id(connection: &Connection, id: &str) -> Result<Option<Spot>, ReadError> {
    Ok(found(connection, "WHERE w.id = ?1", [id])?.pop())
}

/// Checkouts here that tasks other than `task_id` hold, in any project, a removed one too: taken and not given back,
/// settled or not, oldest first.
pub fn holding(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Spot>, ReadError> {
    found(
        connection,
        "WHERE w.device_id = ?1 AND w.kind = 'checkout' AND w.state = 'ready' AND w.returned_at IS NULL
        AND w.task_id <> ?2 ORDER BY w.created_at, w.rowid",
        [device_id, task_id],
    )
}

/// The tasks here that hold a checkout, taken and not given back.
pub fn tasks_holding(connection: &Connection, device_id: &str) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT task_id FROM folders
        WHERE device_id = ?1 AND kind = 'checkout' AND state = 'ready' AND returned_at IS NULL",
        [device_id],
        |row| row.get(0),
    )
}

/// Checkouts settled tasks still hold, a removed project's tasks too, to give back: as they settle, or whose changes kept
/// them on their task's branch.
pub fn settled_holding(connection: &Connection, device_id: &str) -> Result<Vec<Spot>, ReadError> {
    found(
        connection,
        "WHERE w.device_id = ?1 AND w.kind = 'checkout' AND w.state = 'ready' AND w.returned_at IS NULL
        AND (k.state IN ('done', 'abandoned') OR p.archived_at IS NOT NULL)",
        [device_id],
    )
}

/// The tasks of a project that have its repositories' checkouts here, or are to take them: what removing it stops first.
pub fn local_tasks_in(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT task_id FROM folders
        WHERE project_id = ?1 AND device_id = ?2 AND kind = 'checkout' AND returned_at IS NULL",
        [project_id, device_id],
        |row| row.get(0),
    )
}

/// Whether any task holds a checkout here, or is taking one: what the checkouts are looked at again for.
pub fn checkouts_held(connection: &Connection, device_id: &str) -> Result<bool, ReadError> {
    let one: Option<i64> = first(
        connection,
        "SELECT 1 FROM folders WHERE device_id = ?1 AND kind = 'checkout' AND returned_at IS NULL LIMIT 1",
        [device_id],
        |row| row.get(0),
    )?;
    Ok(one.is_some())
}

/// A task with a move that waits, and where to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveWaiting {
    pub task_id: String,
    pub to: To,
    pub change: Option<String>,
}

/// The tasks here with a move that waits: tried again as their leads finish each turn.
pub fn moves_waiting(
    connection: &Connection,
    device_id: &str,
) -> Result<Vec<MoveWaiting>, ReadError> {
    let found: Vec<(String, Option<String>, Option<String>)> = rows(
        connection,
        "SELECT DISTINCT w.task_id, w.moving_to, w.name AS change FROM folders w JOIN tasks k ON k.id = w.task_id
        WHERE w.device_id = ?1 AND w.moving_to IS NOT NULL AND k.state IN ('open', 'done')",
        [device_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let waits = |(task_id, to, change)| {
        let to = To::read(to)?;
        Some(MoveWaiting {
            task_id,
            to,
            change,
        })
    };
    Ok(found.into_iter().filter_map(waits).collect())
}

/// A checkout as the folder it is, whatever path names it: its device and inode, so the same folder added to two projects,
/// or by a link or in another case, is one checkout; where it really is, where those can't be read. Asks the disk.
pub fn checkout_key(path: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if let Ok(there) = std::fs::metadata(path)
            && there.ino() != 0
        {
            return format!("{}:{}", there.dev(), there.ino());
        }
    }
    let real = real_path(path).or_else(|_| std::path::absolute(path));
    let real = real.unwrap_or_else(|_| path.to_owned());
    real.to_string_lossy().into_owned()
}

/// The keys of several checkouts, each once, in the one order they are all held in.
pub(super) fn keys_of(paths: &[PathBuf]) -> Vec<String> {
    let mut keys: Vec<String> = paths.iter().map(|path| checkout_key(path)).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// The first of `held` that has one of `repositories`' checkouts.
pub(super) fn first_in(held: Vec<Spot>, repositories: &[PathBuf]) -> Option<Spot> {
    let wanted: HashSet<String> = repositories.iter().map(|path| checkout_key(path)).collect();
    let mut known: HashMap<PathBuf, String> = HashMap::new();
    held.into_iter().find(|one| {
        let key = known
            .entry(one.repository.clone())
            .or_insert_with(|| checkout_key(&one.repository));
        wanted.contains(key)
    })
}
