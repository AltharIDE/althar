//! Making an automation and changing what it is, by the person or by an agent; and putting back what an agent changed.

use althar_domain::AggregateType;
use althar_domain::kinds;
use althar_record::json::Json;
use althar_record::{Fact, Set, Writing, fields, set};
use althar_rt_place::code_hosts::queue_words::listed;
use althar_rt_read::automations::Automation;
use althar_rt_store::ActError;
use althar_rt_store::items::At;
use althar_rt_store::reads::first;

use super::approval::{approved_before, paused_since, said_yes_to};
use super::cards::{self, Shows};
use super::running::misses_what_came;
use super::{By, Definition, becomes, defined, load, refused};

/// Why an automation that reviews isn't one on something that isn't a pull request.
const ONLY_PULL_REQUESTS: &str = "A review can follow a time, or something that happens to a pull request; not this. Have it end in a task, or run it on a pull request.";

/// Where a change leaves it standing.
enum Stands {
    AsItDid,
    /// On all along, and starting over from now: its last time was before it, and what is so already is so before it; only what
    /// comes after runs it.
    Since(String),
    /// Waiting for the person to turn it on.
    Proposed,
    On(String),
    PausedByThePerson,
}

impl Stands {
    /// What of its row it sets, and as the record says it.
    fn set(&self) -> (Set, Vec<(String, Json)>) {
        let none = None::<String>;
        let said = |fields: Json| match fields {
            Json::Fields(fields) => fields,
            _ => Vec::new(),
        };
        match self {
            Self::AsItDid => (set!("automations";), Vec::new()),
            Self::Since(at) => (
                set!("automations"; "since" => at.clone()),
                said(fields! { "since" => at.as_str() }),
            ),
            Self::Proposed => (
                set!("automations"; "state" => "proposed".to_owned(), "since" => none.clone(), "paused_by" => none.clone(), "pause_reason" => none),
                said(
                    fields! { "state" => "proposed", "since" => Json::Null, "pausedBy" => Json::Null, "pauseReason" => Json::Null },
                ),
            ),
            Self::On(at) => (
                set!("automations"; "state" => "on".to_owned(), "since" => at.clone(), "paused_by" => none.clone(), "pause_reason" => none),
                said(
                    fields! { "state" => "on", "since" => at.as_str(), "pausedBy" => Json::Null, "pauseReason" => Json::Null },
                ),
            ),
            Self::PausedByThePerson => (
                set!("automations"; "state" => "paused".to_owned(), "paused_by" => "person".to_owned(), "pause_reason" => none),
                said(
                    fields! { "state" => "paused", "pausedBy" => "person", "pauseReason" => Json::Null },
                ),
            ),
        }
    }
}

/// Keeps a definition, by its number.
fn keep(
    writing: &Writing<'_>,
    (automation_id, project_id): (&str, &str),
    (definition, number): (&Definition, i64),
    actor_id: &str,
) -> Result<(), ActError> {
    writing.insert(&set!("automation_definitions";
        "automation_id" => automation_id.to_owned(),
        "project_id" => project_id.to_owned(),
        "number" => number,
        "name" => definition.name().to_owned(),
        "prompt" => definition.prompt().to_owned(),
        "parts" => definition.parts(),
        "made_by_actor_id" => actor_id.to_owned(),
        "made_at" => writing.timestamp()?,
    ))?;
    Ok(())
}

fn fitting(definition: &Definition) -> Result<(), ActError> {
    if definition.fits() {
        Ok(())
    } else {
        Err(refused(ONLY_PULL_REQUESTS))
    }
}

/// Makes a project an automation: on at once where the person says so, else waiting for them to turn it on. Its id.
pub fn make(
    writing: &Writing<'_>,
    by: By<'_>,
    project_id: &str,
    definition: &Definition,
    on: bool,
) -> Result<String, ActError> {
    let sql = "SELECT 1 FROM projects WHERE id = ?1 AND archived_at IS NULL";
    let is_there = writing.read(|connection| {
        first(connection, sql, [project_id], |_| Ok(())).map_err(ActError::from)
    })?;
    is_there.ok_or_else(|| ActError::not_found("project", project_id))?;
    fitting(definition)?;
    let id = writing.id::<kinds::Automation>()?;
    let at = writing.timestamp()?;
    writing.insert(&set!("automations";
        "id" => id.clone(),
        "project_id" => project_id.to_owned(),
        "device_id" => by.device_id.to_owned(),
        "state" => if on { "on" } else { "proposed" }.to_owned(),
        "definition" => 1_i64,
        "since" => on.then(|| at.clone()),
        "made_by_actor_id" => by.actor_id.to_owned(),
        "created_at" => at.clone(),
        "updated_at" => at,
    ))?;
    keep(writing, (&id, project_id), (definition, 1), by.actor_id)?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Automation,
        aggregate_id: &id,
        revision: 1,
        kind: "automation.made",
        payload: fields! { "name" => definition.name(), "on" => on },
        actor_id: by.actor_id,
        command_id: None,
    })?;
    Ok(id)
}

/// Makes one an agent proposes: it waits for the person to turn it on from its card, which says when it would first run.
pub fn propose(
    writing: &Writing<'_>,
    by: By<'_>,
    at: &At,
    definition: &Definition,
) -> Result<String, ActError> {
    let id = make(writing, by, &at.project_id, definition, false)?;
    cards::add(writing, at, &id, (definition, 1), &Shows::default())?;
    Ok(id)
}

/// Keeps a new definition and makes it the automation's, with how it now stands.
fn define(
    writing: &Writing<'_>,
    row: &Automation,
    definition: &Definition,
    actor_id: &str,
    stands: &Stands,
) -> Result<(), ActError> {
    fitting(definition)?;
    // Starting over, or off, what came before and hasn't begun never will.
    if !matches!(stands, Stands::AsItDid) {
        misses_what_came(writing, row)?;
    }
    let number = row.revision + 1;
    keep(
        writing,
        (&row.id, &row.project_id),
        (definition, number),
        actor_id,
    )?;
    let (set, said) = stands.set();
    let set =
        set.and(set!("automations"; "definition" => number, "updated_at" => writing.timestamp()?));
    let mut payload = vec![("definition".to_owned(), Json::from(number))];
    payload.extend(said);
    let fact = ("automation.changed", Json::Fields(payload));
    becomes(writing, row, &set, fact, actor_id)
}

/// Where one on all along stands with another definition: starting over where it runs at another time, or as something else
/// happens.
fn on_all_along(
    writing: &Writing<'_>,
    row: &Automation,
    definition: &Definition,
) -> Result<Stands, ActError> {
    let was = row.definition().and_then(|was| Definition::of(&was));
    if row.state == "on" && definition.starts_anew(was.as_ref()) {
        return Ok(Stands::Since(writing.timestamp()?));
    }
    Ok(Stands::AsItDid)
}

/// The person's change of what one is.
pub fn change(
    writing: &Writing<'_>,
    actor_id: &str,
    automation_id: &str,
    definition: &Definition,
) -> Result<(), ActError> {
    let row = load(writing, automation_id)?;
    let stands = on_all_along(writing, &row, definition)?;
    define(writing, &row, definition, actor_id, &stands)
}

/// The automation an agent changes, as the agent read it.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub automation_id: &'a str,
    pub revision: i64,
}

/// What came of an agent's change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    /// It reaches further than before, so it waits for the person to turn it on again.
    pub waits: bool,
}

/// An agent's change of what one is, shown on a card with what it was: anything but a shorter time waits for the person to turn
/// it on again. The change is of what the agent read: one changed since is left as it is.
pub fn change_for(
    writing: &Writing<'_>,
    actor_id: &str,
    at: &At,
    seen: Seen<'_>,
    definition: &Definition,
) -> Result<Changed, ActError> {
    let row = load(writing, seen.automation_id)?;
    if row.revision != seen.revision {
        return Err(refused(format!(
            "“{}” changed as you asked, so nothing of it was changed. Call it again.",
            row.name
        )));
    }
    let was = defined(&row)?;
    let waits = row.state != "proposed" && definition.widens(&was);
    let stands = if waits {
        Stands::Proposed
    } else {
        Stands::AsItDid
    };
    let approved = writing.read(|connection| {
        approved_before(connection, &row.id, row.revision).map_err(ActError::from)
    })?;
    define(writing, &row, definition, actor_id, &stands)?;
    let shows = Shows {
        was: Some((&was, &row.state)),
        approved: approved.as_ref(),
        asks: None,
    };
    let now = (definition, row.revision + 1);
    cards::add(writing, at, &row.id, now, &shows)?;
    Ok(Changed { waits })
}

/// The person's Undo on a card showing an agent's change, only where the automation is what that change made of it: one that is
/// something else since is left, and what of it differs is said, as it would go back unsaid. It leaves on nothing the person
/// hasn't said yes to, and turns on nothing paused since.
pub fn undo(writing: &Writing<'_>, actor_id: &str, item_id: &str) -> Result<(), ActError> {
    let Some(card) = cards::was(writing, item_id)? else {
        return Ok(());
    };
    let row = load(writing, &card.automation_id)?;
    let now = row.definition().and_then(|now| Definition::of(&now));
    // By what it is, not by how often it changed: back as this change left it, nothing is lost.
    let since = match (&card.became, &now) {
        (Some(became), Some(now)) => Some(became.differing(now)),
        _ => None,
    };
    if since.as_ref().is_none_or(|since| !since.is_empty()) {
        let what = since.map_or_else(String::new, |since| format!(": {}", listed(&since)));
        return Err(refused(format!(
            "“{}” changed again since this{what}. Undoing it would lose that, so nothing was undone. Change it in Automations.",
            row.name
        )));
    }
    let was = (card.definition)
        .ok_or_else(|| refused(format!("“{}” can't be read; make it again.", row.name)))?;
    let made = card.made.unwrap_or(row.revision);
    let (is_theirs, is_paused_since) = writing.read(|connection| {
        let is_theirs = said_yes_to(connection, &row.id, &was)?;
        let is_paused_since = paused_since(connection, &row.id, made)?;
        Ok::<_, ActError>((is_theirs, is_paused_since))
    })?;
    // Off as this change had it wait, rather than another since.
    let waited = (card.became.as_ref()).is_some_and(|became| became.widens(&was));
    let stood = card.state.as_deref().filter(|_| waited && !is_paused_since);
    let stands = match (stood, row.state.as_str()) {
        // It stands where it stood.
        (Some("on"), "proposed") if is_theirs => Stands::On(writing.timestamp()?),
        (Some("paused"), "proposed") if is_theirs => Stands::PausedByThePerson,
        (_, "proposed") => Stands::AsItDid,
        // On or paused since, it stays so.
        _ if is_theirs => on_all_along(writing, &row, &was)?,
        // The person never said yes to what it was, so it waits for them, wherever it stands.
        _ => Stands::Proposed,
    };
    define(writing, &row, &was, actor_id, &stands)?;
    cards::undone(writing, item_id, &row.id)
}
