//! A quick task's worktree, and its branch as its lead first writes in it (packages/runtime/src/workspace/worktrees/
//! firstWrite.ts; ADR-035). It starts with no branch, detached at the commit it starts from. What its lead throws away goes
//! in its scratch folder, which git ignores. Where its lead first changes the repository itself, with new commits or changes
//! not committed that aren't evidence it handed, Althar makes the task's branch right there, with that work on it, so nothing
//! is lost on a detached head. That keeps the work safe, and nothing more: the branch stays on this computer, and the task is
//! still plain.

use std::path::{Path, PathBuf};

use althar_domain::AggregateType;
use althar_git::{Git, GitFailed};
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::cards::{off_scratch, touch_card};
use althar_rt_store::evidence::{Handed, handed_as, handed_pictures};
use althar_rt_store::items::{ItemPlace, add_note};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use rusqlite::Connection;

use super::on_disk;

/// Where a worktree keeps what its lead throws away: prototypes, notes, screenshots.
pub fn scratch_of(worktree: &Path) -> PathBuf {
    worktree.join(".althar").join("scratch")
}

/// Makes a worktree's scratch folder, which git ignores: a `.gitignore` in it ignores everything there, itself too, so no
/// tracked file changes and neither do the repository's own settings. Nothing, where it can't be made: what the lead writes
/// there then counts as anywhere else does.
pub async fn make_scratch(worktree: &Path) {
    let scratch = scratch_of(worktree);
    let made = on_disk(move || {
        std::fs::create_dir_all(&scratch)?;
        std::fs::write(scratch.join(".gitignore"), "*\n")
    });
    let _ = made.await;
}

/// A task's worktree here with no branch yet.
#[derive(Clone, Debug)]
struct Unbranched {
    id: String,
    project_id: String,
    thread_id: String,
    path: PathBuf,
    /// The name planned for its branch.
    branch: String,
    base_commit: Option<String>,
    ready: bool,
    /// Its repository, by the name the person knows it by.
    repository: String,
}

/// The task's own worktrees here that have no branch yet, the project's first first: never a review's copy, which only
/// reads.
fn unbranched_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Unbranched>, ReadError> {
    let found = rows(
        connection,
        "SELECT w.id, w.project_id, t.id AS thread_id, w.path, w.branch, w.base_commit, w.state = 'ready', b.display_name
      FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
      WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.branched_at IS NULL
      ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            Ok(Unbranched {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                branch: row.get(4)?,
                base_commit: row.get(5)?,
                ready: row.get(6)?,
                repository: row.get(7)?,
            })
        },
    )?;
    Ok(found)
}

/// Whether a task has no branch yet: a plain task whose lead hasn't changed the repository.
pub fn unbranched(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<bool, ReadError> {
    Ok(!unbranched_of(connection, device_id, task_id)?.is_empty())
}

/// Whether one of the task's worktrees it writes in has its branch here: its work is on a branch already.
fn changing(connection: &Connection, device_id: &str, task_id: &str) -> Result<bool, ReadError> {
    let one: Option<i64> = first(
        connection,
        "SELECT 1 FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'
        AND branched_at IS NOT NULL LIMIT 1",
        [task_id, device_id],
        |row| row.get(0),
    )?;
    Ok(one.is_some())
}

/// Whether a worktree with no branch has work of its own: commits after where it started, or changes not committed that
/// aren't evidence.
async fn wrote_in(git: &Git, worktree: &Unbranched, pictures: &[Handed]) -> bool {
    let path = &worktree.path;
    let wrote = async {
        if let Some(base) = &worktree.base_commit
            && git.commits_ahead(path, base, "HEAD").await? > 0
        {
            return Ok(true);
        }
        let files = git.uncommitted_files(path).await?;
        Ok::<_, GitFailed>(files.iter().any(|file| !handed_as(pictures, path, file)))
    };
    wrote.await.unwrap_or(false)
}

/// Each once, in the order they first come.
fn distinct(names: &[String]) -> Vec<&str> {
    let mut all: Vec<&str> = Vec::new();
    for name in names {
        if !all.contains(&name.as_str()) {
            all.push(name);
        }
    }
    all
}

/// Where a task's work is, by its branch, or each, where its repositories' differ: "on its branch althar/x".
pub fn branched_words(names: &[String]) -> String {
    match distinct(names).as_slice() {
        [one] => format!("on its branch {one}"),
        all => format!("on {} branches", all.len()),
    }
}

/// Repositories by the names the person knows them by: two at most; more, as a count.
pub fn repositories_words(names: &[&str]) -> String {
    if names.len() <= 2 {
        names.join(" and ")
    } else {
        format!("{} repositories", names.len())
    }
}

/// The task whose branch is made, and what is known of it as it is.
#[derive(Clone, Copy, Debug)]
pub struct Writes<'a> {
    pub task_id: &'a str,
    /// Pictures its lead hands as evidence now, each with its worktree, which aren't work.
    pub handed: &'a [(PathBuf, String)],
    /// As the task is made a change: each gets its branch whatever it holds, and its thread is told by the caller, with the
    /// rest of what changed.
    pub made: bool,
}

/// What came of each worktree.
struct Switched {
    /// Its branch as made, the first free of its planned name, `-2`, `-3`…
    branched: Vec<(Unbranched, String)>,
    missed: Vec<Unbranched>,
}

impl Switched {
    fn names(&self) -> Vec<String> {
        self.branched.iter().map(|(_, name)| name.clone()).collect()
    }

    fn title(&self, already: bool) -> String {
        let own = branched_words(&self.names());
        let of = |all: &mut dyn Iterator<Item = &Unbranched>| {
            repositories_words(&all.map(|one| one.repository.as_str()).collect::<Vec<_>>())
        };
        if already {
            let branched = of(&mut self.branched.iter().map(|(one, _)| one));
            format!("This task’s work is {own} in {branched} too now.")
        } else if self.missed.is_empty() {
            format!("This task’s work is {own}.")
        } else {
            let missed = of(&mut self.missed.iter());
            format!("This task’s work is {own}. Couldn’t branch in {missed} yet.")
        }
    }
}

/// Makes a quick task's branch where its lead first changed the repository: in each of its worktrees with none yet, switched
/// to where the worktree is, so commits made on the detached head and changes not committed are on it. Recorded, said in its
/// thread, found by it, and its card read again; the task stays as it was, plain. Nothing where it has a branch already or
/// wrote nothing. Once one of its worktrees has its branch, the rest get theirs whatever they hold: one git couldn't switch
/// is tried again at each later check, its thread told the first time, and again once it has its branch.
///
/// The branches made as the task first gets one, or as it is made a change; none as one it had already gets another. The
/// caller holds the task's lock, so this never runs beside publishing it.
pub async fn branch_on_first_write(
    git: &Git,
    ledger: &Ledger,
    instance: &Instance,
    writes: &Writes<'_>,
) -> Result<Vec<String>, ActError> {
    let (device, task) = (instance.device_id.clone(), writes.task_id.to_owned());
    let read = move |connection: &Connection| {
        let open = unbranched_of(connection, &device, &task)?;
        let already = changing(connection, &device, &task)?;
        Ok((open, already, handed_pictures(connection, &task)?))
    };
    let reads = Reads::new(ledger.store().clone());
    let (open, already, mut pictures) = reads.run(Lane::Interactive, read).await?;
    let there = on_disk(move || {
        let stands = |one: &Unbranched| one.ready && one.path.exists();
        open.into_iter().filter(stands).collect::<Vec<_>>()
    });
    let open = there.await.unwrap_or_default();
    if open.is_empty() {
        return Ok(Vec::new());
    }
    if !already && !writes.made {
        let handed = writes.handed.iter();
        pictures.extend(
            handed.map(|(tree, file)| (file.clone(), Some(tree.to_string_lossy().into_owned()))),
        );
        let mut wrote = false;
        for worktree in &open {
            wrote = wrote_in(git, worktree, &pictures).await;
            if wrote {
                break;
            }
        }
        if !wrote {
            return Ok(Vec::new());
        }
    }
    // Each one now, so all of the task's work is safe; one git can't switch stays as it is, to be tried again at the next
    // check.
    let mut switched = Switched {
        branched: Vec::new(),
        missed: Vec::new(),
    };
    for worktree in open {
        let mut name = worktree.branch.clone();
        let mut n = 2;
        while git.branch_exists(&worktree.path, &name).await {
            name = format!("{}-{n}", worktree.branch);
            n += 1;
        }
        let args = ["switch", "--quiet", "--create", &name];
        match git.git(&worktree.path, args).await {
            Ok(_) => switched.branched.push((worktree, name)),
            Err(error) => {
                tracing::warn!(%error, "Could not make a quick task’s branch");
                switched.missed.push(worktree);
            }
        }
    }
    if switched.branched.is_empty() {
        return Ok(Vec::new());
    }
    let names = switched.names();
    let (instance, task_id, made) = (instance.clone(), writes.task_id.to_owned(), writes.made);
    let write = move |writing: &Writing<'_>| {
        keep(writing, &instance, &task_id, &switched, (already, made))?;
        // A chat on Scratch that took a worktree moves to the board.
        off_scratch(writing, &instance, &task_id)?;
        touch_card(writing, &task_id)
    };
    ledger.write(None, write).await?;
    Ok(if already && !writes.made {
        Vec::new()
    } else {
        names
    })
}

/// Keeps the branches made, and says so in the task's thread.
fn keep(
    writing: &Writing<'_>,
    instance: &Instance,
    task_id: &str,
    switched: &Switched,
    (already, made): (bool, bool),
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    for (worktree, name) in &switched.branched {
        let set = set!("folders"; "branched_at" => at.clone(), "branch" => name.clone());
        let revision = writing.change(&worktree.id, &set)?;
        writing.record(&Fact {
            project_id: Some(&worktree.project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: &worktree.id,
            revision,
            kind: "folder.branched",
            // `later`: the task's work was on a branch already; `made`: as the task was made a change.
            payload: fields! {
                "from" => None::<String>, "to" => name.as_str(), "later" if already.then_some(true), "made" if made.then_some(true)
            },
            actor_id: &instance.system_id,
            command_id: None,
        })?;
    }
    // Althar's own housekeeping, kept with the lead's work.
    if let (false, Some((one, _))) = (made, switched.branched.first()) {
        let place = ItemPlace::of(&one.project_id, &one.thread_id);
        add_note(writing, &place, &switched.title(already), Some("aside"))?;
    }
    index_task(writing, task_id)
}
