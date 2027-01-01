//! A task's folder opened on a worker (`openRun` and `sharedHold`, packages/runtime/src/api/workerWorkspace/execution.ts): what the
//! task's repositories hold sent there, its setup run, and the run's own agent started, or, where the worker opens a folder with no
//! agent of its own, none, kept through the workspace's absence.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use althar_git::{Git, GitFailed};
use futures_util::{StreamExt, TryStreamExt, stream};
use tokio_util::sync::CancellationToken;

use super::Execution;
use super::folders::{Assigned, Opening, OpensFolder};
use super::holds::{Hold, Opened, Repository as HeldRepository, Uses, Using, WentThere, takes};
use crate::folder::canvases::{canvas_digests, read_canvases};
use crate::folder::{From, GitState, Limits, Prepared, prepare_folder, prepare_refs};
use crate::runs::checkout::{KNOWN_MOST, MOST_BUNDLE, MOST_SET, Repository, size_words};
use crate::runs::files::Ref;
use crate::runs::pool::{Pool, RepositoryAccess};
use crate::runs::process::{Process, SkillFile};
use crate::runs::said::unready;
use crate::runs::settled::Refused;
use crate::runs::starts::{Opens, Placement};

/// How long the task waits for a folder its worker kept to be taken up as the worker's stream comes back, before it opens one.
pub(super) const TAKING_UP_FOR: Duration = Duration::from_secs(20);
/// How often what is waited for is looked at.
pub(super) const LOOKS_EVERY: Duration = Duration::from_millis(100);
/// How many repositories are packed at once.
const PACKED_AT_ONCE: usize = 2;
const NO_LISTENER: &str = "The workspace’s worker listener is unavailable.";
/// Where the workspace keeps what it last took of a worker's work on a branch, and what it pushed of it.
pub const FROM_WORKER: &str = "refs/remotes/althar-worker/";

/// What failed in git, in the words it gives where it gives any: what is too large, and what to do.
pub(super) fn plainly(failed: &GitFailed) -> String {
    failed.reason.clone().unwrap_or_else(|| failed.to_string())
}

/// What the workspace has of what a task's folder on its worker may be at, by the workspace's worktree: its own head, the last it took
/// from there, and what it pushed of the branch. Its worker brings a folder at one of them, or at one the send builds on, in place, and
/// sets aside anything else it has first.
async fn kept_folder_known(git: &Git, worktree: &Path) -> Vec<String> {
    let branch = git
        .outcome(worktree, ["symbolic-ref", "--quiet", "--short", "HEAD"])
        .await;
    let mut names = vec!["HEAD".to_owned()];
    if branch.is_ok() && !branch.stdout.is_empty() {
        let kept = [FROM_WORKER, althar_git::remotes::PUSHED];
        names.extend(kept.map(|kept| format!("{kept}{}", branch.stdout)));
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let commits = git.commits_of(worktree, &names).await;
    crate::runs::said::once(commits.into_iter().flatten(), usize::MAX)
}

/// How a task's folder is opened.
pub(super) struct How {
    /// Several things of the task may work in it.
    pub is_shared: bool,
    /// With no agent of its own, kept by the worker through the workspace's absence.
    pub is_folder: bool,
    /// Opened for a lead: its agent must start there, as the worker's own check found.
    pub for_lead: bool,
    /// The skills its own agent is given, where it has one.
    pub skills: Option<Vec<SkillFile>>,
}

/// A repository of a folder that opened, and what was sent of it.
struct Sent {
    repository: HeldRepository,
    base: GitState,
    /// The commits the worker's copy of the history has now.
    commits: Vec<String>,
}

/// A run that opened on a worker for a task's folder: stopped where this is dropped, until its hold is what uses it.
struct Fresh {
    own: Execution,
    process: Process,
    hold: Option<Arc<Hold>>,
    is_kept: bool,
}

impl Drop for Fresh {
    fn drop(&mut self) {
        if self.is_kept {
            return;
        }
        if let Some(hold) = &self.hold {
            self.own.ends(hold);
            return;
        }
        let process = self.process.clone();
        let stop = async move { process.stop().await.is_ok() };
        self.own
            .background()
            .fork("Workers.stopOpening", &self.own.0.scope, stop);
    }
}

/// A worker readied for a task's folder, until this is dropped.
struct Preparing {
    own: Execution,
    worker_id: String,
    folder_id: String,
}

impl Drop for Preparing {
    fn drop(&mut self) {
        takes(
            &mut self.own.holds().preparing,
            &self.worker_id,
            &self.folder_id,
        );
        self.own.readied(&self.worker_id);
    }
}

/// Worktrees whose folder is opening, or being taken up, until this is dropped.
pub(super) struct Whiles {
    own: Execution,
    worktrees: Vec<String>,
    over: CancellationToken,
}

impl Drop for Whiles {
    fn drop(&mut self) {
        // Over before it is taken out, so it is known by that: one opening since has a token of its own.
        self.over.cancel();
        let mut holds = self.own.holds();
        for worktree in &self.worktrees {
            if holds
                .opening
                .get(worktree)
                .is_some_and(CancellationToken::is_cancelled)
            {
                holds.opening.remove(worktree);
            }
        }
    }
}

impl Execution {
    pub(super) fn while_opening(&self, worktrees: Vec<String>) -> Whiles {
        let over = CancellationToken::new();
        let mut holds = self.holds();
        for worktree in &worktrees {
            holds.opening.insert(worktree.clone(), over.clone());
        }
        drop(holds);
        Whiles {
            own: self.clone(),
            worktrees,
            over,
        }
    }

    pub(super) fn pool(&self) -> Result<Pool, Refused> {
        let pool = self.open().map(|open| open.pool().clone());
        pool.ok_or_else(|| Refused::new(NO_LISTENER))
    }

    /// Whether a worker opens a task's folder with no agent of its own, kept through the workspace's absence.
    pub(super) fn opens_folders(&self, worker_id: &str, project_id: &str) -> bool {
        let listed = self.pool().map(|pool| pool.list(project_id));
        let mut listed = listed.unwrap_or_default().into_iter();
        listed.any(|one| {
            one.worker_id == worker_id && one.capabilities.iter().any(|can| can.folder_runs)
        })
    }

    /// Whether a worker starts agents beside its run's own for a project: what a shared folder needs.
    pub(super) fn shares(&self, on: &Opening, skills: bool) -> bool {
        let listed = self.pool().map(|pool| pool.list(&on.project_id));
        let mut listed = listed.unwrap_or_default().into_iter();
        listed.any(|one| {
            one.worker_id == on.worker_id
                && one.capabilities.iter().any(|can| {
                    can.provider_id == on.provider_id
                        && can.helper_agents
                        && can.managed_commands
                        && (!skills || can.helper_skill_files)
                })
        })
    }

    /// What a send to a worker for a project may leave out and how large it may be, as the worker said it on its stream.
    pub(super) fn limits_of(&self, worker_id: &str, project_id: &str) -> Limits {
        let pool = self.pool().ok();
        match pool.and_then(|pool| pool.history(worker_id, project_id)) {
            None => Limits::whole(MOST_BUNDLE),
            Some(history) => Limits {
                most: history.most,
                keeps: history.keeps,
                known: history.commits,
                remote: None,
                fetches: history.fetches,
            },
        }
    }

    /// A send's limits for a repository a worker fetches from its code host itself: where from, once its check there says it can, and
    /// else a refusal saying how to sign it in. As they were where it takes all from the workspace.
    pub(super) async fn fetching(
        &self,
        worker_id: &str,
        worktree: &str,
        limits: &Limits,
    ) -> Result<Limits, Refused> {
        let mut limits = limits.clone();
        let Some(folders) = self.folders().filter(|_| limits.fetches) else {
            return Ok(limits);
        };
        let Some(source) = folders.fetches_from(worktree).await else {
            return Ok(limits);
        };
        // Its check, as the task starts there: one that doesn't answer in time lets the fetch itself say why.
        let access = match self.pool() {
            Ok(pool) => {
                let header = source.header.as_deref();
                pool.check_repository(worker_id, &source.url, header)
                    .await
                    .ok()
            }
            Err(_) => None,
        };
        if let Some(RepositoryAccess::Refused(problem)) = access {
            return Err(Refused::new(
                self.name_of(worker_id).cant_fetch(&source, &problem),
            ));
        }
        limits.remote = Some(From {
            url: source.url,
            name: source.remote,
            header: source.header,
        });
        Ok(limits)
    }

    /// Readies a worker for a folder: reserved for it by its start ([`Self::reserve`]), this open uses the reservation; else it takes
    /// it here. A worker of an older release is the one task's while it readies it.
    fn prepares(&self, worker_id: &str, folder_id: &str) -> Result<Preparing, Refused> {
        let is_side_by_side = self.is_side_by_side(worker_id);
        let mut holds = self.holds();
        // An older release readies one task at a time: what it readies, or is held for, is another's to wait for.
        let preparing = holds.preparing.get(worker_id);
        let reserved = holds.reserved.get(worker_id);
        let is_others = preparing.is_some_and(|folders| !folders.is_empty())
            || reserved.is_some_and(|folders| folders.iter().any(|one| one != folder_id));
        if !is_side_by_side && is_others {
            return Err(Refused::busy("This worker is preparing another task."));
        }
        if preparing.is_some_and(|folders| folders.contains(folder_id)) {
            let why = "This task’s folder is opening on the worker already.";
            return Err(Refused::busy(why));
        }
        takes(&mut holds.reserved, worker_id, folder_id);
        let preparing = holds.preparing.entry(worker_id.to_owned()).or_default();
        preparing.insert(folder_id.to_owned());
        drop(holds);
        Ok(Preparing {
            own: self.clone(),
            worker_id: worker_id.to_owned(),
            folder_id: folder_id.to_owned(),
        })
    }

    async fn packs(
        &self,
        on: &Opening,
        one: Assigned,
        limits: &Limits,
        is_folder: bool,
        keeping: bool,
    ) -> Result<(Assigned, Prepared), Refused> {
        let limits = self.fetching(&on.worker_id, &one.worktree, limits).await?;
        let (git, worktree) = (self.git(), Path::new(&one.worktree));
        // What the workspace has staged goes too, for a worker that stages it there again; of what its code host has, nothing.
        let packed = prepare_folder(git, worktree, &limits, is_folder, None).await;
        let mut packed = packed.map_err(|failed| Refused::new(plainly(&failed)))?;
        if keeping {
            // With what the workspace has of where a folder kept there may be: anything else there is set aside before it moves.
            let mut known = kept_folder_known(git, worktree).await;
            known.truncate(KNOWN_MOST);
            packed.checkout.known = Some(known);
        }
        Ok((one, packed))
    }

    /// Sends a task's folder to a worker and has it open there.
    async fn sends(
        &self,
        on: &Opening,
        how: How,
    ) -> Result<(Fresh, Limits, WentThere, Vec<Sent>), Refused> {
        let is_folder = how.is_folder;
        let pool = self.pool()?;
        let (worker_id, project_id) = (on.worker_id.as_str(), on.project_id.as_str());
        let _preparing = self.prepares(worker_id, &on.folder_id)?;
        let limits = self.limits_of(worker_id, project_id);
        // The task's own folder, where the worker keeps one: its work stays there between runs, the worker's.
        let keeping = is_folder && self.keeps_folders(worker_id);
        let is_set = on.repositories.is_some();
        let each = on.repositories.clone().unwrap_or_else(|| {
            vec![Assigned {
                folder_id: on.folder_id.clone(),
                worktree: on.worktree.clone(),
                directory: String::new(),
            }]
        });
        let packing = each
            .into_iter()
            .map(|one| self.packs(on, one, &limits, is_folder, keeping));
        let packed: Vec<(Assigned, Prepared)> = stream::iter(packing)
            .buffered(PACKED_AT_ONCE)
            .try_collect()
            .await?;
        if packed.is_empty() {
            let why = "There are no task repositories to send to this worker.";
            return Err(Refused::new(why));
        }
        let bytes: u64 = packed.iter().map(|(_, one)| one.checkout.size).sum();
        // A worker on an older release takes a repository set's sends together only up to its own limit.
        if !limits.keeps && is_set && bytes > MOST_SET {
            return Err(Refused::new(format!(
                "The task’s repositories come to {} together; the worker takes at most {} at once. Update the worker: it then keeps each project’s history, and later sends carry only what’s new. Or run this task on the workspace.",
                size_words(bytes),
                size_words(MOST_SET)
            )));
        }
        // What the workspace knows it needs there: the send staged, then taken into the worker's copy of the history, or, on an older
        // worker, into its checkout. The checkout a copy makes the worker checks itself, as it knows its copy's size.
        let listed = pool.list(project_id).into_iter();
        let mut listed = listed.filter(|one| one.worker_id == worker_id);
        let free = listed.next().and_then(|one| one.capacity);
        let free = free.map(|capacity| u64::from(capacity.free_disk_mib) * 1024 * 1024);
        if let Some(free) = free.filter(|free| bytes * 2 > *free) {
            return Err(Refused::new(format!(
                "The worker has {} free; this task’s send of {} needs about {} there. Free space on the worker, or run this task on the workspace.",
                size_words(free),
                size_words(bytes),
                size_words(bytes * 2)
            )));
        }
        // Sent and set up there from now, which can take minutes: said, so its lead's card reads it rather than a start.
        if let Some(begins) = on.begins.as_ref().filter(|_| on.setup.is_some()) {
            begins().await;
        }
        let went = WentThere {
            bytes,
            is_thin: packed.iter().all(|(_, one)| one.is_thin),
            keeps: limits.keeps,
        };
        let mut checkouts: Vec<Repository> = Vec::new();
        let mut sent = Vec::new();
        for (one, packed) in packed {
            let basis = packed.checkout.basis.iter();
            sent.push(Sent {
                commits: basis.chain([&packed.checkout.head]).cloned().collect(),
                base: GitState {
                    head: packed.checkout.head.clone(),
                    tree: packed.tree.clone(),
                    workspace: None,
                },
                repository: HeldRepository {
                    worktree: one.worktree,
                    directory: one.directory.clone(),
                    folder_id: is_set.then(|| one.folder_id.clone()),
                },
            });
            checkouts.push(Repository {
                folder_id: one.folder_id,
                directory: one.directory,
                checkout: packed.checkout,
            });
        }
        let checkout = match is_set {
            true => None,
            false => checkouts.pop().map(|one| one.checkout),
        };
        let placement = Placement {
            project_id: project_id.to_owned(),
            provider_id: match is_folder {
                true => String::new(),
                false => on.provider_id.clone(),
            },
            folder_id: on.folder_id.clone(),
        };
        let opens = Opens {
            // Decided by the slot that receives it, as its own check found it there now.
            needs_ready: true,
            checkout,
            repositories: is_set.then_some(checkouts),
            tool_port: Some(on.tool_port),
            setup: on.setup.clone(),
            teardown: on.teardown.clone(),
            skills: how.skills.filter(|_| !is_folder),
            keep: is_folder,
            task_folder: keeping,
        };
        let process = pool.start(worker_id, &placement, opens).await?;
        let fresh = Fresh {
            own: self.clone(),
            process,
            hold: None,
            is_kept: false,
        };
        Ok((fresh, limits, went, sent))
    }

    /// Why a folder doesn't open on a worker now, its task moving, or placed elsewhere by a move since this start read where it works.
    fn moves_from(&self, on: &Opening, worktrees: &[String]) -> Option<String> {
        let (is_barred, is_elsewhere) = {
            let holds = self.holds();
            let mut barred = worktrees.iter();
            let mut elsewhere = worktrees.iter();
            (
                barred.any(|one| holds.is_barred(&on.worker_id, one)),
                elsewhere.any(|one| holds.is_elsewhere(&on.worker_id, one)),
            )
        };
        let name = self.name_of(&on.worker_id);
        match (is_barred, is_elsewhere) {
            (true, _) => Some(name.is_moving()),
            (_, true) => Some(format!(
                "This task moved off {}: run it again where it is now.",
                name.goes()
            )),
            _ => None,
        }
    }

    /// Opens a task's folder on a worker. Its run is stopped where this is let go of before it opened.
    pub(super) async fn opens_run(&self, on: &Opening, how: How) -> Result<Arc<Hold>, Refused> {
        let How {
            is_shared,
            is_folder,
            for_lead,
            ..
        } = how;
        let mut worktrees = vec![on.worktree.clone()];
        let others = on.repositories.iter().flatten();
        worktrees.extend(others.map(|one| one.worktree.clone()));
        let _opening = self.while_opening(worktrees.clone());
        let pool = self.pool()?;
        if let Some(why) = self.moves_from(on, &worktrees) {
            return Err(Refused::new(why));
        }
        // Moved off it while this opened there: it doesn't take hold, and its run there stops.
        let moves = self.holds().moves_of(&worktrees);
        // A folder with no agent of its own starts none: the lead it opens for is checked as the worker said it last.
        if is_folder && for_lead {
            let listed = pool.list(&on.project_id).into_iter();
            let mut listed = listed.filter(|one| one.worker_id == on.worker_id);
            let readiness = listed.next().and_then(|one| one.said.readiness);
            if let Some(why) = unready(readiness.as_ref(), &on.provider_id) {
                return Err(Refused::new(why));
            }
        }
        let (mut fresh, mut limits, went, sent) = self.sends(on, how).await?;
        if self.holds().moves_of(&worktrees) != moves || self.moves_from(on, &worktrees).is_some() {
            return Err(Refused::new(format!(
                "This task moved off {} as its folder opened there: it carries on where it went.",
                self.name_of(&on.worker_id).goes()
            )));
        }
        // The refs the workspace brought the task go before the folder is anyone's to use: its lead finds them as it starts.
        for one in &sent {
            self.brings_carried(&fresh.process, &one.repository, &one.base)
                .await;
        }
        let process = fresh.process.clone();
        let Some(tool_port) = process.facts.tool_port else {
            return Err(Refused::new(NO_TOOLS));
        };
        // The worker added what it was sent to its copy of the history: a helper's copy needn't carry it again.
        if limits.keeps {
            limits
                .known
                .extend(sent.iter().flat_map(|one| one.commits.clone()));
        }
        let stood = sent.iter().map(|one| one.base.clone()).collect();
        let repositories = sent.into_iter().map(|one| one.repository).collect();
        let set_aside = process.facts.set_aside.clone();
        let opened = Opened {
            setup: process.facts.setup.clone(),
            sent: Some(went),
        };
        let make = |id| Hold {
            id,
            worker_id: on.worker_id.clone(),
            project_id: on.project_id.clone(),
            folder_id: on.folder_id.clone(),
            process,
            is_shared,
            is_kept: is_folder,
            repositories,
            tool_port,
            workspace_tool_port: on.tool_port,
            limits,
            opened,
        };
        // Opened from the workspace's copy, it has nothing more yet.
        let hold = self.holds_now(make, stood, false);
        fresh.hold = Some(hold.clone());
        // Its canvases, which no checkout carries, go there too.
        self.canvases_there(&hold).await;
        // What the folder there had that the workspace never did, set aside there as it opened: brought here, and said in the thread.
        self.takes_aside(&hold, &set_aside).await;
        // The worker is in use here again: what it keeps of tasks settled or moved off it meanwhile goes now.
        if is_folder {
            self.tells_keeps(&on.worker_id);
        }
        fresh.is_kept = true;
        Ok(hold)
    }

    /// Whether a run of a task's folder its worker kept is outstanding there: with a record of it, or at all.
    fn is_outstanding(&self, on: &Opening, with_record: bool) -> bool {
        let Some(ledger) = self.ledger() else {
            return false;
        };
        let runs = ledger.outstanding(&on.worker_id).unwrap_or_default();
        let mut its = runs.iter().filter(|run| run.folder_id == on.folder_id);
        its.any(|run| {
            let record = || ledger.folder_of(&on.worker_id, &run.run_id);
            !with_record || record().ok().flatten().is_some()
        })
    }

    fn shared_at(&self, on: &Opening) -> Option<Arc<Hold>> {
        let found = self.hold_at(&on.worker_id, &on.project_id, &on.worktree)?;
        found.hold.is_shared.then_some(found.hold)
    }

    /// The task's folder open on its worker for something to use it now: the one open, joined (true), or one opened for it, shared.
    /// Where the worker opens a folder with no agent of its own, it is one, kept through the workspace's absence; else its run's own
    /// agent is the opening's, left idle. One opening at a time for each task: a lead and a command asking together share the one.
    pub(super) async fn shared(&self, on: &Opening, kind: Uses) -> Result<(Using, bool), Refused> {
        let opens = async {
            if let Some(hold) = self.shared_at(on) {
                return Ok((self.uses(&hold, kind), true));
            }
            // Its own folder closing there goes first: its last work comes back before it opens again.
            let closing = self.holds().closing.get(&on.worktree).cloned();
            if let Some(closing) = closing {
                closing.cancelled().await;
            }
            // One the worker kept while the workspace was away, not yet taken up as its stream comes back: joined once it is.
            if self.is_outstanding(on, true) {
                let until = tokio::time::Instant::now() + TAKING_UP_FOR;
                while tokio::time::Instant::now() < until {
                    if let Some(hold) = self.shared_at(on) {
                        return Ok((self.uses(&hold, kind), true));
                    }
                    // Reconciled instead, as its worker came back without it: nothing will be taken up.
                    if !self.is_outstanding(on, false) {
                        break;
                    }
                    tokio::time::sleep(LOOKS_EVERY).await;
                }
            }
            let is_folder = self.opens_folders(&on.worker_id, &on.project_id);
            let how = How {
                is_shared: true,
                is_folder,
                for_lead: kind == Uses::Agent,
                skills: None,
            };
            let hold = self.opens_run(on, how).await?;
            self.watches(&hold);
            Ok((self.uses(&hold, kind), false))
        };
        self.0.openings.with_lock(&on.worktree, opens).await
    }

    /// Opens the task's folder for a command or terminal where nothing of the task holds it: as its lead's start would.
    pub(super) async fn opens_for(
        &self,
        worker_id: &str,
        worktree: &str,
        how: OpensFolder,
    ) -> Result<(Using, HeldRepository), Refused> {
        let OpensFolder {
            opening,
            record,
            unfinished,
        } = how;
        let name = self.name_of(worker_id);
        if !self.opens_folders(worker_id, &opening.project_id) && !self.shares(&opening, false) {
            return Err(Refused::new(format!(
                "Update {} to run this task’s commands while its lead isn’t running: its release runs them only beside its lead.",
                name.goes()
            )));
        }
        // Where it is let go of as it opens, that is said too.
        let mut unfinished = Unfinished(self.clone(), unfinished);
        let (using, is_joined) = self.shared(&opening, Uses::Command).await?;
        unfinished.1 = None;
        if !is_joined && let Some(record) = record {
            record(using.hold.opened.clone()).await;
        }
        let repository = using.hold.repository(worktree).cloned();
        let repository = repository.ok_or_else(|| {
            Refused::new(format!(
                "This repository isn’t part of the task’s folder on {}.",
                name.goes()
            ))
        })?;
        Ok((using, repository))
    }

    /// Brings refs into a repository of a folder its worker has open: a bundle thin against commits the checkout holds (`have`), set
    /// there as the worker takes it. A ref the workspace has since moved goes at the commit it was brought at, and one whose commit the
    /// workspace no longer has is left out.
    pub(super) async fn brings_into(
        &self,
        process: &Process,
        one: &HeldRepository,
        refs: &[Ref],
        have: &[String],
    ) -> Result<(), Refused> {
        if !process.facts.offers.ref_puts {
            return Err(Refused::new(format!(
                "{} runs an older release that can’t take a branch from its workspace. Update it in Settings › Computers.",
                self.name_of(&process.worker_id).starts()
            )));
        }
        let bundled = prepare_refs(self.git(), Path::new(&one.worktree), refs, have).await;
        let (refs, bundle) = bundled.map_err(|failed| {
            let why = "The workspace couldn’t package the refs for the worker.";
            Refused::new(failed.reason.as_deref().unwrap_or(why))
        })?;
        let folder_id = one.folder_id.as_deref().unwrap_or_default();
        process.bring_refs(refs, bundle, folder_id).await
    }

    /// Brings what the workspace carries for one of a folder's repositories, as it opens or is taken up again, before anything of the
    /// task can use it there: one that doesn't go is said in the log.
    pub(super) async fn brings_carried(
        &self,
        process: &Process,
        one: &HeldRepository,
        base: &GitState,
    ) {
        let carried = self.holds().carried.get(&one.worktree).cloned();
        let Some(refs) = carried.filter(|refs| !refs.is_empty()) else {
            return;
        };
        let have = [base.head.clone()];
        if let Err(error) = self.brings_into(process, one, &refs, &have).await {
            tracing::warn!(%error, "Could not bring refs to a task’s folder on its worker");
        }
    }

    /// The workspace's canvases go to the task's folder as it opens there: its checkouts carry none, as git ignores them.
    async fn canvases_there(&self, hold: &Hold) {
        let offers = hold.process.facts.offers;
        if !offers.file_writes {
            return;
        }
        let root = hold.root();
        let places: Vec<(std::path::PathBuf, String)> = match &root {
            None => hold
                .repositories
                .iter()
                .map(|one| {
                    (
                        (&one.worktree).into(),
                        one.folder_id.clone().unwrap_or_default(),
                    )
                })
                .collect(),
            Some(_) if !offers.folder_files => return,
            Some(root) => vec![(root.clone(), String::new())],
        };
        let mut all_went = true;
        for (folder, folder_id) in places {
            let read = tokio::task::spawn_blocking(move || read_canvases(&folder)).await;
            for (path, file) in read.ok().and_then(Result::ok).unwrap_or_default() {
                let put = hold
                    .process
                    .write_file(&path, file.bytes.into(), &folder_id)
                    .await;
                all_went &= put.is_ok();
            }
        }
        // Above a repository set's repositories, all of them there: the two agree on them.
        if let Some(root) = root.filter(|_| all_went) {
            self.agrees_now(hold, root).await;
        }
    }

    /// The workspace and the worker have the same canvases now, as the workspace has them.
    pub(super) async fn agrees_now(&self, hold: &Hold, root: std::path::PathBuf) {
        let read = tokio::task::spawn_blocking(move || canvas_digests(&root)).await;
        if let Ok(Some(digests)) = read {
            self.agrees_on(hold, digests);
        }
    }
}

pub(super) const NO_TOOLS: &str = "The worker did not open the Althar tools connection.";

/// Says that a folder didn't open after all, where it didn't.
struct Unfinished(
    Execution,
    Option<futures_util::future::BoxFuture<'static, ()>>,
);

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(says) = self.1.take() {
            let Self(own, _) = self;
            own.background()
                .fork("Workers.unfinished", &own.0.scope, says);
        }
    }
}
