//! What the person asked for, done (`execute`, packages/runtime/src/connections/errands/errands.ts): by an agent, on their
//! message in its turn or as the next step of an errand kept from one, or by Althar, as a step of an errand kept from a press.
//! On a read made now, never the last poll's news, and once: its intent, the same across messages, sessions, errands and
//! presses, has one receipt, and one whose answer was lost isn't acted on again until its host has been read as not having done
//! it.

use std::time::Duration;

use althar_connectors::errors::ConnectorFailed;
use althar_domain::kinds;
use althar_kit::js::date_parse;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
use althar_rt_place::errands::notes::after_step;
use althar_rt_place::errands::step_notes::{self, StepNote, failed_note, step_note};
use althar_rt_read::standing::errands::{TaskWaits, awaits_a_task, task_waits};
use althar_rt_read::tools::session;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_tools::access::Access;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};

use super::kept::{Row, State, Step, errand_of, stable, steps_of};
use super::word::{Asks, NO_TURN, owned, stands};
use super::{Errands, content_of, move_to, say, seen_in, step_done};
use crate::failed::{Failed, refusal, refused};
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

    /// The read after an earlier call's answer was lost, where it differs: what proves now that it happened.
    fn read_back(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        self.read()
    }

    /// Does it, on that read, through `sending`.
    fn act<'a>(
        &'a mut self,
        fresh: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>>;
}

/// What an agent's tool does as the person asked: on their message, or as a step of an errand of its thread's.
#[derive(Clone, Debug)]
pub struct Asked {
    pub tool: &'static str,
    /// The person's message that asks it.
    pub message: Option<String>,
    /// Else the errand it is a step of, and the step's key.
    pub errand: Option<String>,
    pub step: Option<String>,
    pub target: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    /// Its arguments, without the word they are asked on: with the target and the head, what makes two calls the same. One that
    /// may rightly come again names what tells the two apart, such as a task's revision.
    pub request: Json,
    /// The same may come again and need doing again, as a tag someone deleted is asked for again: a confirmed answer is given
    /// again only once a fresh read agrees it is done, and otherwise it is done again, under a receipt of its own.
    pub recurs: bool,
    /// How long a call whose answer was lost may still land. Past it, one a fresh read shows not done, and ready to take, is
    /// asked for anew: else the lost answer of one word would refuse every word after it. Without it, only a read that proves
    /// it absent says so.
    pub lands_within: Option<Duration>,
}

/// A tool the person asks for, read and ready to be done on their word.
pub struct ToDo {
    pub asked: Asked,
    pub by: Box<dyn Takes>,
}

/// On whose word something is done.
#[derive(Clone)]
enum On {
    /// A press's, whose errand's step Althar takes itself.
    Press { errand: String, key: String },
    /// What an agent was asked.
    Agent(Box<(Access, Asked)>),
}

/// What sends a step's call, once.
pub struct Sending<'a> {
    outside: &'a Outside,
    action: Action,
    on: On,
}

impl Sending<'_> {
    /// Asks for it, where `stands` still holds in the transaction that records it was asked, and with it the word an agent asks
    /// on. What its host refused or lost comes back as the call says it.
    pub async fn send(
        self,
        stands: Stands,
        call: impl Future<Output = Result<Answer, ConnectorFailed>>,
    ) -> Result<Answer, NotTaken> {
        let is_done = |answer: &Answer| matches!(answer, Answer::Done(_));
        let pressed = matches!(self.on, On::Press { .. });
        let on = self.on;
        let still: Stands = Box::new(move |writing| {
            if let On::Agent(_) = &on {
                let word = seen_in(writing, |connection| on.word(connection))?;
                word.map_err(refusal)?;
            }
            stands(writing)
        });
        let sent = self.outside.act(self.action, Some(still), is_done, call);
        sent.await.map_err(|failed| match failed {
            // The line tries a press's again by itself, with nothing to say of it; an agent and its thread are told.
            Failed::Host(failed) if failed.undone && pressed => NotTaken::Unsent(failed.message),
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
    key: String,
    work_item: String,
    state: String,
    response: Option<String>,
    asked_at: String,
}

/// What to do, on a word that stands.
struct Due {
    project_id: String,
    thread_id: String,
    /// The person's words, and the message they are in.
    words: String,
    message_id: String,
    /// The errand it is a step of, and which.
    of: Option<(Row, Step)>,
    tool: &'static str,
    target: String,
    head: Option<String>,
    branch: Option<String>,
    request: Json,
    /// How its receipts are known: the same intent shares one across messages, sessions and errands.
    key: String,
}

impl On {
    /// What it is to do, where the person's word for it stands and it is its turn; else why not.
    fn word(&self, connection: &Connection) -> Result<Result<Due, String>, ReadError> {
        let said = |words: &str| Ok(Err(words.to_owned()));
        let (row, step) = match self {
            Self::Press { errand, key } => {
                let Some(row) = errand_of(connection, errand)? else {
                    return said("There is no such errand.");
                };
                if !row.is_pressed() {
                    return said(NO_TURN);
                }
                let steps = steps_of(connection, errand)?;
                let Some(step) = steps.into_iter().find(|step| step.key == *key) else {
                    return said("There is no such step.");
                };
                (row, step)
            }
            Self::Agent(asks) => {
                let (access, asked) = &**asks;
                let Some(errand) = &asked.errand else {
                    return on_message(connection, access, asked);
                };
                let row = match owned(connection, access, errand)? {
                    Ok(row) => row,
                    Err(why) => return said(why),
                };
                // A press's errand is the person's word as it stands, in no turn.
                if !row.is_pressed() && session::turn(connection, access)?.id.is_none() {
                    return said(NO_TURN);
                }
                let steps = steps_of(connection, errand)?;
                let named = |step: &Step| Some(&step.key) == asked.step.as_ref();
                let same = |step: &Step| {
                    step.said.tool == asked.tool
                        && step.said.target == asked.target
                        && step.request == stable(&asked.request)
                        && step.head == asked.head
                        && step.branch == asked.branch
                };
                let Some(step) = steps.into_iter().find(named).filter(same) else {
                    return said(
                        "This call does not match the recorded errand step, target, head and arguments.",
                    );
                };
                (row, step)
            }
        };
        if let Some(why) = held_back(connection, &row, &step)? {
            return Ok(Err(why));
        }
        // What the record says was asked is as its agent wrote it.
        let (tool, request) = match self {
            Self::Press { .. } => {
                let kept = Json::parse(&step.request);
                let unread = |error| ReadError::unreadable("what a step asks for", error);
                (MERGE, kept.map_err(unread)?)
            }
            Self::Agent(asks) => (asks.1.tool, asks.1.request.clone()),
        };
        Ok(Ok(Due {
            project_id: row.project_id.clone(),
            thread_id: row.thread_id.clone(),
            words: row.words.clone(),
            message_id: row.message_id.clone(),
            tool,
            target: step.said.target.clone(),
            head: step.head.clone(),
            branch: step.branch.clone(),
            request,
            of: Some((row, step)),
            key: String::new(),
        }
        .keyed()))
    }

    fn recurs(&self) -> bool {
        matches!(self, Self::Agent(asks) if asks.1.recurs)
    }

    /// How long a call of it whose answer was lost may still land; none where only a read that proves it absent says so.
    fn lands_within(&self) -> Option<Duration> {
        match self {
            Self::Press { .. } => Some(MAY_LAND_FOR),
            Self::Agent(asks) => asks.1.lands_within,
        }
    }
}

/// What is asked in a message of the person's in the turn at hand.
fn on_message(
    connection: &Connection,
    access: &Access,
    asked: &Asked,
) -> Result<Result<Due, String>, ReadError> {
    let Some(message) = &asked.message else {
        let why = match session::turn(connection, access)?.id {
            None => NO_TURN,
            Some(_) => "Name the person's message, or an errand and its step.",
        };
        return Ok(Err(why.to_owned()));
    };
    let asks = Asks {
        tool: asked.tool,
        message: message.clone(),
        target: asked.target.clone(),
        request: asked.request.clone(),
        task_id: None,
    };
    Ok(match stands(connection, access, &asks)? {
        Err(why) => Err(why.to_owned()),
        Ok(words) => Ok(Due {
            project_id: access.project_id.clone(),
            thread_id: access.thread_id.clone(),
            words,
            message_id: message.clone(),
            of: None,
            tool: asked.tool,
            target: asked.target.clone(),
            head: asked.head.clone(),
            branch: asked.branch.clone(),
            request: asked.request.clone(),
            key: String::new(),
        }
        .keyed()),
    })
}

/// Why it isn't a step's turn; none where it is, or where it is done with its errand.
fn held_back(connection: &Connection, row: &Row, step: &Step) -> Result<Option<String>, ReadError> {
    if row.state != State::Open && !(row.state == State::Done && step.done) {
        let why = row.reason.as_ref().unwrap_or(&row.words);
        return Ok(Some(format!("This errand is {}: {why}", row.state.word())));
    }
    let steps = steps_of(connection, &row.id)?;
    let mut before = steps.iter().take_while(|one| one.key != step.key);
    if before.any(|step| !step.done) {
        return Ok(Some("An earlier step still waits.".to_owned()));
    }
    if step.done {
        return Ok(None);
    }
    Ok(
        match task_waits(connection, &row.project_id, &step.waits)? {
            TaskWaits::Ready => None,
            TaskWaits::Unreachable(why) => Some(why),
            TaskWaits::Waiting => {
                Some("This step still waits for its task. Nothing was changed.".to_owned())
            }
        },
    )
}

/// How the receipts of an intent are known.
fn key_of(
    project_id: &str,
    (tool, target): (&str, &str),
    (head, branch): (Option<&str>, Option<&str>),
    request: &Json,
) -> String {
    let or_null = |text: Option<&str>| text.map_or(Json::Null, Json::from);
    let intent = Json::List(vec![
        project_id.into(),
        tool.into(),
        target.into(),
        or_null(head),
        or_null(branch),
        request.clone(),
    ]);
    format!("asked:{}", sha256_hex(&stable(&intent)))
}

impl Due {
    fn keyed(self) -> Self {
        let bound = (self.head.as_deref(), self.branch.as_deref());
        let key = key_of(
            &self.project_id,
            (self.tool, &self.target),
            bound,
            &self.request,
        );
        Self { key, ..self }
    }

    fn is_over(&self) -> bool {
        (self.of.as_ref()).is_some_and(|(row, step)| step.done || row.state == State::Done)
    }

    /// Its line: its errand's, or its thread's own.
    fn say(&self, writing: &Writing<'_>, note: &StepNote, quiet: bool) -> Result<(), ActError> {
        if let Some((row, _)) = &self.of {
            return say(writing, row, note, quiet);
        }
        let place = At::of(&self.project_id, &self.thread_id);
        add_item(writing, &place, &content_of(note, None))?;
        Ok(())
    }

    fn note(&self, answer: &str) -> StepNote {
        let request = serde_json::from_str(&self.request.text()).unwrap_or_default();
        step_note(self.tool, &self.target, &request, answer)
    }
}

impl Errands {
    /// Takes the step `key` of an errand kept from a press.
    pub async fn take(&self, errand_id: &str, key: &str, by: &mut dyn Takes) -> Result<(), Failed> {
        let on = On::Press {
            errand: errand_id.to_owned(),
            key: key.to_owned(),
        };
        let base = self.due(&on).await?.key;
        let taken = self.locks.with_lock(&base, self.take_now(on, by)).await;
        match taken? {
            Ok(_) => Ok(()),
            Err(not) => Err(refused(not.words())),
        }
    }

    /// Does what an agent's tool was asked, once, on the person's word: what came of it, in words for the agent.
    pub async fn execute(&self, access: &Access, todo: ToDo) -> Result<String, Failed> {
        let ToDo { asked, mut by } = todo;
        let bound = (asked.head.as_deref(), asked.branch.as_deref());
        let of = (asked.tool, asked.target.as_str());
        let base = key_of(&access.project_id, of, bound, &asked.request);
        let on = On::Agent(Box::new((access.clone(), asked)));
        let taken = self.locks.with_lock(&base, self.take_now(on, by.as_mut()));
        match taken.await? {
            Ok(answer) => Ok(answer),
            Err(NotTaken::Lost(words)) => Err(refused(format!(
                "The action’s answer is uncertain: {words} It will be read back before another attempt."
            ))),
            Err(not) => Err(refused(not.words())),
        }
    }

    /// What it is to do, where the word for it stands.
    async fn due(&self, on: &On) -> Result<Due, Failed> {
        let on = on.clone();
        let read = self
            .reads
            .run(Lane::Background, move |connection| on.word(connection));
        read.await?.map_err(refused)
    }

    async fn receipt(&self, due: &Due) -> Result<Option<Receipt>, ReadError> {
        let (project, key) = (due.project_id.clone(), due.key.clone());
        let last = move |connection: &Connection| {
            first(
                connection,
                "SELECT id, work_item_id, state, response, created_at, idempotency_key FROM mutation_receipts
                    WHERE project_id = ?1 AND (idempotency_key = ?2 OR idempotency_key LIKE ?2 || '#%')
                    ORDER BY created_at DESC, rowid DESC LIMIT 1",
                [project, key],
                |row| {
                    Ok(Receipt {
                        id: row.get(0)?,
                        work_item: row.get(1)?,
                        state: row.get(2)?,
                        response: row.get(3)?,
                        asked_at: row.get(4)?,
                        key: row.get(5)?,
                    })
                },
            )
        };
        self.reads.run(Lane::Background, last).await
    }

    async fn take_now(
        &self,
        on: On,
        by: &mut dyn Takes,
    ) -> Result<Result<String, NotTaken>, Failed> {
        let due = self.due(&on).await?;
        let base = due.key.clone();
        let mut receipt = self.receipt(&due).await?;
        // An intent that recurs keeps a receipt a time, keyed after the one before.
        let mut key = receipt
            .as_ref()
            .map_or_else(|| base.clone(), |receipt| receipt.key.clone());
        let last = (receipt.as_ref()).filter(|receipt| receipt.state == "confirmed");
        let last = last.and_then(|receipt| serde_json::from_str(receipt.response.as_deref()?).ok());
        let last = last.and_then(|answer| match answer {
            Answer::Done(answer) => Some(answer),
            Answer::Pending { .. } => None,
        });
        let is_confirmed = (receipt.as_ref()).is_some_and(|receipt| receipt.state == "confirmed");
        let recurring = is_confirmed && on.recurs() && !due.is_over();
        if let Some(answer) = &last
            && !recurring
        {
            self.finish(Due { key, ..due }, answer).await?;
            return Ok(Ok(answer.clone()));
        }
        if due.is_over() {
            return Err(refused("This step is done already."));
        }
        // Asks the host, also where an earlier call's answer was lost.
        let is_lost =
            (receipt.as_ref()).is_some_and(|one| one.state != "failed" && one.state != "confirmed");
        let fresh = match is_lost {
            true => by.read_back().await?,
            false => by.read().await?,
        };
        // Called off, or answered otherwise, during the read.
        let due = self.due(&on).await?;
        self.may_act(&due, &fresh).await?;
        let already = || fresh.answer.clone().unwrap_or_else(|| ALREADY.to_owned());
        if recurring {
            if fresh.now == Now::Done {
                let answer = fresh.answer.clone().or(last).unwrap_or_else(already);
                self.finish(Due { key, ..due }, &answer).await?;
                return Ok(Ok(answer));
            }
            // Done before, and not now: this is another time of it.
            if let Some(before) = receipt.take() {
                key = format!("{base}#{}", before.id);
            }
        }
        let due = Due { key, ..due };
        // What the line read as not done, it has let go of by itself (`let_go`).
        let let_go =
            |receipt: &Receipt| matches!(on, On::Press { .. }) && receipt.state == "failed";
        if let Some(receipt) = receipt.filter(|receipt| !let_go(receipt)) {
            let since = date_parse(&receipt.asked_at).map(|at| self.clock.now_millis() - at);
            let gone = on.lands_within().zip(since);
            let gone = gone.is_some_and(|(within, since)| since >= within.as_millis() as i64);
            let is_told = matches!(fresh.now, Now::Done | Now::Absent);
            if receipt.state != "failed" && !is_told && !gone {
                return Err(refused(
                    "The earlier answer was lost. Read back whether it happened or is still in flight; it will not be acted on twice.",
                ));
            }
            self.read_back(receipt, &fresh).await?;
            if fresh.now == Now::Done {
                let answer = already();
                self.finish(due, &answer).await?;
                return Ok(Ok(answer));
            }
        }
        let sending = Sending {
            outside: &self.outside,
            action: action_of(&due, &fresh),
            on,
        };
        let taken = if fresh.now == Now::Done {
            let nothing: Stands = Box::new(|_| Ok(()));
            let there = async { Ok(Answer::Done(already())) };
            sending.send(nothing, there).await
        } else {
            by.act(&fresh, sending).await
        };
        Ok(match taken {
            Ok(Answer::Done(answer)) => {
                self.finish(due, &answer).await?;
                Ok(answer)
            }
            Ok(Answer::Pending { answer, .. }) => {
                self.lands_later(due, answer.clone()).await?;
                Ok(answer)
            }
            Err(not) => {
                self.say_not_taken(due, &not).await?;
                Err(not)
            }
        })
    }

    /// Refuses a step its fresh read says can't be taken: held where someone objected since, called off where it ended or
    /// someone else moved it.
    async fn may_act(&self, due: &Due, fresh: &Fresh) -> Result<(), Failed> {
        let errand = due.of.as_ref().map(|(row, _)| row.id.as_str());
        let branch = due.branch.as_deref();
        let elsewhere =
            branch.is_some() && fresh.branch.is_some() && branch != fresh.branch.as_deref();
        let words = |otherwise: &str| fresh.reason.clone().unwrap_or_else(|| otherwise.to_owned());
        if fresh.now == Now::Objection {
            let why = words("A new objection needs the person’s word again.");
            if let Some(id) = errand {
                self.pause(id, &why).await?;
            }
            return Err(refused(why));
        }
        if fresh.now == Now::Ended || fresh.pushed_by == Some(By::Other) || elsewhere {
            let why = words("The target changed or someone else acted on it.");
            if let Some(id) = errand {
                self.call_off(id, &why).await?;
            }
            return Err(refused(why));
        }
        if branch.is_some() && fresh.branch.is_none() {
            return Err(refused(
                "This action binds a target branch. Its fresh read must return that branch; nothing was changed.",
            ));
        }
        // An errand goes on where its own lead or Althar moved it since.
        let theirs = errand.is_some() && fresh.pushed_by.is_some();
        if due.head.is_some() && fresh.head != due.head && !theirs {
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

    /// What is confirmed is said once, however often it is asked; a step of an errand's is done, and its errand with it where it
    /// was the last.
    async fn finish(&self, due: Due, answer: &str) -> Result<(), Failed> {
        let note = due.note(answer);
        let system = self.instance.system_id.clone();
        let finishing = move |writing: &Writing<'_>| {
            let kept: Option<(String, Option<String>)> = seen_in(writing, |connection| {
                first(
                    connection,
                    "SELECT id, said_at FROM mutation_receipts WHERE project_id = ?1 AND idempotency_key = ?2
                        AND state = 'confirmed' ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    [&due.project_id, &due.key],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })?;
            let Some((receipt, said_at)) = kept else {
                return Ok(());
            };
            if let Some((row, step)) = &due.of {
                step_taken(writing, (row, step), (note, said_at.is_some()), &system)?;
            } else if said_at.is_none() {
                due.say(writing, &note, true)?;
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
        let note = due.note(&answer);
        let saying = move |writing: &Writing<'_>| {
            let receipt: Option<(String, String)> = seen_in(writing, |connection| {
                let last = "SELECT id, work_item_id FROM mutation_receipts WHERE project_id = ?1 AND idempotency_key = ?2
                    ORDER BY created_at DESC, rowid DESC LIMIT 1";
                let of = [&due.project_id, &due.key];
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
            due.say(writing, &note, true)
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
        let request = serde_json::from_str(&due.request.text()).unwrap_or_default();
        let note = failed_note(step_notes::Failed {
            tool: due.tool,
            target: &due.target,
            request: &request,
            message: not.words(),
            uncertain,
            step: due.of.as_ref().map(|(_, step)| &step.said),
        });
        let saying = move |writing: &Writing<'_>| due.say(writing, &note, false);
        self.ledger.write(None, saying).await
    }
}

/// A step's action is confirmed: its line, unless it `was_said`, and its errand moving on or done.
fn step_taken(
    writing: &Writing<'_>,
    (row, step): (&Row, &Step),
    (note, was_said): (StepNote, bool),
    system_id: &str,
) -> Result<(), ActError> {
    step_done(writing, &row.id, &step.key)?;
    let (next, state) = seen_in(writing, |connection| {
        let mut steps = steps_of(connection, &row.id)?.into_iter();
        let next = steps.find(|step| !step.done);
        let state = errand_of(connection, &row.id)?.map(|now| now.state);
        Ok((next, state))
    })?;
    let next = next.map(|step| step.said);
    if !was_said {
        say(writing, row, &after_step(note, next.as_ref()), true)?;
    }
    // As it stands now: a sweep may have found it done meanwhile, and said so.
    if state == Some(State::Open) && next.is_none() {
        move_to(writing, row, State::Done, (None, None), system_id)?;
        // Its last step's note said so; where that was said before, the errand ending still gets its line.
        if was_said {
            let done = StepNote {
                title: "Errand done".to_owned(),
                links: Vec::new(),
                details: None,
            };
            say(writing, row, &done, true)?;
        }
    }
    Ok(())
}

/// What is asked of a host, as its record has it.
fn action_of(due: &Due, fresh: &Fresh) -> Action {
    let head = fresh.head.as_deref().map_or(Json::Null, Json::from);
    let subject = match &due.of {
        Some((row, _)) => ("errand", row.id.clone()),
        None => ("user_input", due.message_id.clone()),
    };
    Action {
        project_id: due.project_id.clone(),
        subject,
        target: due.target.clone(),
        operation: due.tool,
        key: due.key.clone(),
        request: fields! {
            "messageId" => due.message_id.as_str(),
            "words" => due.words.as_str(),
            "target" => due.target.as_str(),
            "head" => head,
            "request" => due.request.clone(),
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
