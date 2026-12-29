//! A project's rules as the person changes them one at a time, of the `accounts` and `tasks` areas
//! (packages/runtime/src/api/{accounts,tasks}.ts): what a usage limit does, which accounts its agents use, and a task
//! allowed everything.

use althar_record::fields;
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_place::policy::rules::{AccountRule, OnlyAccounts};
use althar_wire::generated::{
    SetProjectAccountsPayload, SetTaskAllowEverythingPayload, SetUsageLimitPayload,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::errors::act_failed;

fn by<P>(asked: &Commanded<P>) -> Reviser<'_> {
    Reviser {
        instance: asked.instance(),
        actor_id: &asked.caller.identity.actor_id,
    }
}

/// `SetUsageLimit`.
pub async fn set_usage_limit(asked: Commanded<SetUsageLimitPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        by(asked).set_usage_limit(writing, &given.project_id, given.policy)
    })
    .await
}

/// `SetProjectAccounts`: the accounts said by agent, in the order of the agents' names, as the wire's map gives them.
pub async fn set_project_accounts(asked: Commanded<SetProjectAccountsPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let only = given.only.clone();
        let accounts = AccountRule {
            rotate: given.rotate,
            strategy: None,
            only: only.map(|only| OnlyAccounts(only.into_iter().collect())),
        };
        by(asked).set_accounts(writing, &given.project_id, accounts)
    })
    .await
}

/// `SetTaskAllowEverything`.
pub async fn set_task_allow_everything(
    asked: Commanded<SetTaskAllowEverythingPayload>,
) -> Answered<()> {
    let given = &asked.payload;
    let (task_id, on) = (given.task_id.as_str(), given.allow_everything);
    let payload = fields! { "taskId" => task_id, "allowEverything" => on };
    let envelope = asked.envelope("task.set_allow_everything", payload);
    let allowed = asked
        .services
        .permissions
        .allow_everything(envelope, task_id, on);
    allowed.await.map_err(act_failed(asked.caller.rules.tag))
}
