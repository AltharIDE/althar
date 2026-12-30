//! Shipping (packages/runtime/src/workflow/runs/runShipping.ts): what waits on a task's branches goes up as the person says,
//! past the hold, in a run of its own, which keeps the commits it was asked with and how far it goes.
//!
//! What needs an agent stays with the sessions, and is refused as owed before anything begins: the review before a Ship, and
//! the one Merge now owes after it. What an agent's own turn leads to, a Ship asked for by its tool, comes with them too.

mod ending;
mod marks;
mod parameters;
pub mod pressing;
mod records;
pub mod recovery;
mod rerouting;
mod standing;
mod stops;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::Queue;
use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_record::ledger::Cause;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::ActError;
use tokio::sync::oneshot;

use self::parameters::{Ship, owes_review};
use self::pressing::{Asked, NEXT_SHIP_EVERY, NEXT_SHIP_TRIES, Pressed};
use super::merging::StandsStill;
use super::records::seen_of;
use super::shipping::Sending;
use super::{Changes, Inner, cut_short};
use crate::failed::Failed;

/// The Ships that wait to merge, as they are kept in memory.
#[derive(Default)]
pub(super) struct Ships {
    /// What has each look again now, by its run.
    wakes: Mutex<HashMap<String, Arc<Queue<()>>>>,
    /// The pull requests, by run and address, whose host refused them while their checks ran: since when.
    refused: Mutex<HashMap<String, i64>>,
}

impl Ships {
    fn wakes(&self) -> MutexGuard<'_, HashMap<String, Arc<Queue<()>>>> {
        self.wakes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refused(&self) -> MutexGuard<'_, HashMap<String, i64>> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner)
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

fn is_working(failed: &Failed) -> bool {
    let Failed::Act(ActError::Refused(code)) = failed else {
        return false;
    };
    matches!(
        **code,
        ErrorCode::ShipRefused {
            why: ShipRefusal::Working
        }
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
            pressed: true,
            ..Asked::default()
        };
        self.0.presses(cause, task_id, asked).await
    }

    /// Merges the task's pull requests, `url` alone where it is given, with what waits here: shipped, or sent up as it is.
    pub async fn merge_waiting(
        &self,
        cause: Cause,
        task_id: String,
        how: MergeHow,
        (head, url): (String, Option<String>),
    ) -> Result<(), Failed> {
        if how == MergeHow::Review && self.0.has_waiting(&task_id).await? {
            let route = Route {
                review: true,
                far: "merge".to_owned(),
            };
            let asked = Asked {
                route: Some(route),
                ..Asked::default()
            };
            return self.0.presses(cause, task_id, asked).await;
        }
        self.asked(
            cause,
            "Changes.mergeWaiting",
            task_id,
            move |of, task_id| async move { of.merges_now(&task_id, &head, url.as_deref()).await },
        )
        .await
    }
}

impl Inner {
    /// Whether commits wait here for a pull request that is open, or for Ship.
    async fn has_waiting(&self, task_id: &str) -> Result<bool, Failed> {
        let (task, device) = (
            task_id.to_owned(),
            self.listening.instance.device_id.clone(),
        );
        let held = self
            .listening
            .read(move |connection| super::holding::is_held(connection, &device, &task));
        Ok(self.listening.waits_on_open(task_id).await? > 0 || held.await?)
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
        let (tell, told) = oneshot::channel();
        let shipping = async move {
            let task = task_id.clone();
            let its = inner.clone();
            let shipping = async move {
                if let Err(cut) = its.cut() {
                    let _ = tell.send(Err(cut));
                    return;
                }
                let actor = cause.actor_id.clone();
                let admitting = its.listening.admits(&task, &actor, &asked);
                let pressed = match cause.clone().over(admitting).await {
                    Ok(pressed) => pressed,
                    Err(failed) => {
                        let _ = tell.send(Err(failed));
                        return;
                    }
                };
                match pressed {
                    Pressed::Sent(far) => {
                        let _ = tell.send(cause.over(its.goes_on(&task, &far)).await);
                    }
                    Pressed::Admitted(run) => {
                        let _ = tell.send(Ok(()));
                        its.concludes(&run, None).await;
                    }
                }
            };
            inner.listening.locks.with_lock(&task_id, shipping).await;
        };
        let listening = &self.listening;
        (listening.background).finish("Ship.ship", &listening.scope, shipping);
        told.await.unwrap_or_else(|_| Err(cut_short()))
    }

    /// What only brought the base branch in went up: its pull requests go as far as the route from there.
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
            if far == "merge" {
                let head = one.head_sha().unwrap_or_default();
                self.merges_as_it_stands((task_id, one.url(), head), &|| None)
                    .await?;
            } else if one.draft() {
                self.listening.mark_ready(task_id, Some(one.url())).await?;
            }
        }
        Ok(())
    }

    /// Merges a pull request at `head`, whatever waits here past it, and has what follows a merge done behind it.
    async fn merges_as_it_stands(
        self: &Arc<Self>,
        on: (&str, &str, &str),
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

    /// Merge now: what waits goes up as it is, past the hold, and each open pull request merges at what it has then.
    async fn merges_now(
        self: &Arc<Self>,
        task_id: &str,
        head: &str,
        url: Option<&str>,
    ) -> Result<(), Failed> {
        let listening = &self.listening;
        listening.is_here(task_id).await?;
        listening.take_up_in(task_id).await?;
        listening.on_its_branches(task_id).await?;
        let waits = self.has_waiting(task_id).await?;
        let task = task_id.to_owned();
        let read = listening.read(move |connection| {
            Ok((seen_of(connection, &task)?, owes_review(connection, &task)?))
        });
        let (mut open, reviewed) = read.await?;
        open.retain(|one| one.is_open() && url.is_none_or(|url| one.url() == url));
        // What no review read is owed one after its merge, where the task has a reviewer.
        if waits && reviewed {
            return Err(ActError::owed("the review after Merge now").into());
        }
        // The one pressed on moved on since the person saw it: they look again.
        if let ([one], false) = (open.as_slice(), head.is_empty())
            && one.head_sha() != Some(head)
        {
            return Err(ErrorCode::ChangedSinceSeen { what: None }.into());
        }
        if waits {
            let heads = listening.ship_heads(task_id, None).await?;
            let sending = Sending {
                only: None,
                heads: &heads,
            };
            listening.ship_to_open(task_id, sending).await?;
            listening.release_holds(task_id, sending).await?;
        }
        let task = task_id.to_owned();
        let seen = listening
            .read(move |connection| seen_of(connection, &task))
            .await?;
        for one in open {
            self.cut()?;
            let now = seen.iter().find(|now| now.url() == one.url());
            let at = now.and_then(|now| now.head_sha()).unwrap_or_default();
            self.merges_as_it_stands((task_id, one.url(), at), &|| None)
                .await?;
        }
        Ok(())
    }

    /// Ships the task's next change, once the Ship before it is over and nothing of the task is at work.
    fn ships_next(self: &Arc<Self>, task_id: String, ship: Ship) {
        let (inner, system) = (self.clone(), self.listening.instance.system_id.clone());
        let listening = &self.listening;
        let route = ship.route.clone().or_else(|| {
            ship.merges.then(|| Route {
                review: true,
                far: "merge".to_owned(),
            })
        });
        let asked = Asked {
            route,
            queued: Some(ship.next),
            open_draft: ship.open_draft,
            ..Asked::default()
        };
        listening
            .background
            .fork("Ship.next", &listening.scope, async move {
                for tries in 0.. {
                    let cause = Cause {
                        actor_id: system.clone(),
                        command_id: None,
                    };
                    match inner.presses(cause, task_id.clone(), asked.clone()).await {
                        Ok(()) => return,
                        Err(failed) if is_working(&failed) && tries < NEXT_SHIP_TRIES => {
                            inner.listening.clock.sleep(NEXT_SHIP_EVERY).await;
                        }
                        Err(failed) => {
                            if inner.cut().is_ok() {
                                tracing::warn!(error = %failed, "Could not ship the next change");
                            }
                            return;
                        }
                    }
                }
            });
    }
}
