//! The task folders workers kept going while the workspace was away, or their connection dropped (`kept`,
//! packages/runtime/src/api/workerWorkspace/execution.ts): taken up again as they were; or, where a worker comes back without its run,
//! what was done there since brought back before it lets the folder go. And what the workspace says of a task's copy here meanwhile.

use std::path::Path;
use std::sync::{Arc, Weak};

use althar_git::GitFailed;
use tokio_util::sync::CancellationToken;

use super::Execution;
use super::holds::{Hold, Opened, Repository, logged};
use super::opening::plainly;
use super::record::{Entry, FolderRecord};
use super::said::Behind;
use crate::folder::canvases::{CANVASES, bring_canvases};
use crate::folder::{GitState, Sent, accept_patch, changes_in, held_commits, keep_aside};
use crate::ledger::{Ledger, LedgerError, Run};
use crate::runs::brought::{
    BringingBack, Brought, CheckoutAsked, CheckoutBrought, Lands, Permitted,
};
use crate::runs::pool::{Home, KeepsRuns, Wants};
use crate::runs::process::Process;
use crate::runs::settled::Refused;

/// Whose work of a worktree's task the workspace's copy may not have, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    pub worker_id: String,
    /// None where its folder is open there: its work is there, the task's own copy of it.
    pub why: Option<Behind>,
}

/// A worktree's folder that a worker keeps for the workspace, by its durable record, where nothing has it open here now.
struct KeptThere {
    worker_id: String,
    /// Its worker stopped keeping it before the workspace took it up.
    is_lost: bool,
    /// It was let go while its worker was away: what runs there stops once it's back.
    is_stopping: bool,
}

/// One try to bring a run's folder back, over once this is dropped.
struct Bringing {
    own: Execution,
    run_id: String,
    task: String,
    over: CancellationToken,
}

impl Drop for Bringing {
    fn drop(&mut self) {
        self.over.cancel();
        let mut holds = self.own.holds();
        holds.bringing.remove(&self.run_id);
        if holds
            .closing
            .get(&self.task)
            .is_some_and(CancellationToken::is_cancelled)
        {
            holds.closing.remove(&self.task);
        }
    }
}

/// What a landing is of.
struct Landing {
    own: Execution,
    ledger: Ledger,
    worker_id: String,
    run_id: String,
    record: FolderRecord,
}

fn sent_of(one: &CheckoutBrought) -> Sent<'_> {
    Sent {
        head: &one.head,
        tree: &one.tree,
        patch: &one.patch,
        commits: &one.commits,
        from_head: one.from_head,
    }
}

impl Landing {
    fn keeps(&self) {
        logged(self.ledger.keep_folder(&self.run_id, &self.record.stored()));
    }

    /// The last changes of one of its repositories haven't come yet, and why.
    fn is_short(&self, worktree: &str, why: &str) {
        let words = self.own.name_of(&self.worker_id).short(why);
        let (worker_id, own) = (&self.worker_id, &self.own);
        own.falls_behind(worktree, worker_id, Behind::Kept, Some(words));
    }

    /// Takes in what came of one repository: whether it is the workspace's now, or was before.
    async fn takes(&mut self, at: usize, one: &CheckoutBrought, permitted: &Permitted) -> bool {
        let own = self.own.clone();
        let (git, entry) = (own.git(), self.record.entries[at].clone());
        let worktree = Path::new(&entry.worktree);
        // Into the task's checkout, where it still stands where the worker's changes start from.
        let is_open = own.holds().is_open(&entry.worktree);
        let mut failed: Option<GitFailed> = None;
        if !is_open {
            let sent = sent_of(one);
            match accept_patch(git, worktree, &entry.base, sent, &**permitted).await {
                Ok(workspace) => {
                    self.record.entries[at].base = GitState {
                        head: one.head.clone(),
                        tree: one.tree.clone(),
                        workspace: Some(workspace),
                    };
                    own.holds().behind.remove(&entry.worktree);
                    self.keeps();
                    return true;
                }
                Err(error) => failed = Some(error),
            }
        }
        if !permitted() {
            return false;
        }
        // Not landed, though its checkout here still stands where they start from (a git error, a disk that's full): they stay on the
        // worker, and come again on the next try.
        if let Some(failed) = failed
            && !own.moved_from(&entry).await
        {
            let cause = plainly(&failed);
            self.is_short(
                &entry.worktree,
                &format!("The workspace couldn’t take them in. {cause}"),
            );
            tracing::warn!(
                worker = self.worker_id,
                run = self.run_id,
                cause,
                "A task’s last changes on its worker couldn’t land"
            );
            return false;
        }
        // Else, its checkout having moved meanwhile, or open again, beside it in its repository, where nothing is lost.
        let kept = format!("refs/althar/kept/{}", self.run_id);
        match keep_aside(git, worktree, &entry.base, sent_of(one), &kept).await {
            Ok(()) => {
                self.record.entries[at].settled = true;
                let words = own.name_of(&self.worker_id).aside(&kept);
                own.falls_behind(&entry.worktree, &self.worker_id, Behind::Lost, Some(words));
                self.keeps();
                true
            }
            Err(error) => {
                self.is_short(&entry.worktree, "The workspace couldn’t keep them.");
                tracing::warn!(worker = self.worker_id, run = self.run_id, %error, "A task’s last changes on its worker couldn’t come back");
                false
            }
        }
    }

    /// Lands what came, each write asked for first: once the worker's project no longer grants it the run, nothing more of it lands.
    async fn lands(mut self, brought: Brought, permitted: Permitted) -> bool {
        let (checkouts, canvases) = match brought {
            // A worker of a release that sends none, or one whose project no longer grants it the run: the workspace's copy is as it
            // last had it.
            Brought::Older | Brought::Withdrawn => {
                logged(self.own.loses(&self.worker_id, &self.run_id));
                return true;
            }
            Brought::Short(why) => {
                for entry in self.record.entries.iter().filter(|entry| !entry.settled) {
                    self.is_short(&entry.worktree, &why);
                }
                return false;
            }
            Brought::Whole {
                checkouts,
                canvases,
            } => (checkouts, canvases),
        };
        let mut is_whole = true;
        for one in &checkouts {
            let mut entries = self.record.entries.iter();
            let at = entries
                .position(|entry| entry.folder_id.as_deref().unwrap_or_default() == one.folder_id);
            let Some(at) = at.filter(|at| !self.record.entries[*at].settled) else {
                continue;
            };
            if !permitted() {
                is_whole = false;
                break;
            }
            is_whole &= self.takes(at, one, &permitted).await;
            if !is_whole && !permitted() {
                break;
            }
        }
        // A repository set's canvases, above its repositories: added and updated, the workspace's own since kept.
        if let Some(canvases) = canvases {
            let first = Path::new(&self.record.entries[0].worktree);
            let root = first.parent().map(Path::to_owned);
            if let Some(root) = root.filter(|_| is_whole && permitted()) {
                let agreed = self.record.canvases.clone();
                let canvases = canvases.into_iter();
                let canvases = canvases.map(|(path, came)| (format!("{CANVASES}/{path}"), came));
                let canvases: Vec<_> = canvases.collect();
                let bring = move || bring_canvases(&root, &canvases, agreed.as_ref());
                match tokio::task::spawn_blocking(bring).await {
                    Ok(Ok(beside)) if beside.is_empty() => {}
                    Ok(Ok(beside)) => {
                        let beside = beside.join(", ");
                        tracing::info!(
                            worker = self.worker_id,
                            run = self.run_id,
                            beside,
                            "A worker’s copy of canvases changed on the workspace too was kept beside them"
                        );
                    }
                    Ok(Err(_)) | Err(_) => is_whole = false,
                }
            } else {
                is_whole = false;
            }
        }
        // All of it back: nothing is said of its folder any more, as an earlier try may have.
        if is_whole {
            logged(self.ledger.drop_folder(&self.run_id));
        }
        is_whole
    }
}

impl Execution {
    /// The folder a worker keeps of a worktree, by its durable record. It reads the ledger.
    fn kept_at(&self, worktree: &str) -> Option<KeptThere> {
        let ledger = self.ledger()?;
        if self.holds().is_open(worktree) {
            return None;
        }
        for worker in ledger.workers().unwrap_or_default() {
            for run in ledger.outstanding(&worker.worker_id).unwrap_or_default() {
                let record = ledger
                    .folder_of(&worker.worker_id, &run.run_id)
                    .ok()
                    .flatten();
                let record = record.and_then(|record| FolderRecord::read(&record));
                if let Some(record) = record.filter(|record| record.has(worktree)) {
                    return Some(KeptThere {
                        worker_id: worker.worker_id,
                        is_lost: false,
                        is_stopping: record.let_go,
                    });
                }
            }
        }
        let mut lost = ledger.lost_folders().unwrap_or_default().into_iter();
        let is_its = |record: &str| FolderRecord::read(record).is_some_and(|one| one.has(worktree));
        let lost = lost.find(|lost| is_its(&lost.record))?;
        Some(KeptThere {
            worker_id: lost.worker_id,
            is_lost: true,
            is_stopping: false,
        })
    }

    pub(super) fn is_kept_at(&self, worktree: &str) -> bool {
        self.kept_at(worktree).is_some()
    }

    /// What to say of a worktree's copy here: behind its open folder, or one its worker keeps or stopped keeping; none where nothing is.
    pub fn behind(&self, worktree: &str) -> Option<String> {
        // Open there, its work is there, the task's own copy of it: nothing is behind.
        if self.holds().is_open(worktree) {
            return None;
        }
        let kept = self.kept_at(worktree);
        // Let go while its worker was away: what runs there stops once it's back, which is said until it has.
        if let Some(kept) = kept.as_ref().filter(|kept| kept.is_stopping) {
            return Some(self.name_of(&kept.worker_id).is_stopping());
        }
        let recorded = self
            .holds()
            .behind
            .get(worktree)
            .map(|fell| fell.words.clone());
        recorded.or_else(|| {
            let kept = kept?;
            let why = match kept.is_lost {
                true => Behind::Lost,
                false => Behind::Kept,
            };
            Some(self.name_of(&kept.worker_id).behind(why))
        })
    }

    /// Whose work of a worktree's task the workspace's copy may not have, and why: what [`Self::behind`] says, as what it is.
    pub fn away(&self, worktree: &str) -> Option<Away> {
        if let Some(found) = self.found(worktree) {
            return Some(Away {
                worker_id: found.hold.worker_id.clone(),
                why: None,
            });
        }
        let recorded = self.holds().behind.get(worktree).cloned();
        if let Some(fell) = recorded {
            return Some(Away {
                worker_id: fell.worker_id,
                why: Some(fell.why),
            });
        }
        let kept = self.kept_at(worktree)?;
        Some(Away {
            why: Some(match (kept.is_stopping, kept.is_lost) {
                (true, _) => Behind::Stopped,
                (_, true) => Behind::Lost,
                _ => Behind::Kept,
            }),
            worker_id: kept.worker_id,
        })
    }

    fn record_of(&self, worker_id: &str, run_id: &str) -> Option<FolderRecord> {
        let record = self.ledger()?.folder_of(worker_id, run_id).ok().flatten()?;
        FolderRecord::read(&record)
    }

    /// A task's folder its worker stopped keeping before the workspace took it up, as after it restarted, without its last changes: kept
    /// past its run's end to say so, through a restart too, until it opens again. One let go while its worker was away, and gone from it
    /// since, stopped all the same, its work there not come back.
    fn loses(&self, worker_id: &str, run_id: &str) -> Result<(), LedgerError> {
        let record = self.record_of(worker_id, run_id).filter(|record| {
            // A worktree still here: what it says of the workspace's copy is kept until it opens again.
            let mut entries = record.entries.iter();
            entries.any(|entry| Path::new(&entry.worktree).exists())
        });
        let (Some(record), Some(ledger)) = (record, self.ledger()) else {
            return Ok(());
        };
        let why = match record.let_go {
            true => Behind::Stopped,
            false => {
                ledger.lose_folder(run_id)?;
                Behind::Lost
            }
        };
        for entry in &record.entries {
            if !self.holds().is_open(&entry.worktree) {
                self.falls_behind(&entry.worktree, worker_id, why, None);
            }
        }
        Ok(())
    }

    /// Whether a repository's checkout here moved from where the worker's changes start, as an edit here since would.
    async fn moved_from(&self, entry: &Entry) -> bool {
        let worktree = Path::new(&entry.worktree);
        let head = self
            .git()
            .git(worktree, ["rev-parse", "--verify", "HEAD"])
            .await;
        let now = self.git().tree_of(worktree).await;
        // Unreadable now: not known to have moved, so tried again.
        let (Ok(head), Ok(now)) = (head, now) else {
            return false;
        };
        let own = entry.base.workspace.as_ref().unwrap_or(&entry.base.tree);
        head != entry.base.head || now != *own
    }

    /// Where a repository of a kept folder stands, by its record: what the workspace last took of it; or, where a sync of an earlier
    /// release was taking something in as the workspace went, as far as that landed, by what its checkout here says. Its files go in
    /// first, then its commits: nothing landed; its files only, the checkout still at its last commit; or all of it.
    async fn base_of(&self, entry: &Entry) -> GitState {
        let base = entry.base.clone();
        let Some(pending) = &entry.pending else {
            return base;
        };
        let (git, worktree) = (self.git(), Path::new(&entry.worktree));
        let head = git.git(worktree, ["rev-parse", "--verify", "HEAD"]).await;
        let now = git.tree_of(worktree).await;
        let (Ok(head), Ok(now)) = (head, now) else {
            return base;
        };
        let own = base.workspace.as_ref().unwrap_or(&base.tree);
        let is_untouched = now == *own && head == base.head;
        // Its files there as the worker sent them, not an edit here since, nor a sync refused before it wrote anything.
        let are_in = changes_in(git, worktree, &base.tree, &pending.tree, &now).await;
        if is_untouched || !are_in.unwrap_or(false) || (head != pending.head && head != base.head) {
            return base;
        }
        GitState {
            head,
            tree: pending.tree.clone(),
            workspace: Some(now),
        }
    }

    /// What of a run's folder comes back as its worker comes back without the run: each repository asked for from where its copy here
    /// stands, and how what came lands. None where nothing of it was kept, its task's worktree here is gone, it was let go while its
    /// worker was away, or all of it was pushed.
    fn brings_back(&self, worker_id: &str, run_id: &str) -> Option<Home> {
        let ledger = self.ledger()?.clone();
        let record = self.record_of(worker_id, run_id)?;
        if record.let_go || record.pushed || !record.is_here() {
            return None;
        }
        // The task opening again there waits for it, as for a folder closing: its lead then starts from all its work.
        let over = CancellationToken::new();
        let task = record.entries[0].worktree.clone();
        {
            let mut holds = self.holds();
            holds.closing.insert(task.clone(), over.clone());
            holds.bringing.insert(run_id.to_owned(), over.clone());
        }
        let bringing = Bringing {
            own: self.clone(),
            run_id: run_id.to_owned(),
            task,
            over,
        };
        let landing = Landing {
            own: self.clone(),
            ledger,
            worker_id: worker_id.to_owned(),
            run_id: run_id.to_owned(),
            record,
        };
        Some(Box::pin(landing.asks(bringing)))
    }

    /// Takes up again a task's folder a worker kept going after the workspace's stream for it ended, as when the workspace restarted: it
    /// stays open a while for its lead, or a command, to join as it was, and after that as long as it holds work that wasn't pushed.
    async fn takes_up(&self, run: &Run, process: Process) {
        let record = self.record_of(&process.worker_id, &run.run_id);
        let tools = self.holds().workspace_tools;
        let (Some(record), Some(workspace_tool_port), Some(tool_port)) =
            (record, tools, process.facts.tool_port)
        else {
            // How it ended is its worker's to say, and its ledger's to keep.
            let _ = process.stop().await;
            return;
        };
        let worktrees = record.entries.iter().map(|entry| entry.worktree.clone());
        let _opening = self.while_opening(worktrees.collect());
        let mut repositories = Vec::new();
        let mut stood = Vec::new();
        for entry in &record.entries {
            let one = Repository {
                worktree: entry.worktree.clone(),
                directory: entry.directory.clone(),
                folder_id: entry.folder_id.clone(),
            };
            // What the workspace brought the task while its worker kept it goes before the folder is taken up: a lead joining it then,
            // as one asked to resolve a conflict meanwhile, finds it.
            self.brings_carried(&process, &one, &entry.base).await;
            repositories.push(one);
            stood.push(entry.base.clone());
        }
        // Asked of the pool before what is held is locked.
        let limits = self.limits_of(&process.worker_id, &record.project_id);
        let make = |id| Hold {
            id,
            worker_id: process.worker_id.clone(),
            limits,
            project_id: record.project_id,
            folder_id: record.folder_id,
            process,
            is_shared: true,
            is_kept: true,
            repositories,
            tool_port,
            workspace_tool_port,
            opened: Opened::default(),
        };
        // Its work there is the task's own copy of what was done since it was last pushed: it stays open until a push.
        let hold = self.holds_now(make, stood, !record.pushed);
        self.watches(&hold);
        // Held for a while by its taking up, then let go where nothing else uses it, or at once where its task settles, or its worker is
        // asked to update, which it does before its next task.
        self.lingers(&hold);
    }
}

impl Landing {
    async fn asks(mut self, bringing: Bringing) -> Result<Option<BringingBack>, Refused> {
        // Each repository from where its copy here stands: a sync an earlier release was taking in as it went, as far as it landed.
        for at in 0..self.record.entries.len() {
            let base = self.own.base_of(&self.record.entries[at]).await;
            let entry = &mut self.record.entries[at];
            (entry.base, entry.pending) = (base, None);
        }
        let canvases = self.record.entries.len() > 1;
        let mut asked = Vec::new();
        for entry in self.record.entries.iter().filter(|entry| !entry.settled) {
            asked.push(CheckoutAsked {
                folder_id: entry.folder_id.clone().unwrap_or_default(),
                directory: entry.directory.clone(),
                base_tree: entry.base.tree.clone(),
                base_head: entry.base.head.clone(),
                // What the workspace holds of each stays out of what comes back, as the main its lead merged in there.
                holds: held_commits(self.own.git(), Path::new(&entry.worktree)).await,
            });
        }
        if asked.is_empty() && !canvases {
            return Ok(None);
        }
        let lands: Lands = Box::new(move |brought, permitted| {
            let permitted = permitted.unwrap_or_else(|| Arc::new(|| true));
            Box::pin(async move {
                let landed = self.lands(brought, permitted).await;
                drop(bringing);
                landed
            })
        });
        Ok(Some(BringingBack {
            asked,
            canvases,
            lands,
        }))
    }
}

/// What its pool asks of the runs workers kept.
pub(super) struct Keeps(pub(super) Weak<super::Shared>);

impl Keeps {
    fn own(&self) -> Option<Execution> {
        self.0.upgrade().map(Execution)
    }
}

impl KeepsRuns for Keeps {
    fn wants(&self, worker_id: &str, run: &Run) -> Wants {
        let Some(own) = self.own().filter(|own| own.ledger().is_some()) else {
            return Wants::Wait;
        };
        // None, or one let go while the worker was away, whose stop is owed: reconciled, so stopped.
        let record = own.record_of(worker_id, &run.run_id);
        let Some(record) = record.filter(|record| !record.let_go) else {
            return Wants::Nothing;
        };
        // A folder of a task the workspace still has, in a worktree that is still there, and not one moving off the worker.
        let is_here = record.is_here();
        let holds = own.holds();
        // Not yet: the workspace's tools' port isn't known as it starts. It is taken up once it is.
        let Some(tool_port) = holds.workspace_tools else {
            return Wants::Wait;
        };
        let mut entries = record.entries.iter();
        if holds.is_open(&record.entries[0].worktree)
            || !is_here
            || entries.any(|entry| holds.is_barred(worker_id, &entry.worktree))
        {
            return Wants::Nothing;
        }
        let entries = record.entries.iter();
        Wants::TakesUp {
            tool_port: Some(tool_port),
            repositories: entries
                .filter_map(|entry| entry.folder_id.clone())
                .collect(),
        }
    }

    fn taken(&self, _: &str, run: &Run, process: Process) {
        if let Some(own) = self.own() {
            let (run, up) = (run.clone(), own.clone());
            let taking = async move { up.takes_up(&run, process).await };
            own.background()
                .fork("Workers.takeUp", &own.0.scope, taking);
        }
    }

    fn lost(&self, worker_id: &str, run_id: &str) -> Result<(), LedgerError> {
        match self.own() {
            Some(own) if !own.holds().bringing.contains_key(run_id) => own.loses(worker_id, run_id),
            _ => Ok(()),
        }
    }

    fn bring_back(&self, worker_id: &str, run_id: &str) -> Option<Home> {
        let own = self.own()?;
        // One try at a time: a worker back on another stream while the last try's changes still land is asked once that try is over, from
        // where it left the folder's record, rather than racing its writes.
        let before = own.holds().bringing.get(run_id).cloned();
        let Some(before) = before else {
            return own.brings_back(worker_id, run_id);
        };
        let (worker_id, run_id) = (worker_id.to_owned(), run_id.to_owned());
        Some(Box::pin(async move {
            before.cancelled().await;
            match own.brings_back(&worker_id, &run_id) {
                Some(home) => home.await,
                None => Ok(None),
            }
        }))
    }
}
