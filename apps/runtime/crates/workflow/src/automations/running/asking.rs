//! A run that no agent could take, skipped twice in a row, is one call in Needs you, the same for each night after: a question
//! in the coordinator's conversation saying why and what would make it run. Never one per skip.

use althar_domain::{AggregateType, AttentionState, kinds};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::{move_attention, open_attention};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::agents::accounts::limits::{Unable, Why};
use althar_rt_place::policy::questions::touch_question;
use althar_rt_read::automations::Automation;
use althar_rt_store::follow_ups::{CallClosed, Outcome};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, ReadError, content};

use super::super::{Definition, cards};
use super::Inner;
use super::limits::{NO_OTHER, signs_in};

/// What Althar asks, and what it says with it.
struct Asks {
    question: String,
    message: String,
}

/// The thread a call about an automation goes to: its project's coordinator's, once both its last two runs were skipped as no
/// agent could take them and none is asked already.
fn asks_in(
    connection: &Connection,
    row: &Automation,
    person_id: &str,
) -> Result<Option<String>, ReadError> {
    let lately =
        "SELECT state, reason FROM automation_occurrences WHERE automation_id = ?1 AND subject = ''
        ORDER BY fired_at DESC, rowid DESC LIMIT 2";
    let lately: Vec<(String, Option<String>)> = rows(connection, lately, [&row.id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let unable = |(state, reason): &(String, Option<String>)| {
        state == "skipped" && reason.as_deref().is_some_and(|why| why.contains(NO_OTHER))
    };
    if lately.len() < 2 || !lately.iter().all(unable) || !open(connection, &row.id)?.is_empty() {
        return Ok(None);
    }
    let thread = "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' AND owner_actor_id = ?2";
    first(connection, thread, [&row.project_id, person_id], |row| {
        row.get(0)
    })
}

/// A call about an automation that still waits for the person.
struct Call {
    id: String,
    project_id: String,
    thread_id: String,
}

fn open(connection: &Connection, automation_id: &str) -> Result<Vec<Call>, ReadError> {
    let sql = "SELECT id, project_id, thread_id FROM attention_requests
        WHERE kind = 'question' AND state = 'open' AND json_extract(payload, '$.automationId') = ?1";
    rows(connection, sql, [automation_id], |row| {
        Ok(Call {
            id: row.get(0)?,
            project_id: row.get(1)?,
            thread_id: row.get(2)?,
        })
    })
}

fn said(
    writing: &Writing<'_>,
    (project_id, id): (&str, &str),
    (revision, kind): (i64, &'static str),
    payload: Json,
    system_id: &str,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::AttentionRequest,
        aggregate_id: id,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(())
}

fn ask(
    writing: &Writing<'_>,
    row: &Automation,
    asks: &Asks,
    instance: &Instance,
) -> Result<(), ActError> {
    let thread = writing
        .read(|connection| asks_in(connection, row, &instance.person_id).map_err(ActError::from))?;
    let Some(thread) = thread else {
        return Ok(());
    };
    let option = |value: &str, label: &str| fields! { "value" => value, "label" => label };
    let field = fields! {
        "id" => "next",
        "question" => asks.question.as_str(),
        "type" => "choice",
        "options" => Json::List(vec![option("run", "Run it now"), option("leave", "Leave it")]),
        "multiple" => false,
        "required" => true,
    };
    let asked = Json::List(vec![field]);
    let id = writing.id::<kinds::AttentionRequest>()?;
    let item = content!(Question;
        "attentionId" => id.as_str(),
        "message" => asks.message.as_str(),
        "toolCallId" => Json::Null,
        "fields" => asked.clone(),
    );
    let item = add_item(writing, &At::of(&row.project_id, &thread), &item)?;
    // Althar asks, in no session: its payload keeps the thread too, for a release (migration 0110).
    let payload = fields! {
        "threadId" => thread.as_str(),
        "sessionId" => "",
        "itemId" => item.id,
        "toolCallId" => Json::Null,
        "message" => asks.message.as_str(),
        "fields" => asked,
        "automationId" => row.id.as_str(),
    };
    let call = set!("attention_requests";
        "id" => id.clone(),
        "project_id" => row.project_id.clone(),
        "task_id" => None::<String>,
        "kind" => "question".to_owned(),
        "addressee_actor_id" => instance.person_id.clone(),
        "thread_id" => thread,
        "payload" => payload.text(),
        "created_at" => writing.timestamp()?,
    );
    open_attention(writing, call, "Automations.askAfterTwoSkips")?;
    let opened = (1, "attention_request.opened");
    let payload = fields! { "question" => asks.question.as_str() };
    said(
        writing,
        (&row.project_id, &id),
        opened,
        payload,
        &instance.system_id,
    )
}

/// Takes back every call about an automation: those taken.
fn withdraw(
    writing: &Writing<'_>,
    automation_id: &str,
    system_id: &str,
) -> Result<Vec<Call>, ActError> {
    let calls =
        writing.read(|connection| open(connection, automation_id).map_err(ActError::from))?;
    for call in &calls {
        let taken = Move {
            to: AttentionState::Withdrawn,
            set: set!("attention_requests";),
            by: "Automations.withdrawAsk",
        };
        let revision = move_attention(writing, &call.id, taken)?;
        let withdrawn = (revision, "attention_request.withdrawn");
        let of = (call.project_id.as_str(), call.id.as_str());
        said(writing, of, withdrawn, fields! {}, system_id)?;
        touch_question(writing, &call.id)?;
    }
    Ok(calls)
}

impl Inner {
    pub(super) async fn ask_after_two_skips(
        &self,
        row: &Automation,
        definition: &Definition,
        unable: Option<Unable>,
    ) -> Result<(), ActError> {
        let Some(unable) = unable else {
            return Ok(());
        };
        let name = definition.name();
        let question = match unable.why {
            Why::Out | Why::Off => format!(
                "“{name}” skipped its last two runs: {}. Run it again?",
                self.reason(&unable)
            ),
            Why::SignedOut | Why::Refused => {
                format!("Sign in to {}, then run “{name}” again?", signs_in(&unable))
            }
        };
        let message = format!(
            "{name} skipped its last two runs: {}",
            self.unable_words(&unable)
        );
        let asks = Asks { question, message };
        let (row, instance) = (row.clone(), self.instance.clone());
        let asking = self
            .ledger
            .write(None, move |writing| ask(writing, &row, &asks, &instance));
        asking.await
    }

    /// A run that started takes back the call its skips made: nothing waits on the person any more. Not where its task couldn't
    /// start.
    pub(super) async fn withdraw_ask(
        &self,
        automation_id: &str,
        occurrence_id: &str,
    ) -> Result<(), ActError> {
        let (automation, occurrence) = (automation_id.to_owned(), occurrence_id.to_owned());
        let system = self.instance.system_id.clone();
        let taking = self.ledger.write(None, move |writing| {
            let state = "SELECT state FROM automation_occurrences WHERE id = ?1";
            let state: Option<String> = writing.read(|connection| {
                first(connection, state, [&occurrence], |row| row.get(0)).map_err(ActError::from)
            })?;
            if state.is_none_or(|state| state == "failed") {
                return Ok(Vec::new());
            }
            let calls = withdraw(writing, &automation, &system)?;
            cards::refresh(writing, &automation)?;
            Ok::<_, ActError>(calls)
        });
        for call in taking.await? {
            self.live.tell(LiveEvent::AttentionClosed(CallClosed {
                thread_id: call.thread_id,
                attention_id: call.id,
                outcome: Outcome::Withdrawn,
                set_aside: None,
            }));
        }
        Ok(())
    }
}
