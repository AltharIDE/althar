//! What is said to a project's coordinator (`say`, packages/runtime/src/coordinator/coordinator.ts): it starts, where it
//! isn't running, with what was said as its first turn; and what follows of its own turns and of what it set aside
//! (`unplannedNews` there, and `answered`, packages/runtime/src/workflow/tasks/situations.ts).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{Background, Scope};
use althar_kit::errors::ErrorCode;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, fields};
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::models::coordinator::{Coordinator as Picked, suggested_coordinator};
use althar_rt_place::policy::answers::{
    answer_envelope, answered_question, earlier_words, told_as,
};
use althar_rt_sessions::input::waiting::{STARTS, stopped, waits_for_agent};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::sessions::{Asked, Sessions};
use althar_rt_store::follow_ups::{
    CallClosed, Decision, End, EndKind, FollowUps, SetAside, TurnEnd,
};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

use crate::drafting::still_draft;

/// What it stands on.
#[derive(Clone)]
pub struct Parts {
    pub sessions: Sessions,
    /// Which agents can run here, and who each project's coordinator runs on.
    pub limits: Limits,
    pub reads: Reads,
    pub instance: Instance,
}

/// The projects' coordinators, as they are spoken to. Cloning it shares it.
#[derive(Clone)]
pub struct Coordinator(Parts, Arc<Mutex<Turns>>);

/// The drafts the coordinators made since this launch, each by its id and slug, by the turn it was made in: told at that
/// turn's end where one has no plan. By turn, one that ends as the next has drafted already never takes the next one's. A
/// draft whose call names no turn is kept by its thread, for its next end.
type Turns = HashMap<String, Vec<(String, String)>>;

/// A thread's kind; none where there is no such thread.
fn kind_of(connection: &Connection, thread_id: &str) -> Result<Option<String>, ReadError> {
    let sql = "SELECT kind FROM threads WHERE id = ?1";
    first(connection, sql, [thread_id], |row| row.get(0))
}

/// The coordinators' threads the person's words wait on, with their projects, where no agent was ever started.
fn waiting_unstarted(connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        &format!(
            "SELECT t.id, t.project_id FROM threads t JOIN projects p ON p.id = t.project_id AND p.archived_at IS NULL
            WHERE t.kind = 'coordinator' AND t.waits_for_place IS NULL
              AND NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id)
              AND EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = t.id AND i.state = 'queued' AND i.held_for_person = 0
                AND {STARTS} AND NOT {})
            ORDER BY t.rowid",
            stopped("0")
        ),
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

impl Coordinator {
    pub fn new(parts: Parts) -> Self {
        Self(parts, Arc::default())
    }

    fn drafts(&self) -> MutexGuard<'_, Turns> {
        self.1.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A coordinator drafted a task in a turn, or on a thread where its call names none.
    pub(crate) fn drafted(&self, turn: &str, task_id: &str, slug: &str) {
        let mut turns = self.drafts();
        let drafts = turns.entry(turn.to_owned()).or_default();
        if !drafts.iter().any(|(id, _)| id == task_id) {
            drafts.push((task_id.to_owned(), slug.to_owned()));
        }
    }

    /// Says something to a project's coordinator, which starts where it isn't running. Refused where its agent can't run
    /// here, before the person's words are taken: what Althar tells it itself waits for it all the same.
    pub async fn say(&self, message: Message) -> Result<(), SessionError> {
        let Parts {
            sessions, limits, ..
        } = &self.0;
        let thread_id = message.thread_id.clone();
        sessions.may_run(&thread_id).await?;
        let id = thread_id.clone();
        let read = self.0.reads.run(Lane::Interactive, move |connection| {
            let sql = "SELECT project_id FROM threads WHERE id = ?1 AND kind = 'coordinator'";
            let project = first(connection, sql, [&id], |row| row.get::<_, String>(0))?;
            project.ok_or_else(|| ReadError::not_found("thread", &id))
        });
        let project_id = read.await?;
        // Said as its agent stops, it starts one all the same, but for Althar's own news.
        let wakes = !message.news || message.envelope.actor_id == self.0.instance.person_id;
        let mut message = Some(Message { wakes, ..message });
        if sessions.on(&thread_id).is_some()
            && let Some(message) = message.take()
        {
            sessions.send(message).await?;
            // One that ended as this was said reads it no more: another starts on it.
            if sessions.on(&thread_id).is_some() {
                return Ok(());
            }
        }
        let picked = suggested_coordinator(limits, &project_id).await?;
        // What Althar tells it quietly (an answer to its question) waits for it, whether or not it can start now.
        if let Some(message) = message.take_if(|message| message.quiet) {
            sessions.send(message).await?;
        }
        let Some(picked) = picked.as_ref().filter(|picked| picked.available) else {
            let name = picked.map_or_else(|| "The agent".to_owned(), |picked| picked.agent_name);
            return Err(ErrorCode::CoordinatorUnavailable { name }.into());
        };
        // Queued first, so the coordinator's first turn is its brief with what the person said.
        if let Some(message) = message {
            sessions.send(message).await?;
        }
        self.starts(thread_id, picked).await
    }

    /// Starts a coordinator as `picked`.
    async fn starts(&self, thread_id: String, picked: &Picked) -> Result<(), SessionError> {
        let asked = Asked {
            thread_id,
            agent_id: picked.agent_id.clone(),
            model: picked.model.clone(),
            effort: picked.effort.clone(),
            account_id: None,
        };
        match self
            .0
            .sessions
            .start(asked)
            .await
            .map_err(|failed| failed.error)
        {
            // One started meanwhile, as a fresh session taking the conversation over does: what was said waits for it.
            Err(SessionError::Act(ActError::Refused(code)))
                if *code == ErrorCode::SessionRunning =>
            {
                Ok(())
            }
            started => started.map(|_| ()),
        }
    }

    /// Carries on what the person said to a coordinator no agent ever started on, as where the launch before this one stopped
    /// between their words and its start: one that had a session is the sessions' (`recover_queued`).
    pub fn carry_on(&self, background: &Background, scope: &Scope) {
        let on = self.clone();
        background.fork("Coordinator.carryOn", scope, async move {
            let waiting = (on.0.reads).run(Lane::Background, waiting_unstarted).await;
            let waiting = waiting.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not read what waits for a coordinator");
                Vec::new()
            });
            for (thread_id, project_id) in waiting {
                let thread = thread_id.clone();
                if let Err(error) = on.starts_waiting(thread_id, &project_id).await {
                    tracing::warn!(%error, thread, "What waited for a coordinator couldn't start it");
                }
            }
        });
    }

    async fn starts_waiting(
        &self,
        thread_id: String,
        project_id: &str,
    ) -> Result<(), SessionError> {
        let Parts {
            sessions, limits, ..
        } = &self.0;
        sessions.may_run(&thread_id).await?;
        let picked = suggested_coordinator(limits, project_id).await?;
        match picked.as_ref().filter(|picked| picked.available) {
            // What waits is said to wait by its card, and goes once the person picks one that can run.
            None => Ok(()),
            Some(picked) => self.starts(thread_id, picked).await,
        }
    }

    /// Tells the coordinator on a thread next what the person answered a question of one that has gone: once, by the question.
    pub async fn tell_answer(
        &self,
        attention_id: &str,
        thread_id: &str,
        body: &str,
    ) -> Result<(), SessionError> {
        let Instance {
            person_id,
            device_id,
            ..
        } = &self.0.instance;
        let envelope = answer_envelope(person_id, device_id, thread_id, attention_id);
        let message = Message {
            quiet: true,
            answers: Some(attention_id.to_owned()),
            ..Message::of(envelope, thread_id, body)
        };
        self.say(message).await
    }

    /// Listens for what ends and closes on the coordinators' threads, for as long as `scope` lasts.
    pub fn follow(&self, follow_ups: &FollowUps, scope: &Scope) {
        let on = self.clone();
        let of = &[EndKind::TurnEnded];
        follow_ups.after("Coordinator.unplanned", of, scope, move |end, given| {
            let on = on.clone();
            async move {
                match end {
                    End::TurnEnded(turn) => on.unplanned(&turn, given.after_restart).await,
                    _ => Ok(()),
                }
            }
        });
        let on = self.clone();
        let of = &[EndKind::AttentionClosed];
        follow_ups.after("Situations.answered", of, scope, move |end, _| {
            let on = on.clone();
            async move {
                match end {
                    End::AttentionClosed(call) => on.answered(&call).await,
                    _ => Ok(()),
                }
            }
        });
    }

    /// Althar's own word, by an id made of what it follows: given again it is the same message, which goes once.
    fn envelope(&self, once: &str, command_type: &'static str, payload: Json) -> Envelope {
        let instance = &self.0.instance;
        Envelope {
            command_id: format!("cmd_{}", &sha256_hex(once)[..32]),
            command_type,
            actor_id: instance.system_id.clone(),
            on_behalf_of: None,
            device_id: instance.device_id.clone(),
            aggregate_id: None,
            payload,
        }
    }

    /// A coordinator's turn ended: where a draft it made in it still has no plan, it is told so, once, as news. The draft's
    /// own tool reply said to propose its plan, and a failed propose_plan, or one never made, looks the same to it as one
    /// that worked. The person's stopping the turn, or a failed one, tells it nothing. After a restart the news waits for
    /// its next turn rather than start it.
    async fn unplanned(&self, turn: &TurnEnd, after_restart: bool) -> Result<(), SessionError> {
        // After a restart, what it drafted in the turn is read from the store. What this launch's turns drafted is its own:
        // one given again leaves it be.
        let made = (!after_restart).then(|| {
            let mut turns = self.drafts();
            let on_thread = turns.remove(&turn.thread_id).unwrap_or_default();
            let in_turn = turns.remove(&turn.turn_id).unwrap_or_default();
            [on_thread, in_turn].concat()
        });
        if turn.state != "completed" || made.as_ref().is_some_and(Vec::is_empty) {
            return Ok(());
        }
        let turn_id = turn.turn_id.clone();
        let read = (self.0.reads).run(Lane::Background, move |connection| match made {
            None => bare_drafts(connection, &turn_id),
            Some(made) => still_drafts(connection, made),
        });
        let bare = read.await?;
        if bare.is_empty() {
            return Ok(());
        }
        let once = format!("unplanned\0{}", turn.turn_id);
        let envelope = self.envelope(&once, "coordinator.news", fields! {});
        let news = Message {
            news: true,
            quiet: true,
            ..Message::of(envelope, &turn.thread_id, &unplanned_words(&bare))
        };
        if after_restart {
            self.0.sessions.send(news).await?;
            return Ok(());
        }
        self.say(news).await
    }

    /// Starts the coordinator last on a thread, where none is on it, to read what waits there.
    async fn reads_it(&self, thread_id: &str) -> Result<(), SessionError> {
        if self.0.sessions.on(thread_id).is_some() {
            return Ok(());
        }
        match self.0.sessions.start_last(thread_id).await {
            Err(SessionError::Act(ActError::Refused(code)))
                if *code == ErrorCode::SessionRunning =>
            {
                Ok(())
            }
            started => started.map(drop),
        }
    }

    /// The coordinator is told what the person answered of a call it went on without: once, by the call. A task's lead may
    /// have ended since, and is started again to read it by its runs, which aren't here: the end of its call stays owed. (What
    /// `Runs.readOwed` starts there after a restart, for an answer no run carries on, goes with them.)
    async fn answered(&self, call: &CallClosed) -> Result<(), SessionError> {
        let thread_id = call.thread_id.clone();
        let read = (self.0.reads).run(Lane::Interactive, move |connection| {
            kind_of(connection, &thread_id)
        });
        if read.await?.as_deref() != Some("coordinator") {
            return Ok(());
        }
        // A question's answer, which an earlier launch had no time to tell: its command can't be given again.
        let Some(aside) = &call.set_aside else {
            let attention_id = call.attention_id.clone();
            let question = (self.0.reads).run(Lane::Interactive, move |connection| {
                answered_question(connection, &attention_id)
            });
            let Some(question) = question.await? else {
                return Ok(());
            };
            // Put in the queue before its telling was over, only its agent may be missing: read by one started since, or
            // stopped by the person as one started, it is owed no more.
            if let Some(input_id) = told_as(&question).map(str::to_owned) {
                let waits = (self.0.reads).run(Lane::Interactive, move |connection| {
                    waits_for_agent(connection, &input_id)
                });
                if waits.await? {
                    self.reads_it(&call.thread_id).await?;
                }
                return Ok(());
            }
            let body = earlier_words(&question)?;
            let telling = self.tell_answer(&call.attention_id, &call.thread_id, &body);
            // None can start now: it is kept in its thread all the same, for the one that does.
            return telling.await.or_else(|error| match is_unavailable(&error) {
                true => Ok(()),
                false => Err(error),
            });
        };
        let body = answered_words(aside);
        let payload = fields! { "threadId" => call.thread_id.clone(), "body" => body.clone() };
        let once = format!("answered\0{}", call.attention_id);
        let envelope = self.envelope(&once, "thread.send", payload);
        let told = Message {
            quiet: true,
            ..Message::of(envelope, &call.thread_id, &body)
        };
        self.0.sessions.send(told).await?;
        Ok(())
    }
}

/// Whether no coordinator could start on what was said, which is kept in its thread for the one that does.
pub fn is_unavailable(error: &SessionError) -> bool {
    let SessionError::Act(ActError::Refused(code)) = error else {
        return false;
    };
    matches!(**code, ErrorCode::CoordinatorUnavailable { .. })
}

/// Those still drafts with no plan, by their slugs.
fn still_drafts(
    connection: &Connection,
    made: Vec<(String, String)>,
) -> Result<Vec<String>, ReadError> {
    let mut bare = Vec::new();
    for (task_id, slug) in made {
        if still_draft(connection, &task_id)? {
            bare.push(slug);
        }
    }
    Ok(bare)
}

/// The drafts a coordinator made in a turn that have no plan, by their slugs, as the store keeps them: the tasks asked for
/// in the words that turn read (`task_request_inputs`), made while it ran (`draftedIn` and `stillDraft`,
/// packages/runtime/src/workflow/plans/draftDeadlines.ts). Only a coordinator's turn: a lead's drafts record its own
/// turn's words too, and are no news to it.
fn bare_drafts(connection: &Connection, turn_id: &str) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT k.slug FROM turn_deliveries d
      JOIN threads t ON t.id = d.thread_id AND t.kind = 'coordinator'
      JOIN turn_delivery_inputs di ON di.delivery_id = d.id
      JOIN task_request_inputs r ON r.user_input_id = di.user_input_id
      JOIN tasks k ON k.id = r.task_id AND k.created_at >= d.requested_at AND k.created_at <= coalesce(d.ended_at, '9999')
      WHERE d.id = ?1 AND k.state = 'draft'
        AND NOT EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state IN ('proposed', 'accepted'))
      GROUP BY k.id
      ORDER BY k.created_at, k.rowid",
        [turn_id],
        |row| row.get(0),
    )
}

fn unplanned_words(bare: &[String]) -> String {
    let named = bare.join(", ");
    let [are, they, say, them, each, still] = if bare.len() == 1 {
        [
            "is a draft that has",
            "it hasn’t",
            "its card says",
            "it",
            "it",
            "it is",
        ]
    } else {
        [
            "are drafts that have",
            "they haven’t",
            "their cards say",
            "them",
            "each",
            "they are",
        ]
    };
    format!(
        "Althar's news (not the person's word): {named} {are} no plan, so {they} started and {say} so to the person, offering to plan or discard {them}. Your propose_plan did not go through. Call propose_plan for {each} now, or tell the person that planning failed. Don't say {still} planned."
    )
}

fn answered_words(aside: &SetAside) -> String {
    let title = &aside.title;
    match aside.decision {
        Decision::Allow => {
            format!(
                "The person allowed what you set aside: {title}. Make the call again; it goes through."
            )
        }
        Decision::Reject => format!(
            "The person declined what you set aside: {title}. Don't make it again; do it another way, or say in your report what it needed."
        ),
    }
}

#[cfg(test)]
mod tests {
    use althar_record::{Options, Store};

    use super::*;

    const AT: &str = "2026-12-01T09:00:00.000Z";

    /// A thread with one turn, which read one message, and three tasks asked for in it: one still a draft, one with its
    /// plan, and one drafted after the turn was over.
    fn drafted(connection: &Connection, kind: &str) {
        let id = |kind: &str, n: u8| format!("{kind}_{n:032}");
        let (project, act) = (id("proj", 1), id("act", 1));
        let (turn, said) = (id("turn", 1), id("input", 1));
        let (owner, of) = match kind {
            "coordinator" => (format!("'{act}'"), "NULL".to_owned()),
            _ => ("NULL".to_owned(), format!("'{}'", id("task", 9))),
        };
        let mut rows = format!(
            "PRAGMA foreign_keys = OFF;
            INSERT INTO threads (id, project_id, kind, owner_actor_id, task_id, created_at)
              VALUES ('{thread}', '{project}', '{kind}', {owner}, {of}, '{AT}');
            INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at, ended_at)
              VALUES ('{turn}', '{project}', '{thread}', '{session}', 1, 'completed', '{AT}', '2026-12-01T09:05:00.000Z');
            INSERT INTO turn_delivery_inputs (project_id, delivery_id, user_input_id, position) VALUES ('{project}', '{turn}', '{said}', 1);
            INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, proposed_by_actor_id, state, proposed_at)
              VALUES ('{plan}', '{project}', '{planned}', 'wver', '{act}', 'proposed', '{AT}');",
            thread = id("thr", 1),
            session = id("sess", 1),
            plan = id("plan", 1),
            planned = id("task", 2),
        );
        let tasks = [
            ("a-draft", "09:01"),
            ("planned", "09:02"),
            ("later", "09:06"),
        ];
        for (n, (slug, at)) in (1..).zip(tasks) {
            let task = id("task", n);
            rows += &format!(
                "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
                  VALUES ('{task}', '{project}', '{slug}', '{slug}', 'draft', '{act}', '2026-12-01T{at}:00.000Z');
                INSERT INTO task_request_inputs (project_id, task_id, position, user_input_id) VALUES ('{project}', '{task}', 1, '{said}');"
            );
        }
        connection.execute_batch(&rows).unwrap();
    }

    #[test]
    fn a_draft_made_in_a_coordinators_turn_with_no_plan_is_found_and_no_leads() {
        for (kind, bare) in [("coordinator", vec!["a-draft"]), ("task", vec![])] {
            let folder = tempfile::tempdir().unwrap();
            let store = Store::open(Options::file(folder.path().join("althar.db"))).unwrap();
            let connection = Connection::open(store.filename()).unwrap();
            drafted(&connection, kind);
            let turn = format!("turn_{:032}", 1);
            assert_eq!(bare_drafts(&connection, &turn).unwrap(), bare, "{kind}");
        }
    }

    #[test]
    fn it_is_told_of_one_draft_or_several_and_of_what_the_person_answered() {
        assert_eq!(
            unplanned_words(&["a-draft".to_owned()]),
            "Althar's news (not the person's word): a-draft is a draft that has no plan, so it hasn’t started and its card says so to the person, offering to plan or discard it. Your propose_plan did not go through. Call propose_plan for it now, or tell the person that planning failed. Don't say it is planned."
        );
        assert_eq!(
            unplanned_words(&["one".to_owned(), "two".to_owned()]),
            "Althar's news (not the person's word): one, two are drafts that have no plan, so they haven’t started and their cards say so to the person, offering to plan or discard them. Your propose_plan did not go through. Call propose_plan for each now, or tell the person that planning failed. Don't say they are planned."
        );
        let words = |decision| {
            answered_words(&SetAside {
                title: "Run npm publish".to_owned(),
                decision,
            })
        };
        assert_eq!(
            words(Decision::Allow),
            "The person allowed what you set aside: Run npm publish. Make the call again; it goes through."
        );
        assert_eq!(
            words(Decision::Reject),
            "The person declined what you set aside: Run npm publish. Don't make it again; do it another way, or say in your report what it needed."
        );
    }
}
