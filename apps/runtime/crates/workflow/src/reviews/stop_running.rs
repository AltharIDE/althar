//! "Stop running it" of a pull request under review (`stopRunning`, packages/runtime/src/workflow/reviews/reviews.ts): the
//! trust its code was given is taken back. What was started of it stops, its copy is read only again, and its lead starts
//! afresh as a reader, told so.

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, ReviewRefusedWhy};
use althar_record::json::sha256_hex;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::types::Null;
use althar_record::{Cause, Envelope, Fact, Ledger, fields, set};
use althar_rt_place::launches::Launches;
use althar_rt_place::reviewing::review_of;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError, content};

/// What it stops through.
pub struct Stops<'a> {
    pub ledger: &'a Ledger,
    pub instance: &'a Instance,
    pub launches: &'a Launches,
    pub sessions: &'a Sessions,
}

/// The task's copy of the pull request.
struct Copy {
    folder_id: String,
    project_id: String,
    trust: Option<String>,
    thread_id: String,
}

fn copy_of(connection: &Connection, task_id: &str) -> Result<Option<Copy>, ReadError> {
    first(
        connection,
        "SELECT w.id, w.project_id, w.trust, t.id FROM folders w JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
          WHERE w.task_id = ?1 AND w.access = 'read' AND w.state = 'ready' ORDER BY w.created_at LIMIT 1",
        [task_id],
        |row| {
            Ok(Copy {
                folder_id: row.get(0)?,
                project_id: row.get(1)?,
                trust: row.get(2)?,
                thread_id: row.get(3)?,
            })
        },
    )
}

impl Stops<'_> {
    /// Stops running it, saying what that did; refused for a task that reviews no pull request.
    pub async fn stop_running(&self, by: Cause, task_id: &str) -> Result<String, ActError> {
        let (task, actor_id) = (task_id.to_owned(), by.actor_id.clone());
        let whose = by.actor_id.clone();
        let command = by.command_id.clone();
        let untrusted = self.ledger.write(Some(by), move |writing| {
            let found = writing.read(|connection| {
                let review = review_of(connection, &task)?;
                Ok::<_, ActError>((review, copy_of(connection, &task)?))
            })?;
            let (Some(review), copy) = found else {
                return Err(ActError::from(ErrorCode::ReviewRefused {
                    why: ReviewRefusedWhy::NothingRuns,
                    name: None,
                    state: None,
                    path: None,
                    repositories: None,
                    said: None,
                }));
            };
            let words = &review.reviewed.words;
            let name = format!("{} {}{}", words.short, words.prefix, review.reviewed.number);
            let Some((copy, was)) = copy.and_then(|copy| {
                let was = copy.trust.clone()?;
                Some((copy, was))
            }) else {
                return Ok((name, None));
            };
            let trust = set!("folders"; "trust" => Null);
            let revision = writing.change(&copy.folder_id, &trust)?;
            writing.record(&Fact {
                project_id: Some(&copy.project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &copy.folder_id,
                revision,
                kind: "folder.untrusted",
                payload: fields! { "was" => was },
                actor_id: &actor_id,
                command_id: None,
            })?;
            Ok((name, Some(copy)))
        });
        let (name, copy) = untrusted.await?;
        let Some(copy) = copy else {
            return Ok(format!("{name} doesn’t run: its lead reads it only."));
        };
        // What was started of it, its servers and watchers, as the person's Stop does each: the task itself goes on.
        (self.launches)
            .stop_all(&copy.project_id, Some(task_id))
            .await;
        let said = format!(
            "Stopped running {name}: its copy is read only again, and its lead reads it only."
        );
        let (title, place) = (said.clone(), (copy.project_id, copy.thread_id.clone()));
        let noted = self.ledger.write(None, move |writing| {
            let notice =
                content!(Notice; "source" => "runtime", "severity" => "info", "title" => title);
            add_item(writing, &At::of(&place.0, &place.1), &notice).map(drop)
        });
        noted.await?;
        // Its lead starts afresh as a reader, its sandbox as it was before the code ran.
        self.sessions.moved(&copy.thread_id, None);
        let body = format!(
            "The person stopped running {name}. Its copy is read only again: read it, and run nothing of it, no install, build, tests or scripts."
        );
        let once = command.unwrap_or_else(|| copy.folder_id.clone());
        if let Err(error) = self.tells(&copy.thread_id, (&once, &whose), &body).await {
            tracing::warn!(%error, "Could not tell a review’s lead it runs nothing now");
        }
        let task = task_id.to_owned();
        let touched = (self.ledger).write(None, move |writing| touch_card(writing, &task));
        touched.await?;
        Ok(said)
    }

    /// Tells its lead, once for the press.
    async fn tells(
        &self,
        thread_id: &str,
        (press, whose): (&str, &str),
        body: &str,
    ) -> Result<(), ActError> {
        let once = sha256_hex(&format!("stopped-running\0{press}"));
        let envelope = Envelope {
            command_id: format!("cmd_{}", &once[..32]),
            command_type: "thread.send",
            actor_id: whose.to_owned(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "threadId" => thread_id },
        };
        let message = Message {
            quiet: true,
            ..Message::of(envelope, thread_id, body)
        };
        self.sessions.send(message).await.map(drop)
    }
}
