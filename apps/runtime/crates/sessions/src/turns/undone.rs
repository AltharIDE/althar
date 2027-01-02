//! What an undone turn leaves in the record: its messages out of the thread, with what waited on them, in the one
//! transaction its command's receipt is kept in.

use althar_domain::{AggregateType, AttentionState};
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::{Envelope, Fact, Writing, fields, set, sql};
use althar_rt_store::ActError;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_thread;

use super::undo::{GivenBack, Target, Undone, said_since};

/// An undo whose files are back, to be written.
pub(super) struct Undoing {
    pub envelope: Envelope,
    pub item_id: String,
    /// The first message undone, by its place in the thread.
    pub from: i64,
    /// The turns undone.
    pub deliveries: Vec<String>,
    /// How many files went back.
    pub restored: i64,
    pub target: Target,
}

impl Undoing {
    /// Writes it, once.
    pub fn write(self, writing: &Writing<'_>) -> Result<Undone, ActError> {
        let project_id = Some(self.target.project_id.as_str());
        writing.once(&self.envelope, project_id, || {
            // Read with what takes them away: one accepted while the files went back is given back too.
            let (thread_id, from) = (&self.target.thread_id, self.from);
            let messages = writing.read(|connection| {
                said_since(connection, thread_id, from).map_err(ActError::from)
            })?;
            self.leave(writing)?;
            let texts: Vec<&str> = messages
                .iter()
                .map(|said: &GivenBack| said.text.as_str())
                .collect();
            Ok(Undone {
                prompt: texts.join("\n\n"),
                restored: self.restored,
                messages,
            })
        })
    }

    fn leave(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let at = writing.timestamp()?;
        let Target {
            thread_id,
            project_id,
            ..
        } = &self.target;
        let command_id = &self.envelope.command_id;
        writing.run(
            sql!("UPDATE thread_items SET undone_at = ?1 WHERE thread_id = ?2 AND sequence >= ?3 AND undone_at IS NULL"),
            (&at, thread_id, self.from),
        )?;
        // The gallery is made of the reports that stay: it is made again without the ones undone.
        writing.run(
            sql!("DELETE FROM evidence_galleries WHERE thread_id = ?1"),
            [thread_id],
        )?;
        for id in &self.deliveries {
            writing.run(
                sql!("UPDATE turn_deliveries SET undone_at = ?1 WHERE id = ?2"),
                [&at, id],
            )?;
        }
        // One held for the person since before what is undone stays, as its message does.
        writing.run(
            sql!("UPDATE user_inputs SET state = 'withdrawn' WHERE thread_id = ?1 AND (
                (state IN ('queued', 'noted') AND NOT EXISTS (SELECT 1 FROM thread_items i
                  WHERE i.user_input_id = user_inputs.id AND i.undone_at IS NULL)) OR (state = 'delivered' AND id IN (SELECT user_input_id FROM thread_items
                  WHERE thread_id = ?1 AND undone_at = ?2 AND user_input_id IS NOT NULL)))"),
            [thread_id, &at],
        )?;
        self.withdraw_calls(writing, &at)?;
        let version: Option<i64> = writing.read(|connection| {
            first(
                connection,
                "SELECT conversation_version FROM threads WHERE id = ?1",
                [thread_id],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        let version = version.unwrap_or(1) + 1;
        let revision = writing.change(
            thread_id,
            &set!("threads"; "conversation_version" => version),
        )?;
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::Thread,
            aggregate_id: thread_id,
            revision,
            kind: "thread.turn_undone",
            payload: fields! {
                "itemId" => self.item_id.clone(),
                "from" => self.from,
                "recovery" => command_id.clone(),
            },
            actor_id: &self.envelope.actor_id,
            command_id: Some(command_id),
        })?;
        index_thread(writing, thread_id)?;
        writing.run(
            sql!("UPDATE turn_undo_recoveries SET state = 'completed' WHERE command_id = ?1"),
            [command_id],
        )?;
        Ok(())
    }

    /// What was asked of the person and still waits must not reach the next session: the thread's own calls, and the
    /// questions undone with it.
    fn withdraw_calls(&self, writing: &Writing<'_>, at: &str) -> Result<(), ActError> {
        let of = (&self.target.task_id, &self.target.thread_id, at);
        let open: Vec<String> = writing.read(|connection| {
            rows(
                connection,
                "SELECT id FROM attention_requests WHERE task_id = ?1 AND state = 'open'
                  AND (thread_id = ?2 OR permission_request_id IN (
                    SELECT r.id FROM permission_requests r JOIN provider_sessions s ON s.id = r.provider_session_id
                    WHERE s.thread_id = ?2) OR id IN (
                    SELECT subject_id FROM thread_items WHERE thread_id = ?2 AND undone_at = ?3 AND kind = 'question'))",
                of,
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        for id in open {
            let withdrawn = Move {
                to: AttentionState::Withdrawn,
                set: set!("attention_requests"; ),
                by: "TurnUndo.undo",
            };
            move_attention(writing, &id, withdrawn)?;
        }
        Ok(())
    }
}
