//! Who does a task, how its work is checked and how it ends, changed at any time (packages/runtime/src/api/{coordinator,reviews,
//! tasks}.ts). A socket may change them, but not take off a review under way or the one after its merge: the person's word.

use althar_record::fields;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, content};
use althar_rt_workflow::plans::team_words::team_changes;
use althar_rt_workflow::runs::team::TeamAsked;
use althar_wire::generated::{
    ChangeTeamPayload, ClientRole, DeclineReviewPayload, ShapeTaskPayload, SkipReviewPayload,
};
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::errors::act_failed;
use crate::keeps::not_moved;
use crate::plans::steps_of;

/// Whether what is asked has the person's word.
fn word<P>(asked: &Commanded<P>) -> bool {
    asked.caller.identity.role != ClientRole::Socket
}

/// `ChangeTeam`: each change said in the task's thread as the person made it.
pub async fn change_team(asked: Commanded<ChangeTeamPayload>) -> Answered<()> {
    let (services, failed) = (&asked.services, act_failed("ChangeTeam"));
    let task_id = asked.payload.task_id.clone();
    let change = TeamAsked {
        task_id: task_id.clone(),
        steps: steps_of(&asked.payload.steps),
        actor_id: asked.caller.identity.actor_id.clone(),
        at_ship: false,
        word: word(&asked),
    };
    let changed = Box::pin(services.runs.change_team(change)).await;
    let changed = changed.map_err(&failed)?;
    let names = ModelNames::read(&services.moves.picks.limits)
        .await
        .map_err(&failed)?;
    let lines = team_changes(&changed, |step| {
        names.of(&step.agent_id, step.model.as_deref())
    });
    if lines.is_empty() {
        return Ok(());
    }
    let said = services.ledger.write(Some(asked.cause()), move |writing| {
        let thread = "SELECT project_id, id FROM threads WHERE task_id = ?1 AND kind = 'task'";
        let thread: Option<(String, String)> = writing.read(|connection| {
            let read = first(connection, thread, [&task_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            });
            read.map_err(ActError::from)
        })?;
        let Some((project, thread)) = thread else {
            return Ok(());
        };
        for line in lines {
            let line = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("You {}", line.said()),
            );
            add_item(writing, &At::of(&project, &thread), &line)?;
        }
        Ok(())
    });
    said.await.map_err(failed)
}

/// `SkipReview`.
pub async fn skip_review(asked: Commanded<SkipReviewPayload>) -> Answered<()> {
    let task_id = asked.payload.task_id.as_str();
    let said = asked.envelope("task.skip_review", fields! { "taskId" => task_id });
    let skipped = Box::pin(asked.services.runs.skip_review(task_id, said)).await;
    skipped.map_err(act_failed("SkipReview"))
}

/// `DeclineReview`: the review its lead or the coordinator offered, turned down.
pub async fn decline_review(asked: Commanded<DeclineReviewPayload>) -> Answered<()> {
    let by = &asked.caller.identity.actor_id;
    let declined = (asked.services.runs).decline_review(&asked.payload.task_id, by);
    declined.await.map_err(act_failed("DeclineReview"))
}

/// `ShapeTask`: another preset's parts.
pub async fn shape_task(asked: Commanded<ShapeTaskPayload>) -> Answered<()> {
    let given = &asked.payload;
    let of = (given.task_id.as_str(), given.preset.as_str());
    let (cause, word) = (asked.cause(), word(&asked));
    let shaped = Box::pin(asked.services.moves.shape(&cause, of, word)).await;
    shaped.map_err(not_moved(&asked.services, "ShapeTask"))
}
