//! The person's presses of a pull request, Merge when checks pass and Don't merge, as they are noted (`pressNote`,
//! `pressNoteIf`, `saySentBack`, packages/runtime/src/coordinator/mergeLine.ts): each read and written in one transaction, so
//! the person's last word on it is never overwritten by what was found out for one before it.

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::Line;
use super::entries::Entry;
use super::notes::{Notes, note};
use crate::errands::{CALLED_OFF, PRESSED, State, seen_in};
use crate::failed::Failed;

/// A press on a task's pull request.
#[derive(Clone, Debug)]
pub struct Pressed {
    pub project_id: String,
    pub task_id: String,
    pub url: String,
    pub press_id: String,
}

/// What a press's notes are kept of: its pull request, by its address.
pub fn subject(url: &str) -> String {
    format!("press {}", url.to_lowercase())
}

/// Where the person's last press of a pull request stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Last {
    /// `asked`, `sent_back` or `left`.
    pub state: String,
    pub press: Option<String>,
    /// The errand an asked press joined, kept before it by another press or an agent; or the only one Don't merge calls off.
    pub errand: Option<String>,
}

impl Last {
    pub fn is(&self, state: &str, press_id: &str) -> bool {
        self.state == state && self.press.as_deref() == Some(press_id)
    }

    /// Whether Don't merge is the person's last word on it, said of this errand or of any.
    pub fn leaves(&self, errand_id: &str) -> bool {
        self.state == "left" && self.errand.as_deref().is_none_or(|only| only == errand_id)
    }
}

pub fn last_of(connection: &Connection, url: &str) -> Result<Option<Last>, ReadError> {
    let notes = Notes::of(connection, &subject(url))?;
    Ok(notes.last("press").map(|note| Last {
        state: note.text("state").unwrap_or_default().to_owned(),
        press: note.text("press").map(str::to_owned),
        errand: note.text("errand").map(str::to_owned),
    }))
}

/// What a press's note says after which press it is and where it stands.
#[derive(Clone, Debug, Default)]
pub struct Said {
    pub reason: Option<String>,
    pub errand: Option<String>,
}

/// Notes where a press stands, which its task's card reads.
pub fn say(
    writing: &Writing<'_>,
    pressed: &Pressed,
    state: &'static str,
    said: Said,
) -> Result<(), ActError> {
    let press = pressed.press_id.as_str();
    let id = format!("{state}:{press}:{}", writing.timestamp()?);
    let said = fields! {
        "press" => press,
        "state" => state,
        "reason" if said.reason,
        "errand" if said.errand,
    };
    let of = (pressed.project_id.as_str(), subject(&pressed.url));
    note(writing, (of.0, &of.1), "press", &id, said)?;
    touch_task(writing, &pressed.task_id)
}

/// As `say`, only while the press is still the person's last word, as `was` says; whether it was.
pub fn say_if(
    writing: &Writing<'_>,
    pressed: &Pressed,
    (was, state): (&str, &'static str),
    said: Said,
) -> Result<bool, ActError> {
    let last = seen_in(writing, |connection| last_of(connection, &pressed.url))?;
    if !last.is_some_and(|last| last.is(was, &pressed.press_id)) {
        return Ok(false);
    }
    say(writing, pressed, state, said)?;
    Ok(true)
}

/// Whether a press's errand still stands as the person's word: open, and no Don't merge since.
pub fn stands(connection: &Connection, entry: &Entry) -> Result<bool, ReadError> {
    if last_of(connection, &entry.target)?.is_some_and(|last| last.leaves(&entry.errand_id)) {
        return Ok(false);
    }
    let state = "SELECT state FROM errands WHERE id = ?1";
    let state: Option<State> = first(connection, state, [&entry.errand_id], |row| row.get(0))?;
    Ok(state == Some(State::Open))
}

impl Line {
    /// Says a press came to `state`, while it is still the person's last word; whether it is.
    pub(super) async fn say_press(
        &self,
        pressed: &Pressed,
        states: (&'static str, &'static str),
        said: Said,
    ) -> Result<bool, ActError> {
        let pressed = pressed.clone();
        let saying = move |writing: &Writing<'_>| say_if(writing, &pressed, states, said);
        self.ledger.write(None, saying).await
    }

    /// Sends a press's errand back, saying why where its card reads it.
    pub(super) async fn send_back(
        &self,
        project_id: &str,
        entry: &Entry,
        reason: &str,
    ) -> Result<(), Failed> {
        self.errands.call_off(&entry.errand_id, reason).await?;
        self.say_sent_back(project_id, entry).await
    }

    /// A press's errand, sent back by the line or by its host: said where its card reads it, with the errand's own reason, unless
    /// the person called it off themselves. Said to the person's latest press of it, where that press kept this errand or joined
    /// it: a press since, for an errand of its own, is never overwritten.
    pub(super) async fn say_sent_back(
        &self,
        project_id: &str,
        entry: &Entry,
    ) -> Result<(), Failed> {
        let (project, entry) = (project_id.to_owned(), entry.clone());
        let saying = move |writing: &Writing<'_>| {
            let (errand, last) = seen_in(writing, |connection| {
                let errand: Option<(State, Option<String>, String)> = first(
                    connection,
                    "SELECT state, reason, message_id FROM errands WHERE id = ?1",
                    [&entry.errand_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                Ok((errand, last_of(connection, &entry.target)?))
            })?;
            let Some((State::Cancelled | State::Paused, Some(reason), message)) = errand else {
                return Ok(());
            };
            if reason == CALLED_OFF {
                return Ok(());
            }
            let own = message.strip_prefix(PRESSED).map(str::to_owned);
            let press = match last {
                Some(last) if last.state == "asked" => {
                    let its = last.press == own || last.errand.as_deref() == Some(&entry.errand_id);
                    last.press.filter(|_| its)
                }
                _ => own,
            };
            let Some(press) = press else {
                return Ok(());
            };
            let said = fields! { "press" => press, "state" => "sent_back", "reason" => reason };
            let id = format!("sent_back:{}", entry.errand_id);
            note(
                writing,
                (&project, &subject(&entry.target)),
                "press",
                &id,
                said,
            )?;
            match &entry.task_id {
                Some(task_id) => touch_task(writing, task_id),
                None => Ok(()),
            }
        };
        Ok(self.ledger.write(None, saying).await?)
    }

    /// Whether Don't merge is the person's last word on a step's pull request.
    pub(super) async fn is_left(&self, entry: &Entry) -> Result<bool, ReadError> {
        let (target, errand) = (entry.target.clone(), entry.errand_id.clone());
        let last = self
            .read(move |connection| last_of(connection, &target))
            .await?;
        Ok(last.is_some_and(|last| last.leaves(&errand)))
    }
}

/// Notes that what a Don't merge does with the host is under way (`let_go`), or through (`gone`), so one a stop cut short is
/// done again.
pub fn letting_go(
    writing: &Writing<'_>,
    pressed: &Pressed,
    kind: &'static str,
) -> Result<(), ActError> {
    let of = (pressed.project_id.as_str(), subject(&pressed.url));
    let said: Json = fields! {
        "press" => pressed.press_id.as_str(),
        "taskId" => pressed.task_id.as_str(),
        "url" => pressed.url.as_str(),
    };
    note(writing, (of.0, &of.1), kind, &pressed.press_id, said)?;
    Ok(())
}
