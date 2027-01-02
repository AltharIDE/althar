//! A run's plan gone on without its review (`skipReview`, packages/runtime/src/workflow/runs/planChanges.ts): a Ship then sends
//! what its branches have now, as nothing it read holds it to a copy any more.

use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::parameters::{Ship, has_review, plan_of};
use super::pressing::texts;
use crate::changes::Changes;
use crate::failed::Failed;

/// Whether a run's plan has a review still.
pub(crate) fn reviews(parameters: &str) -> Result<bool, ReadError> {
    Ok(has_review(&plan_of(parameters)?))
}

/// Skips the review of a run's plan, as the plan is now: what another press made of it while `heads` were read stays, how far
/// its Ship goes too. The plan as it goes on.
pub fn without_review(
    writing: &Writing<'_>,
    run_id: &str,
    heads: Option<Json>,
) -> Result<Json, ActError> {
    let kept: Option<String> = writing.read(|connection| {
        let kept = "SELECT parameters FROM runs WHERE id = ?1";
        first(connection, kept, [run_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    let mut plan = plan_of(&kept.unwrap_or_default())?;
    if let Some(Json::List(steps)) = plan.get_mut("steps") {
        let reviews = |step: &&mut Json| step.text_of("key") == Some("review");
        for step in steps.iter_mut().filter(reviews) {
            step.set_before("skipped", true, &[]);
        }
    }
    if let Some(ships) = plan.get_mut("ships") {
        if let Some(heads) = heads {
            ships.set_before("heads", heads, &[]);
        }
        ships.remove("snapshots");
        // Its route goes on without the review, as its card says.
        if let Some(route) = ships.get_mut("route") {
            route.set_before("review", false, &[]);
        }
    }
    Ok(plan)
}

impl Changes {
    /// What the branches a run ships are at now, by their folders: none where it is no Ship.
    pub async fn ships_now(&self, task_id: &str, parameters: &str) -> Result<Option<Json>, Failed> {
        let Some(ship) = Ship::of(&plan_of(parameters)?) else {
            return Ok(None);
        };
        let folders = match &ship.heads {
            None => ship.only.clone(),
            Some(heads) => Some(heads.iter().map(|(folder, _)| folder.clone()).collect()),
        };
        let listening = &self.0.listening;
        let heads = listening.ship_heads(task_id, folders.as_deref()).await?;
        Ok(Some(texts(&heads)))
    }
}
