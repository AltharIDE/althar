//! A task's agents as its card reads them: what only memory knows of their sessions (`Sessions.running`,
//! packages/runtime/src/sessions/sessions.ts), beside what the record says of their turns.

use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::card::{ASKED, fix_asked};
use super::facts::Facts;
use super::line::Places;
use super::line::minding::Session;
use super::task::Task;

/// Its lead's session and its reviewer's, where there is one on their threads. One who reads what merged is none of it: its task
/// is settled as it reads.
pub struct OnIt<'a> {
    pub lead: Option<&'a Session>,
    reviewer: Option<&'a Session>,
    starting: bool,
}

impl<'a> OnIt<'a> {
    pub fn read(places: &'a Places, task: &Task) -> Self {
        let sessions = &places.sessions;
        let reviews = |on: &&Session| Some(&on.thread_id) == task.review.as_ref();
        Self {
            lead: sessions.iter().find(|on| on.thread_id == task.thread_id),
            reviewer: sessions.iter().find(reviews),
            starting: task.starting > 0,
        }
    }

    fn each(&self) -> impl Iterator<Item = &'a Session> {
        self.lead.into_iter().chain(self.reviewer)
    }

    /// One of them is mid-turn, or starting: work under way, whatever the run that came before it said.
    pub fn is_busy(&self) -> bool {
        self.starting || self.each().any(|on| on.in_turn)
    }

    /// Its folder is set up meanwhile: a setup begun while its lead is in a turn doesn't stop it.
    pub fn is_lead_in_turn(&self) -> bool {
        self.lead.is_some_and(|lead| lead.in_turn)
    }

    /// One is on it, or starting. Not where its lead's last turn was cut short (the person interrupted it, or declined a
    /// call) and nothing took it up again: the session stays attached, but no agent is on it.
    pub fn is_on_it(
        &self,
        connection: &Connection,
        task: &Task,
        queued: bool,
    ) -> Result<bool, ReadError> {
        if self.is_busy() {
            return Ok(true);
        }
        if self.each().next().is_none() {
            return Ok(false);
        }
        let cut_short = !queued
            && self.lead.is_some()
            && task.held.is_none()
            && last_turn(connection, task)?.as_deref() == Some("interrupted");
        Ok(!cut_short)
    }

    /// A turn of its lead or reviewer, outside any step, waits for its account's usage limit to reset: held for the limit, as
    /// a step would be, never waiting for a place, however many agents are at work.
    pub fn usage_waits(&self) -> Option<Value> {
        let out = match self.is_busy() {
            true => None,
            false => self.each().find_map(|on| on.out.as_ref()),
        };
        out.map(|out| {
            json!({ "agentId": out.agent_id, "accountId": out.account_id, "until": out.until })
        })
    }

    /// What the person asked of its lead, its turn not begun yet: Fix it on a review after a merge, which says so from the
    /// moment it is answered until the turn that takes it is over; or a message waiting for a lead that holds a session. Under
    /// way, as the turn is, so a merged task is never settled, nor stopped, in the moment between the asking and the turn.
    pub fn is_asked(&self, facts: &Facts<'_>, task: &Task) -> Result<bool, ReadError> {
        if self.is_busy() || task.is("abandoned") {
            return Ok(false);
        }
        let fix_since = fix_asked(facts.connection, task)?;
        if facts.is_within(fix_since.as_deref(), ASKED) {
            return Ok(true);
        }
        if self.lead.is_none() {
            return Ok(false);
        }
        // The turn taking it is claimed, then its input delivered, and only after that is the session busy: none of those
        // moments leaves the task settled.
        let (told, taken_since) = told(facts.connection, task)?;
        Ok(told || facts.is_within(taken_since.as_deref(), ASKED))
    }
}

/// How its lead's last turn came out, or stands.
pub fn last_turn(connection: &Connection, task: &Task) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT state FROM turn_deliveries WHERE thread_id = ?1 ORDER BY requested_at DESC, rowid DESC LIMIT 1",
        [&task.thread_id],
        |row| row.get(0),
    )
}

/// Whether the person's words wait for its lead, and since when a turn of theirs is on its way. Words whose latest turn failed,
/// as on a lost connection outside any step, wait for Try again or the person's next message, not for a turn, unless that
/// failure goes again by itself.
fn told(connection: &Connection, task: &Task) -> Result<(bool, Option<String>), ReadError> {
    let told = first(
        connection,
        include_str!("../sql/told.sql"),
        [&task.thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(told.unwrap_or_default())
}
