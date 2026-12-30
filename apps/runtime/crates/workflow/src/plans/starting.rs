//! A plan started (`start`, packages/runtime/src/workflow/plans/plans.ts): accepted, and its run made up to its first step.

use althar_domain::PlanState;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::{Writing, set};
use althar_rt_place::agents::models::presets::offer::{Starts, offer_preset};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, ReadError};

use super::holding::hold_unstarted;
use super::placing::{On, begun, placement};
use super::record::Plan;
use super::theirs::{Theirs, Which, theirs};
use super::{Inner, Plans};
use crate::runs::admission::Begun;

/// A plan's first task still open that it waits for (workspace/tasks/waits.ts, `blockedIn`), over a row called `p`.
pub(super) const BLOCKED: &str =
    "EXISTS (SELECT 1 FROM task_waits w JOIN tasks b ON b.id = w.on_task_id
      WHERE w.task_id = p.task_id AND w.cleared_at IS NULL AND b.state <> 'done')";

/// Who starts a plan, and where.
#[derive(Clone, Copy)]
pub(super) enum Word<'a> {
    /// The person's: it doesn't wait for another task.
    Person(On<'a>),
    /// The person's, given to a card that showed the plan as it was at this revision: changed since, it doesn't start.
    Shown(i64),
    /// A tool's that proposed it to start at once: where the person held or changed it since, it is theirs to start.
    Tool,
    /// Its countdown's, where it still stands to start by itself.
    Due,
}

/// What accepting a plan came to.
struct Accepted {
    accepted: bool,
    plan: Plan,
}

/// A plan as whoever starts it left it, or, where a tool would start it, whose it is.
type Stood = Result<Option<Accepted>, Theirs>;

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
    instance: &Instance,
) -> Result<Stood, ActError> {
    let due = matches!(word, Word::Due);
    if due && writing.read(|connection| is_blocked(connection, plan_id).map_err(ActError::from))? {
        return Ok(Ok(None));
    }
    if matches!(word, Word::Tool)
        && let Some(theirs) = theirs(writing, Which::Plan(plan_id), instance)?
    {
        return Ok(Err(theirs));
    }
    let plan = Plan::now(writing, plan_id)?;
    let at = writing.timestamp()?;
    let stands = match word {
        Word::Due => {
            plan.counts_down() && plan.starts_at.as_ref().is_some_and(|starts| *starts <= at)
        }
        Word::Person(_) | Word::Tool => plan.state == PlanState::Proposed,
        Word::Shown(revision) => plan.state == PlanState::Proposed && plan.revision == revision,
    };
    let as_it_stands = |plan| {
        Ok(Ok(Some(Accepted {
            accepted: false,
            plan,
        })))
    };
    if !stands {
        return as_it_stands(plan);
    }
    let on = match word {
        Word::Person(on) => on,
        Word::Due | Word::Tool | Word::Shown(_) => On::AsPlaced,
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
    Ok(Ok(Some(Accepted {
        accepted: true,
        plan: Plan::now(writing, plan_id)?,
    })))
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

    /// The same for a card that shows the plan as it was at `revision`: changed since, it doesn't start, and it is none.
    pub async fn start_as_shown(
        &self,
        plan_id: &str,
        actor_id: &str,
        revision: i64,
    ) -> Result<Option<Begun>, ActError> {
        self.0.start(plan_id, actor_id, Word::Shown(revision)).await
    }

    /// The same for a tool that proposed it to start at once, but where the person held or changed it since: that one is
    /// theirs to start, checked in the transaction that would start it.
    pub async fn start_unless_theirs(
        &self,
        plan_id: &str,
        actor_id: &str,
    ) -> Result<Result<Option<Begun>, Theirs>, ActError> {
        self.0.starts(plan_id, actor_id, Word::Tool).await
    }
}

impl Inner {
    pub(super) async fn start(
        &self,
        plan_id: &str,
        actor_id: &str,
        word: Word<'_>,
    ) -> Result<Option<Begun>, ActError> {
        // Only a tool's start finds it theirs.
        let started = self.starts(plan_id, actor_id, word).await?;
        Ok(started.unwrap_or(None))
    }

    async fn starts(
        &self,
        plan_id: &str,
        actor_id: &str,
        word: Word<'_>,
    ) -> Result<Result<Option<Begun>, Theirs>, ActError> {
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
        let shown = match word {
            Word::Shown(revision) => Some(revision),
            _ => None,
        };
        let on_workspace = matches!(word, Word::Person(On::Workspace));
        let (tool, instance) = (matches!(word, Word::Tool), self.instance.clone());
        let (id, by, named) = (plan_id.to_owned(), actor_id.to_owned(), worker.clone());
        let accepting = self.ledger.write(None, move |writing| {
            let on = match &named {
                Some(worker) => On::Worker(worker),
                None if on_workspace => On::Workspace,
                None => On::AsPlaced,
            };
            let word = match (due, tool, shown) {
                (true, ..) => Word::Due,
                (_, true, _) => Word::Tool,
                (.., Some(revision)) => Word::Shown(revision),
                _ => Word::Person(on),
            };
            accept(writing, (&id, &by), word, &instance)
        });
        let Accepted { accepted, plan } = match accepting.await? {
            Err(theirs) => return Ok(Err(theirs)),
            Ok(None) => return Ok(Ok(None)),
            Ok(Some(stood)) => stood,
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
                return Ok(Ok(None));
            };
            let Some(lead) = steps.first().filter(|_| accepted) else {
                return Ok(Ok(None));
            };
            self.reviews.lead(&plan.task, lead, actor_id).await?;
            return Ok(Ok(Some(Begun::Running)));
        }
        // Accepted, but Althar stopped before its run was made: an explicit start can admit it now. A stale countdown that
        // didn't accept this plan must leave another start's acceptance alone.
        if !accepted && (due || plan.state != PlanState::Accepted) {
            return Ok(Ok(None));
        }
        let started = self.runs.run(plan_id, &plan.task).await;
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
        started.map(Ok)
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
