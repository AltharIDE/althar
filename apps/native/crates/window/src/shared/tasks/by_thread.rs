//! The task, and the project, a thread is of, by the cards the store holds.

use althar_store::store::{ShownById, Snapshot};
use serde_json::Value;

/// The task whose thread this is, by its card's id: found among the cards the store holds.
pub fn task_of_thread(thread_id: &str, cards: &ShownById) -> Option<String> {
    cards.values().find_map(|card| {
        let task = card.task()?;
        (task.get("threadId").and_then(Value::as_str) == Some(thread_id))
            .then(|| card.id().to_owned())
    })
}

/// The project a thread's task is in, where the store holds its card.
pub fn project_of_thread(thread_id: &str, snapshot: &Snapshot) -> Option<String> {
    let card = task_of_thread(thread_id, &snapshot.cards)?;
    snapshot.cards.get(&card)?.project_id().map(str::to_owned)
}
