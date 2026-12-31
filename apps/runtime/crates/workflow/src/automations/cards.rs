//! An automation's cards in the coordinator's thread: what it proposed, changed or asks, each kept as the automation stands.

use althar_domain::ThreadItemKind;
use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_read::automations::{Automation, all_paused};
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, content};

use super::Definition;

const KIND: ThreadItemKind = ThreadItemKind::Automation;

/// Rewrites an automation's cards with where it stands now; one showing a change keeps it, and each what it asked.
pub(super) fn refresh(writing: &Writing<'_>, automation_id: &str) -> Result<(), ActError> {
    let found = writing.read(|connection| {
        let cards: Vec<(String, String, String)> = rows(
            connection,
            "SELECT id, project_id, content FROM thread_items WHERE kind = 'automation' AND subject_id = ?1",
            [automation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        if cards.is_empty() {
            return Ok(None);
        }
        let row = Automation::standing(connection, automation_id)?;
        let paused = all_paused(connection)?;
        Ok::<_, ActError>(row.map(|row| (cards, row, paused)))
    })?;
    let Some((cards, row, paused)) = found else {
        return Ok(());
    };
    let kept = row.definition();
    let next = (kept.as_ref()).and_then(|kept| row.next_at(writing.millis(), kept, paused));
    let definition = kept.as_ref().and_then(Definition::of);
    for (item_id, project_id, kept) in cards {
        let Some(mut card) = Content::read(KIND, &kept) else {
            continue;
        };
        // A card showing what the coordinator changed keeps it; any other shows the automation as it is now.
        if card.get("was") == Some(&Json::Null)
            && let Some(definition) = &definition
        {
            card.set("definition", definition.json().clone());
            card.set("revision", row.revision);
        }
        card.set("state", row.state.as_str());
        card.set("nextAt", next.clone());
        update_item(writing, &project_id, &item_id, &card)?;
    }
    Ok(())
}

/// What a card says beside the automation itself.
#[derive(Default)]
pub(super) struct Shows<'a> {
    /// What it was before the change the card shows, and where it stood, for its Undo; the window doesn't read the second.
    pub(super) was: Option<(&'a Definition, &'a str)>,
    /// What it asks the person to do: `resume` or `run`.
    pub(super) asks: Option<&'static str>,
}

/// Adds an automation's card to a thread, and says on it where the automation stands.
pub(super) fn add(
    writing: &Writing<'_>,
    at: &At,
    automation_id: &str,
    (definition, revision): (&Definition, i64),
    shows: &Shows<'_>,
) -> Result<(), ActError> {
    let ask = shows
        .asks
        .map(|what| althar_record::fields! { "what" => what, "done" => false });
    let card = content!(Automation;
        "automationId" => automation_id,
        "definition" => definition.json().clone(),
        "was" => shows.was.map(|(was, _)| was.json().clone()),
        "ask" => ask,
        "state" => "proposed",
        "nextAt" => Json::Null,
        "revision" => revision,
        "wasState" if shows.was.map(|(_, state)| state),
    );
    add_item(writing, at, &card)?;
    refresh(writing, automation_id)
}

/// Marks the card the person answered as done.
pub(super) fn answered(writing: &Writing<'_>, item_id: Option<&str>) -> Result<(), ActError> {
    let Some((project_id, mut card)) = item_id.map(|id| read(writing, id)).transpose()?.flatten()
    else {
        return Ok(());
    };
    let Some(mut ask) = card.get("ask").cloned() else {
        return Ok(());
    };
    let Some(done) = ask.get_mut("done") else {
        return Ok(());
    };
    *done = Json::Bool(true);
    card.set("ask", ask);
    update_item(writing, &project_id, item_id.unwrap_or_default(), &card)?;
    Ok(())
}

/// A card, and its project; none where there is none by that id, or it doesn't read.
fn read(writing: &Writing<'_>, item_id: &str) -> Result<Option<(String, Content)>, ActError> {
    let sql = "SELECT project_id, content FROM thread_items WHERE id = ?1 AND kind = 'automation'";
    let found: Option<(String, String)> = writing.read(|connection| {
        let row = first(connection, sql, [item_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
        row.map_err(ActError::from)
    })?;
    Ok(found.and_then(|(project_id, kept)| Some((project_id, Content::read(KIND, &kept)?))))
}

/// What a card's Undo puts back: whose, what it was and where it stood; none where the card shows no change.
pub(super) struct Was {
    pub(super) automation_id: String,
    pub(super) definition: Json,
    pub(super) state: Option<String>,
}

/// What the card shows it was, gone where there is no such card.
pub(super) fn was(writing: &Writing<'_>, item_id: &str) -> Result<Option<Was>, ActError> {
    let sql = "SELECT 1 FROM thread_items WHERE id = ?1 AND kind = 'automation'";
    let is_there = writing
        .read(|connection| first(connection, sql, [item_id], |_| Ok(())).map_err(ActError::from))?;
    if is_there.is_none() {
        return Err(ActError::not_found("thread item", item_id));
    }
    let Some((_, card)) = read(writing, item_id)? else {
        return Ok(None);
    };
    let was = card.get("was").filter(|was| **was != Json::Null);
    Ok(was.zip(card.text_of("automationId")).map(|(was, id)| Was {
        automation_id: id.to_owned(),
        definition: was.clone(),
        state: card.text_of("wasState").map(str::to_owned),
    }))
}
