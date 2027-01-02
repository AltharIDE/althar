//! Finished tasks' folders, removed to free the disk (packages/runtime/src/workflow/tasks/folderCleanup.ts; ADR-056): each
//! once its wait is up, whatever its wait where the disk runs low, and as the person cleans up or removes one. What nothing
//! else keeps holds one ([`held`]): files not committed, what git can't read, what its agents wrote beside its worktrees;
//! so does something running from it, or its being opened within the day. Its last commit is kept first, and its folder
//! comes back from there (`althar_rt_place::worktrees::bring_back`), so a task's work is never lost with its folder
//! ([`removal`]).
//!
//! What a folder takes on the disk, and what holds it, is measured in the background as Settings asks, and kept a while.
//!
//! One whose task's plan has it on a worker, whose work may still be there, isn't removed here yet, and says so by hand.

mod finished;
mod held;
mod own_files;
mod removal;
pub mod words;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{Background, First, Scope};
use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, TaskRefusal};
use althar_kit::files::TaskRoot;
use althar_kit::files::{Disk, disk_of, there};
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, Writing, sql};
use althar_rt_place::going::Going;
use althar_rt_place::settings;
use althar_rt_place::setups::Setups;
use althar_rt_place::workers::back::{NotInWorkspace, WorkBack};
use althar_rt_place::worktrees::bring_back::{Folders, task_thread_of};
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::removal::{Stayed, aside_of, erase, finish_asides};
use althar_rt_read::Queries;
use althar_rt_read::standing::{commits_in, shipping};
use althar_rt_store::evidence::kept_pictures;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, ReadError, content};
use althar_wire::generated::{
    FinishedFolder, FolderHeld, FolderHold, FolderKind, FolderWait, FoldersFreed, TaskFolders,
    TaskFoldersDisk,
};

use finished::{Again, Candidate, candidates, recorded};
use held::{held, hold_of, lost_with, size_of_all};
use words::{Why, gone_words, wait_days};

/// Below this share of the disk free, finished tasks' folders go whatever their wait, the oldest first, until there is
/// [`ROOMY`] much.
const LOW: f64 = 0.1;
const ROOMY: f64 = 0.15;

const DAY: i64 = 24 * 60 * 60 * 1000;

/// A folder opened from Althar this long ago or less, in milliseconds, is held back.
const OPENED: i64 = DAY;

/// How long what a folder takes and what holds it are kept, in milliseconds, before Settings measures them again.
const KEPT_FOR: i64 = 10 * 60 * 1000;

/// When the first sweep runs after Althar starts, and how often after: a task's folder goes within minutes of its agents
/// stopping.
const FIRST_SWEEP: Duration = Duration::from_secs(2 * 60);
const EVERY_SWEEP: Duration = Duration::from_secs(5 * 60);

const KEY: &str = "folder_wait";

/// The disks folders are on, as the system says them; tests say their own.
#[derive(Clone, Copy)]
pub struct Disks {
    /// The disk a folder is on.
    pub disk: fn(&Path) -> Option<Disk>,
    /// Which device a path is on, which tells two disks apart where one is mounted inside the other.
    pub device: fn(&Path) -> Option<u64>,
}

impl Default for Disks {
    fn default() -> Self {
        Self {
            disk: disk_of,
            device: althar_kit::files::device_of,
        }
    }
}

/// What finished tasks' folders are cleaned up with.
pub struct Parts {
    pub git: Git,
    pub ledger: Ledger,
    pub queries: Queries,
    pub instance: Instance,
    /// Where Althar keeps its worktrees.
    pub worktree_root: TaskRoot,
    pub folders: Arc<Folders>,
    pub going: Arc<dyn Going>,
    /// What tears a folder down before it goes.
    pub setups: Setups,
    pub work_back: WorkBack,
    pub disks: Disks,
    pub background: Background,
    pub scope: Scope,
}

/// Finished tasks' folders on this computer. Cloning it shares it.
#[derive(Clone)]
pub struct Cleanup(Arc<Inner>);

struct Inner {
    of: Parts,
    /// What each task's folders take and what holds them, by task, as last measured.
    facts: Mutex<HashMap<String, Facts>>,
    measuring: AtomicBool,
    /// One sweep or clean-up at a time.
    one: tokio::sync::Mutex<()>,
}

/// What a task's folder takes on the disk, what of what is in it would be lost with it, and whether it isn't finished after
/// all: measured, and when.
#[derive(Clone)]
struct Facts {
    bytes: Option<u64>,
    lost: Option<FolderHeld>,
    /// A merged change with commits after its pull request: it waits in Needs you, not Settled.
    unshipped: bool,
    at: i64,
}

/// A folder to remove: why it goes, the wait it had, and, by hand, what the person was told holds it as they chose to.
struct Chosen {
    candidate: Candidate,
    why: Why,
    days: Option<i64>,
    seen: Option<FolderHeld>,
}

/// How removing a task's folders came out.
enum Went {
    /// Its size as measured just before it went; none where it couldn't be.
    Gone(Option<u64>),
    /// Nothing did, as when the task went back to work meanwhile.
    Not,
    /// By hand, it is refused.
    Refused(ActError),
}

/// Why a folder that should have gone is there still.
#[derive(Debug, thiserror::Error)]
enum CouldNot {
    #[error(transparent)]
    Act(#[from] ActError),
    #[error(transparent)]
    Stayed(#[from] Stayed),
}

/// Let go of as a round of measuring ends, however it does.
struct Measuring(Arc<Inner>);

impl Drop for Measuring {
    fn drop(&mut self) {
        self.0.measuring.store(false, Ordering::Release);
    }
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// When finished tasks' folders go: Smart, unless the person chose otherwise.
pub fn wait_kept(connection: &Connection) -> Result<FolderWait, ReadError> {
    let kept = "SELECT value FROM settings WHERE key = ?1";
    let kept: Option<String> = first(connection, kept, [KEY], |row| row.get(0))?;
    let chosen = [
        FolderWait::Day,
        FolderWait::Week,
        FolderWait::Month,
        FolderWait::Never,
    ];
    let chosen = chosen
        .into_iter()
        .find(|wait| kept.as_deref() == Some(wait.as_str()));
    Ok(chosen.unwrap_or(FolderWait::Smart))
}

/// Keeps when finished tasks' folders go: no row for Smart, what it is without one.
pub fn keep_wait(writing: &Writing<'_>, wait: FolderWait) -> Result<(), ActError> {
    if wait == FolderWait::Smart {
        writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [KEY])?;
    } else {
        writing.run(
            sql!(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                  ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
            ),
            (KEY, wait.as_str(), writing.timestamp()?),
        )?;
    }
    settings::say(writing, "folderWait")?;
    Ok(())
}

fn freed(freed: u64, failed: i64) -> FoldersFreed {
    FoldersFreed {
        freed: (freed as f64).into(),
        failed,
        extra: Default::default(),
    }
}

impl Cleanup {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            of: parts,
            facts: Mutex::default(),
            measuring: AtomicBool::new(false),
            one: tokio::sync::Mutex::new(()),
        }))
    }

    /// Sweeps a while after Althar starts, then every few minutes: what came due while it was closed goes too.
    pub fn begin(&self) {
        let inner = self.0.clone();
        let round = move || {
            let inner = inner.clone();
            // On the heap: all a removal may do is in it, too much to hand from call to call on a stack.
            Box::pin(async move { inner.sweep_logged().await })
        };
        let (background, scope) = (&self.0.of.background, &self.0.of.scope);
        let first = First::After(FIRST_SWEEP);
        background.every("Folders.sweep", scope, EVERY_SWEEP, first, round);
    }

    /// Finished tasks' folders on this computer, with the disk they are on; those not measured yet start being measured.
    pub async fn list(&self) -> Result<TaskFolders, ActError> {
        let all = self.0.candidates().await?;
        self.0.measure_later(&all);
        let known = locked(&self.0.facts).clone();
        let mut folders = Vec::new();
        for candidate in all {
            let known = known.get(&candidate.task_id);
            // Its work still on its worker, or more of it to come: not finished after all.
            if known.is_some_and(|known| known.unshipped)
                || self.0.still_there(&candidate).is_some()
            {
                continue;
            }
            let lost = known.and_then(|known| known.lost.clone());
            let running = self.0.running_from(&candidate);
            let held = hold_of(running, lost, self.0.opened_lately(&candidate));
            folders.push(FinishedFolder {
                task_id: candidate.task_id,
                thread_id: candidate.thread_id.unwrap_or_default(),
                title: candidate.title,
                project: candidate.project,
                kind: candidate.kind,
                settled_at: candidate.settled_at,
                bytes: known
                    .and_then(|known| known.bytes)
                    .map(|bytes| (bytes as f64).into()),
                held,
                extra: Default::default(),
            });
        }
        let disk = self.0.disk().await.map(|disk| TaskFoldersDisk {
            total: (disk.total as f64).into(),
            used: (disk.used as f64).into(),
            extra: Default::default(),
        });
        Ok(TaskFolders {
            disk,
            folders,
            measuring: self.0.measuring.load(Ordering::Acquire),
            extra: Default::default(),
        })
    }

    /// Keeps another choice of when they go, and sweeps by it at once, in the background.
    pub async fn set_wait(&self, wait: FolderWait) -> Result<(), ActError> {
        let write = move |writing: &Writing<'_>| keep_wait(writing, wait);
        self.0.of.ledger.write(None, write).await?;
        self.sweep_now();
        Ok(())
    }

    /// Goes round now, for a wait just kept, without whoever set it waiting for it.
    pub fn sweep_now(&self) {
        let inner = self.0.clone();
        let sweep = Box::pin(async move { inner.sweep_logged().await });
        let (background, scope) = (&self.0.of.background, &self.0.of.scope);
        background.fork("Folders.sweepNow", scope, sweep);
    }

    /// Removes every finished task's folder nothing holds, whatever its wait.
    pub async fn clean_up(&self, actor_id: &str) -> Result<FoldersFreed, ActError> {
        let _one = self.0.one.lock().await;
        let wait = self.0.wait().await?;
        let chosen = self.0.free(self.0.candidates().await?, Why::Clean, wait);
        let chosen = chosen.await;
        self.0.remove_all(chosen, actor_id, None).await
    }

    /// Removes one finished task's folder by hand, though something of what is in it holds it: refused while something runs
    /// from it, and where more would be lost with it than `seen`, what the person was told holds it. Beside a sweep, whose
    /// teardowns of other tasks' folders have minutes each: its own task's lock keeps the two apart.
    pub async fn remove(
        &self,
        task_id: &str,
        seen: Option<FolderHeld>,
        actor_id: &str,
    ) -> Result<FoldersFreed, ActError> {
        let mut all = self.0.candidates().await?.into_iter();
        let Some(candidate) = all.find(|one| one.task_id == task_id) else {
            return Ok(freed(0, 0));
        };
        let chosen = Chosen {
            days: wait_days(self.0.wait().await?, candidate.kind),
            candidate,
            why: Why::Hand,
            seen,
        };
        self.0.remove_all(vec![chosen], actor_id, None).await
    }

    /// Removes the folders whose wait is up, and makes room when the disk runs low.
    pub async fn sweep(&self) -> Result<(), ActError> {
        self.0.sweep().await
    }
}

impl Inner {
    async fn candidates(&self) -> Result<Vec<Candidate>, ActError> {
        let device = self.of.instance.device_id.clone();
        let read = move |connection: &Connection, _: &_| recorded(connection, &device);
        let recorded = self.of.queries.read(Lane::Background, read).await?;
        let looked = on_disk(move || candidates(&recorded)).await;
        Ok(looked.unwrap_or_default())
    }

    async fn wait(&self) -> Result<FolderWait, ActError> {
        let read = |connection: &Connection, _: &_| wait_kept(connection);
        Ok(self.of.queries.read(Lane::Background, read).await?)
    }

    fn now(&self) -> i64 {
        self.of.queries.reading.clock.now_millis()
    }

    /// The disk new tasks' folders go on.
    async fn disk(&self) -> Option<Disk> {
        let (disk, root) = (self.of.disks.disk, self.of.worktree_root.now());
        on_disk(move || disk(&root)).await.flatten()
    }

    /// Its lead's work on a worker that its worker still has, as things stand.
    fn still_there(&self, candidate: &Candidate) -> Option<NotInWorkspace> {
        let written = candidate.folders.iter().filter(|one| one.writes);
        let paths = written.map(|one| one.path.as_path());
        self.of.work_back.still_there(&candidate.project_id, paths)
    }

    /// Something runs from a task's folder that the person started since it settled; an agent works in it; or it is coming
    /// back, not set up again yet.
    fn running_from(&self, candidate: &Candidate) -> bool {
        let (task, settled) = (&candidate.task_id, &candidate.settled_at);
        self.of.going.runs_from(task, settled)
            || candidate.folders.iter().any(|one| match one.coming_back {
                Some(Again::Owed) => true,
                // One cut short holds nothing.
                Some(Again::Begun) => self.of.setups.is_setting_up(&one.id),
                None => false,
            })
    }

    fn opened_lately(&self, candidate: &Candidate) -> bool {
        let now = self.now();
        candidate.opened.is_some_and(|at| now - at < OPENED)
    }

    async fn lost(&self, candidate: &Candidate) -> Option<FolderHeld> {
        let task = candidate.task_id.clone();
        let read = move |connection: &Connection, _: &_| kept_pictures(connection, &task);
        let handed = self.of.queries.read(Lane::Background, read).await;
        lost_with(&self.of.git, candidate, &handed.unwrap_or_default()).await
    }

    /// A merged change with commits after its pull request: not finished after all. None where git can't say, which is no word
    /// that it is.
    async fn unshipped(&self, candidate: &Candidate) -> Option<bool> {
        if candidate.kind != FolderKind::Merged {
            return Some(false);
        }
        let task = candidate.task_id.clone();
        let read = self
            .of
            .queries
            .read(Lane::Background, move |connection, reading| {
                shipping(connection, reading, &task)
            });
        let commits = match read.await {
            Ok(worktrees) => commits_in(&self.of.git, &worktrees).await,
            Err(error) => Err(error),
        };
        commits
            .inspect_err(|error| {
                tracing::warn!(%error, "Could not tell whether a finished task has commits in no pull request");
            })
            .ok()
            .map(|commits| commits > 0)
    }

    /// Measures, in the background, the folders whose facts are missing or old; one round at a time.
    fn measure_later(self: &Arc<Self>, all: &[Candidate]) {
        let since = self.now() - KEPT_FOR;
        let stale: Vec<Candidate> = {
            let facts = locked(&self.facts);
            let old =
                |one: &&Candidate| facts.get(&one.task_id).is_none_or(|known| known.at < since);
            all.iter().filter(old).cloned().collect()
        };
        if stale.is_empty() || self.measuring.swap(true, Ordering::AcqRel) {
            return;
        }
        let round = Measuring(self.clone());
        let work = async move {
            // Two at a time: each walks a whole folder.
            let (even, odd): (Vec<_>, Vec<_>) =
                (stale.iter().enumerate()).partition(|(at, _)| at % 2 == 0);
            let each = |some: Vec<(usize, &Candidate)>| {
                let some: Vec<Candidate> = some.into_iter().map(|(_, one)| one.clone()).collect();
                let inner = round.0.clone();
                async move {
                    for one in some {
                        inner.measure(&one).await;
                    }
                }
            };
            tokio::join!(each(even), each(odd));
        };
        let (background, scope) = (&self.of.background, &self.of.scope);
        background.fork("Folders.measure", scope, work);
    }

    async fn measure(&self, candidate: &Candidate) {
        let bytes = size_of_all(candidate).await;
        let unshipped = self.unshipped(candidate).await;
        // Where git can't say what its branch has more of, it is one git can't read.
        let unread = unshipped
            .is_none()
            .then(|| held(FolderHold::Unreadable, None));
        let measured = Facts {
            bytes,
            lost: self.lost(candidate).await.or(unread),
            unshipped: unshipped == Some(true),
            at: self.now(),
        };
        locked(&self.facts).insert(candidate.task_id.clone(), measured);
    }

    /// Whether a folder stays by itself as things stand: something holds it, or it isn't finished after all.
    async fn stays_by(&self, candidate: &Candidate) -> bool {
        self.running_from(candidate)
            || self.still_there(candidate).is_some()
            || self.opened_lately(candidate)
            || self.lost(candidate).await.is_some()
            || self.unshipped(candidate).await != Some(false)
    }

    /// Those of `all` nothing holds as things stand, chosen to go so; each is asked again as it goes.
    async fn free(&self, all: Vec<Candidate>, why: Why, wait: FolderWait) -> Vec<Chosen> {
        let mut chosen = Vec::new();
        for candidate in all {
            if !self.stays_by(&candidate).await {
                chosen.push(Chosen {
                    days: wait_days(wait, candidate.kind),
                    candidate,
                    why,
                    seen: None,
                });
            }
        }
        chosen
    }

    /// Removes a finished task's folders, by hand or not. What holds them is asked again while nothing can start on its
    /// thread, bring them back, open them or start running from them.
    async fn remove_task(&self, chosen: &Chosen, actor_id: &str) -> Result<Went, CouldNot> {
        let task = &chosen.candidate.task_id;
        let in_use = || match chosen.why {
            Why::Hand => Went::Refused(
                ErrorCode::TaskRefused {
                    why: TaskRefusal::FolderInUse,
                }
                .into(),
            ),
            _ => Went::Not,
        };
        // Nothing starts on the task's thread while its folders go.
        let Some(_quiet) = self.of.going.keep_quiet(task.clone()).await else {
            return Ok(in_use());
        };
        let go = async {
            // As it is now: it may have gone back to work, come back, been opened, changed or started running meanwhile.
            let mut all = self.candidates().await?.into_iter();
            let Some(now) = all.find(|one| one.task_id == *task) else {
                return Ok(Went::Not);
            };
            // Its project removed meanwhile: held back from the sweep, and only Clean up or Remove take it.
            if now.removed && matches!(chosen.why, Why::Wait | Why::Low) {
                return Ok(Went::Not);
            }
            // Its lead's work still on its worker, or coming back from it as its idle lead stops: it comes into this folder.
            if let Some(there) = self.still_there(&now) {
                return Ok(match chosen.why {
                    Why::Hand => Went::Refused(there.code().into()),
                    _ => Went::Not,
                });
            }
            if self.running_from(&now) {
                return Ok(in_use());
            }
            let lost = self.lost(&now).await;
            if chosen.why == Why::Hand {
                if let Some(lost) = &lost
                    && !(chosen.seen.as_ref())
                        .is_some_and(|seen| (seen.why, seen.count) == (lost.why, lost.count))
                {
                    let what = Some(ChangedSinceSeenWhat::Folder);
                    return Ok(Went::Refused(ErrorCode::ChangedSinceSeen { what }.into()));
                }
            } else if lost.is_some()
                || self.opened_lately(&now)
                || self.unshipped(&now).await != Some(false)
            {
                return Ok(Went::Not);
            }
            // What still runs from them, from before it settled, stops first, and the person's terminals in them close.
            let stops = self
                .of
                .going
                .folders_go(now.project_id.clone(), now.task_id.clone());
            stops.await;
            // Measured again, as it is now: what it holds may have changed since it was listed.
            let bytes = size_of_all(&now).await;
            let unreadable = lost.is_some_and(|lost| lost.why == FolderHold::Unreadable);
            self.remove_folders(&now, chosen, unreadable, bytes, actor_id)
                .await?;
            Ok(Went::Gone(bytes))
        };
        self.of.folders.with_folder(task, go).await
    }

    /// Removes a task's folders, and marks each removed once nothing of it is left. Fails at the first that stays; those
    /// before it are removed.
    async fn remove_folders(
        &self,
        now: &Candidate,
        chosen: &Chosen,
        unreadable: bool,
        bytes: Option<u64>,
        actor_id: &str,
    ) -> Result<(), CouldNot> {
        let paths: Vec<PathBuf> = now.folders.iter().map(|one| one.path.clone()).collect();
        // Gone already, as one deleted by hand: only marked so, with nothing said of Althar removing it.
        let is_here = |path: &PathBuf| there(path) || there(&aside_of(path));
        let here = on_disk(move || paths.iter().any(is_here)).await;
        let by_hand = chosen.why == Why::Hand;
        for folder in &now.folders {
            let (git, setups) = (&self.of.git, &self.of.setups);
            let going = async {
                removal::remove(git, setups, folder, by_hand && unreadable).await?;
                let (folder, actor, why) = (folder.clone(), actor_id.to_owned(), chosen.why);
                let write = move |writing: &Writing<'_>| {
                    removal::cleaned(writing, &folder, why, bytes, &actor)
                };
                self.of.ledger.write(None, write).await?;
                Ok::<_, CouldNot>(())
            };
            // Its setup is stopped first, as one still under way would start things after it was torn down.
            setups.while_they_go([folder.id.as_str()], going).await?;
        }
        // Its own folder, its worktrees gone, and only one that is its alone: by hand with whatever its agents wrote there,
        // which the person was told goes; by itself only once nothing is left in it but tools' state and placeholders.
        for own in &now.task_folders {
            if by_hand {
                erase(&own.path).await?;
            } else {
                let path = own.path.clone();
                on_disk(move || own_files::erase_empty(&path)).await;
            }
        }
        if let Some(first) = now.folders.first().filter(|one| one.writes) {
            removal::erase_reviews(first).await;
        }
        locked(&self.facts).remove(&now.task_id);
        self.of.going.folders_gone(now.task_id.clone()).await;
        if here == Some(false) && !by_hand {
            return Ok(());
        }
        let (task, words) = (
            now.task_id.clone(),
            gone_words(chosen.why, chosen.days, bytes),
        );
        self.of
            .ledger
            .write(None, move |writing| say_gone(writing, &task, &words))
            .await?;
        Ok(())
    }

    /// Removes what it is given, one by one: what it freed, the sizes of what went as they were measured, and how many
    /// couldn't go, as a folder that stays. The disk's free space says what it freed only where a size couldn't be measured:
    /// other writes move it by as much as a worktree frees. A refusal, by hand, is said instead. With `enough`, a share of
    /// the disk free, it stops there.
    async fn remove_all(
        &self,
        chosen: Vec<Chosen>,
        actor_id: &str,
        enough: Option<f64>,
    ) -> Result<FoldersFreed, ActError> {
        let before = self.disk().await;
        let (mut failed, mut measured, mut unknown) = (0, 0_u64, false);
        for one in &chosen {
            if let Some(enough) = enough
                && self
                    .disk()
                    .await
                    .is_none_or(|disk| share_free(disk) >= enough)
            {
                break;
            }
            match self.remove_task(one, actor_id).await {
                Ok(Went::Gone(Some(bytes))) => measured = measured.saturating_add(bytes),
                Ok(Went::Gone(None)) => unknown = true,
                Ok(Went::Not) => {}
                Ok(Went::Refused(refused)) => return Err(refused),
                Err(error) => {
                    tracing::warn!(error = %error, "A finished task’s folder couldn’t be removed");
                    failed += 1;
                }
            }
        }
        if !unknown {
            return Ok(freed(measured, failed));
        }
        let after = self.disk().await;
        let more = match (before, after) {
            (Some(before), Some(after)) => after.free.saturating_sub(before.free),
            _ => 0,
        };
        Ok(freed(measured.max(more), failed))
    }

    async fn sweep_logged(&self) {
        if let Err(error) = self.sweep().await {
            tracing::warn!(place = "Folders.sweep", error = %error, "Could not sweep finished tasks' folders");
        }
    }

    async fn sweep(&self) -> Result<(), ActError> {
        let _one = self.one.lock().await;
        // What was to go already, whatever the person chose of what goes by itself.
        finish_asides(&self.of.worktree_root.now()).await;
        let wait = self.wait().await?;
        if wait == FolderWait::Never {
            return Ok(());
        }
        let now = self.now();
        // A removed project's are held back while it is gone, as it comes back as it was; Settings lists them, and Clean up
        // takes them.
        let mut oldest = self.candidates().await?;
        oldest.retain(|one| !one.removed);
        oldest.sort_by_key(|one| one.clock);
        let due = |one: &Candidate| {
            wait_days(wait, one.kind).is_some_and(|days| one.clock + days * DAY <= now)
        };
        let (up, rest): (Vec<_>, Vec<_>) = oldest.into_iter().partition(due);
        let system = self.of.instance.system_id.clone();
        let up = self.free(up, Why::Wait, wait).await;
        self.remove_all(up, &system, None).await?;
        // A wait the person chose gives way when the disk runs low: the oldest finished folders first, whatever their wait,
        // until there is enough, and only folders on that disk, since removing one elsewhere frees nothing here.
        if !self.disk().await.is_some_and(|disk| share_free(disk) < LOW) {
            return Ok(());
        }
        let (device, root) = (self.of.disks.device, self.of.worktree_root.now());
        let here = on_disk(move || {
            let Some(low) = device(&root) else {
                return Vec::new();
            };
            let on_it = |one: &Candidate| {
                let folders = one.folders.iter().map(|folder| &folder.path);
                let own = one.task_folders.iter().map(|own| &own.path);
                let devices: HashSet<Option<u64>> =
                    folders.chain(own).map(|path| device(path)).collect();
                devices == HashSet::from([Some(low)])
            };
            rest.into_iter().filter(on_it).collect()
        });
        let here = here.await.unwrap_or_default();
        let here = self.free(here, Why::Low, wait).await;
        self.remove_all(here, &system, Some(ROOMY)).await?;
        Ok(())
    }
}

fn share_free(disk: Disk) -> f64 {
    disk.free as f64 / disk.total as f64
}

/// Says in a task's thread that its folder went, as a line across it.
fn say_gone(writing: &Writing<'_>, task_id: &str, words: &str) -> Result<(), ActError> {
    let thread = writing.read(|connection| task_thread_of(connection, task_id))?;
    if let Some(thread) = thread {
        let at = At::of(&thread.project_id, &thread.id);
        let notice = content!(Notice; "source" => "runtime", "severity" => "info", "title" => words,
            "description" => None::<String>, "role" => "folder");
        add_item(writing, &at, &notice)?;
    }
    Ok(())
}
