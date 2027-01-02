//! A chat with no project put away once it has been quiet long enough (`putAway`,
//! packages/runtime/src/workflow/tasks/tasks.ts): settled as Done by Althar, and only while it is at rest, so nothing of it
//! is let go or stopped.

use althar_domain::TaskState;
use althar_record::json::Json;
use althar_record::states::Move;
use althar_record::states::tasks::move_task;
use althar_record::{Envelope, Writing, fields, set};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance};

use super::{Course, cause_of, to_done};

/// Whether a chat with no project, `k` a task's row, is at rest, and when something last happened in it: written so that
/// what follows it is the time it is quiet since before. No one has pinned it, its lead is at no turn nor has one waiting to
/// go to it, and nothing of it waits on the person, a call or a card (`quietChat`, workspace/tasks/kinds.ts).
pub(crate) fn quiet_chat() -> &'static str {
    "k.shelf = 'scratch' AND k.state IN ('open', 'draft')
      AND NOT EXISTS (SELECT 1 FROM pins qn WHERE qn.task_id = k.id)
      AND NOT EXISTS (SELECT 1 FROM turn_deliveries qd JOIN threads qt ON qt.id = qd.thread_id
        WHERE qt.task_id = k.id AND qd.state IN ('pending', 'delivered'))
      AND NOT EXISTS (SELECT 1 FROM attention_requests qa WHERE qa.task_id = k.id AND qa.state = 'open')
      AND NOT EXISTS (SELECT 1 FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
        WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain'))
      AND NOT EXISTS (SELECT 1 FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
        WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed'))
      AND coalesce((SELECT max(i.created_at) FROM thread_items i JOIN threads t ON t.id = i.thread_id WHERE t.task_id = k.id),
        k.created_at)"
}

impl Course {
    /// Settles a chat with no project that has been quiet since before `quiet_since`: whether it did.
    pub async fn put_away(
        &self,
        said: Envelope,
        task_id: &str,
        quiet_since: &str,
    ) -> Result<bool, ActError> {
        let turn = async {
            let _stopping = self.counted(task_id);
            let (instance, id) = (self.instance.clone(), task_id.to_owned());
            let since = quiet_since.to_owned();
            let away = self
                .ledger
                .write(Some(cause_of(&said)), move |writing| {
                    away(writing, &instance, &said, (&id, &since))
                })
                .await?;
            let Some(project_id) = away else {
                return Ok(false);
            };
            let going = self
                .going
                .task_settled(project_id, task_id.to_owned(), false);
            going.await;
            Ok(true)
        };
        self.turns.with_lock(task_id, turn).await
    }
}

fn away(
    writing: &Writing<'_>,
    instance: &Instance,
    said: &Envelope,
    (task_id, quiet_since): (&str, &str),
) -> Result<Option<String>, ActError> {
    const BY: &str = "Tasks.putAway";
    // Read where it is written: a message sent, a pin, a turn or a call since the sweep found it quiet, and it stays.
    let sql = format!(
        "SELECT k.project_id, k.state = 'draft' FROM tasks k
          JOIN projects p ON p.id = k.project_id AND p.kind = 'computer'
          WHERE k.id = ?1 AND {} < ?2",
        quiet_chat()
    );
    let chat: Option<(String, bool)> = writing.read(|connection| {
        let read = first(connection, &sql, [task_id, quiet_since], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
        read.map_err(ActError::from)
    })?;
    let Some((project_id, draft)) = chat else {
        return Ok(None);
    };
    if draft {
        let begun = Move {
            to: TaskState::Open,
            set: set!("tasks";),
            by: BY,
        };
        move_task(writing, task_id, begun)?;
    }
    let payload: Json = fields! { "marked" => true };
    to_done(writing, instance, said, (&project_id, task_id), BY, payload)?;
    Ok(Some(project_id))
}
