//! What a task's lead hears of a draft of its, an issue or changes to issues, once the person decided it (packages/runtime/src/
//! workflow/tasks/draftsTold.ts): quietly, in its thread, as input Althar writes. It is owed in the transaction that says what
//! became of the draft, so Althar closing right after doesn't lose it, and sent by a command of its own, so given twice it is
//! told once. Nothing for the coordinator's, which it hears as news, nor for a task that is over. A lead that isn't running is
//! told all the same: it reads it as it is resumed.

use std::sync::Arc;

use althar_domain::kinds;
use althar_kit::background::Scope;
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_store::follow_ups::{DraftAbout, DraftTold, End, EndKind, FollowUps, Owed};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, Reads};

use crate::changes::lead::{Lead, Told};
use crate::failed::Failed;

/// A draft its lead is told of.
pub(super) struct Of<'a> {
    pub about: DraftAbout,
    pub id: &'a str,
    pub project_id: &'a str,
    pub thread_id: &'a str,
}

/// Whether a thread is an open task's, whose lead is told.
fn is_led(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let sql = "SELECT 1 FROM threads t JOIN tasks k ON k.id = t.task_id
        WHERE t.id = ?1 AND t.kind = 'task' AND k.state = 'open'";
    let led: Option<i64> = first(connection, sql, [thread_id], |row| row.get(0))?;
    Ok(led.is_some())
}

/// In the transaction that says what became of a draft: what its lead is told of it, owed; none where it has no lead to tell.
pub(super) fn owe_lead(
    writing: &Writing<'_>,
    follow_ups: &FollowUps,
    of: Of<'_>,
    words: String,
) -> Result<Option<Owed>, ActError> {
    if !writing.read(|connection| is_led(connection, of.thread_id).map_err(ActError::from))? {
        return Ok(None);
    }
    let told = End::DraftTold(DraftTold {
        thread_id: of.thread_id.to_owned(),
        about: of.about,
        draft_id: of.id.to_owned(),
        command_id: writing.id::<kinds::Command>()?,
        words,
    });
    Ok(Some(follow_ups.owe(writing, of.project_id, told)?))
}

/// Leads told what became of their drafts, as it is owed.
pub(super) fn tell_leads(follow_ups: &FollowUps, scope: &Scope, reads: Reads, lead: Arc<dyn Lead>) {
    let of = &[EndKind::DraftTold];
    follow_ups.after("Drafts.tellLead", of, scope, move |end, _| {
        let (reads, lead) = (reads.clone(), lead.clone());
        async move {
            let End::DraftTold(told) = end else {
                return Ok(());
            };
            let thread = told.thread_id.clone();
            let led = move |connection: &Connection| is_led(connection, &thread);
            if !reads.run(Lane::Interactive, led).await? {
                return Ok(());
            }
            let telling = Told {
                command_id: told.command_id,
                actor_id: None,
                thread_id: told.thread_id,
                about: (told.about.as_str(), told.draft_id),
                attempt: None,
                body: told.words,
                note: false,
            };
            lead.tell(telling).await?;
            Ok::<_, Failed>(())
        }
    });
}
