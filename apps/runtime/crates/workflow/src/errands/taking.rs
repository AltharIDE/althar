//! An errand's step taken (`execute`, packages/runtime/src/connections/errands/errands.ts): on a read made now, never the last
//! poll's news, and once: its intent, the same across errands and presses, has one receipt, and one whose answer was lost isn't
//! acted on again until its host has been read as not having done it for a while.

use std::time::Duration;

use althar_connectors::errors::ConnectorFailed;
use althar_domain::kinds;
use althar_kit::js::date_parse;
use althar_record::json::{Json, sha256_hex};
use althar_record::{Writing, fields, set};
use althar_rt_place::errands::notes::after_step;
use althar_rt_place::errands::step_notes::{self, failed_note, step_note};
use althar_rt_read::standing::errands::{TaskWaits, awaits_a_task, task_waits};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};

use super::kept::{Row, State, Step, errand_of, stable, steps_of};
use super::{Errands, move_to, say, seen_in, step_done};
use crate::failed::{Failed, refused};
use crate::outward::{Action, Outside, Stands};

/// How long an action whose answer was lost may still land. Past it, one its host is read as not having done is asked for anew.
pub const MAY_LAND_FOR: Duration = Duration::from_secs(10 * 60);

/// The tool a merge is.
pub const MERGE: &str = "merge_pull_request";

const ALREADY: &str = "Already done.";

/// Who moved what a step acts on since the person saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Lead,
    Althar,
    Other,
}

/// How what a step acts on stands, read now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    Ready,
    /// Proof that an earlier call whose answer was lost did not do it, and is no longer in flight.
    Absent,
    Waiting,
    Done,
    Unknown,
    Objection,
    Ended,
}

/// A read made now by the tool whose step it is.
#[derive(Clone, Debug)]
pub struct Fresh {
    pub now: Now,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub pushed_by: Option<By>,
    pub reason: Option<String>,
    pub answer: Option<String>,
}

/// What a step's call came to, as its receipt keeps it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    Done(String),
    /// Its host took it and lands it later.
    Pending {
        pending: bool,
        answer: String,
    },
}

/// Why a step's call didn't do it.
#[derive(Clone, Debug)]
pub enum NotTaken {
    /// It was refused, so nothing was done.
    Refused(String),
    /// Its answer was lost: it may have been done.
    Lost(String),
    /// It was never sent, for now: tried again, with nothing to say of it.
    Unsent(String),
}

impl NotTaken {
    fn words(&self) -> &str {
        match self {
            Self::Refused(words) | Self::Lost(words) | Self::Unsent(words) => words,
        }
    }
}

impl From<Failed> for NotTaken {
    fn from(failed: Failed) -> Self {
        Self::Unsent(failed.says())
    }
}

/// The tool a step is of.
pub trait Takes: Send {
    /// Reads what it acts on, now.
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>>;

    /// Does it, on that read, through `sending`.
    fn act<'a>(
        &'a mut self,
        fresh: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>>;
}

/// What sends a step's call, once.
pub struct Sending<'a> {
    outside: &'a Outside,
    action: Action,
}

impl Sending<'_> {
    /// Asks for it, where `stands` still holds in the transaction that records it was asked. What its host refused or lost
    /// comes back as the call says it.
    pub async fn send(
        self,
        stands: Stands,
        call: impl Future<Output = Result<Answer, ConnectorFailed>>,
    ) -> Result<Answer, NotTaken> {
        let is_done = |answer: &Answer| matches!(answer, Answer::Done(_));
        let sent = self.outside.act(self.action, Some(stands), is_done, call);
        sent.await.map_err(|failed| match failed {
            Failed::Host(failed) if failed.undone => NotTaken::Unsent(failed.message),
            Failed::Host(failed) if crate::outward::lost(&failed) => NotTaken::Lost(failed.message),
            Failed::Host(failed) => NotTaken::Refused(failed.message),
            // Called off since it was read.
            Failed::Act(ActError::Said { words, .. }) => NotTaken::Unsent(words),
            other => {
                tracing::warn!(error = %other, "Could not record an errand’s step");
                NotTaken::Lost(
                    "Althar couldn’t record it. It is read back before another try.".to_owned(),
                )
            }
        })
    }
}

/// An intent's last receipt.
struct Receipt {
    id: String,
    work_item: String,
    state: String,
    response: Option<String>,
    asked_at: String,
}

/// A step to take, with its errand, and the key of what it asks for.
struct Due {
    row: Row,
    step: Step,
    key: String,
}

impl Errands {
    /// Takes the step `key` of an errand kept from a press.
    pub async fn take(&self, errand_id: &str, key: &str, by: &mut dyn Takes) -> Result<(), Failed> {
        let base = self.due(errand_id, key).await?.key;
        self.locks
            .with_lock(&base, self.take_now((errand_id, key), by))
            .await
    }

    /// The step, where the person's word for it stands and it is its turn.
    async fn due(&self, errand_id: &str, key: &str) -> Result<Due, Failed> {
        let (id, key) = (errand_id.to_owned(), key.to_owned());
        let read = self.reads.run(Lane::Background, move |connection| {
            let Some(row) = errand_of(connection, &id)? else {
                return Ok(Err("There is no such errand.".to_owned()));
            };
            if !row.is_pressed() {
                let words = "An asked-for tool runs only during a live turn.";
                return Ok(Err(words.to_owned()));
            }
            let steps = steps_of(connection, &id)?;
            let Some(at) = steps.iter().position(|step| step.key == key) else {
                return Ok(Err("There is no such step.".to_owned()));
            };
            let step = steps[at].clone();
            if row.state != State::Open && !(row.state == State::Done && step.done) {
                let why = row.reason.as_ref().unwrap_or(&row.words);
                return Ok(Err(format!("This errand is {}: {why}", row.state.word())));
            }
            if steps[..at].iter().any(|step| !step.done) {
                return Ok(Err("An earlier step still waits.".to_owned()));
            }
            if !step.done {
                match task_waits(connection, &row.project_id, &step.waits)? {
                    TaskWaits::Ready => {}
                    TaskWaits::Unreachable(why) => return Ok(Err(why)),
                    TaskWaits::Waiting => {
                        let words = "This step still waits for its task. Nothing was changed.";
                        return Ok(Err(words.to_owned()));
                    }
                }
            }
            let request = Json::parse(&step.request)
                .map_err(|error| ReadError::unreadable("what a step asks for", error))?;
            let text = |text: &Option<String>| text.as_deref().map_or(Json::Null, Json::from);
            // The same intent shares a receipt across messages, sessions and errands.
            let intent = Json::List(vec![
                row.project_id.as_str().into(),
                step.said.tool.as_str().into(),
                step.said.target.as_str().into(),
                text(&step.head),
                text(&step.branch),
                request,
            ]);
            let key = format!("asked:{}", sha256_hex(&stable(&intent)));
            Ok(Ok(Due { row, step, key }))
        });
        read.await?.map_err(refused)
    }

    async fn receipt(&self, due: &Due) -> Result<Option<Receipt>, ReadError> {
        let (project, key) = (due.row.project_id.clone(), due.key.clone());
        let last = move |connection: &althar_record::rusqlite::Connection| {
            first(
                connection,
                "SELECT id, work_item_id, state, response, created_at FROM mutation_receipts
                    WHERE project_id = ?1 AND idempotency_key = ?2 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                [project, key],
                |row| {
                    Ok(Receipt {
                        id: row.get(0)?,
                        work_item: row.get(1)?,
                        state: row.get(2)?,
                        response: row.get(3)?,
                        asked_at: row.get(4)?,
                    })
                },
            )
        };
        self.reads.run(Lane::Background, last).await
    }

    async fn take_now(
        &self,
        (errand_id, key): (&str, &str),
        by: &mut dyn Takes,
    ) -> Result<(), Failed> {
        let due = self.due(errand_id, key).await?;
        let receipt = self.receipt(&due).await?;
        let kept = receipt
            .as_ref()
            .filter(|receipt| receipt.state == "confirmed");
        let kept = kept.and_then(|receipt| serde_json::from_str(receipt.response.as_deref()?).ok());
        if let Some(Answer::Done(answer)) = kept {
            return self.finish(due, &answer).await;
        }
        if due.step.done || due.row.state == State::Done {
            return Err(refused("This step is done already."));
        }
        // Asks the host, also where an earlier call's answer was lost.
        let fresh = by.read().await?;
        // Called off, or answered otherwise, during the read.
        let due = self.due(errand_id, key).await?;
        self.may_act(&due, &fresh).await?;
        let open = receipt.filter(|receipt| receipt.state != "failed");
        if let Some(receipt) = &open {
            let since = date_parse(&receipt.asked_at).map(|at| self.clock.now_millis() - at);
            let gone = since.is_some_and(|since| since >= MAY_LAND_FOR.as_millis() as i64);
            if !matches!(fresh.now, Now::Done | Now::Absent) && !gone {
                return Err(refused(
                    "The earlier answer was lost. Read back whether it happened or is still in flight; it will not be acted on twice.",
                ));
            }
        }
        let was = open.is_some();
        if let Some(receipt) = open {
            self.read_back(receipt, &fresh).await?;
        }
        let already = fresh.answer.clone().unwrap_or_else(|| ALREADY.to_owned());
        if fresh.now == Now::Done && was {
            return self.finish(due, &already).await;
        }
        let action = action_of(&due, &fresh);
        let outside = &self.outside;
        let taken = if fresh.now == Now::Done {
            let nothing: Stands = Box::new(|_| Ok(()));
            let there = async { Ok(Answer::Done(already)) };
            Sending { outside, action }.send(nothing, there).await
        } else {
            by.act(&fresh, Sending { outside, action }).await
        };
        match taken {
            Ok(Answer::Done(answer)) => self.finish(due, &answer).await,
            Ok(Answer::Pending { answer, .. }) => Ok(self.lands_later(due, answer).await?),
            Err(not) => {
                self.say_not_taken(due, &not).await?;
                Err(refused(not.words()))
            }
        }
    }

    /// Refuses a step its fresh read says can't be taken: held where someone objected since, called off where it ended or
    /// someone else moved it.
    async fn may_act(&self, due: &Due, fresh: &Fresh) -> Result<(), Failed> {
        let id = &due.row.id;
        let branch = due.step.branch.as_deref();
        let elsewhere =
            branch.is_some() && fresh.branch.is_some() && branch != fresh.branch.as_deref();
        let words = |otherwise: &str| fresh.reason.clone().unwrap_or_else(|| otherwise.to_owned());
        if fresh.now == Now::Objection {
            let why = words("A new objection needs the person’s word again.");
            self.pause(id, &why).await?;
            return Err(refused(why));
        }
        if fresh.now == Now::Ended || fresh.pushed_by == Some(By::Other) || elsewhere {
            let why = words("The target changed or someone else acted on it.");
            self.call_off(id, &why).await?;
            return Err(refused(why));
        }
        if branch.is_some() && fresh.branch.is_none() {
            return Err(refused(
                "This action binds a target branch. Its fresh read must return that branch; nothing was changed.",
            ));
        }
        if due.step.head.is_some() && fresh.head != due.step.head && fresh.pushed_by.is_none() {
            return Err(refused(
                "The head moved. Read it again before asking for this action.",
            ));
        }
        if matches!(fresh.now, Now::Unknown | Now::Waiting) {
            return Err(refused(words(
                "This step still waits; nothing was changed.",
            )));
        }
        Ok(())
    }

    /// Settles a receipt whose answer was lost, by what its host says now: done, or not.
    async fn read_back(&self, receipt: Receipt, fresh: &Fresh) -> Result<(), ActError> {
        let answer = (fresh.now == Now::Done).then(|| {
            let answer = fresh.answer.clone().unwrap_or_else(|| ALREADY.to_owned());
            Json::Text(answer).text()
        });
        let state = if answer.is_some() {
            "confirmed"
        } else {
            "failed"
        };
        let settling = move |writing: &Writing<'_>| {
            let at = writing.timestamp()?;
            writing.change(
                &receipt.id,
                &set!("mutation_receipts";
                    "state" => state.to_owned(),
                    "said_at" => None::<String>,
                    "confirmed_at" => answer.is_some().then(|| at.clone()),
                    "response" => answer,
                ),
            )?;
            writing.change(
                &receipt.work_item,
                &set!("work_items";
                    "state" => if state == "confirmed" { "done" } else { state }.to_owned(),
                    "claimed_by_instance_id" => None::<String>,
                    "lease_expires_at" => None::<String>,
                    "updated_at" => at,
                ),
            )?;
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, settling).await
    }

    /// A step confirmed is done, and its errand with it where it was the last; said once, however often it is asked.
    async fn finish(&self, due: Due, answer: &str) -> Result<(), Failed> {
        let Due { row, step, key } = due;
        let said = &step.said;
        let note = step_note(&said.tool, &said.target, &said.request, answer);
        let system = self.instance.system_id.clone();
        let finishing = move |writing: &Writing<'_>| {
            let kept: Option<(String, Option<String>)> = seen_in(writing, |connection| {
                first(
                    connection,
                    "SELECT id, said_at FROM mutation_receipts WHERE project_id = ?1 AND idempotency_key = ?2
                        AND state = 'confirmed' ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    [&row.project_id, &key],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })?;
            let Some((receipt, said_at)) = kept else {
                return Ok(());
            };
            step_done(writing, &row.id, &step.key)?;
            let (next, state) = seen_in(writing, |connection| {
                let mut steps = steps_of(connection, &row.id)?.into_iter();
                let next = steps.find(|step| !step.done);
                let state = errand_of(connection, &row.id)?.map(|now| now.state);
                Ok((next, state))
            })?;
            let next = next.map(|step| step.said);
            if said_at.is_none() {
                say(writing, &row, &after_step(note, next.as_ref()), true)?;
            }
            // As it stands now: a sweep may have found it done meanwhile, and said so.
            if state == Some(State::Open) && next.is_none() {
                move_to(writing, &row, State::Done, (None, None), &system)?;
                // Its last step's note said so; where that was said before, the errand ending still gets its line.
                if said_at.is_some() {
                    let done = step_notes::StepNote {
                        title: "Errand done".to_owned(),
                        links: Vec::new(),
                        details: None,
                    };
                    say(writing, &row, &done, true)?;
                }
            }
            let at = writing.timestamp()?;
            writing.change(&receipt, &set!("mutation_receipts"; "said_at" => at))?;
            Ok::<_, ActError>(())
        };
        Ok(self.ledger.write(None, finishing).await?)
    }

    /// Its host took it and lands it later: the errand moving on, which its merging line shows. Its receipt stays uncertain
    /// until a read shows it landed.
    async fn lands_later(&self, due: Due, answer: String) -> Result<(), ActError> {
        let Due { row, step, key } = due;
        let said = &step.said;
        let note = step_note(&said.tool, &said.target, &said.request, &answer);
        let saying = move |writing: &Writing<'_>| {
            let receipt: Option<(String, String)> = seen_in(writing, |connection| {
                let last = "SELECT id, work_item_id FROM mutation_receipts WHERE project_id = ?1 AND idempotency_key = ?2
                    ORDER BY created_at DESC, rowid DESC LIMIT 1";
                let of = [&row.project_id, &key];
                first(connection, last, of, |row| Ok((row.get(0)?, row.get(1)?)))
            })?;
            if let Some((receipt, work_item)) = receipt {
                let at = writing.timestamp()?;
                writing.change(
                    &receipt,
                    &set!("mutation_receipts"; "said_at" => at.clone()),
                )?;
                let uncertain =
                    set!("work_items"; "state" => "uncertain".to_owned(), "updated_at" => at);
                writing.change(&work_item, &uncertain)?;
            }
            say(writing, &row, &note, true)
        };
        self.ledger.write(None, saying).await
    }

    /// A step that did not go through says so, plainly, in a line: refused, so nothing happened, or not known either way.
    async fn say_not_taken(&self, due: Due, not: &NotTaken) -> Result<(), ActError> {
        let uncertain = match not {
            NotTaken::Unsent(_) => return Ok(()),
            NotTaken::Refused(_) => false,
            NotTaken::Lost(_) => true,
        };
        let said = &due.step.said;
        let note = failed_note(step_notes::Failed {
            tool: &said.tool,
            target: &said.target,
            request: &said.request,
            message: not.words(),
            uncertain,
            step: Some(said),
        });
        let row = due.row;
        let saying = move |writing: &Writing<'_>| say(writing, &row, &note, false);
        self.ledger.write(None, saying).await
    }
}

/// What a step asks of its host, as its record has it.
fn action_of(due: &Due, fresh: &Fresh) -> Action {
    let Due { row, step, key } = due;
    let head = fresh.head.as_deref().map_or(Json::Null, Json::from);
    let request = Json::parse(&step.request).unwrap_or(Json::Null);
    Action {
        project_id: row.project_id.clone(),
        subject: ("errand", row.id.clone()),
        target: step.said.target.clone(),
        operation: MERGE,
        key: key.clone(),
        request: fields! {
            "messageId" => row.message_id.as_str(),
            "words" => row.words.as_str(),
            "target" => step.said.target.as_str(),
            "head" => head,
            "request" => request,
        },
        retryable: false,
        again: None,
    }
}

/// The steps a release takes, whose watcher wakes their thread itself (`releaseWaitKinds`), as the merge line does its own.
const WATCHED: [&str; 4] = [MERGE, "push_tag", "approve_release_run", "publish_release"];

/// What to wake a step's thread with, its task's results all there: none where another watcher sees to it, it waits for more, or
/// it was woken within the hour. Where nobody hears it, nothing is kept as said.
pub(super) fn due_now(
    writing: &Writing<'_>,
    row: &Row,
    step: &Step,
    hears: bool,
) -> Result<Option<String>, ActError> {
    let tool = &step.said.tool;
    let all = |wait: &serde_json::Value| awaits_a_task(std::slice::from_ref(wait));
    if !hears || WATCHED.contains(&tool.as_str()) || !step.waits.iter().all(all) {
        return Ok(None);
    }
    let subject = format!("{}/{}", row.id, step.key);
    let hour = (writing.millis() / 3_600_000).to_string();
    let woken: Option<i64> = seen_in(writing, |connection| {
        let woken = "SELECT 1 FROM observations WHERE subject_type = 'errand_wake' AND subject_id = ?1 AND kind = ?2 LIMIT 1";
        first(connection, woken, [&subject, &hour], |row| row.get(0))
    })?;
    if woken.is_some() {
        return Ok(None);
    }
    let at = writing.timestamp()?;
    writing.insert(&set!("observations";
        "id" => writing.id::<kinds::Observation>()?,
        "project_id" => row.project_id.clone(),
        "subject_type" => "errand_wake".to_owned(),
        "subject_id" => subject,
        "kind" => hour,
        "payload" => "{}".to_owned(),
        "source" => "althar".to_owned(),
        "observed_at" => at.clone(),
    ))?;
    writing.change(&row.id, &set!("errands"; "news_at" => at))?;
    let mut asked = Json::parse(&step.request).unwrap_or(Json::Null);
    asked.set_before("errand", row.id.as_str(), &[]);
    asked.set_before("step", step.key.as_str(), &[]);
    let (id, key) = (&row.id, &step.key);
    Ok(Some(format!(
        "- Errand {id}, step {key}: its waits are met. Take it now: {tool} with {}.",
        asked.text()
    )))
}
