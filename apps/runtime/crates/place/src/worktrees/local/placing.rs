//! A task placed where its plan says, as its first step begins (`place`): in worktrees of its own, or Local, in each of its
//! repositories' checkouts. Until it starts, where it works can change: a plan's choice moves its folder between a worktree
//! and the checkout only now, so nothing waits on git while the person decides.

use althar_domain::WorksIn;
use althar_git::forks::on_remote;
use althar_record::{fields, set};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_wire::generated::{
    CheckoutAsk, CheckoutAskHoldup, CheckoutAskUntracked, CheckoutMidway,
};
use rusqlite::Connection;
use serde_json::Map;

use super::super::checkouts::{
    Checkout, Holdup, Midway, holdup_of, read_checkout, switch_refused, take_checkout, untracked_of,
};
use super::super::first_write::make_scratch;
use super::super::making::{
    Planned, StartCommit, branch_name, prepare_worktree, start_commit_of, toward_here,
};
use super::{Given, Kept, Kind, Local, Said, Settling, Spot, git_failed};
use crate::starts_from::{Start, start_of};

/// A repository's checkout as the person was asked about it: the folder, and what it was on and at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckoutSeen {
    pub spot_id: String,
    pub branch: Option<String>,
    pub head: String,
}

/// What the person said of a checkout they were asked about, but that the task works in a worktree instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agreed {
    Wait,
    Switch,
    FromBranch,
}

/// The person's answer about one repository's checkout, as it was when they were asked. It holds for that checkout only:
/// waiting, while it still has changes not committed; switching it, or starting from its branch, while it is still on that
/// branch at that commit. Anything else is asked again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckoutConsent {
    pub seen: CheckoutSeen,
    pub holdup: CheckoutAskHoldup,
    pub answer: Agreed,
}

/// Where a task stands as its first step would begin: placed where it works, or waiting, and why.
#[derive(Clone, Debug, PartialEq)]
pub enum Placed {
    Ready,
    /// Another task works in the checkout.
    Taken {
        task_id: String,
        title: String,
    },
    /// The person is asked first: the checkout has changes not committed, or is on a branch of their own; `seen` is what
    /// their answer holds for.
    Asks {
        ask: Box<CheckoutAsk>,
        seen: CheckoutSeen,
    },
    /// The person chose to wait until the checkout's changes are committed, or the step of git's it is in the middle of is
    /// finished.
    Changes {
        repository: String,
        midway: Option<Midway>,
    },
    /// Git won't switch the checkout to where the task starts over files it doesn't track there: the first it named.
    Overwrites {
        repository: String,
        files: Vec<String>,
    },
}

/// A checkout that can be taken.
struct Taking {
    spot: Spot,
    start: String,
    base_ref: String,
    remote: String,
    was: Checkout,
}

/// What looking at a checkout found.
enum Looked {
    Can(Box<Taking>),
    /// Taken already, by this task, as Althar stopped before it said so.
    Has,
    Waits(Placed),
}

impl Local {
    /// Places a task where its plan says (ADR-091). A worktree: a planned Local folder becomes one now, and a checkout it took
    /// already, moved to a worktree while it waited to start, is left for one, or waited for where git won't switch it. Local: a worktree
    /// made with its draft goes, and it takes each of its repositories' checkouts, unless another task holds one (a settled
    /// one only until all of it has stopped), or one has changes not committed or is on a branch of the person's own, which
    /// the person is asked about, one repository at a time, or answered for that checkout as it still is (`consents`).
    /// Nothing is taken until every checkout can be: a task never holds one while it waits for another.
    pub async fn place(
        &self,
        task_id: &str,
        works_in: WorksIn,
        consents: &[CheckoutConsent],
        settling: &Settling<'_>,
    ) -> Result<Placed, ActError> {
        let spots = self.spots(task_id).await?;
        let placing = async {
            if works_in == WorksIn::Worktree {
                self.in_worktrees(task_id).await
            } else {
                self.in_checkouts(task_id, consents, settling).await
            }
        };
        self.locking_for(task_id, &spots, placing).await
    }

    async fn in_worktrees(&self, task_id: &str) -> Result<Placed, ActError> {
        if let Some(waits) = self.leaving(task_id).await? {
            return Ok(waits);
        }
        for spot in self.spots(task_id).await? {
            match (spot.kind, spot.state.as_str()) {
                (Kind::Checkout, "preparing") => self.to_worktree(&spot).await?,
                (Kind::Worktree, "ready") if !self.begun(&spot).await => {
                    self.retarget(&spot).await?;
                }
                _ => {}
            }
        }
        Ok(Placed::Ready)
    }

    async fn in_checkouts(
        &self,
        task_id: &str,
        consents: &[CheckoutConsent],
        settling: &Settling<'_>,
    ) -> Result<Placed, ActError> {
        let mut unused = Vec::new();
        for spot in self.spots(task_id).await? {
            if spot.kind == Kind::Checkout && spot.state == "ready" {
                self.held_still(&spot).await?;
                continue;
            }
            let made = spot.kind == Kind::Worktree && spot.state == "ready" && !spot.returned;
            if made && !self.begun(&spot).await {
                unused.push(spot);
            }
        }
        for spot in &unused {
            let going = self.to_checkout(spot);
            self.setups.while_they_go([spot.id.as_str()], going).await?;
        }
        // First, whether each can be taken, changing nothing.
        let mut taking = Vec::new();
        for spot in self.spots(task_id).await? {
            if spot.kind != Kind::Checkout || spot.state != "preparing" {
                continue;
            }
            match self.look(spot, consents, settling).await? {
                Looked::Can(one) => taking.push(one),
                Looked::Has => {}
                Looked::Waits(why) => return Ok(why),
            }
        }
        // Then each is taken: its branch made where the task starts, and checked out.
        for one in taking {
            self.take(*one).await?;
        }
        Ok(Placed::Ready)
    }

    /// Whether a checkout can be taken now, and what it would be taken with.
    async fn look(
        &self,
        spot: Spot,
        consents: &[CheckoutConsent],
        settling: &Settling<'_>,
    ) -> Result<Looked, ActError> {
        if let Some(holder) = self.holder_of(&spot.repository, &spot.task_id).await? {
            // One settled, or of a removed project, all of it stopped: given back now where it can be, or let go as it is.
            let freed = holder.is_over()
                && matches!(
                    self.giving_back(&holder, settling).await?,
                    Given::Back | Given::Left
                );
            if !freed {
                return Ok(Looked::Waits(Placed::Taken {
                    task_id: holder.task_id,
                    title: holder.title,
                }));
            }
        }
        let git = &self.git;
        let was = read_checkout(git, &spot.repository)
            .await
            .map_err(git_failed)?;
        if was.branch.as_ref() == Some(&spot.branch)
            && git.branch_exists(&spot.repository, &spot.branch).await
        {
            let returns_to = spot.default_base().to_owned();
            let taken = move |writing: &althar_record::Writing<'_>| {
                Ok(Kept {
                    set: set!("folders"; "state" => "ready".to_owned(), "returns_to" => returns_to, "branched_at" => writing.timestamp()?),
                    fact: "folder.taken",
                    payload: None,
                })
            };
            self.keep(&spot, taken, None).await?;
            return Ok(Looked::Has);
        }
        let (Start { remote, base }, start) = self.start(&spot).await?;
        let also: Vec<&str> = spot.base.as_deref().into_iter().collect();
        let holdup = holdup_of(&was, &base, &start.base_commit, &also);
        let seen = CheckoutSeen {
            spot_id: spot.id.clone(),
            branch: was.branch.clone(),
            head: was.head.clone(),
        };
        // What the person answered about this checkout, while it is as it was when they were asked.
        let agreed = |about: CheckoutAskHoldup| {
            let holds = |one: &&CheckoutConsent| {
                one.seen.spot_id == spot.id
                    && one.holdup == about
                    && (about == CheckoutAskHoldup::Changes || one.seen == seen)
            };
            consents.iter().find(holds).map(|one| one.answer)
        };
        let mut from = start.base_commit;
        match holdup {
            Some(Holdup::Changes(files)) => {
                if agreed(CheckoutAskHoldup::Changes) == Some(Agreed::Wait) {
                    return Ok(Looked::Waits(Placed::Changes {
                        repository: spot.name,
                        midway: was.midway,
                    }));
                }
                // Its files git tracks, by name; those it doesn't, which stay as they are, only counted (DEV-322).
                let untracked = untracked_of(&was.untracked);
                let ask = CheckoutAsk {
                    repository: spot.name,
                    holdup: CheckoutAskHoldup::Changes,
                    files,
                    branch: was.branch,
                    base,
                    untracked: (untracked.count > 0).then(|| CheckoutAskUntracked {
                        count: i64::try_from(untracked.count).unwrap_or(i64::MAX),
                        folders: untracked.folders,
                        extra: Map::new(),
                    }),
                    midway: was.midway.map(on_the_wire),
                    extra: Map::new(),
                };
                let ask = Box::new(ask);
                return Ok(Looked::Waits(Placed::Asks { ask, seen }));
            }
            Some(Holdup::Branch(branch)) => match agreed(CheckoutAskHoldup::Branch) {
                Some(Agreed::Switch) => {}
                Some(Agreed::FromBranch) => from.clone_from(&was.head),
                _ => {
                    let ask = Box::new(on_a_branch(spot.name, branch, base));
                    return Ok(Looked::Waits(Placed::Asks { ask, seen }));
                }
            },
            None => {}
        }
        // Untracked files hold nothing back, but git won't switch over one where the task starts has: asked of git first,
        // so it waits until it's moved before anything is taken.
        let files = switch_refused(git, &spot.repository, &from).await;
        if !files.is_empty() {
            return Ok(Looked::Waits(Placed::Overwrites {
                repository: spot.name,
                files,
            }));
        }
        Ok(Looked::Can(Box::new(Taking {
            spot,
            start: from,
            base_ref: start.base_ref,
            remote,
            was,
        })))
    }

    async fn take(&self, taking: Taking) -> Result<(), ActError> {
        let Taking {
            spot,
            start,
            base_ref,
            remote,
            was,
        } = taking;
        let git = &self.git;
        let taken = take_checkout(git, &spot.repository, &spot.branch, &start)
            .await
            .map_err(git_failed)?;
        if let Some(toward) = &spot.toward {
            let on = on_remote(&base_ref, &[&remote]).map_or("origin", |on| on.remote);
            toward_here(git, &spot.repository, toward, on).await;
        }
        let said = Said::new(
            format!("{}: checked out {}", spot.name, taken.branch),
            format!(
                "It was on {}, and goes back when you settle this task.",
                was.on()
            ),
        );
        let kept = move |writing: &althar_record::Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "state" => "ready".to_owned(), "branch" => taken.branch.clone(), "base_ref" => base_ref, "base_commit" => start,
                    "returns_to" => taken.returns_to.clone(), "branched_at" => writing.timestamp()?
                ),
                fact: "folder.taken",
                // What git didn't track there as it was taken: the person's, and what the task makes is told from them.
                payload: Some(fields! {
                    "branch" => taken.branch, "returnsTo" => taken.returns_to, "untracked" => was.untracked
                }),
            })
        };
        self.keep(&spot, kept, Some(said)).await?;
        // A quick task's throwaway work goes where git ignores it, as in its own worktree.
        if !spot.branched {
            make_scratch(&spot.repository).await;
        }
        Ok(())
    }

    /// Where a folder's work starts now, and the commit there.
    async fn start(&self, spot: &Spot) -> Result<(Start, StartCommit), ActError> {
        let start = self.starts_at(spot).await;
        let commit = start_commit_of(
            &self.git,
            &spot.repository,
            &start.base,
            &start.remote,
            true,
        );
        let commit = commit.await.map_err(git_failed)?;
        Ok((start, commit))
    }

    async fn starts_at(&self, spot: &Spot) -> Start {
        let (base, toward) = (spot.base.as_deref(), spot.toward.as_deref());
        start_of(
            &self.git,
            &spot.repository,
            base,
            spot.change_target,
            toward,
        )
        .await
    }

    /// A planned Local folder becomes a worktree of its own, made now from where the task starts, as one made with the task
    /// would be. Set up before its lead's first turn, as any worktree is.
    async fn to_worktree(&self, spot: &Spot) -> Result<(), ActError> {
        let Start { remote, base } = self.starts_at(spot).await;
        let worktree = self.task_folder_of(spot).await?.join(&spot.binding_slug);
        let planned = Planned {
            repository: &spot.repository,
            base: &base,
            from: &remote,
            worktree: &worktree,
            branch: &spot.branch,
            plain: !spot.branched,
            fetch: true,
        };
        let made = prepare_worktree(&self.git, &self.room, planned).await?;
        if let Some(toward) = &spot.toward {
            toward_here(&self.git, &spot.repository, toward, &remote).await;
        }
        let kept = move |_: &althar_record::Writing<'_>| {
            let path = made.worktree.to_string_lossy().into_owned();
            let start = made.start;
            Ok(Kept {
                set: set!("folders";
                    "kind" => None::<String>, "state" => "ready".to_owned(), "path" => path.clone(), "branch" => made.branch.clone(),
                    "base_ref" => start.base_ref.clone(), "base_commit" => start.base_commit.clone(),
                    "returns_to" => None::<String>, "returned_at" => None::<String>, "setup" => None::<String>
                ),
                fact: "folder.ready",
                payload: Some(fields! {
                    "worktree" => path, "branch" => made.branch, "baseRef" => start.base_ref, "baseCommit" => start.base_commit,
                    "fetched" => start.fetched, "plain" if made.plain.then_some(true), "worksIn" => "worktree"
                }),
            })
        };
        self.keep(spot, kept, None).await
    }

    /// A worktree made with a draft that starts Local goes, unused: its folder, and its branch where nothing was committed
    /// on it. The folder is the checkout from now on, waiting to be taken. One that holds anything stays as it is, with its
    /// branch, and the task's thread says where.
    async fn to_checkout(&self, spot: &Spot) -> Result<(), ActError> {
        self.tear_down(spot).await?;
        let stays = self.let_go(spot).await;
        if stays.is_none()
            && let Some(base) = spot.base_commit.as_ref().filter(|_| spot.branched)
            && self.git.branch_exists(&spot.repository, &spot.branch).await
            && (self.git.commit_of(&spot.repository, &spot.branch).await)
                .is_ok_and(|tip| tip == *base)
        {
            let args = ["branch", "-D", &spot.branch];
            let _ = self.git.git(&spot.repository, args).await;
        }
        let path = spot.repository.to_string_lossy().into_owned();
        let kept = move |_: &althar_record::Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "kind" => "checkout".to_owned(), "state" => "preparing".to_owned(), "path" => path, "setup" => None::<String>
                ),
                fact: "folder.planned",
                payload: Some(fields! { "worksIn" => "checkout" }),
            })
        };
        self.keep(spot, kept, stays).await
    }

    /// A worktree made with a draft whose branch to work toward changed on its plan card (ADR-093): unused, it moves to
    /// where the task starts now, the branch with it, keeping the files its setup made, which git ignores. One whose task
    /// waited for other tasks moves up to its base as it is now, fetched, so it starts with what they merged meanwhile.
    async fn retarget(&self, spot: &Spot) -> Result<(), ActError> {
        let Start { remote, base } = self.starts_at(spot).await;
        let moved = branch_name(&spot.base_ref, &[&remote]) != base;
        if !moved && !self.waited(&spot.task_id).await? {
            return Ok(());
        }
        let git = &self.git;
        let start = start_commit_of(git, &spot.repository, &base, &remote, true).await;
        let start = start.map_err(git_failed)?;
        if !moved && spot.base_commit.as_ref() == Some(&start.base_commit) {
            return Ok(());
        }
        // `--keep` moves nothing that isn't committed out of the way: git refuses where it would.
        let args = ["reset", "-q", "--keep", &start.base_commit];
        git.git(&spot.path, args).await.map_err(git_failed)?;
        if let Some(toward) = &spot.toward {
            toward_here(git, &spot.repository, toward, &remote).await;
        }
        let toward = spot.toward.clone();
        let kept = move |_: &althar_record::Writing<'_>| {
            Ok(Kept {
                set: set!("folders"; "base_ref" => start.base_ref.clone(), "base_commit" => start.base_commit.clone()),
                fact: "folder.retargeted",
                payload: Some(fields! {
                    "baseRef" => start.base_ref, "baseCommit" => start.base_commit, "toward" => toward
                }),
            })
        };
        self.keep(spot, kept, None).await
    }

    /// Whether a task was to wait for others.
    async fn waited(&self, task_id: &str) -> Result<bool, ActError> {
        let task = task_id.to_owned();
        let read = move |connection: &Connection| {
            let one: Option<i64> = first(
                connection,
                "SELECT 1 FROM task_waits WHERE task_id = ?1 LIMIT 1",
                [task],
                |row| row.get(0),
            )?;
            Ok(one.is_some())
        };
        self.read(read).await
    }

    /// Whether a task's worktree has seen work: anything committed on its branch past where it started.
    async fn begun(&self, spot: &Spot) -> bool {
        let Some(base) = spot.base_commit.as_ref().filter(|_| spot.branched) else {
            return false;
        };
        let tip = self.git.commit_of(&spot.repository, &spot.branch).await;
        tip.is_ok_and(|tip| tip != *base)
    }
}

/// A step of git's under way, as the contract has it.
fn on_the_wire(midway: Midway) -> CheckoutMidway {
    match midway {
        Midway::Merge => CheckoutMidway::Merge,
        Midway::Rebase => CheckoutMidway::Rebase,
        Midway::CherryPick => CheckoutMidway::CherryPick,
        Midway::Revert => CheckoutMidway::Revert,
        Midway::Am => CheckoutMidway::Am,
    }
}

/// A checkout on a branch of the person's own, asked about.
pub(super) fn on_a_branch(repository: String, branch: String, base: String) -> CheckoutAsk {
    CheckoutAsk {
        repository,
        holdup: CheckoutAskHoldup::Branch,
        files: Vec::new(),
        branch: Some(branch),
        base,
        midway: None,
        untracked: None,
        extra: Map::new(),
    }
}
