//! A task's lead, as its pull request's listening tells it what was heard (`tellLead`, `tellUntold`, `withdrawChecks`,
//! packages/runtime/src/workflow/changes/listening.ts, changes.ts). The agent is behind [`Lead`]: the layer above starts it.

use std::time::Duration;

use althar_connectors::model::{ChangeState, Check, CheckState};
use althar_domain::AggregateType;
use althar_record::json::sha256_hex;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::code_hosts::check_logs::{LOGS_TO_LEAD, log_for_lead, read_log};
use althar_rt_place::code_hosts::checks::Outcome;
use althar_rt_place::code_hosts::checks_words::unreached_line;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::checks::{Part, ran_again};
use super::heard::{self, Heard};
use super::look::{Look, Looked};
use super::records::Link;
use super::turns::Listening;
use crate::failed::Failed;

/// What a task's lead is told, by the runtime rather than the person: quietly, with no message of theirs shown.
#[derive(Clone, Debug)]
pub struct Told {
    /// The command it is told by, made of the look it was heard in and its words: a look taken up again after a stop tells it
    /// by the same one.
    pub command_id: String,
    /// Whose press it follows; none where Althar tells of its own accord.
    pub actor_id: Option<String>,
    pub thread_id: String,
    /// What it tells of, and as what its command says it: `heard`, on a pull request, by its link, or on a change of the
    /// task's, by its folder; or a draft of the lead's own.
    pub about: (&'static str, String),
    /// Which try of a round's it is asked for.
    pub attempt: Option<i64>,
    pub body: String,
    /// It needs nothing of the lead now: it starts no turn, and is read with its next.
    pub note: bool,
}

/// How waiting for an agent to be done ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idle {
    /// It is done.
    Idle,
    /// It has no session any more.
    Gone,
    /// It is at work still.
    Late,
}

/// What came of asking leave for a command Althar would run for a lead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leave {
    Given,
    /// Refused, by the person or the rules, and why where they said.
    Refused(Option<String>),
    /// Its session ended before it was answered, or none runs.
    Gone,
}

/// The agents that lead tasks.
pub trait Lead: Send + Sync {
    /// Whether what is told reaches a lead at all. Where it doesn't, as in a runtime that runs no agents, nothing said on a
    /// pull request is taken as heard: it is left for one that does.
    fn hears(&self) -> bool;

    /// Whether the agent on a thread is running, in a turn or not.
    fn running(&self, thread_id: &str) -> bool;

    /// Tells it, giving the message's id. Its message is kept, as `user_inputs` has them, before this answers; told again by
    /// the same command, it is that message, and nothing is sent anew.
    fn tell(&self, told: Told) -> BoxFuture<'_, Result<String, Failed>>;

    /// Starts it again, on the agent it was last on; false where it has no session to start again from.
    fn start_last(&self, thread_id: String) -> BoxFuture<'_, Result<bool, Failed>>;

    /// Waits for the agent on a thread to be done, a turn of its own and what it left running too: once it is, once it is gone,
    /// or once it has been at work for `within` still.
    fn until_idle(&self, _thread_id: String, _within: Duration) -> BoxFuture<'_, Idle> {
        Box::pin(async { Idle::Gone })
    }

    /// A project's code host has more of its work than its agents were last told: those that wait for that look again
    /// (`hostMoved`).
    fn host_moved(&self, _project_id: &str) {}

    /// Asks leave for a command Althar would run for the agent on a thread, under the rules its own go by, as the tool call
    /// `call`: the person's on a card, where the rules don't decide it.
    fn asks_leave(
        &self,
        _thread_id: String,
        _call: String,
        _command: String,
    ) -> BoxFuture<'_, Leave> {
        Box::pin(async { Leave::Gone })
    }
}

/// A runtime that runs no agents has no lead to tell.
#[derive(Clone, Copy, Debug, Default)]
pub struct NobodyLeads;

impl Lead for NobodyLeads {
    fn hears(&self) -> bool {
        false
    }

    fn running(&self, _: &str) -> bool {
        false
    }

    fn tell(&self, _: Told) -> BoxFuture<'_, Result<String, Failed>> {
        Box::pin(async { Err(ActError::owed("telling a task’s lead").into()) })
    }

    fn start_last(&self, _: String) -> BoxFuture<'_, Result<bool, Failed>> {
        Box::pin(async { Ok(false) })
    }
}

/// A message that told a task's lead the checks on a pull request failed, and where it is.
pub(super) struct Sent {
    pub id: String,
    thread_id: String,
    project_id: String,
    state: String,
}

pub(super) fn checks_sent(
    connection: &Connection,
    link_id: &str,
    since: &str,
) -> Result<Vec<Sent>, ReadError> {
    rows(
        connection,
        "SELECT i.id, i.thread_id, i.project_id, i.state FROM observations o
            JOIN user_inputs i ON i.id = json_extract(o.payload, '$.inputId')
            WHERE o.subject_type = 'external_link' AND o.subject_id = ?1 AND o.kind = 'checks_sent' AND o.observed_at >= ?2
            ORDER BY o.observed_at",
        [link_id, since],
        |row| {
            Ok(Sent {
                id: row.get(0)?,
                thread_id: row.get(1)?,
                project_id: row.get(2)?,
                state: row.get(3)?,
            })
        },
    )
}

/// Checks handed to the person are theirs: a message that told the lead to fix them, waiting still for its next turn, is
/// withdrawn, so a lead started later for something else doesn't take it up and push a fix of its own.
pub fn withdraw_checks(
    writing: &Writing<'_>,
    system_id: &str,
    link_id: &str,
) -> Result<(), ActError> {
    let sent =
        writing.read(|connection| Ok::<_, ActError>(checks_sent(connection, link_id, "")?))?;
    for one in sent {
        if !matches!(one.state.as_str(), "queued" | "noted") {
            continue;
        }
        let revision = writing.change(
            &one.id,
            &set!("user_inputs"; "state" => "withdrawn".to_owned()),
        )?;
        writing.record(&Fact {
            project_id: Some(&one.project_id),
            aggregate_type: AggregateType::UserInput,
            aggregate_id: &one.id,
            revision,
            kind: "user_input.withdrawn",
            payload: fields! {},
            actor_id: system_id,
            command_id: None,
        })?;
    }
    Ok(())
}

/// A task's thread, with the task's state.
pub(super) fn led(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<(String, String)>, ReadError> {
    first(
        connection,
        "SELECT t.id, k.state FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.task_id = ?1 AND t.kind = 'task'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// How a lead is told.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Telling {
    /// One that has no session is started again for it (ADR-040).
    pub wake: bool,
    /// It needs nothing of it now.
    pub note: bool,
}

/// Where a lead is told, and how it takes it.
struct Reached {
    thread_id: String,
    running: bool,
    note: bool,
}

/// One of a task's pull requests, to tell its lead of.
pub(super) struct ToLead<'a> {
    pub of: &'a Listening,
    pub link: &'a Link,
}

impl ToLead<'_> {
    /// The command what this look heard is told by. One look to the next is told apart by when the last was over, which one a
    /// stop cut short leaves as it was.
    fn told_by(&self, body: &str, note: bool) -> String {
        let since = self.link.polled_at.as_deref().unwrap_or_default();
        let how = if note { "note" } else { "turn" };
        let told = sha256_hex(&format!("told {how}\0{}\0{since}\0{body}", self.link.id));
        format!("cmd_{}", &told[..32])
    }

    /// What a look at this pull request told this thread's agent since the last was over: each message, by its id.
    async fn kept_since(&self, thread_id: &str) -> Result<Vec<(String, String)>, Failed> {
        let since = self.link.polled_at.clone().unwrap_or_default();
        let (thread_id, system) = (thread_id.to_owned(), self.of.instance.system_id.clone());
        type Kept = (String, String, String);
        let read = |row: &Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        let all: Vec<Kept> = self
            .of
            .read(move |connection| {
            rows(
                connection,
                "SELECT id, body, command_id FROM user_inputs WHERE thread_id = ?1 AND author_actor_id = ?2 AND accepted_at > ?3
                    AND state <> 'withdrawn'",
                [thread_id, system, since],
                read,
            )
        })
        .await?;
        let its = |(_, body, by): &Kept| {
            [true, false]
                .iter()
                .any(|note| self.told_by(body, *note) == *by)
        };
        let its = all.into_iter().filter(its);
        Ok(its.map(|(id, body, _)| (id, body)).collect())
    }

    /// Hears that a message told it this pull request's checks failed.
    async fn sent(&self, input_id: &str) -> Result<(), Failed> {
        let payload = fields! { "inputId" => input_id };
        let sent = Heard::new("checks_sent", format!("sent:{input_id}"), payload);
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let hearing =
            move |writing: &Writing<'_>| heard::hear(writing, &system, &link, &sent, None);
        self.of.ledger.write(None, hearing).await?;
        Ok(())
    }

    /// Its lead's thread, where it can be told so.
    async fn reached(&self, how: Telling) -> Result<Option<Reached>, Failed> {
        let lead = &self.of.lead;
        if !lead.hears() {
            return Ok(None);
        }
        let task = self.link.task_id.clone();
        let led = self
            .of
            .read(move |connection| led(connection, &task))
            .await?;
        let Some((thread_id, state)) =
            led.filter(|(_, state)| matches!(state.as_str(), "open" | "done"))
        else {
            return Ok(None);
        };
        let settled = self
            .link
            .seen()
            .is_ok_and(|seen| seen.state() != ChangeState::Open);
        let note = how.note || state == "done" || settled;
        let running = lead.running(&thread_id);
        // A note is kept whatever: the lead reads it with its next turn, in this session or the next.
        Ok((running || how.wake || note).then_some(Reached {
            thread_id,
            running,
            note,
        }))
    }

    /// Tells it something once, whichever look does: a second telling by the same `key` is the same message.
    pub(super) async fn tell_once(
        &self,
        key: &str,
        body: String,
        how: Telling,
    ) -> Result<(), Failed> {
        let Some(to) = self.reached(how).await? else {
            return Ok(());
        };
        let by = sha256_hex(&format!("once\0{}\0{key}", self.link.id));
        let told = Told {
            command_id: format!("cmd_{}", &by[..32]),
            actor_id: None,
            thread_id: to.thread_id.clone(),
            about: ("heard", self.link.id.clone()),
            attempt: None,
            body,
            note: to.note,
        };
        self.of.lead.tell(told).await?;
        // Told, it reads it once it starts, whoever starts it: one that can't now isn't told again.
        if !to.running
            && !to.note
            && let Err(error) = self.of.lead.start_last(to.thread_id).await
        {
            tracing::warn!(%error, "Could not start the lead for what it was told");
        }
        Ok(())
    }

    /// Tells the task's lead, quietly, when it has a session; whether it takes it. What needs nothing of it now starts no
    /// turn, and waits for no place among the agents at work: its lead reads it with its next turn. So is all of it for a
    /// task merged or settled, or a pull request merged or closed: nothing Althar says starts its lead.
    pub(super) async fn tell(&self, parts: &[Part], how: Telling) -> Result<bool, Failed> {
        let lead = &self.of.lead;
        if parts.is_empty() {
            return Ok(true);
        }
        let Some(Reached {
            thread_id,
            running,
            note,
        }) = self.reached(how).await?
        else {
            return Ok(false);
        };
        let mut texts = Vec::new();
        let kept = self.kept_since(&thread_id).await?;
        for part in parts {
            // Told by a look a stop cut short: it isn't told again, only heard to have been.
            let told = kept.iter().find(|(_, body)| body.contains(&part.text));
            match told {
                Some((input_id, _)) if part.of_checks => self.sent(input_id).await?,
                Some(_) => {}
                None => texts.push(part.text.as_str()),
            }
        }
        if texts.is_empty() {
            return Ok(running || note || lead.start_last(thread_id).await?);
        }
        let body = texts.join("\n\n");
        let told = Told {
            command_id: self.told_by(&body, note),
            actor_id: None,
            thread_id: thread_id.clone(),
            about: ("heard", self.link.id.clone()),
            attempt: None,
            body,
            note,
        };
        let input_id = lead.tell(told).await?;
        // Which message told it this pull request's checks failed, by this link, not its words: another repository's pull
        // request can have the same number, and a hand-off withdraws it.
        if parts.iter().any(|part| part.of_checks) {
            self.sent(&input_id).await?;
        }
        // Whether its lead takes it: one with no session to start again from doesn't.
        Ok(running || note || lead.start_last(thread_id).await?)
    }
}

impl Look<'_> {
    /// Tells the task's lead what this look heard ([`ToLead::tell`]).
    pub(super) async fn tell_lead(&self, parts: &[Part], how: Telling) -> Result<bool, Failed> {
        let to = ToLead {
            of: self.of,
            link: self.link,
        };
        to.tell(parts, how).await
    }

    /// Failing checks on the pull request's head that are its lead's to see through (ADR-070), with nothing on its thread
    /// since they failed: a look at the pull request heard them, kept that it told the lead, and ended before it did, so the
    /// next look heard nothing new and the lead was never told, nor the person. Its lead is told now, started again if it
    /// must be; where that fails, they are the person's, with a line saying so. Never neither. Another agent at work on the
    /// pull request since they failed, its lead holds back a while first, as it would have as it heard them.
    pub(super) async fn tell_untold(&self, looked: &Looked<'_>) -> Result<(), Failed> {
        if !self.of.lead.hears() {
            return Ok(());
        }
        let Some(fixing) = self.fixing().await? else {
            return Ok(());
        };
        if !fixing.unreached || fixing.running {
            return Ok(());
        }
        let after = looked.after;
        let Some(sum) = after.checks() else {
            return Ok(());
        };
        if Some(sum.sha.as_str()) != after.head_sha() || sum.outcome != Outcome::Failed {
            return Ok(());
        }
        if self.others_first(&sum.sha, &[]).await? {
            return Ok(());
        }
        let told = match self.told_now(looked, &sum.sha, &sum.failing, &fixing).await {
            Ok(told) => told,
            Err(error) => {
                tracing::warn!(error = %error, "Could not tell the lead its checks failed");
                false
            }
        };
        if told {
            return Ok(());
        }
        // The person's, with the line saying so, or neither: kept together, so a hand-off is never left without its line.
        let why = unreached_line(&sum.failing);
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let handing = move |writing: &Writing<'_>| {
            let at = writing.timestamp()?;
            let payload = fields! { "sha" => sum.sha.as_str(), "why" => why.as_str() };
            let handed = Heard::new("checks_handed", format!("handed:{}:{at}", sum.sha), payload);
            heard::hear(writing, &system, &link, &handed, None)?;
            withdraw_checks(writing, &system, &link.id)?;
            heard::show(writing, &link, &heard::line(why))?;
            touch_card(writing, &link.task_id)
        };
        Ok(self.of.ledger.write(None, handing).await?)
    }

    async fn told_now(
        &self,
        looked: &Looked<'_>,
        sha: &str,
        failing: &[String],
        fixing: &althar_rt_read::standing::FixingOn,
    ) -> Result<bool, Failed> {
        // Told already, its message waiting for a lead whose session never started, or went: started again for it, not told
        // twice.
        let id = self.link.id.clone();
        let sent = self
            .read(move |connection| checks_sent(connection, &id, ""))
            .await?;
        if let Some(waiting) = sent.into_iter().find(|one| one.state == "queued") {
            let lead = &self.of.lead;
            return Ok(
                lead.running(&waiting.thread_id) || lead.start_last(waiting.thread_id).await?
            );
        }
        let logs = self.failed_logs(sha).await;
        // Stopped by the person as its logs were read, they are theirs: neither told, nor handed over.
        if self.fixing().await?.is_some_and(|fixing| fixing.stopped) {
            return Ok(true);
        }
        let (link, of) = (self.link.id.clone(), sha.to_owned());
        let reran = self
            .read(move |connection| ran_again(connection, &link, &of))
            .await?;
        let again = reran.map_or(String::new(), |reran| reran.again);
        // Kept by now, it is at its page as its host has it.
        let at = (looked.now, looked.after.url());
        let text = self
            .tell_alone(at, sha, &again, failing, &logs, fixing)
            .await?;
        let waking = Telling {
            wake: true,
            note: false,
        };
        self.tell_lead(&[Part::of_checks(text)], waking).await
    }

    /// The logs of what failed on a commit, as its lead reads them: none where its host can't say what did.
    pub(super) async fn failed_logs(&self, sha: &str) -> Vec<String> {
        match self.host.checks(self.repository, sha, false).await {
            Ok(checks) => self.logs_of(&checks).await,
            Err(_) => Vec::new(),
        }
    }

    /// The same, of checks read already.
    pub(super) async fn logs_of(&self, checks: &[Check]) -> Vec<String> {
        let failed = checks
            .iter()
            .filter(|check| check.state == CheckState::Failed);
        let mut logs = Vec::new();
        for check in failed.take(LOGS_TO_LEAD) {
            logs.push(log_for_lead(
                &read_log(self.host, self.repository, check, false).await,
            ));
        }
        logs
    }
}
