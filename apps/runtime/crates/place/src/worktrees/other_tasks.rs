//! What a lead (or a reviewer) sees of the project's other tasks' work (packages/runtime/src/workspace/worktrees/
//! otherTasks.ts): each one's change against where its branch started, read from git when asked and never kept, as the
//! Changes view reads it. Read-only, and read by the runtime on the lead's behalf, so the lead's sandbox needn't reach
//! another task's folder. Its worktree, or for a Local task the person's checkout while the task holds it, is read as it
//! stands, what isn't committed included, without touching it (`untouched`): on a copy of its index, with git's optional
//! locks off, so the lead working there sees no index written and no lock taken. A task whose folder is gone, or a Local
//! one whose checkout is on another branch now, is read from its branch's commits alone.
//!
//! `other_tasks_words` says it to the lead.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use althar_git::Git;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::ChangedFile;
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use rusqlite::Connection;

use super::diffs::{base_of, changed_between, changed_files};

/// How many of a task's repositories are read at once.
const AT_ONCE: usize = 4;

/// A task's place in one of its repositories here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub slug: String,
    pub name: String,
    pub path: PathBuf,
    pub branch: String,
    pub base_ref: Option<String>,
    pub base_commit: Option<String>,
    /// The branch its work goes into, where it isn't the default (ADR-093).
    pub toward: Option<String>,
    pub branched: bool,
    /// Whether it is a Local task's, in the person's own checkout, rather than a worktree of its own.
    pub local: bool,
    /// Whether the folder's record says it is ready, and removed.
    pub ready: bool,
    pub cleaned: bool,
    /// Whether a Local task gave its checkout back.
    pub returned: bool,
    /// The repository's own checkout here, where its branches are.
    pub root: Option<PathBuf>,
}

/// Why a task's branch was read rather than its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromBranch {
    /// Its folder is gone.
    Gone,
    /// It works Local, and the checkout isn't on its branch.
    Away,
}

/// Why there was nothing to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nothing {
    Unbranched,
    Unstarted,
}

/// How a task's change in a repository was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadFrom {
    /// Its folder as it stands.
    Folder { local: bool },
    /// Its branch's commits alone.
    Branch(FromBranch),
    /// Nothing yet.
    Nothing(Nothing),
}

/// What a task changed in one of its repositories, as another task's lead reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct RepositoryChange {
    /// Its place here, with the ref its branch started from, such as origin/release/0.8.0, and the branch its work goes
    /// into, none for the default.
    pub place: Place,
    pub from: ReadFrom,
    /// The folder git read it in: its own, or the repository's where its own is gone; none where nothing was read.
    pub read_in: Option<PathBuf>,
    pub base: Option<String>,
    /// The branch's commit read, where its commits alone were.
    pub head: Option<String>,
    pub files: Vec<ChangedFile>,
}

/// A task's change across its repositories here, each file's path as the lead names it: under its repository's slug, in a
/// task of several.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskChange {
    pub repositories: Vec<RepositoryChange>,
    pub several: bool,
}

/// A task's places on this computer.
pub fn places_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Place>, ReadError> {
    let places = rows(
        connection,
        "SELECT b.slug, b.display_name, w.path, w.branch, w.base_ref, w.base_commit, w.toward, w.branched_at IS NOT NULL,
        w.kind, w.state, w.returned_at IS NOT NULL, l.path
      FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
      WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            let state: String = row.get(9)?;
            Ok(Place {
                slug: row.get(0)?,
                name: row.get(1)?,
                path: row.get::<_, String>(2)?.into(),
                branch: row.get(3)?,
                base_ref: row.get(4)?,
                base_commit: row.get(5)?,
                toward: row.get(6)?,
                branched: row.get(7)?,
                local: row.get::<_, Option<String>>(8)?.as_deref() == Some("checkout"),
                ready: state == "ready",
                cleaned: state == "cleaned",
                returned: row.get(10)?,
                root: row.get::<_, Option<String>>(11)?.map(PathBuf::from),
            })
        },
    )?;
    Ok(places)
}

impl RepositoryChange {
    fn nothing(place: &Place, why: Nothing) -> Self {
        Self {
            place: place.clone(),
            from: ReadFrom::Nothing(why),
            read_in: None,
            base: None,
            head: None,
            files: Vec::new(),
        }
    }
}

/// What a task changed in its folder as it stands.
async fn in_folder(git: Git, place: &Place, started: &str) -> Result<RepositoryChange, ReadError> {
    let base = base_of(&git, &place.path, place.base_ref.as_deref(), started).await;
    let files = changed_files(&git, &place.path, &base).await?;
    Ok(RepositoryChange {
        place: place.clone(),
        from: ReadFrom::Folder { local: place.local },
        read_in: Some(place.path.clone()),
        base: Some(base),
        head: None,
        files,
    })
}

/// What a task's branch has, as committed.
async fn on_branch(
    git: Git,
    place: &Place,
    (repository, why): (&Path, FromBranch),
    started: &str,
) -> Result<RepositoryChange, ReadError> {
    let branch = format!("refs/heads/{}", place.branch);
    let Ok(head) = git.commit_of(repository, &branch).await else {
        return Ok(RepositoryChange::nothing(place, Nothing::Unbranched));
    };
    let met = match &place.base_ref {
        Some(base) => git.git(repository, ["merge-base", base, &head]).await.ok(),
        None => None,
    };
    let base = met.unwrap_or_else(|| started.to_owned());
    let files = changed_between(&git, repository, &base, &head).await?;
    Ok(RepositoryChange {
        place: place.clone(),
        from: ReadFrom::Branch(why),
        read_in: Some(repository.to_owned()),
        base: Some(base),
        head: Some(head),
        files,
    })
}

/// What a task changed in one repository: from its folder as it stands where it is there and its own, else from its
/// branch.
async fn change_in(git: &Git, place: &Place) -> Result<RepositoryChange, ReadError> {
    let nothing = |why| Ok(RepositoryChange::nothing(place, why));
    let Some(started) = &place.base_commit else {
        return nothing(Nothing::Unstarted);
    };
    // A Local task's checkout is its only while it holds it, and on its branch: the person may have switched it since.
    let here = place.path.exists() && !place.cleaned;
    let held = !place.local || (place.ready && !place.returned);
    if here
        && held
        && (!place.local || git.current_branch(&place.path).await.as_ref() == Some(&place.branch))
    {
        let read = |git| in_folder(git, place, started);
        return git.untouched(&place.path, read).await?;
    }
    if !place.branched {
        return nothing(Nothing::Unbranched);
    }
    // Worktrees share their repository, so the branch is there whichever folder git reads it from.
    let (repository, why) = if here {
        (Some(&place.path), FromBranch::Away)
    } else {
        (place.root.as_ref(), FromBranch::Gone)
    };
    let Some(repository) = repository.filter(|repository| repository.exists()) else {
        return nothing(if place.local {
            Nothing::Unstarted
        } else {
            Nothing::Unbranched
        });
    };
    let read = |git| on_branch(git, place, (repository, why), started);
    git.untouched(repository, read).await?
}

/// A task's change here, in each of its repositories, uncommitted work included where its folder is read.
pub async fn change_of(git: &Git, places: &[Place]) -> Result<TaskChange, ReadError> {
    // Each begun apart from the walk of them, so whoever waits for it may move between threads.
    let reading: Vec<_> = places.iter().map(|place| change_in(git, place)).collect();
    let repositories = stream::iter(reading)
        .buffered(AT_ONCE)
        .try_collect()
        .await?;
    Ok(TaskChange {
        repositories,
        several: places.len() > 1,
    })
}

/// A file's path as the lead names it: under its repository's slug, in a task of several.
pub fn shown_path(change: &TaskChange, repository: &RepositoryChange, path: &str) -> String {
    if change.several {
        format!("{}/{path}", repository.place.slug)
    } else {
        path.to_owned()
    }
}

/// The paths two changes both touch, in the same repositories, as the first names them.
pub fn shared_paths(mine: &TaskChange, theirs: &TaskChange) -> Vec<String> {
    /// Only where both go into the same branch (ADR-093): work into release/0.8.0 and work into main don't conflict.
    fn key<'a>(change: &'a RepositoryChange, path: &'a str) -> (&'a str, &'a str, &'a str) {
        let toward = change.place.toward.as_deref().unwrap_or_default();
        (&change.place.slug, toward, path)
    }
    fn named(file: &ChangedFile) -> impl Iterator<Item = &str> {
        [Some(&*file.path), file.from.as_deref()]
            .into_iter()
            .flatten()
    }
    let touched: HashSet<_> = theirs
        .repositories
        .iter()
        .flat_map(|change| {
            let files = change.files.iter().flat_map(named);
            files.map(move |path| key(change, path))
        })
        .collect();
    let mut shared = Vec::new();
    for change in &mine.repositories {
        for file in &change.files {
            if named(file).any(|path| touched.contains(&key(change, path))) {
                shared.push(shown_path(mine, change, &file.path));
            }
        }
    }
    shared.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    shared.dedup();
    shared
}
