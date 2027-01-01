//! Shipping (packages/runtime/src/workflow/runs/runShipping.ts): what waits on a task's branches goes up as the person says,
//! past the hold, in a run of its own, which keeps the commits it was asked with and how far it goes.
//!
//! The review Merge now owes after it is refused as owed, before anything begins. One its lead asks for in its own turn is
//! kept until that turn is over ([`kept`]).

mod again;
mod ending;
pub mod kept;
mod marks;
pub(crate) mod parameters;
pub mod pressing;
mod queue;
mod records;
pub mod recovery;
pub mod rerouting;
pub(crate) mod reviewing;
pub mod skipping;
mod standing;
mod stops;
mod unread;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::Queue;
use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_record::ledger::{Cause, pressed};
use althar_rt_read::thread::ship::Route;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use tokio::sync::oneshot;

use self::kept::KeptShips;
pub(super) use self::marks::Worktree;
use self::parameters::owes_review;
use self::pressing::{Asked, Pressed};
use super::merging::StandsStill;
use super::open_change::Asks;
use super::records::{Snapshot, seen_of};
use super::shipping::{Heads, Sending};
use super::{Changes, Inner, cut_short};
use crate::failed::Failed;
use crate::runs::record::Run;

/// The Ships that wait to merge, as they are kept in memory.
#[derive(Default)]
pub(super) struct Ships {
    /// What has each look again now, by its run.
    wakes: Mutex<HashMap<String, Arc<Queue<()>>>>,
    /// The pull requests, by run and address, whose host refused them while their checks ran: since when.
    refused: Mutex<HashMap<String, i64>>,
    /// Those, by the same, whose host didn't answer as they were to merge: since when.
    unanswered: Mutex<HashMap<String, i64>>,
    /// Those, by the same, that couldn't be looked at: since when, and the checks seen red on them.
    unseen: Mutex<HashMap<String, (i64, Vec<String>)>>,
    /// Those not under way yet, kept for after their lead's turn.
    kept: KeptShips,
}

impl Ships {
    pub(super) fn with(kept: KeptShips) -> Self {
        Self {
            kept,
            ..Self::default()
        }
    }

    fn wakes(&self) -> MutexGuard<'_, HashMap<String, Arc<Queue<()>>>> {
        self.wakes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refused(&self) -> MutexGuard<'_, HashMap<String, i64>> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unanswered(&self) -> MutexGuard<'_, HashMap<String, i64>> {
        self.unanswered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn unseen(&self) -> MutexGuard<'_, HashMap<String, (i64, Vec<String>)>> {
        self.unseen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the person asked with Merge of what waits as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeHow {
    /// Shipped, its review first where it has one, then merged once its required checks pass.
    Review,
    /// Sent up and merged as it is.
    Now,
}

/// Still at work after the turn, or its last work still on its worker: a Ship asked for waits for that too.
fn is_working(failed: &Failed) -> bool {
    let Failed::Act(ActError::Refused(code)) = failed else {
        return false;
    };
    matches!(
        **code,
        ErrorCode::ShipRefused {
            why: ShipRefusal::Working
        } | ErrorCode::NotInWorkspace { .. }
    )
}

impl Changes {
    /// Ships what waits on the task's branches: `change` alone, by its name, or all of them, each in turn; as far as `route`, or
    /// the task's own. Answered once it is under way.
    pub async fn ship(
        &self,
        cause: Cause,
        task_id: String,
        change: Option<String>,
        route: Option<Route>,
    ) -> Result<(), Failed> {
        let asked = Asked {
            route,
            change,
            at: self.0.listening.heads_at_press(&task_id).await?,
            pressed: true,
            ..Asked::default()
        };
        self.0.presses(cause, task_id, asked).await
    }

    /// Whether what waits on the task's branches for a pull request is to be reviewed before one opens, as its plan has it. A
    /// sibling's open pull request doesn't count for one that has none.
    pub(super) async fn is_reviewed_first(
        &self,
        task_id: &str,
        asks: Asks,
    ) -> Result<bool, Failed> {
        let task = task_id.to_owned();
        let read = self.0.listening.read(move |connection| {
            let last = "SELECT state FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1";
            let last: Option<String> = first(connection, last, [&task], |row| row.get(0))?;
            // Work cut short goes nowhere by itself, to a review neither.
            if asks == Asks::Itself && last.is_some_and(|state| state != "succeeded") {
                return Ok(false);
            }
            let plan = "SELECT parameters FROM task_plans WHERE task_id = ?1 AND state IN ('proposed', 'accepted')
                ORDER BY proposed_at DESC, rowid DESC LIMIT 1";
            let plan: Option<String> = first(connection, plan, [&task], |row| row.get(0))?;
            let plan = plan.map(|plan| parameters::plan_of(&plan)).transpose()?;
            Ok(plan.is_some_and(|plan| parameters::reviews_before(&plan)))
        });
        if !read.await? {
            return Ok(false);
        }
        let waiting = self.0.listening.unshipped_of(task_id).await?;
        Ok(waiting.iter().any(|one| !one.commits.is_empty()))
    }

    /// Ships what waits, reviewed first, as far as a draft pull request.
    pub(super) async fn ship_a_draft(&self, cause: Cause, task_id: String) -> Result<(), Failed> {
        let asked = Asked {
            route: Some(Route {
                review: true,
                far: "push".to_owned(),
            }),
            open_draft: true,
            at: self.0.listening.heads_at_press(&task_id).await?,
            pressed: true,
            ..Asked::default()
        };
        let cause = Cause {
            actor_id: self.0.listening.instance.person_id.clone(),
            ..cause
        };
        self.0.presses(cause, task_id, asked).await
    }

    /// Has the reviewer just put on a task read its work as it is up, by whoever put it on.
    pub(crate) fn review_head(&self, task_id: &str, actor_id: &str) {
        let of = (task_id.to_owned(), actor_id.to_owned());
        self.0.reviews_head(of);
    }

    /// Carries a Ship a stop cut short to its end: what it sent already is found where it went.
    pub(crate) async fn carry_ship_on(&self, run: &Run) {
        let ending = Box::pin(self.0.concludes(run, None));
        let locks = &self.0.listening.locks;
        locks.with_lock(&run.task, ending).await;
    }

    /// Merges the task's pull requests, `url` alone where it is given, with what waits here: shipped, or sent up as it is.
    pub async fn merge_waiting(
        &self,
        cause: Cause,
        task_id: String,
        how: MergeHow,
        (head, url): (String, Option<String>),
    ) -> Result<(), Failed> {
        let at = self.0.listening.heads_at_press(&task_id).await?;
        if how == MergeHow::Review && self.0.waits_with(&task_id, url.as_deref()).await? {
            let change = match &url {
                Some(url) => self.0.change_at(&task_id, url).await?,
                None => None,
            };
            let route = Route {
                review: true,
                far: "merge".to_owned(),
            };
            let asked = Asked {
                route: Some(route),
                change,
                at,
                ..Asked::default()
            };
            return self.0.presses(cause, task_id, asked).await;
        }
        self.asked(
            cause,
            "Changes.mergeWaiting",
            task_id,
            move |of, task_id| async move {
                of.merges_now(&task_id, (&head, &at), url.as_deref()).await
            },
        )
        .await
    }
}

impl Inner {
    /// Whether commits wait here for a pull request that is open, or for Ship: those of the one at `url` and of those beneath it
    /// in its stack, which merge with it, where it is given.
    async fn waits_with(&self, task_id: &str, url: Option<&str>) -> Result<bool, Failed> {
        let listening = &self.listening;
        if let Some(url) = url {
            let (urls, folders) = listening.stacks_of(task_id, &[url.to_owned()]).await?;
            return listening.waits_there(task_id, &urls, &folders).await;
        }
        let (task, device) = (task_id.to_owned(), listening.instance.device_id.clone());
        let held =
            listening.read(move |connection| super::holding::is_held(connection, &device, &task));
        Ok(listening.waits_on_open(task_id, None).await? > 0 || held.await?)
    }

    /// The name of the change a pull request of the task's is of, where the task has several: what a Ship of it alone is asked by.
    async fn change_at(&self, task_id: &str, url: &str) -> Result<Option<String>, Failed> {
        let Some(folder) = self.listening.worktree_of(task_id, url).await? else {
            return Ok(None);
        };
        let task = task_id.to_owned();
        let read = self.listening.read(move |connection| {
            let its = "SELECT w.name, (SELECT count(DISTINCT coalesce(o.name, '')) FROM folders o WHERE o.task_id = w.task_id
                AND o.access = 'write' AND o.reviewing IS NULL AND o.state = 'ready') > 1 AS several
                FROM folders w WHERE w.id = ?1 AND w.task_id = ?2";
            first(connection, its, [&folder.id, &task], |row| {
                Ok((row.get::<_, Option<String>>(0)?, row.get::<_, bool>(1)?))
            })
        });
        let its = read.await?.filter(|(_, several)| *several);
        Ok(its.and_then(|(name, _)| name))
    }

    /// Admits a Ship and begins it. The press has its answer once it is admitted, or refused; what follows shows on the task.
    /// Once begun it is seen through as far as it can be, and one cut short is carried on as Althar starts.
    async fn presses(
        self: &Arc<Self>,
        cause: Cause,
        task_id: String,
        asked: Asked,
    ) -> Result<(), Failed> {
        let inner = self.clone();
        // One pressed is part of the answer to that; one that follows a lead's turn answers nothing.
        let answering = Cause::answered();
        let (tell, told) = oneshot::channel();
        let shipping = async move {
            let task = task_id.clone();
            let its = inner.clone();
            let shipping = async move {
                if let Err(cut) = its.cut() {
                    let _ = tell.send(Err(cut));
                    return None;
                }
                let actor = cause.actor_id.clone();
                let admitting = its.listening.admits(&task, &actor, &asked);
                let pressed = match Cause::over_where(answering.clone(), admitting).await {
                    Ok(pressed) => pressed,
                    Err(failed) => {
                        let _ = tell.send(Err(failed));
                        return None;
                    }
                };
                match pressed {
                    Pressed::Sent(far) => {
                        let going = its.goes_on(&task, &far);
                        let _ = tell.send(Cause::over_where(answering, going).await);
                        None
                    }
                    Pressed::Admitted(run) => {
                        let _ = tell.send(Ok(()));
                        its.begins(*run).await
                    }
                }
            };
            let reviewed = inner.listening.locks.with_lock(&task_id, shipping).await;
            if let Some(run) = reviewed {
                inner.reviews(run).await;
            }
        };
        let listening = &self.listening;
        let shipping = pressed::carried(shipping);
        (listening.background).finish("Ship.ship", &listening.scope, shipping);
        told.await.unwrap_or_else(|_| Err(cut_short()))
    }

    /// What only brought the base branch in went up: its pull requests go as far as the route from there, ready for review.
    async fn goes_on(self: &Arc<Self>, task_id: &str, far: &str) -> Result<(), Failed> {
        self.wake.offer(Some(task_id.to_owned()));
        if far == "push" {
            return Ok(());
        }
        let task = task_id.to_owned();
        let open = self
            .listening
            .read(move |connection| seen_of(connection, &task));
        for one in open.await? {
            if !one.is_open() {
                continue;
            }
            self.cut()?;
            if one.draft() {
                self.listening.mark_ready(task_id, Some(one.url())).await?;
            }
        }
        Ok(())
    }

    /// Merges a pull request at its commit in `heads`, whatever waits here past it, and has what follows a merge done behind it.
    async fn merges_as_it_stands(
        self: &Arc<Self>,
        on: (&str, &str, &Heads),
        stands: &StandsStill<'_>,
    ) -> Result<(), Failed> {
        let mut after = Vec::new();
        let merged = self
            .listening
            .merge_as_it_stands(on, (stands, &mut after))
            .await;
        self.after_merges(after);
        merged
    }

    /// Merge now: what waits goes up as it is, past the hold, and each open pull request merges at what it has then: the one
    /// named, where one is, with those beneath it in its stack, and nothing of the task's others.
    async fn merges_now(
        self: &Arc<Self>,
        task_id: &str,
        (head, pressed): (&str, &Heads),
        url: Option<&str>,
    ) -> Result<(), Failed> {
        let listening = &self.listening;
        listening.back_first(task_id).await?;
        let at = listening.at_press(task_id, pressed).await?;
        listening.take_up_in(task_id).await?;
        listening.on_its_branches(task_id).await?;
        let task = task_id.to_owned();
        let read = listening.read(move |connection| {
            Ok((seen_of(connection, &task)?, owes_review(connection, &task)?))
        });
        let (mut open, reviewed) = read.await?;
        open.retain(|one| one.is_open() && url.is_none_or(|url| one.url() == url));
        let urls: Vec<String> = open.iter().map(|one| one.url().to_owned()).collect();
        let (stacks, folders) = listening.stacks_of(task_id, &urls).await?;
        let waits = listening.waits_there(task_id, &stacks, &folders).await?;
        // The one pressed on moved on since the person saw it: they look again.
        if let ([one], false) = (open.as_slice(), head.is_empty())
            && one.head_sha() != Some(head)
        {
            return Err(ErrorCode::ChangedSinceSeen { what: None }.into());
        }
        if waits {
            // What no review read is owed one after its merge, where the task has a reviewer, kept before anything goes up.
            if reviewed && let Some(reviews) = listening.merge_reviews.get() {
                let marks = listening.review_marks(task_id, None).await?;
                for url in open.iter().map(Snapshot::url) {
                    reviews.owes(task_id, url, marks.clone()).await?;
                }
            }
            let heads = listening.ship_heads(task_id, Some(&folders)).await?;
            let heads = listening.up_to_press(task_id, &at, heads).await?;
            let sending = Sending {
                only: Some(&folders),
                heads: &heads,
            };
            listening.ship_to_open(task_id, sending).await?;
            listening.release_holds(task_id, sending).await?;
        }
        let task = task_id.to_owned();
        let seen = listening
            .read(move |connection| seen_of(connection, &task))
            .await?;
        let at = |one: &Snapshot| {
            let head = one.head_sha().unwrap_or_default();
            (one.url().to_owned(), head.to_owned())
        };
        let heads: Heads = seen.iter().map(at).collect();
        for one in open {
            self.cut()?;
            self.merges_as_it_stands((task_id, one.url(), &heads), &|| None)
                .await?;
        }
        Ok(())
    }
}
