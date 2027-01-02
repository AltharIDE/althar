//! What the person answers where a task needs them, of the `sessions` area (`AnswerStuck`, `AnswerCheckout` and `HandOverHeld`,
//! packages/runtime/src/api/sessions.ts): a step that stopped, the checkout a task waits for, and the limit one waits out.

use althar_record::fields;
use althar_rt_place::worktrees::local::Agreed;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_workflow::changes::ship::recovery::StuckAnswer;
use althar_rt_workflow::runs::answering::{Answering, StuckSaid};
use althar_rt_workflow::runs::carrying::{Picked, StepAnswer};
use althar_wire::generated::{
    AnswerCheckoutPayload, AnswerStuckPayload, AnswerStuckPayloadAnswer, CheckoutAnswer,
    FixWithCoordinatorPayload, HandOverHeldPayload,
};
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::errors::change_failed;
use crate::sessions::session_failed;

fn said_of(answer: &AnswerStuckPayloadAnswer) -> StuckSaid {
    StuckSaid::Goes(match answer {
        AnswerStuckPayloadAnswer::Wait(_) => return StuckSaid::Waits,
        AnswerStuckPayloadAnswer::Retry(retry) => StepAnswer::Retry(Picked {
            agent_id: retry.agent_id.clone(),
            account_id: retry.account_id.clone(),
            model: retry.model.clone(),
            effort: retry.effort.clone(),
        }),
        AnswerStuckPayloadAnswer::Tell(tell) => StepAnswer::Tell {
            note: tell.note.clone(),
            quiet: false,
        },
        AnswerStuckPayloadAnswer::Abandon(_) => StepAnswer::Abandon,
    })
}

/// `AnswerStuck`: an agent's step carries on, once its lead has a place; publishing is Althar's own, and tried again.
pub async fn answer_stuck(asked: Commanded<AnswerStuckPayload>) -> Answered<()> {
    let (given, services) = (&asked.payload, &asked.services);
    let id = given.attention_id.clone();
    let said = said_of(&given.answer);
    let payload = fields! { "attentionId" => id.as_str(), "answer" => said.json() };
    let envelope = asked.envelope("attention.answer_stuck", payload);
    let from = asked.answers_from();
    let ships = services.runs.asks_of_a_ship(&id).await;
    if ships.map_err(asked.failed())? {
        let answer = match &said {
            StuckSaid::Waits => StuckAnswer::Wait,
            StuckSaid::Goes(StepAnswer::Abandon) => StuckAnswer::Abandon(said.json()),
            StuckSaid::Goes(_) => StuckAnswer::Retry(said.json()),
        };
        let answered = services
            .changes
            .answer_stuck(envelope, Some(from), id, answer);
        return answered
            .await
            .map_err(change_failed(asked.caller.rules.tag));
    }
    let answering = Answering {
        from: DecidedFrom::of(Some(from), &envelope),
        envelope,
        attention_id: id,
        said,
        sender: Some(asked.sender()),
        again: false,
    };
    let answered = services.runs.answer_stuck(answering).await;
    answered.map_err(session_failed(services, asked.caller.rules.tag))
}

/// `FixWithCoordinator`: the coordinator is asked to fix what stops a task's agent on this computer.
pub async fn fix_with_coordinator(asked: Commanded<FixWithCoordinatorPayload>) -> Answered<()> {
    let (services, id) = (&asked.services, asked.payload.attention_id.as_str());
    let payload = fields! { "attentionId" => id };
    let envelope = asked.envelope("attention.fix_with_coordinator", payload);
    let fix = services.runs.ask_to_fix(id, &envelope).await;
    let fix = fix.map_err(asked.failed())?;
    let news = Message {
        news: true,
        quiet: true,
        ..Message::of(envelope, &fix.thread_id, &fix.body)
    };
    let said = services.coordinator.say(news).await;
    said.map_err(session_failed(services, asked.caller.rules.tag))
}

/// `HandOverHeld`: a step held for a usage limit goes on with another agent, without waiting for the reset.
pub async fn hand_over_held(asked: Commanded<HandOverHeldPayload>) -> Answered<()> {
    let given = &asked.payload;
    let picked = Picked {
        agent_id: given.agent_id.clone(),
        account_id: given.account_id.clone(),
        model: given.model.clone(),
        effort: None,
    };
    let payload = fields! {
        "taskId" => given.task_id.as_str(),
        "answer" => StepAnswer::Retry(picked.clone()).json(),
    };
    let envelope = asked.envelope("task.hand_over_held", payload);
    let handed = (asked.services.runs).hand_over_held(envelope, &given.task_id, picked);
    handed.await.map_err(asked.failed())
}

/// `AnswerCheckout`: how a task that waits for its repository's checkout goes on.
pub async fn answer_checkout(asked: Commanded<AnswerCheckoutPayload>) -> Answered<()> {
    let given = &asked.payload;
    let payload = fields! {
        "attentionId" => given.attention_id.as_str(),
        "answer" => given.answer.as_str(),
    };
    let envelope = asked.envelope("attention.answer_checkout", payload);
    let answer = match given.answer {
        CheckoutAnswer::Wait => Agreed::Wait,
        CheckoutAnswer::Switch => Agreed::Switch,
        CheckoutAnswer::FromBranch => Agreed::FromBranch,
        CheckoutAnswer::Worktree => {
            let moved = asked
                .services
                .runs
                .answer_checkout(&envelope, &given.attention_id, None);
            return moved.await.map_err(asked.failed());
        }
    };
    let answered =
        asked
            .services
            .runs
            .answer_checkout(&envelope, &given.attention_id, Some(answer));
    answered.await.map_err(asked.failed())
}
