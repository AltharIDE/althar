//! The person's new route for a Ship under way (`routeShip`, packages/runtime/src/workflow/runs/planChanges.ts): kept at once,
//! with no lock of its task's taken, so Don't merge is never behind the merge it is against. How far, from wherever it stands:
//! once marked ready, it can't go back to a draft, and a Ship waiting to merge that goes no further than ready stops waiting,
//! and ends there. Its review turned off as it reads stops behind the press.

use althar_domain::AggregateType;
use althar_kit::errors::ShipRefusal;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_read::thread::ship::{Route, under_way};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::parameters::route_json;
use super::pressing::refused;
use super::records::{Run, current_run};
use crate::changes::Changes;
use crate::failed::Failed;

/// Whether a merge of the task's went to its host while the run was under way, and hasn't come back: it can't be called back.
fn is_merging(connection: &Connection, run: &Run) -> Result<bool, ReadError> {
    let sent: Option<i64> = first(
        connection,
        "SELECT count(*) AS n FROM mutation_receipts m JOIN work_items w ON w.id = m.work_item_id
                  JOIN external_links l ON l.id = w.subject_id AND w.subject_type = 'external_link'
                  JOIN runs r ON r.id = ?1
                  WHERE l.task_id = ?2 AND m.operation = 'merge' AND m.state IN ('intended', 'uncertain')
                    AND m.created_at >= r.created_at",
        [&run.id, &run.task],
        |row| row.get(0),
    )?;
    Ok(sent.unwrap_or_default() > 0)
}

/// The step a run is on.
fn step_of(connection: &Connection, run: &Run) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                WHERE n.execution_id = ?1 AND a.state IN ('admitted', 'running', 'held', 'waiting_attention')
                ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1",
        [&run.execution],
        |row| row.get(0),
    )
}

/// What a new route leaves to do once it is kept.
enum Then {
    Nothing,
    /// The review under way stops.
    Skips,
    /// This run, which waited to merge, won't: it looks again now, and ends at ready.
    StopsWaiting(String),
}

/// Keeps a route.
fn reroute(
    writing: &Writing<'_>,
    (task_id, actor_id, command_id): (&str, &str, Option<&str>),
    wanted: &Route,
) -> Result<Then, ActError> {
    let not_shipping = || refused(ShipRefusal::NotShipping);
    let read = writing.read(|connection| {
        let Some(run) = current_run(connection, task_id)? else {
            return Ok(None);
        };
        let plan = run.plan(connection)?;
        // As its card shows it, which reads what a Ship waits on beside the rest.
        let kept = "SELECT parameters FROM runs WHERE id = ?1";
        let kept: Option<String> = first(connection, kept, [&run.id], |row| row.get(0))?;
        let step = step_of(connection, &run)?;
        let stands = under_way(&kept.unwrap_or_default(), step.as_deref());
        let merging = is_merging(connection, &run)?;
        Ok::<_, ActError>(stands.map(|stands| (run, plan, stands, merging)))
    })?;
    let Some((run, mut plan, stands, merging)) = read else {
        return Err(not_shipping());
    };
    let was = Route::read(&stands["route"]).ok_or_else(not_shipping)?;
    let at = stands["at"].as_str().unwrap_or_default();
    let past_push = at == "ready" || at == "merge";
    let far = match wanted.far.as_str() {
        "push" if past_push => "ready",
        far => far,
    };
    let route = Route {
        review: was.review && (at != "review" || wanted.review),
        far: far.to_owned(),
    };
    if at == "merge" && route.far != "merge" && merging {
        return Err(refused(ShipRefusal::Merging));
    }
    let Some(ships) = plan.get_mut("ships") else {
        return Err(not_shipping());
    };
    ships.set_before("route", route_json(&route), &[]);
    let kept = set!("runs"; "parameters" => plan.text());
    let revision = writing.change(&run.id, &kept)?;
    writing.record(&Fact {
        project_id: Some(&run.project),
        aggregate_type: AggregateType::Run,
        aggregate_id: &run.id,
        revision,
        kind: "run.rerouted",
        payload: fields! { "route" => route_json(&route) },
        actor_id,
        command_id,
    })?;
    touch_card(writing, task_id)?;
    Ok(match at {
        "review" if was.review && !route.review => Then::Skips,
        "merge" if route.far != "merge" => Then::StopsWaiting(run.id),
        _ => Then::Nothing,
    })
}

impl Changes {
    /// Has the task's Ship under way go as far as `route` from where it stands.
    pub async fn route_ship(
        &self,
        cause: althar_record::ledger::Cause,
        task_id: String,
        route: Route,
    ) -> Result<(), Failed> {
        let (actor, command) = (cause.actor_id.clone(), cause.command_id.clone());
        let of = task_id.clone();
        let rerouting = move |writing: &Writing<'_>| {
            reroute(writing, (&of, &actor, command.as_deref()), &route)
        };
        let ledger = &self.0.listening.ledger;
        match ledger.write(Some(cause.clone()), rerouting).await? {
            Then::Skips => self.0.skips_review(task_id, cause),
            Then::StopsWaiting(run) => {
                if let Some(wake) = self.0.ships.wakes().get(&run) {
                    wake.offer(());
                }
            }
            Then::Nothing => {}
        }
        Ok(())
    }
}
