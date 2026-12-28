//! What the person says of a task, of the `tasks` area (packages/runtime/src/api/tasks.ts): its name, that they have it
//! open, that it waits for later, and how they settled a card.

use althar_record::fields;
use althar_rt_workflow::tasks;
use althar_wire::generated::{
    KeepTaskForLaterPayload, RenameTaskPayload, SeeTaskPayload, SettledWithOnePressPayload,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};

/// `RenameTask`.
pub async fn rename_task(asked: Commanded<RenameTaskPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let payload = fields! {
            "taskId" => given.task_id.as_str(),
            "title" => given.title.as_str(),
        };
        let envelope = asked.envelope("task.rename", payload);
        tasks::rename(writing, &envelope, &given.task_id, &given.title)
    })
    .await
}

/// `SeeTask`.
pub async fn see_task(asked: Commanded<SeeTaskPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        tasks::see(writing, &asked.payload.task_id)
    })
    .await
}

/// `KeepTaskForLater`.
pub async fn keep_task_for_later(asked: Commanded<KeepTaskForLaterPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let task_id = asked.payload.task_id.as_str();
        let envelope = asked.envelope("task.keep", fields! { "taskId" => task_id });
        tasks::keep(writing, &envelope, task_id)
    })
    .await
}

/// `SettledWithOnePress`.
pub async fn settled_with_one_press(asked: Commanded<SettledWithOnePressPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        tasks::pressed(
            writing,
            given.task_id.as_deref(),
            given.attention_id.as_deref(),
            given.action.as_str(),
        )
    })
    .await
}
