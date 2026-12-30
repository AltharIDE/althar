//! A plan started (`start`, packages/runtime/src/workflow/plans/plans.ts): accepted, and its run made up to its first step.

use althar_domain::PlanState;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::{Writing, set};
use althar_rt_place::agents::models::presets::offer::{Starts, offer_preset};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::holding::hold_unstarted;
use super::placing::{On, begun, placement};
use super::record::Plan;
use super::{Inner, Plans};
use crate::runs::admission::{Admitting, Begun};

/// A plan's first task still open that it waits for (workspace/tasks/waits.ts, `blockedIn`), over a row called `p`.
pub(super) const BLOCKED: &str =
    "EXISTS (SELECT 1 FROM task_waits w JOIN tasks b ON b.id = w.on_task_id
      WHERE w.task_id = p.task_id AND w.cleared_at IS NULL AND b.state <> 'done')";

/// Who starts a plan, and where.
#[derive(Clone, Copy)]
pub(super) enum Word<'a> {
    /// The person's: it doesn't wait for another task.
    Person(On<'a>),
    /// Its countdown's, where it still stands to start by itself.
    Due,
}

/// What accepting a plan came to.
struct Accepted {
    accepted: bool,
    plan: Plan,
}

fn is_blocked(connection: &Connection, plan_id: &str) -> Result<bool, ReadError> {
    let sql = format!("SELECT 1 FROM task_plans p WHERE p.id = ?1 AND {BLOCKED}");
    Ok(first(connection, &sql, [plan_id], |_| Ok(()))?.is_some())
}

/// Accepts a plan as it stands to be, where it is placed. Due on a worker that can't take it now, it is held for the person,
/// its card saying why, rather than tried again. None where it waits for another task.
fn accept(
    writing: &Writing<'_>,
    (plan_id, actor_id): (&str, &str),
    word: Word<'_>,
) -> Result<Option<Accepted>, ActError> {
    let due = matches!(word, Word::Due);
    if due && writing.read(|connection| is_blocked(connection, plan_id).map_err(ActError::from))? {
        return Ok(None);
    }
    let plan = Plan::now(writing, plan_id)?;
    let at = writing.timestamp()?;
    let stands = match word {
        Word::Due => {
            plan.counts_down() && plan.starts_at.as_ref().is_some_and(|starts| *starts <= at)
        }
        Word::Person(_) => plan.state == PlanState::Proposed,
    };
    let as_it_stands = |plan| {
        Ok(Some(Accepted {
            accepted: false,
            plan,
        }))
    };
    if !stands {
        return as_it_stands(plan);
    }
    let on = match word {
        Word::Person(on) => on,
        Word::Due => On::AsPlaced,
    };
    let placed = match placement(writing, &plan, &plan.parameters, on) {
        Ok(placed) => placed,
        Err(ActError::Called { .. }) if due => {
            plan.held(writing, actor_id)?;
            return as_it_stands(Plan::now(writing, plan_id)?);
        }
        Err(error) => return Err(error),
    };
    let accepted = Move {
        to: PlanState::Accepted,
        set: set!("task_plans";
            "starts_at" => None::<String>,
            "decided_at" => at,
            "parameters" if placed.as_ref().map(Json::text),
        ),
        by: "Plans.task_plan.accepted",
    };
    plan.moves(writing, accepted, "task_plan.accepted", actor_id)?;
    touch_card(writing, &plan.task)?;
    Ok(Some(Accepted {
        accepted: true,
        plan: Plan::now(writing, plan_id)?,
    }))
}

impl Plans {
    /// Starts a proposed plan now: its first step has a place, or waits for one; none where it no longer stood to start. One
    /// accepted whose run was never made, as when Althar stopped in between, runs now.
    pub async fn start(
        &self,
        plan_id: &str,
        actor_id: &str,
        on: On<'_>,
    ) -> Result<Option<Begun>, ActError> {
        self.0.start(plan_id, actor_id, Word::Person(on)).await
    }
}

impl Inner {
    pub(super) async fn start(
        &self,
        plan_id: &str,
        actor_id: &str,
        word: Word<'_>,
    ) -> Result<Option<Begun>, ActError> {
        let due = matches!(word, Word::Due);
        // A review's lead starts in its thread: refused before anything of it is, where nothing leads one.
        let id = plan_id.to_owned();
        let reads = move |connection: &Connection| Ok(Plan::load(connection, &id)?.says("reads"));
        if self.reads.run(Lane::Interactive, reads).await? {
            self.reviews.ready()?;
        }
        let worker = match word {
            Word::Person(On::Worker(worker)) => Some(worker.to_owned()),
            _ => None,
        };
        let on_workspace = matches!(word, Word::Person(On::Workspace));
        let (id, by, named) = (plan_id.to_owned(), actor_id.to_owned(), worker.clone());
        let accepting = self.ledger.write(None, move |writing| {
            let on = match &named {
                Some(worker) => On::Worker(worker),
                None if on_workspace => On::Workspace,
                None => On::AsPlaced,
            };
            let word = if due { Word::Due } else { Word::Person(on) };
            accept(writing, (&id, &by), word)
        });
        let Some(Accepted { accepted, plan }) = accepting.await? else {
            return Ok(None);
        };
        self.wake();
        if !accepted && worker.is_some() {
            return Err(begun());
        }
        if accepted {
            self.offer_preset(&plan).await;
        }
        if plan.says("reads") {
            // Accepted before, its lead started then, or its thread says why it couldn't.
            let Some(Json::List(steps)) = plan.parameters.get("steps") else {
                return Ok(None);
            };
            let Some(lead) = steps.first().filter(|_| accepted) else {
                return Ok(None);
            };
            self.reviews.lead(&plan.task, lead, actor_id).await?;
            return Ok(Some(Begun::Running));
        }
        // Accepted, but Althar stopped before its run was made: an explicit start can admit it now. A stale countdown that
        // didn't accept this plan must leave another start's acceptance alone.
        if !accepted && (due || plan.state != PlanState::Accepted) {
            return Ok(None);
        }
        let started = self.run(plan_id, &plan.task).await;
        // A failure before the run was recorded leaves a visible, startable plan, without masking the failure.
        if !matches!(started, Ok(Some(_))) {
            let held = self.hold_unstarted(Some(plan_id)).await;
            match (&started, held) {
                (Ok(_), Err(error)) => return Err(error),
                (Err(_), Err(error)) => {
                    tracing::warn!(error = %error, "Could not hold a plan whose run was not made");
                }
                _ => {}
            }
        }
        started
    }

    async fn run(&self, plan_id: &str, task_id: &str) -> Result<Option<Begun>, ActError> {
        let (instance, launch_id) = (self.instance.clone(), self.launch_id.clone());
        let (busy, id) = (self.busy.clone(), plan_id.to_owned());
        let made = (self.ledger)
            .write(None, move |writing| {
                let admitting = Admitting {
                    instance: &instance,
                    launch_id: &launch_id,
                    busy: &busy,
                };
                admitting.run(writing, &id)
            })
            .await?;
        let begun = made.as_ref().map(|made| made.begun);
        if begun == Some(Begun::Waiting) {
            self.busy.wake();
            // Its card says so, after what it says is written.
            let task = task_id.to_owned();
            let touched = (self.ledger).write(None, move |writing| touch_card(writing, &task));
            touched.await?;
        }
        Ok(begun)
    }

    pub(super) async fn hold_unstarted(&self, plan_id: Option<&str>) -> Result<(), ActError> {
        let (system, id) = (self.instance.system_id.clone(), plan_id.map(str::to_owned));
        let held = self.ledger.write(None, move |writing| {
            hold_unstarted(writing, &system, id.as_deref())
        });
        if held.await? {
            self.wake();
        }
        Ok(())
    }

    /// Parts the person set up themselves, alike a few times: its card offers them as a preset, once.
    async fn offer_preset(&self, plan: &Plan) {
        let instance = self.instance.clone();
        let (project, task) = (plan.project.clone(), plan.task.clone());
        let offered = self.ledger.write(None, move |writing| {
            let starts = Starts {
                project_id: &project,
                task_id: &task,
                person_id: &instance.person_id,
                actor_id: &instance.coordinator_id,
            };
            offer_preset(writing, starts)
        });
        if let Err(error) = offered.await {
            tracing::warn!(error = %error, "Could not offer a preset");
        }
    }
}
