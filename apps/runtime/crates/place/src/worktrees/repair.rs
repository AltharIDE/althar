//! Worktrees whose link to their repository broke, repaired (packages/runtime/src/workspace/worktrees/repair.ts;
//! decisions: folders-and-runs, A worktree whose link broke). A task's worktree, or the copy its reviews read, whose `.git`
//! file names a git directory that isn't there, or whose repository's record of it names another place, as moving a profile
//! from a Flatpak to a native build leaves them, can't be opened by git. Althar has git repair the link (`git worktree
//! repair`), from the main checkout of the repository the worktree was made from, and runs the command that failed once
//! more. It looks at every worktree it keeps when it starts, and at one the first time a git command in it fails so. What
//! it repaired goes in the record, its task's thread and the log.
//!
//! It never moves, removes, resets or prunes anything: where git can't repair it, what git said goes to the thread and the
//! log, and the folder stays as it is. Nor does it have git join a folder to a record in the repository that is another
//! worktree's, as a prune freeing a moved one's name for the next leaves it: that is said the same way, and nothing is
//! changed. A folder that isn't there at all is left to what says so ("its folder isn't on this computer").

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_domain::{AggregateType, ThreadItemKind};
use althar_git::mending::Mending;
use althar_git::said::{git_summary, redacted};
use althar_git::worktree_links::{
    BrokenWhy, Link, OnBranch, Taken, link_of, taken_from, worktree_at,
};
use althar_git::{Git, GitFailed};
use althar_kit::background::{AfterOpen, Background, Scope, after_open};
use althar_kit::clock::SharedClock;
use althar_record::json::Json;
use althar_record::ledger::Table;
use althar_record::{Fact, Ledger, Writing, fields};
use althar_rt_store::items::{ItemLinks, ItemPlace, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

use super::bring_back::task_thread_of;
use super::repair_words::{Linked, Unrepaired, repaired_words};
use super::review_copy::review_copy_of;
use super::{on_disk, resolved};

/// A worktree Althar keeps: a task's, with the main checkout of the repository it was made from.
#[derive(Clone, Debug)]
struct Kept {
    id: String,
    task_id: String,
    project_id: String,
    path: PathBuf,
    root: PathBuf,
    /// The branch its work is on, or will be once it is made.
    branch: Option<String>,
}

impl Kept {
    /// The folders of a worktree Althar keeps: the worktree, and the copy its reviews read.
    fn folders(&self) -> [(PathBuf, bool); 2] {
        let copy = review_copy_of(&self.path);
        [
            (resolved(&self.path, ""), false),
            (resolved(&copy, ""), true),
        ]
    }
}

/// A folder Althar repaired, or couldn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repaired {
    /// The worktree it belongs to.
    pub folder_id: String,
    pub task_id: String,
    pub folder: PathBuf,
    /// Whether it is the copy its reviews read.
    pub copy: bool,
    pub why: BrokenWhy,
    pub repaired: bool,
    /// What git said, or why it wasn't asked: what the record keeps.
    pub said: String,
    /// What the task's thread says of it, where it wasn't repaired.
    pub words: Option<Unrepaired>,
}

/// One found broken, before any is repaired.
struct Broken {
    worktree: Kept,
    folder: PathBuf,
    copy: bool,
    link: Link,
    why: BrokenWhy,
}

impl Broken {
    fn linked<'a>(&'a self, home: &'a str) -> Linked<'a> {
        Linked {
            folder: &self.folder,
            copy: self.copy,
            root: &self.worktree.root,
            branch: self.worktree.branch.as_deref(),
            home,
        }
    }

    fn done(&self, said: String, words: Option<Unrepaired>) -> Repaired {
        Repaired {
            folder_id: self.worktree.id.clone(),
            task_id: self.worktree.task_id.clone(),
            folder: self.folder.clone(),
            copy: self.copy,
            why: self.why,
            repaired: words.is_none(),
            said,
            words,
        }
    }
}

/// What has been tried since Althar started.
#[derive(Default)]
struct Tried {
    /// Folders repaired, with when: a command that failed while another repaired its folder runs again.
    repaired: HashMap<PathBuf, i64>,
    /// Folders git couldn't repair: not tried again on each command that fails there.
    unrepaired: HashSet<PathBuf>,
}

/// What the repairs are made with.
pub struct Parts {
    pub git: Git,
    pub ledger: Ledger,
    pub instance: Instance,
    /// Where Althar keeps its worktrees.
    pub worktree_root: PathBuf,
    pub clock: SharedClock,
}

/// Worktrees mended as git fails in them, until it is let go of.
pub struct Mends {
    _mending: Mending,
    _by: Arc<WorktreeRepair>,
}

/// The repairs of worktrees' links.
pub struct WorktreeRepair {
    git: Git,
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    worktree_root: PathBuf,
    clock: SharedClock,
    home: String,
    /// One repair at a time: git repairs every worktree of a repository whose `.git` file broke at once.
    serial: tokio::sync::Mutex<()>,
    tried: Mutex<Tried>,
}

impl WorktreeRepair {
    pub fn new(parts: Parts) -> Arc<Self> {
        let home = parts.git.environment().home();
        Arc::new(Self {
            reads: Reads::new(parts.ledger.store().clone()),
            git: parts.git,
            ledger: parts.ledger,
            instance: parts.instance,
            worktree_root: parts.worktree_root,
            clock: parts.clock,
            home: home.to_string_lossy().into_owned(),
            serial: tokio::sync::Mutex::new(()),
            tried: Mutex::default(),
        })
    }

    /// Mends the worktrees git fails in from now on, until what this gives is dropped; and once the first screen shows,
    /// looks at those Althar keeps that it isn't done with.
    pub fn begin(
        self: &Arc<Self>,
        background: &Background,
        scope: &Scope,
        gate: AfterOpen,
    ) -> Mends {
        // The git it mends with holds the mender, so the mender doesn't hold it.
        let mender = Arc::downgrade(self);
        let mending = self.git.mending_under(
            &self.worktree_root,
            Arc::new(move |folder, since| {
                let mender = mender.upgrade();
                Box::pin(async move {
                    match mender {
                        Some(mender) => mender.mend(&folder, since).await,
                        None => false,
                    }
                })
            }),
        );
        let sweeping = self.clone();
        background.fork("worktrees’ links looked at", scope, async move {
            after_open(&gate, async {
                if let Err(error) = sweeping.sweep().await {
                    tracing::warn!(%error, "Could not look at whether worktrees’ links broke");
                }
            })
            .await;
        });
        Mends {
            _mending: mending,
            _by: self.clone(),
        }
    }

    fn tried(&self) -> MutexGuard<'_, Tried> {
        self.tried.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The worktrees Althar keeps on this computer, not cleaned, each with its repository's main checkout.
    async fn kept(&self) -> Result<Vec<Kept>, ReadError> {
        let device_id = self.instance.device_id.clone();
        let read = move |connection: &rusqlite::Connection| {
            let kept = rows(
                connection,
                "SELECT w.id, w.task_id, w.project_id, w.path, l.path AS root, w.branch FROM folders w
          JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = ?1
          WHERE w.device_id = ?1 AND w.state <> 'cleaned' AND w.kind IS NULL
          ORDER BY w.created_at, w.rowid",
                [device_id],
                |row| {
                    Ok(Kept {
                        id: row.get(0)?,
                        task_id: row.get(1)?,
                        project_id: row.get(2)?,
                        path: row.get::<_, String>(3)?.into(),
                        root: row.get::<_, String>(4)?.into(),
                        branch: row.get(5)?,
                    })
                },
            )?;
            Ok(kept)
        };
        self.reads.run(Lane::Background, read).await
    }

    /// Looks at every worktree Althar keeps on this computer, and the copies its reviews read, and repairs those whose link
    /// broke.
    pub async fn sweep(&self) -> Result<Vec<Repaired>, ReadError> {
        let _one = self.serial.lock().await;
        let kept = self.kept().await?;
        Ok(self.repair_broken(kept).await)
    }

    /// Repairs the worktree a folder is in, where its link broke and Althar keeps it: whether it did, or it was since.
    pub async fn mend(&self, cwd: &Path, since: i64) -> bool {
        let _one = self.serial.lock().await;
        self.mended(cwd, since).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not look at whether a worktree’s link to its repository broke");
            false
        })
    }

    async fn mended(&self, cwd: &Path, since: i64) -> Result<bool, ReadError> {
        let (at, within) = (cwd.to_owned(), self.worktree_root.clone());
        let found = on_disk(move || {
            let there = || at.exists().then(|| resolved(&at, ""));
            let folder = worktree_at(&at, &within).or_else(there)?;
            let broken = matches!(link_of(&folder), Link::Broken { .. });
            Some((folder, broken))
        });
        let Some((folder, broken)) = found.await.flatten() else {
            return Ok(false);
        };
        // Repaired meanwhile, as one more command waited for the repair: it runs again.
        if !broken {
            let repaired = self.tried().repaired.get(&folder).copied();
            return Ok(repaired.unwrap_or(-1) >= since);
        }
        if self.tried().unrepaired.contains(&folder) {
            return Ok(false);
        }
        let mut kept = self.kept().await?;
        let its = |one: &Kept| one.folders().iter().any(|(path, _)| *path == folder);
        let Some(root) = kept
            .iter()
            .find(|one| its(one))
            .map(|one| resolved(&one.root, ""))
        else {
            return Ok(false);
        };
        // Its repository's other broken worktrees with it, as git repairs them together.
        kept.retain(|other| resolved(&other.root, "") == root);
        let done = self.repair_broken(kept).await;
        Ok(done.iter().any(|one| one.folder == folder && one.repaired))
    }

    /// Repairs the broken ones among the worktrees given, and the copies their reviews read. Every broken one is found
    /// before any is repaired: git repairs all of a repository's broken `.git` files at once, and each is recorded. One git
    /// couldn't repair since Althar started is left.
    async fn repair_broken(&self, kept: Vec<Kept>) -> Vec<Repaired> {
        let looked = on_disk(move || {
            let mut broken = Vec::new();
            for worktree in kept {
                for (folder, copy) in worktree.folders() {
                    let link = link_of(&folder);
                    if let Link::Broken { why, .. } = link {
                        broken.push(Broken {
                            worktree: worktree.clone(),
                            folder,
                            copy,
                            link,
                            why,
                        });
                    }
                }
            }
            broken
        });
        let mut broken = looked.await.unwrap_or_default();
        {
            let tried = self.tried();
            broken.retain(|one| !tried.unrepaired.contains(&one.folder));
        }
        let mut done = Vec::new();
        // Each task's news, in the order its first came.
        let mut news: Vec<(String, Vec<Repaired>)> = Vec::new();
        for one in broken {
            let task_id = one.worktree.task_id.clone();
            let Some((repaired, is_news)) = self.repair(one).await else {
                break;
            };
            if is_news {
                match news.iter_mut().find(|(task, _)| *task == task_id) {
                    Some((_, said)) => said.push(repaired.clone()),
                    None => news.push((task_id, vec![repaired.clone()])),
                }
            }
            done.push(repaired);
        }
        for (task_id, said) in news {
            if let Err(error) = self.say(task_id, said).await {
                tracing::warn!(%error, "Could not say how a worktree’s repair went");
            }
        }
        done
    }

    /// Has git repair one folder's link from the repository's main checkout, and records how it went; not where it would
    /// take another's record. What was done, and whether it is news.
    async fn repair(&self, one: Broken) -> Option<(Repaired, bool)> {
        let looked = on_disk(move || {
            let branch = match (&one.worktree.branch, one.copy) {
                (_, true) => OnBranch::Never,
                (Some(branch), false) => OnBranch::Named(branch.clone()),
                (None, false) => OnBranch::Unknown,
            };
            let taken = taken_from(&one.folder, &one.link, &one.worktree.root, &branch);
            (one, taken)
        });
        // Stopped only as the runtime itself is: nothing was repaired.
        let (one, taken) = looked.await?;
        if let Some(taken) = taken {
            return Some(self.refused(&one, &taken).await);
        }
        let (root, folder) = (one.worktree.root.clone(), one.folder.clone());
        let ran = self.git.repair_worktree(&root, &folder).await;
        // Whether it reaches its repository now is what counts: git repairs a worktree by the main checkout's record of it,
        // and still fails where its `.git` named a worktree by another name.
        let at = folder.clone();
        let fine = on_disk(move || link_of(&at) == Link::Fine).await == Some(true);
        let done = match (fine, ran) {
            (true, Ok(said)) => one.done(said, None),
            (true, Err(failed)) => one.done(failed.stderr.clone(), None),
            (false, ran) => {
                let args = ["worktree", "repair", &folder.to_string_lossy()];
                let failed = ran.err().unwrap_or_else(|| {
                    let nothing = "fatal: the folder still doesn’t reach its repository";
                    GitFailed::telling(&args, &root, nothing)
                });
                let words = one.linked(&self.home).unrepaired(&failed.stderr);
                one.done(git_summary(&failed, Some(&self.home)), Some(words))
            }
        };
        if done.repaired {
            let now = self.clock.now_millis();
            let mut tried = self.tried();
            tried.unrepaired.remove(&folder);
            tried.repaired.insert(folder, now);
        } else {
            self.tried().unrepaired.insert(folder);
        }
        let news = self.recorded(&one.worktree, &done).await;
        let (task, path) = (&done.task_id, redacted(&done.folder.to_string_lossy()));
        let (why, said) = (done.why.as_str(), &done.said);
        if done.repaired {
            tracing::info!(
                task,
                folder = done.folder_id,
                path,
                copy = done.copy,
                why,
                "Repaired a worktree’s link to its repository"
            );
        } else if news {
            // Said once, as the record is: a folder git can't repair fails again at each start, and that isn't news.
            tracing::warn!(
                task,
                folder = done.folder_id,
                path,
                copy = done.copy,
                why,
                said,
                "Could not repair a worktree’s link to its repository"
            );
        }
        Some((done, news))
    }

    /// Records that a folder wasn't repaired, for the record git would join it to being another worktree's: git isn't run.
    async fn refused(&self, one: &Broken, taken: &Taken) -> (Repaired, bool) {
        let linked = one.linked(&self.home);
        let said = match taken {
            Taken::Folder(other) => format!("its record is another folder’s: {}", other.display()),
            Taken::Branch(other) => {
                format!("its record is on another branch: {}", linked.shown(other))
            }
        };
        let done = one.done(said, Some(linked.taken(taken)));
        self.tried().unrepaired.insert(one.folder.clone());
        let news = self.recorded(&one.worktree, &done).await;
        // Said once, as the record is: the same refusal at each start isn't news.
        if news {
            tracing::warn!(
                task = done.task_id,
                folder = done.folder_id,
                path = redacted(&done.folder.to_string_lossy()),
                copy = done.copy,
                why = done.why.as_str(),
                said = redacted(&done.said),
                "Did not repair a worktree’s link: the record it names is another worktree’s"
            );
        }
        (done, news)
    }

    /// Records it, and whether it is news; one that couldn't be recorded is.
    async fn recorded(&self, worktree: &Kept, done: &Repaired) -> bool {
        let (project_id, system_id) =
            (worktree.project_id.clone(), self.instance.system_id.clone());
        let done = done.clone();
        let write = move |writing: &Writing<'_>| record(writing, &project_id, &system_id, &done);
        let kept = self.ledger.write(None, write).await;
        kept.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not record a worktree’s repair");
            true
        })
    }

    async fn say(&self, task_id: String, done: Vec<Repaired>) -> Result<(), ActError> {
        let write = move |writing: &Writing<'_>| say(writing, &task_id, &done);
        self.ledger.write(None, write).await
    }
}

/// Records a repair on its folder, as a fact: whether it is news. One that failed as the last one for that folder did, as a
/// folder git can't repair fails at each start, isn't recorded again, nor said.
fn record(
    writing: &Writing<'_>,
    project_id: &str,
    system_id: &str,
    done: &Repaired,
) -> Result<bool, ActError> {
    let folder = redacted(&done.folder.to_string_lossy());
    let said = redacted(&done.said);
    let (last, revision) = writing.read(|connection| {
        let last: Option<(String, String)> = first(
            connection,
            "SELECT type, payload FROM record_events
                WHERE aggregate_id = ?1 AND type IN ('folder.repaired', 'folder.repair_failed')
                  AND json_extract(payload, '$.folder') = ?2
                ORDER BY rowid DESC LIMIT 1",
            [&done.folder_id, &folder],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let revision: Option<i64> = first(
            connection,
            "SELECT revision FROM folders WHERE id = ?1",
            [&done.folder_id],
            |row| row.get(0),
        )?;
        Ok::<_, ActError>((last, revision))
    })?;
    if let (false, Some((kind, payload))) = (done.repaired, &last)
        && kind == "folder.repair_failed"
    {
        let was =
            Json::parse(payload).map_err(|error| ReadError::unreadable("a repair kept", error))?;
        if was.text_of("why") == Some(done.why.as_str()) && was.text_of("said") == Some(&said) {
            return Ok(false);
        }
    }
    let Some(revision) = revision else {
        return Ok(false);
    };
    let revision = writing.bump(Table::Folders, &done.folder_id, revision)?;
    let kind = if done.repaired {
        "folder.repaired"
    } else {
        "folder.repair_failed"
    };
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &done.folder_id,
        revision,
        kind,
        payload: fields! {
            "folder" => folder, "copy" => done.copy, "why" => done.why.as_str(), "said" => said
        },
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(true)
}

/// Says in a task's thread how its folders' repairs went: one line across it for those repaired, as its folder going or
/// coming back is, and a warning, the person's, for each that wasn't.
fn say(writing: &Writing<'_>, task_id: &str, done: &[Repaired]) -> Result<(), ActError> {
    let thread = writing.read(|connection| task_thread_of(connection, task_id))?;
    let Some(thread) = thread else {
        return Ok(());
    };
    let place = ItemPlace::of(&thread.project_id, &thread.id);
    let add = |content| {
        let links = ItemLinks::default();
        add_item(writing, &place, ThreadItemKind::Notice, &content, &links).map(|_| ())
    };
    let repaired = || done.iter().filter(|one| one.repaired);
    if repaired().next().is_some() {
        let title = repaired_words(
            repaired().any(|one| !one.copy),
            repaired().any(|one| one.copy),
        );
        add(fields! {
            "source" => "runtime", "severity" => "info", "title" => title, "description" => None::<String>, "role" => "folder"
        })?;
    }
    for words in done.iter().filter_map(|one| one.words.as_ref()) {
        add(fields! {
            "source" => "runtime", "severity" => "warning", "title" => words.title.as_str(),
            "description" => words.description.as_str()
        })?;
    }
    Ok(())
}
