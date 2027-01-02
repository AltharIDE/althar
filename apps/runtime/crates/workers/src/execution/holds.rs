//! The task folders open on workers (`Hold`, packages/runtime/src/api/workerWorkspace/execution.ts): the run the workspace started
//! there for each, and everything of the task that works in it, each counted. A worker that starts agents beside its run's own keeps
//! a folder open while anything of the task uses it, and it closes once the last of them ends and all of its work was pushed: until
//! then the worker's checkout is the task's only copy of what was done there. On an older worker its lead is the run's own agent,
//! and the folder lasts as long as that lead does.
//!
//! What is known of them is under one lock ([`Holds`]), never held while the pool is asked anything: the pool asks this what holds
//! an update back.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio_util::sync::CancellationToken;

use super::Execution;
use super::record::{Entry, FolderRecord};
use super::said::Behind;
use crate::enrolled::{Resume, WaitsFor};
use crate::folder::canvases::Digests;
use crate::folder::{GitState, Limits};
use crate::runs::files::Ref;
use crate::runs::process::{Process, SetupReport};
use crate::runs::settled::Refused;
use crate::runs::updates::UpdateState;

/// How long a task's folder taken up again after the workspace restarted stays open with nothing using it: its lead, or a command
/// run again, joins it as it was rather than a folder opened afresh.
pub(super) const TAKEN_UP_FOR: Duration = Duration::from_mins(10);

/// What went to a worker as a folder opened there, all of its repositories together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WentThere {
    pub bytes: u64,
    /// It carried only what the worker's copy of the history lacked.
    pub is_thin: bool,
    /// The worker keeps the history it was sent, so its next send carries only what's new.
    pub keeps: bool,
}

/// What opening a folder found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    pub setup: Option<SetupReport>,
    pub sent: Option<WentThere>,
}

/// A repository of an open folder: its worktree here, and its folder there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Repository {
    pub worktree: String,
    pub directory: String,
    pub folder_id: Option<String>,
}

/// A task's folder open on a worker.
#[derive(Debug)]
pub(super) struct Hold {
    pub id: u64,
    pub worker_id: String,
    pub project_id: String,
    pub folder_id: String,
    pub process: Process,
    /// Several things of the task may work in it, each counted.
    pub is_shared: bool,
    /// Opened with no agent of its own, and kept by the worker through the workspace's absence, to take up again.
    pub is_kept: bool,
    pub repositories: Vec<Repository>,
    pub tool_port: u16,
    pub workspace_tool_port: u16,
    /// What a helper's copy sent to the worker may leave out.
    pub limits: Limits,
    pub opened: Opened,
}

impl Hold {
    /// The task it is of, by its own worktree: the first repository's where it has several.
    pub fn task(&self) -> &str {
        let first = self.repositories.first();
        first.map_or(&self.folder_id, |one| &one.worktree)
    }

    /// The folder above a repository set's repositories, where its lead works and its canvases are, on the workspace: none for a task of
    /// one repository, whose canvases are in its checkout.
    pub fn root(&self) -> Option<PathBuf> {
        let first = self
            .repositories
            .first()
            .filter(|_| self.repositories.len() > 1)?;
        Path::new(&first.worktree).parent().map(Path::to_owned)
    }

    /// Where its canvases are, here and there, by the folder's id there: above a repository set's repositories, where the worker takes files
    /// there, else in the checkout, which carries none to the workspace by itself, as git ignores them.
    pub fn canvas_places(&self) -> Vec<(PathBuf, String)> {
        if let Some(root) = self.root() {
            let takes = self.process.facts.offers.folder_files;
            return takes.then(|| (root, String::new())).into_iter().collect();
        }
        let of = |one: &Repository| {
            let folder_id = one.folder_id.clone().unwrap_or_default();
            (PathBuf::from(&one.worktree), folder_id)
        };
        self.repositories.iter().map(of).collect()
    }

    pub fn repository(&self, worktree: &str) -> Option<&Repository> {
        self.repositories
            .iter()
            .find(|one| one.worktree == worktree)
    }

    /// Whether anything of it can be asked now, or once its worker is back.
    fn is_its(&self) -> bool {
        self.process.owns_run() || self.process.is_away()
    }
}

/// What uses a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Uses {
    Agent,
    Command,
    /// A push of the task's branch from it, which changes nothing of its work.
    Push,
}

/// Stops something that runs in a folder: done once its worker confirms it.
pub(super) type Stops = Arc<dyn Fn() -> BoxFuture<'static, Result<(), Refused>> + Send + Sync>;

/// What the workspace last took of a repository there.
#[derive(Clone, Debug)]
pub(super) struct Stood {
    pub base: GitState,
    /// The commit the folder last sent back of its checkout, which it has.
    pub came: Option<String>,
}

/// How a folder stands.
struct Now {
    hold: Arc<Hold>,
    agents: usize,
    commands: usize,
    pushing: usize,
    /// How many are starting in it: a move waits for them to start, and stops them too.
    starting: usize,
    /// Taken up after a restart, held a while for its lead or a command to join.
    is_lingering: bool,
    /// Something ran in it since its work was last pushed.
    is_unpushed: bool,
    /// The repositories whose last push took all of their work, nothing running there.
    pushed_clean: HashSet<String>,
    /// What ran in it was stopped by a move, each confirmed, and nothing has started since.
    is_stilled: bool,
    /// Its task settled, or moved off: it closes once nothing uses it, pushed or not.
    is_settled: bool,
    canvases: Option<Digests>,
    /// Some of the workspace's canvases didn't get there as it opened: one the worker hasn't isn't one it removed.
    canvases_unsent: bool,
    running: HashMap<u64, Stops>,
    /// By repository, in their order.
    stood: Vec<Stood>,
}

impl Now {
    fn uses(&self) -> usize {
        self.agents + self.commands + self.pushing
    }

    fn is_in_use(&self, holds: &HashMap<String, HashSet<String>>) -> bool {
        let reserved = holds.get(&self.hold.worker_id);
        !self.hold.is_shared
            || self.uses() + self.starting > 0
            || reserved.is_some_and(|folders| folders.contains(&self.hold.folder_id))
    }

    fn record(&self) -> FolderRecord {
        let entries = self.hold.repositories.iter().zip(&self.stood);
        let entries = entries.map(|(one, stood)| Entry {
            worktree: one.worktree.clone(),
            directory: one.directory.clone(),
            folder_id: one.folder_id.clone(),
            base: stood.base.clone(),
            pending: None,
            settled: false,
        });
        FolderRecord {
            project_id: self.hold.project_id.clone(),
            folder_id: self.hold.folder_id.clone(),
            entries: entries.collect(),
            canvases: self.canvases.clone(),
            let_go: false,
            pushed: !self.is_unpushed,
        }
    }
}

/// Where a folder closed without its last changes coming back.
#[derive(Clone, Debug)]
pub(super) struct FellBehind {
    pub worker_id: String,
    pub why: Behind,
    pub words: String,
}

/// What is known of the folders open on workers.
#[derive(Default)]
pub(super) struct Holds {
    next: u64,
    /// Those not closed.
    now: HashMap<u64, Now>,
    /// Each worktree of a task whose folder is open on its worker, by the hold it is in.
    open: HashMap<String, u64>,
    /// Holds closing, by the task's own worktree, over once each has: the task opening again there waits for it.
    pub closing: HashMap<String, CancellationToken>,
    pub behind: HashMap<String, FellBehind>,
    /// Runs whose folder's last changes come back as their worker reconciles them, each over once that try is.
    pub bringing: HashMap<String, CancellationToken>,
    /// Each worktree whose task's folder is opening on its worker now, or being taken up again, over once that is.
    pub opening: HashMap<String, CancellationToken>,
    /// Refs the workspace brought for a task's worktree, the latest last: brought again each time its folder opens on its worker.
    pub carried: HashMap<String, Vec<Ref>>,
    /// Task folders moving off a worker, by worker and worktree: nothing opens them there until the move is done.
    pub barred: HashSet<(String, String)>,
    /// Where each worktree's task was last placed by a move here, none for the workspace.
    pub placed: HashMap<String, Option<String>>,
    /// How many times each worktree's folder moved: an opening under way as one did doesn't take hold.
    pub moves: HashMap<String, u64>,
    /// The folders each worker is being readied for: an older release is held to that one task meanwhile.
    pub preparing: HashMap<String, HashSet<String>>,
    /// The folders held on each worker for a start that hasn't opened there yet: each used once, by its open.
    pub reserved: HashMap<String, HashSet<String>>,
    /// The workers being told which task folders to keep, and whether to be told once more.
    pub telling: HashMap<String, bool>,
    /// The workspace's own tools' port, which a folder taken up after a restart reaches its tools by.
    pub workspace_tools: Option<u16>,
}

impl Holds {
    /// What a worker is being readied for, or held for about to be.
    pub fn readying(&self, worker_id: &str) -> Option<&String> {
        let mut folders = [&self.preparing, &self.reserved]
            .into_iter()
            .filter_map(|of| of.get(worker_id));
        folders.find_map(|folders| folders.iter().next())
    }

    pub fn moves_of(&self, worktrees: &[String]) -> u64 {
        let moves = worktrees.iter().filter_map(|one| self.moves.get(one));
        moves.sum()
    }

    pub fn is_barred(&self, worker_id: &str, worktree: &str) -> bool {
        let one = (worker_id.to_owned(), worktree.to_owned());
        self.barred.contains(&one)
    }

    /// Whether a worktree's task was placed elsewhere since.
    pub fn is_elsewhere(&self, worker_id: &str, worktree: &str) -> bool {
        let placed = self.placed.get(worktree);
        placed.is_some_and(|placed| placed.as_deref() != Some(worker_id))
    }

    fn hold_on(&self, worktree: &str) -> Option<&Now> {
        self.now.get(self.open.get(worktree)?)
    }

    pub fn is_open(&self, worktree: &str) -> bool {
        self.open.contains_key(worktree)
    }
}

/// An open folder, by the repository it was asked for.
#[derive(Clone, Debug)]
pub(super) struct Found {
    pub hold: Arc<Hold>,
    pub repository: Repository,
}

impl Execution {
    pub(super) fn holds(&self) -> MutexGuard<'_, Holds> {
        // Each thing done to it is whole before the lock is let go of.
        self.0.holds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, hold: &Hold, change: impl FnOnce(&mut Now) -> T) -> Option<T> {
        self.holds().now.get_mut(&hold.id).map(change)
    }

    pub(super) fn is_closed(&self, hold: &Hold) -> bool {
        !self.holds().now.contains_key(&hold.id)
    }

    /// The folder a worktree is open in, whosever.
    pub(super) fn found(&self, worktree: &str) -> Option<Found> {
        let holds = self.holds();
        let hold = holds.hold_on(worktree)?.hold.clone();
        let repository = hold.repository(worktree)?.clone();
        Some(Found { hold, repository })
    }

    /// The open folder of a worktree, for this worker and project, while its run is still the worker's: away, as when the connection
    /// to its worker dropped, it is still the task's.
    pub(super) fn hold_at(
        &self,
        worker_id: &str,
        project_id: &str,
        worktree: &str,
    ) -> Option<Found> {
        let found = self.found(worktree)?;
        let is_asked = found.hold.worker_id == worker_id && found.hold.project_id == project_id;
        (is_asked && found.hold.is_its()).then_some(found)
    }

    /// The task folders open on a worker now.
    pub(super) fn holds_on(&self, worker_id: &str) -> Vec<Arc<Hold>> {
        let holds = self.holds();
        let holds = holds.now.values().map(|now| &now.hold);
        let mut its: Vec<Arc<Hold>> = holds
            .filter(|one| one.worker_id == worker_id)
            .cloned()
            .collect();
        its.sort_by_key(|one| one.id);
        its
    }

    /// Registers a folder open on a worker, by its worktrees: `unpushed`, taken up again with work there that wasn't pushed.
    pub(super) fn holds_now(
        &self,
        make: impl FnOnce(u64) -> Hold,
        stood: Vec<GitState>,
        unpushed: bool,
    ) -> Arc<Hold> {
        // Open again here: what was said of a folder its worker stopped keeping is past.
        let hold = {
            let mut holds = self.holds();
            holds.next += 1;
            let hold = Arc::new(make(holds.next));
            for one in &hold.repositories {
                holds.behind.remove(&one.worktree);
                holds.open.insert(one.worktree.clone(), hold.id);
            }
            let stood = stood.into_iter().map(|base| Stood { base, came: None });
            let now = Now {
                hold: hold.clone(),
                agents: 0,
                commands: 0,
                pushing: 0,
                starting: 0,
                is_lingering: false,
                is_unpushed: unpushed,
                pushed_clean: HashSet::new(),
                is_stilled: false,
                is_settled: false,
                canvases: None,
                canvases_unsent: false,
                running: HashMap::new(),
                stood: stood.collect(),
            };
            holds.now.insert(hold.id, now);
            hold
        };
        if let Some(ledger) = self.ledger() {
            for lost in ledger.lost_folders().unwrap_or_default() {
                let record = FolderRecord::read(&lost.record);
                let is_its = |record: &FolderRecord| {
                    hold.repositories
                        .iter()
                        .any(|one| record.has(&one.worktree))
                };
                if record.as_ref().is_some_and(is_its) {
                    logged(ledger.drop_folder(&lost.run_id));
                }
            }
        }
        self.saves(&hold);
        hold
    }

    /// Keeps what taking a kept folder up again needs: nothing for one the worker doesn't keep.
    fn saves(&self, hold: &Hold) {
        if !hold.is_kept {
            return;
        }
        let record = self.with(hold, |now| now.record());
        if let (Some(record), Some(ledger)) = (record, self.ledger()) {
            logged(ledger.keep_folder(&hold.process.run_id, &record.stored()));
        }
    }

    /// A kept folder let go while its worker is away: its stop can't reach the worker, which keeps its run going, so the stop is owed,
    /// kept with the folder's record. As the worker comes back, its run is stopped there rather than taken up.
    fn owes_stop(&self, hold: &Hold) {
        let Some(ledger) = self.ledger().filter(|_| hold.is_kept) else {
            return;
        };
        if hold.process.owns_run() {
            return;
        }
        let run_id = &hold.process.run_id;
        let kept = ledger.folder_of(&hold.worker_id, run_id).ok().flatten();
        let Some(record) = kept.and_then(|kept| FolderRecord::read(&kept)) else {
            return;
        };
        let owes = FolderRecord {
            let_go: true,
            ..record
        };
        logged(ledger.keep_folder(run_id, &owes.stored()));
        self.fell_behind(hold, Behind::Stopped);
    }

    pub(super) fn fell_behind(&self, hold: &Hold, why: Behind) {
        for one in &hold.repositories {
            self.falls_behind(&one.worktree, &hold.worker_id, why, None);
        }
    }

    pub(super) fn falls_behind(
        &self,
        worktree: &str,
        worker_id: &str,
        why: Behind,
        words: Option<String>,
    ) {
        let words = words.unwrap_or_else(|| self.name_of(worker_id).behind(why));
        let fell = FellBehind {
            worker_id: worker_id.to_owned(),
            why,
            words,
        };
        self.holds().behind.insert(worktree.to_owned(), fell);
    }

    /// Forgets a folder that closed: true where it was open until now.
    fn forgets(&self, hold: &Hold) -> bool {
        let was = {
            let mut holds = self.holds();
            let was = holds.now.remove(&hold.id).is_some();
            holds.open.retain(|_, id| *id != hold.id);
            was
        };
        if was {
            self.releases_idle(&hold.worker_id);
        }
        was
    }

    /// Closes a folder: its run stopped there, which removes the worker's checkout. A folder whose worker is away as it is let go of
    /// owes its stop, made once the worker is back. Over once its worker says it stopped.
    pub(super) fn closes(&self, hold: &Arc<Hold>) -> CancellationToken {
        let over = CancellationToken::new();
        if self.is_closed(hold) {
            over.cancel();
            return over;
        }
        self.owes_stop(hold);
        self.ends(hold)
    }

    /// The same, whatever its worker: as one that didn't open after all.
    pub(super) fn ends(&self, hold: &Arc<Hold>) -> CancellationToken {
        let over = CancellationToken::new();
        let task = hold.task().to_owned();
        self.holds().closing.insert(task, over.clone());
        self.forgets(hold);
        let (own, hold, done) = (self.clone(), hold.clone(), over.clone().drop_guard());
        self.background()
            .fork("Workers.closeFolder", &self.0.scope, async move {
                // How it ended is its worker's to say, and its ledger's to keep.
                let _ = hold.process.stop().await;
                drop(done);
                let mut holds = own.holds();
                let is_past = |over: &CancellationToken| over.is_cancelled();
                if holds.closing.get(hold.task()).is_some_and(is_past) {
                    holds.closing.remove(hold.task());
                }
            });
        over
    }

    /// Lets a shared folder go once nothing uses it: only where all of its work was pushed, or its task settled or moved off. Until
    /// then it stays open, idle, the worker's checkout being the task's only copy of what was done there.
    pub(super) fn lets_go(&self, hold: &Arc<Hold>) {
        let goes = self.with(hold, |now| {
            (now.uses() == 0).then_some(!now.is_unpushed || now.is_settled)
        });
        match goes.flatten() {
            None => {}
            // The update may have been requested before this last agent, command or push finished. Only the stream is given up:
            // stopping the run could discard the task's only copy of its work.
            Some(false) => self.releases_idle(&hold.worker_id),
            Some(true) => drop(self.closes(hold)),
        }
    }

    pub(super) fn update_of(&self, worker_id: &str) -> Option<UpdateState> {
        self.open()?.pool().update_of(worker_id)
    }

    /// Whether a worker was asked to update, and not yet told: it updates before its next task.
    pub(super) fn is_update_asked(&self, worker_id: &str) -> bool {
        let update = self.update_of(worker_id);
        update.as_ref().is_some_and(UpdateState::is_pending)
    }

    /// Lets a worker's idle streams go together, for its update: while another task has a terminal or agent there, detaching just one
    /// folder couldn't start the update, and would strand that task until a stream takes it up.
    pub(super) fn releases_idle(&self, worker_id: &str) {
        if !self.is_update_asked(worker_id) {
            return;
        }
        let idle: Vec<Arc<Hold>> = {
            let holds = self.holds();
            let its = || {
                holds
                    .now
                    .values()
                    .filter(|now| now.hold.worker_id == worker_id)
            };
            if its().any(|now| now.is_in_use(&holds.reserved)) {
                return;
            }
            let waits = its().filter(|now| !now.is_settled && now.is_unpushed);
            waits.map(|now| now.hold.clone()).collect()
        };
        for hold in idle.iter().filter(|hold| hold.process.owns_run()) {
            hold.process.release();
        }
    }

    /// What an update asked of a worker waits for of this workspace's, by the task folder's worktree.
    pub(super) fn update_waits_for(&self, worker_id: &str) -> Vec<(String, WaitsFor)> {
        let mut waits: Vec<(Arc<Hold>, WaitsFor)> = {
            let holds = self.holds();
            let its = holds
                .now
                .values()
                .filter(|now| now.hold.worker_id == worker_id);
            let used = its.filter(|now| now.is_in_use(&holds.reserved));
            let why = |now: &Now| match now.commands {
                0 => WaitsFor::Work,
                _ => WaitsFor::Commands,
            };
            used.map(|now| (now.hold.clone(), why(now))).collect()
        };
        waits.retain(|(hold, _)| hold.process.owns_run());
        waits.sort_by_key(|(hold, _)| hold.id);
        let waits = waits.into_iter();
        waits
            .map(|(hold, why)| (hold.task().to_owned(), why))
            .collect()
    }

    /// Holds a folder taken up after a restart for a while, for its lead or a command to join.
    pub(super) fn lingers(&self, hold: &Arc<Hold>) {
        self.with(hold, |now| {
            now.agents += 1;
            now.is_lingering = true;
        });
        let (own, held) = (self.clone(), hold.clone());
        self.background()
            .run("Workers.takenUp", &self.0.scope, |_| async move {
                tokio::select! {
                    () = tokio::time::sleep(TAKEN_UP_FOR) => own.ends_linger(&held),
                    _ = held.process.exit.known_then() => {}
                }
            });
        if self.is_update_asked(&hold.worker_id) {
            self.ends_linger(hold);
        }
    }

    /// A folder taken up after a restart stops being held for its lead or a command to join.
    pub(super) fn ends_linger(&self, hold: &Arc<Hold>) {
        let ended = self.with(hold, |now| {
            let was = std::mem::take(&mut now.is_lingering);
            now.agents -= usize::from(was);
            was
        });
        if ended == Some(true) {
            self.lets_go(hold);
        }
    }

    /// Keeps a shared folder open, and closes it as its run ends, or the worker goes: what uses it hears so as its own processes end.
    /// One the worker keeps is taken up again as it comes back; one it doesn't keep took with it what wasn't pushed.
    pub(super) fn watches(&self, hold: &Arc<Hold>) {
        // Its own agent, where it has one, is never spoken to: what it may print is read and let go.
        let mut output = hold.process.take_output();
        let (own, hold) = (self.clone(), hold.clone());
        self.background()
            .run("Workers.folder", &self.0.scope, |_| async move {
                let printed = async {
                    while let Some(output) = &mut output
                        && output.recv().await.is_some()
                    {}
                    std::future::pending::<()>().await;
                };
                tokio::select! {
                    _ = hold.process.exit.known_then() => {}
                    () = printed => {}
                }
                if own.forgets(&hold) {
                    let why = match hold.is_kept {
                        true => Behind::Kept,
                        false => Behind::Offline,
                    };
                    own.fell_behind(&hold, why);
                }
            });
    }

    /// Counts a use of a folder for as long as what this gives is held: once the last is let go of, the folder may go.
    pub(super) fn uses(&self, hold: &Arc<Hold>, kind: Uses) -> Using {
        let began = self.with(hold, |now| {
            match kind {
                Uses::Agent => now.agents += 1,
                Uses::Command => now.commands += 1,
                Uses::Push => {
                    now.pushing += 1;
                    return false;
                }
            }
            // What runs there may change its work: the worker's copy of it is the task's only one until it is pushed.
            now.is_stilled = false;
            now.pushed_clean.clear();
            !std::mem::replace(&mut now.is_unpushed, true)
        });
        if began == Some(true) {
            self.saves(hold);
        }
        Using {
            own: self.clone(),
            hold: hold.clone(),
            kind,
        }
    }

    /// Something starting in a folder, counted as starting until it runs there or doesn't.
    pub(super) fn starting(&self, hold: &Arc<Hold>) -> Starting {
        self.with(hold, |now| now.starting += 1);
        Starting {
            own: self.clone(),
            hold: hold.clone(),
        }
    }

    /// Counts what runs in a folder as running, stopped by a move before its last push, for as long as what this gives is held.
    pub(super) fn runs(&self, hold: &Arc<Hold>, stops: Stops) -> Running {
        let id = {
            let mut holds = self.holds();
            holds.next += 1;
            let id = holds.next;
            if let Some(now) = holds.now.get_mut(&hold.id) {
                now.running.insert(id, stops);
            }
            id
        };
        Running {
            own: self.clone(),
            hold: hold.clone(),
            id,
        }
    }

    /// Whether anything of a folder is moving off its worker: nothing more starts there once the move begins.
    pub(super) fn is_moving(&self, hold: &Hold) -> bool {
        let holds = self.holds();
        let mut its = hold.repositories.iter();
        its.any(|one| holds.is_barred(&hold.worker_id, &one.worktree))
    }

    pub(super) fn starting_in(&self, hold: &Hold) -> usize {
        self.with(hold, |now| now.starting).unwrap_or(0)
    }

    /// What runs in a folder, each by how it is stopped: taken, as one stopped runs no more.
    pub(super) fn takes_running(&self, hold: &Hold) -> Vec<Stops> {
        let taken = self.with(hold, |now| std::mem::take(&mut now.running));
        taken.unwrap_or_default().into_values().collect()
    }

    /// Whether a folder has work that wasn't pushed, and whether all that ran there was stopped: said so from here on.
    pub(super) fn stills(&self, hold: &Hold) -> Option<bool> {
        let was = self.with(hold, |now| {
            (now.is_unpushed).then(|| std::mem::replace(&mut now.is_stilled, true))
        });
        was.flatten()
    }

    pub(super) fn is_unpushed(&self, hold: &Hold) -> bool {
        self.with(hold, |now| now.is_unpushed).unwrap_or(false)
    }

    /// Its agents and its commands.
    pub(super) fn counts(&self, hold: &Hold) -> Option<(usize, usize)> {
        self.with(hold, |now| (now.agents, now.commands))
    }

    pub(super) fn settles(&self, hold: &Arc<Hold>) {
        self.with(hold, |now| now.is_settled = true);
        self.ends_linger(hold);
        self.lets_go(hold);
    }

    /// Where a repository of an open folder stood as the workspace last took of it.
    pub(super) fn stood(&self, hold: &Hold, worktree: &str) -> Option<Stood> {
        let at = hold
            .repositories
            .iter()
            .position(|one| one.worktree == worktree)?;
        self.with(hold, |now| now.stood.get(at).cloned()).flatten()
    }

    /// A push of a repository's work took it as far as `commit`. All of it there is on its way now, where nothing there is uncommitted
    /// and nothing runs: once each of its repositories is, the folder may close.
    pub(super) fn was_pushed(&self, hold: &Arc<Hold>, worktree: &str, commit: &str, dirty: bool) {
        let at = hold
            .repositories
            .iter()
            .position(|one| one.worktree == worktree);
        let all = self.with(hold, |now| {
            if let Some(stood) = at.and_then(|at| now.stood.get_mut(at)) {
                stood.came = Some(commit.to_owned());
            }
            // Held only by its taking up after a restart, or all that ran there stopped by a move, nothing writes there.
            let using = match now.is_stilled {
                true => 0,
                false => now.agents - usize::from(now.is_lingering) + now.commands,
            };
            if !dirty && using == 0 {
                now.pushed_clean.insert(worktree.to_owned());
            } else {
                now.pushed_clean.remove(worktree);
            }
            let mut its = hold.repositories.iter();
            let all = its.all(|one| now.pushed_clean.contains(&one.worktree));
            all && std::mem::take(&mut now.is_unpushed)
        });
        if all == Some(true) {
            self.saves(hold);
            self.lets_go(hold);
        }
    }

    /// The workspace and the worker have these canvases now: kept, to tell later which changed one since.
    pub(super) fn agrees_on(&self, hold: &Hold, canvases: Digests) {
        self.with(hold, |now| now.canvases = Some(canvases));
        self.saves(hold);
    }

    /// Some of the workspace's canvases didn't get there as it opened.
    pub(super) fn canvases_stay(&self, hold: &Hold) {
        self.with(hold, |now| now.canvases_unsent = true);
    }

    pub(super) fn has_all_canvases(&self, hold: &Hold) -> bool {
        self.with(hold, |now| !now.canvases_unsent) == Some(true)
    }

    /// Whether a returning task can join or open again its folder on a worker, or its kept run hasn't connected again yet.
    pub(super) fn resumes(&self, worker_id: &str, folder_id: &str) -> Option<Resume> {
        let open = self.holds_on(worker_id);
        // A detached run must attach again before it can take a helper: a second copy is never opened over it.
        match open.iter().find(|hold| hold.folder_id == folder_id) {
            Some(hold) if hold.process.is_away() => Some(Resume::Away),
            Some(hold) => (hold.is_shared && hold.process.owns_run()).then_some(Resume::Ready),
            None => {
                let ran = self.open()?.pool().ran_here(worker_id, folder_id);
                ran.then_some(Resume::Ready)
            }
        }
    }

    /// Holds a worker for a start in a task's folder about to be: none where an older release is at work, or it is held for that
    /// already.
    pub fn reserve(&self, worker_id: &str, folder_id: &str) -> Option<Reserved> {
        // An older release runs one task at a time; one that runs them side by side is held only in this folder.
        if !self.is_side_by_side(worker_id) && self.is_working(worker_id) {
            return None;
        }
        let mut holds = self.holds();
        let is_in = |of: &HashMap<String, HashSet<String>>| {
            of.get(worker_id)
                .is_some_and(|folders| folders.contains(folder_id))
        };
        if is_in(&holds.preparing) || is_in(&holds.reserved) {
            return None;
        }
        let held = holds.reserved.entry(worker_id.to_owned()).or_default();
        held.insert(folder_id.to_owned());
        Some(Reserved {
            own: self.clone(),
            worker_id: worker_id.to_owned(),
            folder_id: folder_id.to_owned(),
        })
    }

    /// Stops what an older worker holds that is no lead's here any more: whether there was one. Being readied, or run by a lead here,
    /// it is in use; one that runs tasks side by side holds nothing a start waits for.
    pub fn settle(&self, worker_id: &str) -> bool {
        let is_in_use = self.is_side_by_side(worker_id)
            || self.holds().readying(worker_id).is_some()
            || !self.holds_on(worker_id).is_empty();
        match self.open().filter(|_| !is_in_use) {
            Some(open) => open.pool().stop_run(worker_id),
            None => false,
        }
    }

    /// Whether a worker is at work, or being readied for a task: taking it out would cut its tasks off, so it waits.
    pub(super) fn is_working(&self, worker_id: &str) -> bool {
        if self.holds().readying(worker_id).is_some() || !self.holds_on(worker_id).is_empty() {
            return true;
        }
        let connected = self.open().map(|open| open.pool().connected());
        let mut connected = connected.unwrap_or_default().into_iter();
        let one = connected.find(|one| one.worker_id == worker_id);
        one.is_some_and(|one| one.is_busy || one.running > 0)
    }

    pub(super) fn is_side_by_side(&self, worker_id: &str) -> bool {
        self.says(worker_id, |one| one.is_side_by_side)
    }

    /// Whether a worker keeps each task's folder for the task, not a run.
    pub(super) fn keeps_folders(&self, worker_id: &str) -> bool {
        self.says(worker_id, |one| one.keeps_folders)
    }

    fn says(&self, worker_id: &str, of: impl Fn(&crate::runs::pool::Connected) -> bool) -> bool {
        let connected = self.open().map(|open| open.pool().connected());
        let mut connected = connected.unwrap_or_default().into_iter();
        connected.any(|one| one.worker_id == worker_id && of(&one))
    }
}

/// Says in the log that what is kept of a folder couldn't be, which never stops what goes on there.
pub(super) fn logged<T>(kept: Result<T, crate::ledger::LedgerError>) {
    if let Err(error) = kept {
        tracing::warn!(%error, "What is kept of a task’s folder on its worker couldn’t be");
    }
}

/// A use of a folder, over as this is dropped.
pub(super) struct Using {
    own: Execution,
    pub hold: Arc<Hold>,
    kind: Uses,
}

impl Drop for Using {
    fn drop(&mut self) {
        self.own.with(&self.hold, |now| {
            let count = match self.kind {
                Uses::Agent => &mut now.agents,
                Uses::Command => &mut now.commands,
                Uses::Push => &mut now.pushing,
            };
            *count = count.saturating_sub(1);
        });
        self.own.lets_go(&self.hold);
    }
}

/// Something starting in a folder, until this is dropped.
pub(super) struct Starting {
    own: Execution,
    hold: Arc<Hold>,
}

impl Drop for Starting {
    fn drop(&mut self) {
        self.own.with(&self.hold, |now| now.starting -= 1);
    }
}

/// Something running in a folder, until this is dropped.
pub(super) struct Running {
    own: Execution,
    hold: Arc<Hold>,
    id: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.own
            .with(&self.hold, |now| now.running.remove(&self.id));
    }
}

/// A worker held for a start in a task's folder, until this is dropped or the folder opens.
pub struct Reserved {
    own: Execution,
    worker_id: String,
    folder_id: String,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        let was = {
            let mut holds = self.own.holds();
            takes(&mut holds.reserved, &self.worker_id, &self.folder_id)
        };
        if !was {
            return;
        }
        // A lead joining a shared folder holds it until its start ends. If the last command finished meanwhile and the lead didn't
        // start, the idle folder can now let the update go.
        self.own.releases_idle(&self.worker_id);
        self.own.readied(&self.worker_id);
    }
}

/// Takes a folder from those a worker is held or readied for: whether it was among them.
pub(super) fn takes(
    of: &mut HashMap<String, HashSet<String>>,
    worker_id: &str,
    folder_id: &str,
) -> bool {
    let Some(folders) = of.get_mut(worker_id) else {
        return false;
    };
    let was = folders.remove(folder_id);
    if folders.is_empty() {
        of.remove(worker_id);
    }
    was
}

impl Execution {
    /// Held for a start no longer: an update asked meanwhile goes now, where nothing else is readied there.
    pub(super) fn readied(&self, worker_id: &str) {
        if self.holds().readying(worker_id).is_none()
            && let Some(open) = self.open()
        {
            open.pool().retry_update(worker_id);
        }
    }
}
