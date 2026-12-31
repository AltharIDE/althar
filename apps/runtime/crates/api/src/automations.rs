//! A project's automations: making, changing, turning on, pausing and deleting them, undoing what an agent changed of one, and the
//! switches for all of them (packages/runtime/src/api/automations.ts). Reading them is with the project's other reads.

use althar_record::Writing;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::automations::{self, By, Definition};
use althar_wire::generated::{
    AutomationDefinition, ChangeAutomationPayload, DeleteAutomationPayload, MakeAutomationPayload,
    MakeAutomationSuccess, PauseAutomationPayload, RunAutomationNowPayload,
    SetAutomationPostsReviewsPayload, SetAutomationsPausedPayload, TurnOnAutomationPayload,
    UndoAutomationChangePayload,
};
use althar_wire::server::Answered;
use serde_json::Value;

use crate::commanded::{Commanded, act};

/// What a definition's schema asks that the wire's types weren't made with, as `api.schema.json` doesn't say it: a payload
/// that names one is refused before its call has it, as one that doesn't read.
pub fn admits(tag: &str, payload: &Value) -> Result<(), String> {
    if !matches!(tag, "MakeAutomation" | "ChangeAutomation")
        || Definition::of(&payload["definition"]).is_some()
    {
        return Ok(());
    }
    Err("Expected a definition whose schedule is one\n  at [\"definition\"]".to_owned())
}

/// What was given, as the store keeps it.
fn definition(given: &AutomationDefinition) -> Result<Definition, ActError> {
    let unread = |why: &str| ReadError::unreadable("an automation's definition", why);
    let given = serde_json::to_value(given).map_err(|error| unread(&error.to_string()))?;
    Ok(Definition::of(&given).ok_or_else(|| unread("it breaks its schema's rules"))?)
}

/// `act`, then the clock is told: when each runs next may have changed.
async fn moves<P: Send + 'static, T: Send + 'static>(
    asked: Commanded<P>,
    write: impl FnOnce(&Writing<'_>, &Commanded<P>) -> Result<T, ActError> + Send + 'static,
) -> Answered<T> {
    let automations = asked.services.automations.clone();
    let done = act(asked, write).await?;
    automations.changed();
    Ok(done)
}

/// `MakeAutomation`: on at once where the person says so.
pub async fn make_automation(
    asked: Commanded<MakeAutomationPayload>,
) -> Answered<MakeAutomationSuccess> {
    let made = moves(asked, |writing, asked| {
        let given = &asked.payload;
        let by = By {
            actor_id: &asked.caller.identity.actor_id,
            device_id: &asked.instance().device_id,
        };
        let on = given.on == Some(true);
        let definition = definition(&given.definition)?;
        automations::make(writing, by, &given.project_id, &definition, on)
    });
    Ok(MakeAutomationSuccess {
        automation_id: made.await?,
        extra: Default::default(),
    })
}

/// `ChangeAutomation`: the person's change, which leaves it standing as it did.
pub async fn change_automation(asked: Commanded<ChangeAutomationPayload>) -> Answered<()> {
    moves(asked, |writing, asked| {
        let given = &asked.payload;
        let actor = &asked.caller.identity.actor_id;
        let definition = definition(&given.definition)?;
        automations::change(writing, actor, &given.automation_id, &definition)
    })
    .await
}

/// `TurnOnAutomation`: from its page, or from its card, as it was there.
pub async fn turn_on_automation(asked: Commanded<TurnOnAutomationPayload>) -> Answered<()> {
    moves(asked, |writing, asked| {
        let given = &asked.payload;
        let actor = &asked.caller.identity.actor_id;
        let (item, seen) = (given.item_id.as_deref(), given.revision);
        automations::turn_on(writing, actor, &given.automation_id, item, seen)
    })
    .await
}

/// `PauseAutomation`.
pub async fn pause_automation(asked: Commanded<PauseAutomationPayload>) -> Answered<()> {
    moves(asked, |writing, asked| {
        let actor = &asked.caller.identity.actor_id;
        automations::pause(writing, actor, &asked.payload.automation_id)
    })
    .await
}

/// `DeleteAutomation`.
pub async fn delete_automation(asked: Commanded<DeleteAutomationPayload>) -> Answered<()> {
    moves(asked, |writing, asked| {
        let actor = &asked.caller.identity.actor_id;
        automations::remove(writing, actor, &asked.payload.automation_id)
    })
    .await
}

/// `UndoAutomationChange`: the person's Undo on an agent's card.
pub async fn undo_automation_change(asked: Commanded<UndoAutomationChangePayload>) -> Answered<()> {
    moves(asked, |writing, asked| {
        let actor = &asked.caller.identity.actor_id;
        automations::undo(writing, actor, &asked.payload.item_id)
    })
    .await
}

/// `SetAutomationPostsReviews`: whether its reviews post themselves.
pub async fn set_automation_posts_reviews(
    asked: Commanded<SetAutomationPostsReviewsPayload>,
) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let actor = &asked.caller.identity.actor_id;
        automations::set_posts_reviews(writing, actor, &given.automation_id, given.on)
    })
    .await
}

/// `SetAutomationsPaused`: every one of them, whatever its project.
pub async fn set_automations_paused(asked: Commanded<SetAutomationsPausedPayload>) -> Answered<()> {
    moves(asked, |writing, asked| {
        automations::set_all_paused(writing, asked.payload.paused)
    })
    .await
}

/// `RunAutomationNow`: once, with every limit a run has, whether it is on or not yet, as the person saw it.
pub async fn run_automation_now(asked: Commanded<RunAutomationNowPayload>) -> Answered<()> {
    let given = &asked.payload;
    let (item, seen) = (given.item_id.as_deref(), given.revision);
    let automations = &asked.services.automations;
    let running = Box::pin(automations.run_now(&given.automation_id, item, seen));
    running.await.map_err(asked.failed())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_call_is_refused_where_its_definition_isnt_one() {
        let payload = |at: &str| {
            json!({ "definition": {
                "name": "Release notes", "prompt": "", "schedule": { "every": "week", "days": [5], "at": at }, "zone": "UTC",
                "lead": { "agentId": "codex", "model": null }, "work": { "kind": "review" }, "allowEverything": true,
                "minutes": 45, "late": "once",
            } })
        };
        for tag in ["MakeAutomation", "ChangeAutomation"] {
            assert_eq!(admits(tag, &payload("17:00")), Ok(()));
            assert!(admits(tag, &payload("noon")).is_err(), "{tag}");
        }
        // What another call names so is its own.
        assert_eq!(admits("Send", &json!({ "definition": "noon" })), Ok(()));
    }
}
