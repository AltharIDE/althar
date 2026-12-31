//! A step that waits on something outside, looked at again as its time comes (`pollExternal`,
//! packages/runtime/src/workflow/runs/recovery.ts), only while its wait is still the one read. What a code host is asked is
//! asked outside any transaction, and what comes of it is kept only where nothing took the wait back meanwhile.

use std::sync::Arc;

use althar_domain::{AggregateType, NodeAttemptState};
use althar_kit::js::{date_parse, slice_to};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Writing, fields, set};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::external_waits::{ExternalWait, Mode, Target, external_wait_of};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::{Observation, Outcome, Unseen, outcome, time, told_by_person, undecided};
use crate::busy::Entering;
use crate::runs::carrying::{Carrying, StepAnswer};
use crate::runs::record::Run;
use crate::runs::service::Inner;
use crate::runs::stuck_info::{On, StepKind, StuckInfo};

/// How often what it waits on is asked about, and at most how long between two looks where it can't be read, in milliseconds.
pub(in crate::runs) const EVERY: i64 = 30_000;
const AT_MOST: i64 = 15 * 60_000;

/// How long a wait past its deadline is still looked at while it can't be read, before the person is asked, in milliseconds.
const READ_WITHIN: i64 = 60 * 60_000;

/// A step that waits on something outside.
#[derive(Clone, Debug)]
pub(in crate::runs) struct Outside {
    pub task_id: String,
    pub attempt_id: String,
    step: StepKind,
    round: i64,
    output: String,
    /// None where what it keeps doesn't read.
    wait: Option<ExternalWait>,
}

/// The steps that wait so, of runs that go on.
pub(in crate::runs) fn outside(connection: &Connection) -> Result<Vec<Outside>, ReadError> {
    let held = "SELECT r.task_id, a.id, n.node_key, n.iteration, a.output
        FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
        JOIN node_attempts a ON a.node_id = n.id
        JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
        WHERE r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'external'
          AND k.state IN ('draft', 'open') AND p.archived_at IS NULL";
    rows(connection, held, [], |row| {
        let key: String = row.get(2)?;
        let output: Option<String> = row.get(4)?;
        Ok(Outside {
            task_id: row.get(0)?,
            attempt_id: row.get(1)?,
            step: StepKind::of(&key).unwrap_or(StepKind::Implement),
            round: row.get(3)?,
            wait: external_wait_of(output.as_deref()),
            output: output.unwrap_or_default(),
        })
    })
}

impl Outside {
    /// When it is looked at: at once where its wait doesn't read, which its lead is to say again.
    pub fn due(&self) -> i64 {
        let Some(wait) = &self.wait else {
            return 0;
        };
        date_parse(wait.next_check.as_str()).unwrap_or(0)
    }

    /// Whether it still waits as it was read: nothing the person said since, or did, took the wait back.
    fn still_waits(&self, connection: &Connection, run: &Run) -> Result<bool, ReadError> {
        let read = self.wait.as_ref().and_then(|wait| wait.words_read);
        if let Some(read) = read
            && told_by_person(connection, &run.thread)?.total != read
        {
            return Ok(false);
        }
        Ok(self.is_as_read(connection)? && run.is_going(connection)?)
    }

    /// Whether its step still keeps the very wait that was read.
    pub fn is_as_read(&self, connection: &Connection) -> Result<bool, ReadError> {
        let still = "SELECT state, output FROM node_attempts WHERE id = ?1";
        let still: Option<(String, Option<String>)> =
            first(connection, still, [&self.attempt_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        Ok(still.is_some_and(|(state, output)| {
            state == "held" && output.as_deref().unwrap_or_default() == self.output
        }))
    }

    fn still(&self, writing: &Writing<'_>, run: &Run) -> Result<bool, ActError> {
        writing.read(|connection| self.still_waits(connection, run).map_err(ActError::from))
    }
}

/// When a wait that isn't over is looked at next, by what was seen of it: at the latest at `last`, as it ends.
fn next_look(
    wait: &ExternalWait,
    seen: &[Observation],
    (now, failures): (i64, i64),
    last: i64,
) -> i64 {
    let delay = match failures {
        0 => EVERY,
        failures => AT_MOST.min(EVERY << failures.min(8)),
    };
    // A host that limits how often may be asked again no sooner than it says.
    let retry = seen.iter().filter_map(|one| one.retry_at.as_deref());
    let retry = retry.filter_map(date_parse).max().unwrap_or(0);
    let is_time = |target: &Target| matches!(target, Target::Time { .. });
    let conditions = &wait.conditions;
    let mut due = last;
    if !conditions.iter().all(|one| is_time(&one.target)) {
        due = due.min((now + delay).max(retry));
    }
    // Where all of it is waited for, a time counts once the rest is met.
    let rest_met =
        (conditions.iter().zip(seen)).all(|(one, seen)| is_time(&one.target) || seen.met);
    if wait.mode == Mode::Any || rest_met {
        for one in conditions {
            if let Target::Time { at } = &one.target
                && let Some(at) = date_parse(at.as_str()).filter(|at| *at > now)
            {
                due = due.min(at);
            }
        }
    }
    due
}

/// What the lead is told once its wait is over: Althar's words, not the person's.
fn over(wait: &ExternalWait, seen: &[Observation]) -> String {
    let summaries: Vec<&str> = seen
        .iter()
        .filter_map(|one| one.summary.as_deref())
        .collect();
    format!(
        "Carry on with the task from where it stands. The external wait resolved: {}\n{}\nCarry on toward the task’s goal. Read current host state before writing; this wake-up does not approve any push or merge, and an uncertain earlier write must be checked before retrying.",
        wait.reason,
        summaries.join("\n"),
    )
}

/// What came of a wait that is over.
enum Taken {
    /// It was taken back meanwhile.
    Not,
    /// Its step waits for a place among the agents at work on this computer.
    Waits,
    /// Its step goes on, its place held as long as this is.
    Goes(Box<dyn std::any::Any + Send>),
}

impl Inner {
    /// Looks at what a step waits on: whether it goes on, waits on, or needs the person.
    pub(in crate::runs) async fn looks_at_outside(
        self: &Arc<Self>,
        held: &Outside,
    ) -> Result<(), SessionError> {
        let Some(run) = self.current(&held.task_id).await? else {
            return Ok(());
        };
        let live = self.sessions.on(&run.thread);
        let now = self.now_millis();
        let agent_id = match &live {
            Some(on) => on.account.agent_id.clone(),
            None => self.last_lead(&run).await?.agent_id,
        };
        let on = On {
            step: held.step,
            round: held.round,
            agent_id: Some(&agent_id),
        };
        let asks = |detail: &str| StuckInfo::new(on, "waiting_on_person", Some(detail));
        let Some(wait) = &held.wait else {
            let unread =
                "The saved wait could not be read. Tell the lead what it should wait for again.";
            self.stuck(&run, Some(&held.attempt_id), asks(unread))
                .await?;
            return Ok(());
        };
        // Its lead asked for it in a turn: no other starts before that one has ended.
        if live.is_some_and(|on| on.in_turn()) {
            let after = ExternalWait {
                next_check: time(now + 1000)?,
                ..wait.clone()
            };
            return Ok(self.keeps_wait(&run, held, after).await?);
        }
        let seen = self.sees_all(wait, now).await;
        match outcome(wait.mode, &seen) {
            Outcome::Blocked => {
                let blocked = seen.iter().find_map(|one| one.blocked.as_deref());
                let blocked = asks(blocked.unwrap_or_default());
                Ok(self.asks_of_wait(&run, held, blocked).await?)
            }
            Outcome::Waiting => {
                let late = date_parse(wait.deadline.as_str()).is_some_and(|at| now >= at);
                let unread = late && undecided(wait.mode, &seen);
                let since = unread.then(|| unread_since(wait, now));
                let after = seen_so(wait, &seen, now, since)?;
                // Expired only as what it waits for was just seen not to be so: the computer may have slept, or Althar been
                // closed, as it came to be, and a time within the wait was reached.
                let last = (after.error.as_ref()).map(|error| format!(" Last check: {error}"));
                if late && !unread {
                    let expired = format!(
                        "Wait expired: {}. Check what is blocking it, then tell the lead whether to keep waiting or change the task.{}",
                        wait.reason,
                        last.unwrap_or_default(),
                    );
                    return Ok(self.asks_of_wait(&run, held, asks(&expired)).await?);
                }
                if since.is_some_and(|since| now >= since + READ_WITHIN) {
                    let over = format!(
                        "Wait over, but Althar couldn’t read whether it was met: {}. Check it, then tell the lead whether to go on, keep waiting or change the task.{}",
                        wait.reason,
                        last.unwrap_or_default(),
                    );
                    return Ok(self.asks_of_wait(&run, held, asks(&over)).await?);
                }
                Ok(self.keeps_wait(&run, held, after).await?)
            }
            Outcome::Ready => {
                let info = StuckInfo::new(on, "waiting_on_person", None);
                let over = over(wait, &seen);
                self.goes_on_after(&run, (held, &wait.reason), (&info, over))
                    .await
            }
        }
    }

    /// Each condition as it is now; one that can't be read says why.
    async fn sees_all(&self, wait: &ExternalWait, now: i64) -> Vec<Observation> {
        // A time that is reached ends a wait for any of its conditions, whatever a code host would say or when it may be asked.
        let reached = wait.mode == Mode::Any
            && (wait.conditions.iter()).any(|one| match &one.target {
                Target::Time { at } => date_parse(at.as_str()).is_some_and(|at| at <= now),
                _ => false,
            });
        let mut seen = Vec::new();
        for one in &wait.conditions {
            seen.push(match &one.target {
                Target::Time { .. } => self.observes(one).await,
                _ if reached => Ok(Observation::default()),
                _ => self.observes(one).await,
            });
        }
        (seen.into_iter())
            .map(|seen| seen.unwrap_or_else(Unseen::observed))
            .collect()
    }

    /// Keeps a wait that goes on, as it was just seen.
    async fn keeps_wait(
        &self,
        run: &Run,
        held: &Outside,
        after: ExternalWait,
    ) -> Result<(), ActError> {
        let (run, held) = (run.clone(), held.clone());
        self.write(move |writing| {
            if !held.still(writing, &run)? {
                return Ok(());
            }
            let output = fields! { "externalWait" => after.json() }.text();
            writing.change(&held.attempt_id, &set!("node_attempts"; "output" => output))?;
            touch_card(writing, &run.task)
        })
        .await
    }

    /// Asks the person about a wait that can't end by itself, where it still is one.
    async fn asks_of_wait(
        &self,
        run: &Run,
        held: &Outside,
        asks: StuckInfo,
    ) -> Result<(), ActError> {
        let (of, waits) = (run.clone(), held.clone());
        let still = move |connection: &Connection| waits.still_waits(connection, &of);
        self.stuck_while(run, &held.attempt_id, asks, Box::new(still))
            .await?;
        Ok(())
    }

    /// A step whose wait is over goes on, its lead told what changed, once it has a place among the agents at work here.
    async fn goes_on_after(
        self: &Arc<Self>,
        run: &Run,
        (held, reason): (&Outside, &str),
        (info, over): (&StuckInfo, String),
    ) -> Result<(), SessionError> {
        let resumed = fields! { "threadId" => &run.thread, "externalWait" => &held.attempt_id };
        let envelope = self.sends_by(resumed).await?;
        let answer = StepAnswer::Tell {
            note: over.clone(),
            quiet: true,
        };
        let place = fields! {
            "how" => "answered",
            "info" => info.json().clone(),
            "answer" => answer.json(),
        };
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("Done waiting: {reason}"),
        };
        let (of, waits, admits) = (run.clone(), held.clone(), self.own());
        let (system, busy) = (self.instance.system_id.clone(), self.busy.clone());
        let taken = self.write(move |writing| {
            if !waits.still(writing, &of)? {
                return Ok(Taken::Not);
            }
            // Said with what it goes on by, so Althar stopping before its lead is told leaves it said.
            of.say(writing, &said)?;
            let asked = Entering {
                order: Order::Underway,
                ..Entering::first(&of.task)
            };
            let attempt = waits.attempt_id.as_str();
            let Some(room) = admits.enter(writing, &asked)? else {
                (admits.admitting()).wait_for_place(writing, &of, attempt, place, None)?;
                touch_card(writing, &of.task)?;
                writing.once_kept(move || busy.wake());
                return Ok(Taken::Waits);
            };
            let resumes: Json = fields! { "externalResume" => over };
            let admitted = Move {
                to: NodeAttemptState::Admitted,
                set: set!("node_attempts"; "hold_reason" => None::<String>, "output" => resumes.text()),
                by: "runRecovery.pollExternal",
            };
            let revision = move_attempt(writing, attempt, admitted)?;
            let of_it = (AggregateType::NodeAttempt, attempt, revision);
            let ready = ("node_attempt.external_ready", fields! {});
            of.record(writing, &system, of_it, ready)?;
            Ok(Taken::Goes(Box::new(room)))
        });
        let Taken::Goes(_place) = taken.await? else {
            return Ok(());
        };
        let carrying = Carrying::of(answer, envelope, None);
        let carried = self.carries_on(run, Some(&held.attempt_id), info, carrying);
        if let Err(error) = Box::pin(carried).await
            && !error.is_quit()
        {
            let asks = (info.clone().with("why", "failed_to_start"))
                .with("detail", self.summarized(error));
            self.stuck(run, Some(&held.attempt_id), asks).await?;
        }
        Ok(self.touched(run).await?)
    }
}

/// Since when a wait past its deadline couldn't be read. One that can't be is looked at for an hour more: a computer that just
/// woke has no network yet. The hour starts over where Althar slept through its next look.
fn unread_since(wait: &ExternalWait, now: i64) -> i64 {
    let slept = date_parse(wait.next_check.as_str()).is_some_and(|due| now - due > AT_MOST);
    let since = wait.unread_since.filter(|_| !slept);
    since.and_then(|at| date_parse(at.as_str())).unwrap_or(now)
}

/// A wait that goes on, with what was seen of it, and when it is looked at next: past its deadline, unread since `since`.
fn seen_so(
    wait: &ExternalWait,
    seen: &[Observation],
    now: i64,
    since: Option<i64>,
) -> Result<ExternalWait, ActError> {
    let errors: Vec<&str> = seen.iter().filter_map(|one| one.error.as_deref()).collect();
    let failures = match errors.is_empty() {
        true => 0,
        false => wait.failures + 1,
    };
    let mut after = wait.clone();
    for (one, seen) in after.conditions.iter_mut().zip(seen) {
        if let Some(seen) = &seen.seen {
            one.seen = Some(seen.clone());
        }
        one.met = Some(seen.met);
    }
    after.last_check = Some(time(now)?);
    let deadline = date_parse(wait.deadline.as_str()).unwrap_or(now + EVERY);
    let last = since.map_or(deadline, |since| since + READ_WITHIN);
    after.unread_since = since.map(time).transpose()?;
    after.next_check = time(next_look(wait, seen, (now, failures), last))?;
    after.failures = failures;
    after.error = (!errors.is_empty()).then(|| slice_to(&errors.join("; "), 1000));
    Ok(after)
}
