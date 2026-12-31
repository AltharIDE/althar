//! An automation's runs as the store keeps them, an occurrence each: made once for its slot, linked to the task it makes, and
//! ended with how it went. Three that failed in a row pause their automation.

use althar_domain::{AggregateType, kinds};
use althar_kit::clock::iso_of_millis;
use althar_kit::js::date_parse;
use althar_kit::time::{
    TimedSchedule, Zone, comes_at, instant_of, last_come, stagger_of, window_of,
};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_read::automations::{Automation, all_paused};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::super::events::Sighting;
use super::super::{Definition, standing};
use super::seen;
use super::starting::clock_of;

/// Failures in a row that pause an automation.
const FAILURES: usize = 3;

/// What makes an automation run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cause {
    /// Its time came.
    Schedule,
    /// The person said to run it now.
    Now,
}

impl Cause {
    fn word(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Now => "now",
        }
    }

    pub(super) fn of(word: &str) -> Self {
        match word {
            "now" => Self::Now,
            _ => Self::Schedule,
        }
    }
}

/// How a run begins, or that it doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Begins {
    Starting,
    Skipped,
    Missed,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Went {
    Made,
    Nothing,
    Failed,
    Skipped,
}

impl Went {
    fn word(self) -> &'static str {
        match self {
            Self::Made => "made",
            Self::Nothing => "nothing",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

/// A run to keep.
pub(super) struct Occurrence<'a> {
    /// The automation as it was read: changed, paused or deleted since, it keeps none.
    pub(super) row: &'a Automation,
    pub(super) cause: Cause,
    /// What it is of, which has one run: its time where the computer is, or a press of its own.
    pub(super) slot: Slot<'a>,
    /// What it is on, of all its slot found, where it runs on an event.
    pub(super) subject: Option<&'a Sighting>,
    pub(super) due: i64,
    pub(super) begins: Begins,
    pub(super) reason: Option<&'a str>,
}

/// What an occurrence is of.
pub(super) enum Slot<'a> {
    /// A time, as its automation's schedule names it, or a look at what happened.
    At(&'a str),
    /// The person's press.
    Pressed,
}

/// The slot of the person's press, by the run it made.
pub(super) fn pressed(id: &str) -> String {
    format!("now:{id}")
}

/// What keeping a run came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Kept {
    /// It is kept, by this id.
    As(String),
    /// Its slot has a run already.
    Had,
    /// Its automation isn't what was read any more.
    Moved,
}

/// A run whose time has come.
pub(super) struct Came {
    pub(super) slot: String,
    /// Its time, and when it was to begin, its stagger after it.
    pub(super) time: i64,
    pub(super) comes: i64,
    /// How long after its time it may still start.
    pub(super) window: i64,
}

/// The run of an automation on a schedule whose time came last, since it stands as it does; none where that was before.
pub(super) fn came(
    row: &Automation,
    schedule: &TimedSchedule,
    at: i64,
    zone: &Zone,
) -> Option<Came> {
    let stagger = stagger_of(&row.id);
    let slot = last_come(schedule, at, zone, stagger);
    let comes = comes_at(slot, zone, stagger);
    let since = date_parse(row.since.as_deref()?)?;
    (comes > since).then(|| Came {
        slot: slot.to_string(),
        time: instant_of(slot, zone),
        comes,
        window: window_of(schedule, slot, zone),
    })
}

/// Keeps that a run was missed, unless its slot has one.
pub(super) fn miss(
    writing: &Writing<'_>,
    system_id: &str,
    (row, came): (&Automation, &Came),
    zone: &Zone,
) -> Result<(), ActError> {
    let reason = format!("Missed {}.", clock_of(came.time, zone));
    let missed = Occurrence {
        row,
        cause: Cause::Schedule,
        slot: Slot::At(&came.slot),
        subject: None,
        due: came.time,
        begins: Begins::Missed,
        reason: Some(&reason),
    };
    record(writing, system_id, &missed).map(drop)
}

/// A run whose time came that hasn't begun, as the computer slept, is said to be missed where its automation goes off or starts
/// over: nothing else would say what became of it.
pub(in crate::automations) fn misses_what_came(
    writing: &Writing<'_>,
    row: &Automation,
) -> Result<(), ActError> {
    let runs = |definition: &Definition| definition.runs_here().is_ok();
    let definition = row.definition().and_then(|kept| Definition::of(&kept));
    let schedule = definition.filter(runs).and_then(|one| one.timed());
    let zone = Zone::local();
    let came = |schedule| came(row, &schedule, writing.millis(), &zone);
    let Some(came) = schedule.filter(|_| row.state == "on").and_then(came) else {
        return Ok(());
    };
    let system = "SELECT id FROM actors WHERE kind = 'system' ORDER BY created_at, id LIMIT 1";
    let system: Option<String> = writing.read(|connection| {
        first(connection, system, [], |row| row.get(0)).map_err(ActError::from)
    })?;
    let system = system.ok_or_else(|| ActError::not_found("actor", "system"))?;
    miss(writing, &system, (row, &came), &zone)
}

/// Whether an automation still stands as it was read, so that a run of it is one the person wants: whatever they changed,
/// paused or deleted while it waited its turn holds.
fn stands(connection: &Connection, one: &Occurrence<'_>) -> Result<bool, ReadError> {
    let now = "SELECT a.state, a.definition, a.since FROM automations a
        JOIN projects p ON p.id = a.project_id AND p.archived_at IS NULL WHERE a.id = ?1";
    let now: Option<(String, i64, Option<String>)> =
        first(connection, now, [&one.row.id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    let Some((state, definition, since)) = now else {
        return Ok(false);
    };
    if state == "deleted" || definition != one.row.revision {
        return Ok(false);
    }
    if one.cause == Cause::Now {
        return Ok(true);
    }
    let holds = state == "on" && since == one.row.since;
    Ok(holds && (one.begins != Begins::Starting || !all_paused(connection)?))
}

/// Keeps a run, once for its slot.
pub(super) fn record(
    writing: &Writing<'_>,
    system_id: &str,
    one: &Occurrence<'_>,
) -> Result<Kept, ActError> {
    let id = writing.id::<kinds::AutomationOccurrence>()?;
    let slot = match one.slot {
        Slot::At(slot) => slot.to_owned(),
        Slot::Pressed => pressed(&id),
    };
    let subject = one.subject.map_or("", |subject| &subject.key);
    let found = writing.read(|connection| {
        if !stands(connection, one)? {
            return Ok(Some(Kept::Moved));
        }
        let had = "SELECT 1 FROM automation_occurrences WHERE automation_id = ?1 AND slot = ?2 AND subject = ?3";
        let had = first(connection, had, (&one.row.id, &slot, subject), |_| {
            Ok(Kept::Had)
        });
        had.map_err(ActError::from)
    })?;
    if let Some(found) = found {
        return Ok(found);
    }
    let (state, kind) = match one.begins {
        Begins::Starting => ("starting", "automation_occurrence.fired"),
        Begins::Skipped => ("skipped", "automation_occurrence.skipped"),
        Begins::Missed => ("missed", "automation_occurrence.missed"),
    };
    let at = writing.timestamp()?;
    let ended = (one.begins != Begins::Starting).then(|| at.clone());
    writing.insert(&set!("automation_occurrences";
        "id" => id.clone(),
        "project_id" => one.row.project_id.clone(),
        "automation_id" => one.row.id.clone(),
        "definition" => one.row.revision,
        "cause" => one.cause.word().to_owned(),
        "slot" => slot.clone(),
        "subject" => subject.to_owned(),
        "subject_title" => one.subject.map(|subject| subject.title.clone()),
        "head" => one.subject.and_then(|subject| subject.head.clone()),
        "state" => state.to_owned(),
        "reason" => one.reason.map(str::to_owned),
        "due_at" => iso_of_millis(one.due),
        "fired_at" => at,
        "ended_at" => ended,
    ))?;
    let payload = fields! {
        "automationId" => one.row.id.as_str(),
        "slot" => slot,
        "subject" if one.subject.map(|subject| subject.key.clone()),
    };
    said(
        writing,
        (&one.row.project_id, &id),
        (1, kind),
        payload,
        system_id,
    )?;
    Ok(Kept::As(id))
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
        aggregate_type: AggregateType::AutomationOccurrence,
        aggregate_id: id,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(())
}

/// An occurrence as its moves read it.
struct Now {
    project_id: String,
    automation_id: String,
    state: String,
    reason: Option<String>,
}

fn now(writing: &Writing<'_>, id: &str) -> Result<Option<Now>, ActError> {
    let sql =
        "SELECT project_id, automation_id, state, reason FROM automation_occurrences WHERE id = ?1";
    writing.read(|connection| {
        let now = first(connection, sql, [id], |row| {
            Ok(Now {
                project_id: row.get(0)?,
                automation_id: row.get(1)?,
                state: row.get(2)?,
                reason: row.get(3)?,
            })
        });
        now.map_err(ActError::from)
    })
}

/// Names an occurrence's task, in the transaction that makes the task (`linkTask`): the occurrence is running from then, and a
/// restart in between finds the task and never makes a second. What an event's run is on is seen from then too, whether its look
/// goes on or Althar stops, so no later look runs on it again; asked to run now as well.
pub(super) fn link_task(
    writing: &Writing<'_>,
    id: &str,
    task_id: &str,
    system_id: &str,
) -> Result<(), ActError> {
    let Some(one) = now(writing, id)?.filter(|one| one.state == "starting") else {
        return Ok(());
    };
    let running = set!("automation_occurrences";
        "task_id" => task_id.to_owned(),
        "state" => "running".to_owned(),
    );
    let revision = writing.change(id, &running)?;
    let payload = fields! { "taskId" => task_id };
    said(
        writing,
        (&one.project_id, id),
        (revision, "automation_occurrence.started"),
        payload,
        system_id,
    )?;
    let on = "SELECT o.subject, a.since, d.name, d.prompt, d.parts
        FROM automation_occurrences o JOIN automations a ON a.id = o.automation_id
        JOIN automation_definitions d ON d.automation_id = o.automation_id AND d.number = o.definition
        WHERE o.id = ?1 AND o.subject <> '' AND a.since IS NOT NULL";
    let on: Option<(String, String, Option<Definition>)> = writing.read(|connection| {
        let on = first(connection, on, [id], |row| {
            let (name, prompt): (String, String) = (row.get(2)?, row.get(3)?);
            let definition = Definition::stored(&name, &prompt, &row.get::<_, String>(4)?);
            Ok((row.get(0)?, row.get(1)?, definition))
        });
        on.map_err(ActError::from)
    })?;
    match on {
        Some((subject, since, Some(definition))) if definition.hears() => {
            let of = (one.automation_id.as_str(), one.project_id.as_str());
            seen::keep(writing, of, &since, &subject)
        }
        _ => Ok(()),
    }
}

/// Two sentences as one reason; none where there is neither.
fn both(first: Option<String>, then: Option<&str>) -> Option<String> {
    let said: Vec<String> = first
        .into_iter()
        .chain(then.map(str::to_owned))
        .filter(|one| !one.is_empty())
        .collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// Keeps the line saying a run went to another plan, which its ending adds to.
pub(super) fn keep_line(writing: &Writing<'_>, id: &str, line: &str) -> Result<(), ActError> {
    if let Some(one) = now(writing, id)?.filter(|one| one.reason.as_deref() != Some(line)) {
        let reason = both(one.reason, Some(line));
        writing.change(id, &set!("automation_occurrences"; "reason" => reason))?;
    }
    Ok(())
}

/// Ends a run still going: how it went, and why, in a sentence, after the line saying it went to another plan, where it did.
pub(super) fn end(
    writing: &Writing<'_>,
    id: &str,
    (went, why): (Went, Option<&str>),
    system_id: &str,
) -> Result<(), ActError> {
    let going = |one: &Now| matches!(one.state.as_str(), "starting" | "running");
    let Some(one) = now(writing, id)?.filter(going) else {
        return Ok(());
    };
    let ended = set!("automation_occurrences";
        "state" => went.word().to_owned(),
        "reason" => both(one.reason, why),
        "ended_at" => writing.timestamp()?,
    );
    let revision = writing.change(id, &ended)?;
    let payload = fields! { "state" => went.word() };
    said(
        writing,
        (&one.project_id, id),
        (revision, "automation_occurrence.ended"),
        payload,
        system_id,
    )?;
    if went == Went::Failed {
        pause_if_failing(writing, &one.automation_id, system_id)?;
    }
    Ok(())
}

/// A run as its automation's streak reads it.
struct Lately {
    slot: String,
    subject: String,
    state: String,
    reason: Option<String>,
}

/// Where a slot's runs left it: made something where any did, failed only where all did; none while one is still going, or
/// where none ran.
fn slot_outcome(states: &[&str]) -> Option<Went> {
    let ran = |state: &&&str| !matches!(**state, "skipped" | "missed");
    let ended = |state: &&&str| matches!(**state, "made" | "nothing" | "failed");
    let (ran, ended) = (
        states.iter().filter(ran).count(),
        states.iter().filter(ended).count(),
    );
    if ended == 0 || ended < ran {
        return None;
    }
    let count = |of: &str| states.iter().filter(|state| **state == of).count();
    Some(match () {
        () if count("made") > 0 => Went::Made,
        () if count("failed") == ended => Went::Failed,
        () => Went::Nothing,
    })
}

/// Three failures in a row pause an automation, saying why: one that made something, or found nothing to do, ends the streak,
/// and one skipped or missed leaves it.
fn pause_if_failing(
    writing: &Writing<'_>,
    automation_id: &str,
    system_id: &str,
) -> Result<(), ActError> {
    let sql =
        "SELECT slot, subject, state, reason FROM automation_occurrences WHERE automation_id = ?1
        ORDER BY fired_at DESC, rowid DESC LIMIT 60";
    let lately = writing.read(|connection| {
        let lately = rows(connection, sql, [automation_id], |row| {
            Ok(Lately {
                slot: row.get(0)?,
                subject: row.get(1)?,
                state: row.get(2)?,
                reason: row.get(3)?,
            })
        });
        lately.map_err(ActError::from)
    })?;
    let mut slots: Vec<&str> = Vec::new();
    for one in &lately {
        if !slots.contains(&one.slot.as_str()) {
            slots.push(&one.slot);
        }
    }
    let outcome = |slot: &&str| {
        let of = |has_subject: bool| {
            let one = |one: &&Lately| one.slot == *slot && one.subject.is_empty() != has_subject;
            let states: Vec<&str> = lately
                .iter()
                .filter(one)
                .map(|one| one.state.as_str())
                .collect();
            states
        };
        // A slot that found pull requests goes by its reviews, not by the listing that found them.
        let subjects = of(true);
        slot_outcome(&if subjects.is_empty() {
            of(false)
        } else {
            subjects
        })
    };
    let outcomes: Vec<Went> = slots.iter().filter_map(outcome).take(FAILURES).collect();
    if outcomes.len() < FAILURES || outcomes.iter().any(|went| *went != Went::Failed) {
        return Ok(());
    }
    let last = lately.iter().find(|one| one.state == "failed");
    let last = last.and_then(|one| one.reason.as_deref());
    let last = last.map_or_else(|| ".".to_owned(), |last| format!(". The last: {last}"));
    let why = format!("Its last {FAILURES} runs failed{last}");
    standing::pause_itself(writing, system_id, automation_id, &why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_went_as_its_runs_did() {
        assert_eq!(slot_outcome(&["failed", "made"]), Some(Went::Made));
        assert_eq!(slot_outcome(&["failed", "nothing"]), Some(Went::Nothing));
        assert_eq!(slot_outcome(&["failed", "skipped"]), Some(Went::Failed));
        // One still going says nothing yet, and one that never ran is neither.
        assert_eq!(slot_outcome(&["failed", "running"]), None);
        assert_eq!(slot_outcome(&["skipped", "missed"]), None);
    }
}
