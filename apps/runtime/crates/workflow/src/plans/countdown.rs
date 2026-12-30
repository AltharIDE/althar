//! The plans that start by themselves (`Plans.countdown`, packages/runtime/src/workflow/plans/plans.ts): the next one due
//! starts when its time comes, or sooner if a plan changes. One that couldn't start is due again once it has waited, and the
//! others start in their time meanwhile. One that waits for a task still open is looked at again when its time comes, and once
//! its time came, whenever the record changes (a merge, a wait taken off), as nothing else says so.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_kit::background::{Background, Queue, Scope, Tries};
use althar_kit::js::date_parse;
use althar_record::rusqlite::Connection;
use althar_rt_store::failures::Failure;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};

use super::record::Plan;
use super::starting::{BLOCKED, Word};
use super::{Inner, Plans};

/// The record changing while a plan due waits for another task is gathered this long.
const GATHER: Duration = Duration::from_millis(300);

/// How long the countdown waits after it couldn't read the plans.
const FAILED: Duration = Duration::from_secs(10);

/// What wakes the countdown: a plan changed, and, only while one that is due waits for another task, the record grown.
#[derive(Clone, Debug)]
pub struct Grown {
    wake: Queue<()>,
    listens: Arc<AtomicBool>,
}

impl Default for Grown {
    fn default() -> Self {
        Self {
            wake: Queue::sliding(1),
            listens: Arc::default(),
        }
    }
}

impl Grown {
    /// The record grew.
    pub fn grew(&self) {
        if self.listens.load(Ordering::SeqCst) {
            self.wake.offer(());
        }
    }

    pub(super) fn woken(&self) -> &Queue<()> {
        &self.wake
    }

    fn listen(&self, listens: bool) {
        self.listens.store(listens, Ordering::SeqCst);
    }
}

/// A plan that counts down.
struct Counting {
    id: String,
    at: i64,
    blocked: bool,
}

fn counting(connection: &Connection) -> Result<Vec<Counting>, ReadError> {
    let sql = format!(
        "SELECT p.id, p.starts_at, {BLOCKED} FROM task_plans p WHERE p.state = 'proposed' AND p.starts_at IS NOT NULL"
    );
    rows(connection, &sql, [], |row| {
        let at: String = row.get(1)?;
        Ok(Counting {
            id: row.get(0)?,
            at: date_parse(&at).unwrap_or_default(),
            blocked: row.get(2)?,
        })
    })
}

/// When to look again.
struct Again {
    /// The soonest time: the next plan's, or a blocked one's yet to come.
    within: Option<Duration>,
    /// One that is due waits for another task.
    waits: bool,
}

impl Plans {
    /// Settles what an earlier launch left: what came due while Althar was closed waits for the person, rather than starting
    /// unannounced, but for one that waits for another task, which starts by itself once that has merged. An acceptance whose
    /// run was never made is held as one overdue is.
    pub async fn settle_left(&self) {
        let system = self.0.instance.system_id.clone();
        let settled = self.0.ledger.write(None, move |writing| {
            let now = writing.timestamp()?;
            let overdue: Vec<String> = writing.read(|connection| {
                let overdue = format!(
                    "SELECT p.id FROM task_plans p WHERE p.state = 'proposed' AND p.starts_at IS NOT NULL AND p.starts_at < ?1
                      AND NOT {BLOCKED} AND p.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)"
                );
                rows(connection, &overdue, [&now], |row| row.get(0)).map_err(ActError::from)
            })?;
            for plan_id in overdue {
                Plan::now(writing, &plan_id)?.held(writing, &system)?;
            }
            Ok::<_, ActError>(())
        });
        let settled = match settled.await {
            Ok(()) => self.0.hold_unstarted(None).await,
            Err(error) => Err(error),
        };
        if let Err(error) = settled {
            tracing::warn!(error = %error, "Could not hold the plans that came due while Althar was closed");
        }
    }

    /// Starts each plan as its time comes.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let inner = self.0.clone();
        background.run("Plans.countdown", scope, move |looping| async move {
            let wake = inner.grown.woken().clone();
            looping.claim(&wake);
            let tries = Tries::new(looping.clock().clone());
            let mut gathers = false;
            loop {
                let looked = looping.round(async {
                    if gathers {
                        looping.sleep(GATHER).await;
                    }
                    inner.start_due(&tries).await
                });
                let again = match looked.await {
                    Ok(again) => again,
                    Err(error) => {
                        tracing::warn!(error = %error, "Could not look at the plans that count down");
                        looping.rest(FAILED).await;
                        continue;
                    }
                };
                gathers = again.waits;
                let woken = match again.within {
                    Some(within) => looping.take_within(&wake, within).await.map(drop),
                    None => looping.take(&wake).await,
                };
                if woken.is_err() {
                    return;
                }
            }
        });
    }
}

impl Inner {
    /// Starts the plans that are due, one after another, the one due longest first.
    async fn start_due(&self, tries: &Tries) -> Result<Again, ReadError> {
        loop {
            // Heard from before it looks, so nothing that changes meanwhile is missed.
            self.grown.listen(true);
            let plans = self.reads.run(Lane::Background, counting).await?;
            let now = tries.clock().now_millis();
            let blocked = || plans.iter().filter(|plan| plan.blocked).map(|plan| plan.at);
            let next = (plans.iter())
                .filter(|plan| !plan.blocked)
                .map(|plan| (plan.at.max(tries.until(&plan.id)), &plan.id))
                .min_by_key(|(at, _)| *at);
            if let Some((_, plan_id)) = next.filter(|(at, _)| *at <= now) {
                let system = &self.instance.system_id;
                let started = self.start(plan_id, system, Word::Due).await;
                if let Err(error) = &started {
                    tracing::warn!(error = %error, "Could not start a plan as its time came");
                    self.failures.report(Failure {
                        place: "Plans.start",
                        agent: None,
                        name: match error {
                            ActError::Read(_) | ActError::Write(_) => "StoreFailed",
                            _ => "Refused",
                        },
                        message: error.to_string(),
                    });
                }
                tries.tried(plan_id, started.is_ok());
                continue;
            }
            let waits = blocked().any(|at| at <= now);
            self.grown.listen(waits);
            let ahead = blocked().filter(|at| *at > now);
            let soonest = ahead.chain(next.map(|(at, _)| at)).min();
            return Ok(Again {
                within: soonest.map(|at| Duration::from_millis(at.abs_diff(now))),
                waits,
            });
        }
    }
}
