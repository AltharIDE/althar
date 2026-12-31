//! A run's plan gone on without its review (`skipReview`, packages/runtime/src/workflow/runs/planChanges.ts): a Ship then sends
//! what its branches have now, as nothing it read holds it to a copy any more.

use althar_record::json::Json;
use althar_rt_store::ReadError;

use super::parameters::{Ship, has_review, plan_of};
use super::pressing::texts;
use crate::changes::Changes;
use crate::failed::Failed;

/// Whether a run's plan has a review still.
pub(crate) fn reviews(parameters: &str) -> Result<bool, ReadError> {
    Ok(has_review(&plan_of(parameters)?))
}

impl Changes {
    /// A run's parameters with their review skipped.
    pub(crate) async fn without_review(
        &self,
        task_id: &str,
        parameters: &str,
    ) -> Result<Json, Failed> {
        let mut plan = plan_of(parameters)?;
        if let Some(Json::List(steps)) = plan.get_mut("steps") {
            let reviews = |step: &&mut Json| step.text_of("key") == Some("review");
            for step in steps.iter_mut().filter(reviews) {
                step.set_before("skipped", true, &[]);
            }
        }
        let Some(ship) = Ship::of(&plan) else {
            return Ok(plan);
        };
        let folders = match &ship.heads {
            None => ship.only.clone(),
            Some(heads) => Some(heads.iter().map(|(folder, _)| folder.clone()).collect()),
        };
        let listening = &self.0.listening;
        let heads = listening.ship_heads(task_id, folders.as_deref()).await?;
        if let Some(ships) = plan.get_mut("ships") {
            ships.set_before("heads", texts(&heads), &[]);
            ships.remove("snapshots");
            // Its route goes on without the review, as its card says.
            if let Some(route) = ships.get_mut("route") {
                route.set_before("review", false, &[]);
            }
        }
        Ok(plan)
    }
}
