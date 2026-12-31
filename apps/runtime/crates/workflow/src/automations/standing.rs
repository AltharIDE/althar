//! Where an automation stands: turned on, paused and deleted, one at a time; and all of them held at once.

use althar_kit::errors::{DraftChangedWhat, ErrorCode};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Set, Writing, fields, set};
use althar_rt_place::settings as kept;
use althar_rt_read::automations::Automation;
use althar_rt_store::items::At;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::cards::{self, Asks, Shows};
use super::running::misses_what_came;
use super::{becomes, defined, is_approved, load, unseen};

/// Moves one to where it stands now.
fn stand(
    writing: &Writing<'_>,
    actor_id: &str,
    row: &Automation,
    set: Set,
    kind: &'static str,
) -> Result<(), ActError> {
    let set = set.and(set!("automations"; "updated_at" => writing.timestamp()?));
    // Turned on, it is this definition that is.
    let said = match kind {
        "automation.turned_on" => fields! { "definition" => row.revision },
        _ => Json::Fields(Vec::new()),
    };
    becomes(writing, row, &set, (kind, said), actor_id)
}

/// Turns one on, as the person saw it: a change since, the coordinator's, refuses their press. From a card that asks, it is
/// only one paused, and as the card asked, whatever the window sent. The card they answered, where they did, is done.
pub fn turn_on(
    writing: &Writing<'_>,
    actor_id: &str,
    automation_id: &str,
    item_id: Option<&str>,
    seen: Option<i64>,
) -> Result<(), ActError> {
    let asks = cards::asks(writing, item_id)?;
    let row = load(writing, automation_id)?;
    let is_seen = match asks {
        Asks::Nothing => seen.is_none_or(|seen| seen == row.revision),
        Asks::About(revision) => revision == row.revision && row.state != "proposed",
        Asks::Unapproved => false,
    };
    if !is_seen {
        let what = DraftChangedWhat::Automation;
        return Err(ErrorCode::DraftChanged { what }.into());
    }
    if row.state != "on" {
        let on = set!("automations";
            "state" => "on".to_owned(),
            "since" => writing.timestamp()?,
            "paused_by" => None::<String>,
            "pause_reason" => None::<String>,
        );
        stand(writing, actor_id, &row, on, "automation.turned_on")?;
    }
    cards::answered(writing, item_id)
}

/// Pauses one that is on, or that paused itself, which is then the person's to turn on again. A run under way finishes.
pub fn pause(writing: &Writing<'_>, actor_id: &str, automation_id: &str) -> Result<(), ActError> {
    let row = load(writing, automation_id)?;
    if !matches!(row.state.as_str(), "on" | "paused") {
        return Ok(());
    }
    misses_what_came(writing, &row)?;
    let paused = set!("automations";
        "state" => "paused".to_owned(),
        "paused_by" => "person".to_owned(),
        "pause_reason" => None::<String>,
    );
    stand(writing, actor_id, &row, paused, "automation.paused")
}

/// Pauses one that is on by itself, saying why: the person turns it on again. One gone since, deleted or its project archived,
/// is nothing to pause, and the run that ended ends all the same.
pub(super) fn pause_itself(
    writing: &Writing<'_>,
    system_id: &str,
    automation_id: &str,
    why: &str,
) -> Result<(), ActError> {
    let row = writing
        .read(|connection| Automation::there(connection, automation_id).map_err(ActError::from))?;
    let Some(row) = row.filter(|row| row.state == "on") else {
        return Ok(());
    };
    misses_what_came(writing, &row)?;
    let paused = set!("automations";
        "state" => "paused".to_owned(),
        "paused_by" => "itself".to_owned(),
        "pause_reason" => why.to_owned(),
    );
    stand(writing, system_id, &row, paused, "automation.paused_itself")
}

/// Deletes one: its tasks and its history stay.
pub fn remove(writing: &Writing<'_>, actor_id: &str, automation_id: &str) -> Result<(), ActError> {
    let row = load(writing, automation_id)?;
    let deleted = set!("automations";
        "state" => "deleted".to_owned(),
        "paused_by" => None::<String>,
        "pause_reason" => None::<String>,
    );
    stand(writing, actor_id, &row, deleted, "automation.deleted")
}

/// Whether its reviews post themselves once drafted, as the person said on its first.
pub fn set_posts_reviews(
    writing: &Writing<'_>,
    actor_id: &str,
    automation_id: &str,
    on: bool,
) -> Result<(), ActError> {
    let row = load(writing, automation_id)?;
    if row.posts_reviews == on {
        return Ok(());
    }
    let posts = set!("automations"; "posts_reviews" => i64::from(on));
    stand(
        writing,
        actor_id,
        &row,
        posts,
        "automation.posts_reviews_set",
    )
}

/// Pauses every automation, or lets them go on: none starts meanwhile, and each card's next time changes with it.
pub fn set_all_paused(writing: &Writing<'_>, paused: bool) -> Result<(), ActError> {
    kept::keep_automations_paused(writing, paused)?;
    let on: Vec<String> = writing.read(|connection| {
        let sql = "SELECT id FROM automations WHERE state = 'on'";
        rows(connection, sql, [], |row| row.get(0)).map_err(ActError::from)
    })?;
    for id in on {
        cards::refresh(writing, &id)?;
    }
    kept::say(writing, "automationsPaused")?;
    Ok(())
}

/// What an agent asks the person to do of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Turn on again one that is paused.
    Resume,
    /// Run it once now.
    Run,
}

/// Asks the person on a card, of one as they approved it: the card says only its name and when it runs, so what they haven't
/// said yes to waits on a card that shows it whole.
pub fn ask(
    writing: &Writing<'_>,
    at: &At,
    automation_id: &str,
    asked: Asked,
) -> Result<(), ActError> {
    let row = load(writing, automation_id)?;
    let definition = defined(&row)?;
    let approved = writing.read(|connection| {
        is_approved(connection, &row.id, row.revision).map_err(ActError::from)
    })?;
    if !approved {
        return Err(unseen(&row.name));
    }
    let shows = Shows {
        asks: Some(match asked {
            Asked::Resume => "resume",
            Asked::Run => "run",
        }),
        ..Shows::default()
    };
    cards::add(writing, at, &row.id, (&definition, row.revision), &shows)
}

/// A project's automation by its id or its name, the newest of that name.
pub fn find(
    connection: &Connection,
    project_id: &str,
    named: &str,
) -> Result<Automation, ReadError> {
    let wanted = trim(named);
    let sql = "SELECT a.id FROM automations a JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
        WHERE a.project_id = ?1 AND a.state <> 'deleted' AND (a.id = ?2 OR lower(d.name) = lower(?2))
        ORDER BY a.created_at DESC LIMIT 1";
    let found: Option<String> = first(connection, sql, [project_id, wanted], |row| row.get(0))?;
    let id = found.ok_or_else(|| ReadError::Refused {
        by: "AutomationRefused",
        words: format!(
            "The project has no automation called {wanted}. list_automations lists them."
        ),
    })?;
    Automation::load(connection, &id)
}
