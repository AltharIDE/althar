//! A thread's errands read, held, set going again and called off by its agent (`list`, `pause`, `resume`, `cancel`,
//! packages/runtime/src/connections/errands/errands.ts): held for an objection as its agent finds one; set going or called
//! off only on the person's word.

use althar_record::json::Json;
use althar_record::rusqlite::types::ValueRef;
use althar_record::rusqlite::{Connection, Params};
use althar_record::{Writing, fields, set};
use althar_rt_place::errands::notes::resumed_note;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_tools::access::Access;

use super::kept::{CALLED_OFF, State, steps_of};
use super::word::{owned, said_in};
use super::{Errands, fact, move_to, said_of, say, seen_in};
use crate::failed::{Failed, refusal};

/// A column's name as the TypeScript has it: `paused_after_sequence` is `pausedAfterSequence`.
fn camel(column: &str) -> String {
    let mut words = column.split('_');
    let mut name = words.next().unwrap_or_default().to_owned();
    for word in words {
        let mut letters = word.chars();
        name.extend(letters.next().map(|first| first.to_ascii_uppercase()));
        name.push_str(letters.as_str());
    }
    name
}

/// A table's rows whole, each column by its name, as the TypeScript reads one with `SELECT *`.
fn whole(connection: &Connection, sql: &str, of: impl Params) -> Result<Vec<Json>, ReadError> {
    let mut statement = connection.prepare_cached(sql)?;
    let names: Vec<String> = statement.column_names().map(camel).collect();
    let rows = statement.query_map(of, |row| {
        let mut fields = Vec::with_capacity(names.len());
        for (at, name) in names.iter().enumerate() {
            let value = match row.get_ref(at)? {
                ValueRef::Integer(number) => Json::from(number),
                ValueRef::Real(number) => Json::from(number),
                ValueRef::Text(_) => Json::Text(row.get(at)?),
                ValueRef::Null | ValueRef::Blob(_) => Json::Null,
            };
            fields.push((name.clone(), value));
        }
        Ok(Json::Fields(fields))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A thread's errands still to do, held ones among them, each with its steps.
fn open_of(connection: &Connection, access: &Access) -> Result<String, ReadError> {
    let open = "SELECT * FROM errands WHERE project_id = ?1 AND thread_id = ?2 AND state IN ('open', 'paused') ORDER BY created_at, rowid";
    let mut errands = whole(connection, open, [&access.project_id, &access.thread_id])?;
    for errand in &mut errands {
        let id = errand.text_of("id").unwrap_or_default().to_owned();
        let steps = "SELECT * FROM errand_steps WHERE errand_id = ?1 ORDER BY position";
        let steps = whole(connection, steps, [id])?;
        errand.set_before("steps", Json::List(steps), &[]);
    }
    Ok(Json::List(errands).text())
}

impl Errands {
    /// `read_errands`.
    pub async fn list(&self, access: &Access) -> Result<String, Failed> {
        let access = access.clone();
        let read = move |connection: &Connection| open_of(connection, &access);
        Ok(self.reads.run(Lane::Background, read).await?)
    }

    /// `pause_errand`: held for an objection, until the person's fresh word.
    pub async fn hold(&self, access: &Access, id: &str, reason: &str) -> Result<String, Failed> {
        let (access, id, reason) = (access.clone(), id.to_owned(), reason.to_owned());
        let system = self.instance.system_id.clone();
        let holding = move |writing: &Writing<'_>| {
            let row = seen_in(writing, |connection| owned(connection, &access, &id))?;
            let row = row.map_err(refusal)?;
            if row.state != State::Open {
                return Ok(format!("This errand is {}.", row.state.word()));
            }
            move_to(writing, &row, State::Paused, (Some(&reason), None), &system)?;
            Ok::<_, ActError>("Paused the errand.".to_owned())
        };
        Ok(self.ledger.write(None, holding).await?)
    }

    /// `resume_errand`: a held one set going, on a message of the person's since it was held.
    pub async fn resume(&self, access: &Access, id: &str, message: &str) -> Result<String, Failed> {
        let (access, id, message) = (access.clone(), id.to_owned(), message.to_owned());
        let system = self.instance.system_id.clone();
        let resuming = move |writing: &Writing<'_>| {
            let words = seen_in(writing, |connection| said_in(connection, &access, &message))?;
            let words = words.map_err(refusal)?;
            let row = seen_in(writing, |connection| owned(connection, &access, &id))?;
            let row = row.map_err(refusal)?;
            if row.state != State::Paused {
                return Err(refusal("Only a paused errand can be resumed."));
            }
            let fresh = "SELECT i.sequence > coalesce(e.paused_after_sequence, 0) FROM user_inputs i, errands e WHERE i.id = ?1 AND e.id = ?2";
            let fresh: Option<bool> = seen_in(writing, |connection| {
                first(connection, fresh, [&message, &id], |row| row.get(0))
            })?;
            if fresh != Some(true) {
                return Err(refusal(
                    "Resuming needs a fresh message after the objection, not the earlier word again.",
                ));
            }
            let revision = writing.change(
                &id,
                &set!("errands";
                    "state" => State::Open.word().to_owned(),
                    "reason" => None::<String>,
                    "resume_message_id" => message.clone(),
                    "resume_words" => words.clone(),
                    "news_at" => writing.timestamp()?,
                ),
            )?;
            let payload = fields! { "messageId" => message.as_str(), "words" => words.as_str() };
            let of = (row.project_id.as_str(), id.as_str(), revision);
            fact(writing, of, "errand.resumed", payload, &system)?;
            let mut left = seen_in(writing, |connection| steps_of(connection, &id))?;
            left.retain(|step| !step.done);
            say(writing, &row, &resumed_note(&said_of(&left)), true)?;
            Ok::<_, ActError>("Resumed the errand on the person’s word.".to_owned())
        };
        Ok(self.ledger.write(None, resuming).await?)
    }

    /// `cancel_errand`: called off on the person's message.
    pub async fn cancel(&self, access: &Access, id: &str, message: &str) -> Result<String, Failed> {
        let (access, id, message) = (access.clone(), id.to_owned(), message.to_owned());
        let system = self.instance.system_id.clone();
        let cancelling = move |writing: &Writing<'_>| {
            let words = seen_in(writing, |connection| said_in(connection, &access, &message))?;
            words.map_err(refusal)?;
            let row = seen_in(writing, |connection| owned(connection, &access, &id))?;
            let row = row.map_err(refusal)?;
            if matches!(row.state, State::Done | State::Cancelled) {
                return Ok(format!("This errand is {}.", row.state.word()));
            }
            move_to(
                writing,
                &row,
                State::Cancelled,
                (Some(CALLED_OFF), None),
                &system,
            )?;
            Ok::<_, ActError>("Called off the errand.".to_owned())
        };
        Ok(self.ledger.write(None, cancelling).await?)
    }
}
