//! The line for a branch as one card in its thread (`showCard`, packages/runtime/src/coordinator/mergeLine.ts), kept current in
//! place: each pull request in order with where it stands, written again only when something in it changed, never as a line of
//! chat. Once all have merged it stays as it was, and a later ask starts a card of its own.

use std::collections::{HashMap, HashSet};

use althar_connectors::json::Num;
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::items::{At, add_item, update_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError, content};
use serde::{Deserialize, Serialize};

use super::Line;
use super::entries::Entry;
use super::look::or_null;
use super::notes::Notes;
use crate::changes::records::json_of;
use crate::errands::seen_in;

/// One pull request in the line's card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    number: Num,
    title: String,
    url: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

/// Where a pull request stands as just read, for its row.
#[derive(Clone, Debug)]
pub struct Stands {
    pub state: &'static str,
    pub reason: Option<String>,
    pub title: Option<String>,
}

#[derive(Deserialize)]
struct Content {
    key: Option<String>,
    branch: Option<String>,
    #[serde(default)]
    rows: Vec<Shown>,
}

/// A card of a line's, as it is.
struct Card {
    id: String,
    thread_id: String,
    key: String,
    branch: Option<String>,
    rows: Vec<Shown>,
}

/// The project's cards of its lines, newest first.
fn cards_of(connection: &Connection, project_id: &str) -> Result<Vec<Card>, ReadError> {
    let kept: Vec<Option<Card>> = rows(
        connection,
        "SELECT id, thread_id, content FROM thread_items WHERE project_id = ?1 AND kind = 'merge_line' ORDER BY rowid DESC",
        [project_id],
        |row| {
            let content = serde_json::from_str(&row.get::<_, String>(2)?).ok();
            let Some(Content {
                key: Some(key),
                branch,
                rows,
            }) = content
            else {
                return Ok(None);
            };
            Ok(Some(Card {
                id: row.get(0)?,
                thread_id: row.get(1)?,
                key,
                branch,
                rows,
            }))
        },
    )?;
    Ok(kept.into_iter().flatten().collect())
}

/// Each line whose newest card still shows something on its way: what was called off comes off it, with nothing waiting any
/// more.
pub fn moving(connection: &Connection, project_id: &str) -> Result<Vec<String>, ReadError> {
    let mut newest: Vec<Card> = Vec::new();
    for card in cards_of(connection, project_id)? {
        if !newest.iter().any(|one| one.key == card.key) {
            newest.push(card);
        }
    }
    let goes = |card: &Card| card.rows.iter().any(|row| row.state != "merged");
    let lines = newest.into_iter().rev().filter(goes);
    Ok(lines.map(|card| card.key).collect())
}

/// Shows a line as it stands now: `here` in the order it merges, each as `now` says it was just read.
fn show(
    writing: &Writing<'_>,
    (project_id, key): (&str, &str),
    here: &[Entry],
    now: &HashMap<String, Stands>,
    default_branch: Option<&str>,
) -> Result<(), ActError> {
    let first = here.first();
    let (cards, notes) = seen_in(writing, |connection| {
        Ok((
            cards_of(connection, project_id)?,
            Notes::of(connection, key)?,
        ))
    })?;
    // With nothing waiting any more, it is the card's own thread that says where it is.
    let latest = cards.into_iter().find(|card| {
        card.key == key && first.is_none_or(|first| first.thread_id == card.thread_id)
    });
    let latest = latest.as_ref();
    let thread = first.map(|first| &first.thread_id);
    let Some(thread_id) = thread.or(latest.map(|card| &card.thread_id)) else {
        return Ok(());
    };
    // A card whose pull requests all merged is what happened: a new ask is a card of its own.
    let fresh = latest.is_some_and(|latest| {
        let knows = |entry: &Entry| {
            latest
                .rows
                .iter()
                .any(|row| row.number == entry.request.number)
        };
        latest.rows.iter().all(|row| row.state == "merged") && !here.iter().all(knows)
    });
    let before: &[Shown] = match latest {
        Some(latest) if !fresh => &latest.rows,
        _ => &[],
    };
    let landed: HashSet<String> = (notes.all("landed"))
        .filter_map(|note| note.number("number"))
        .map(|number| Num(number).to_string())
        .collect();
    let waits = |row: &Shown| here.iter().any(|entry| entry.request.number == row.number);
    // What landed or was taken out of the line is history, in the place it had: it merged, or it was taken out and the person
    // was told so.
    let history = before.iter().filter(|row| {
        !waits(row) && (row.state == "merged" || landed.contains(&row.number.to_string()))
    });
    let mut shown: Vec<Shown> = history
        .map(|row| Shown {
            state: "merged".to_owned(),
            reason: None,
            ..row.clone()
        })
        .collect();
    // What is still in the line, in the order it merges now, which a "now" ask changes.
    shown.extend(here.iter().map(|entry| {
        let number = entry.request.number;
        let got = now.get(&entry.errand_id);
        let was = before.iter().rev().find(|row| row.number == number);
        let title = got.and_then(|got| got.title.clone());
        let title = title.or_else(|| was.map(|row| row.title.clone()));
        let state = got.map(|got| got.state.to_owned());
        let state = state.or_else(|| was.map(|row| row.state.clone()));
        Shown {
            number,
            title: (title.or_else(|| entry.request.title.clone())).unwrap_or_default(),
            url: entry.target.clone(),
            state: state.unwrap_or_else(|| "waiting".to_owned()),
            reason: got.and_then(|got| got.reason.clone()),
        }
    }));
    let branch = match default_branch {
        None => latest
            .filter(|_| !fresh)
            .and_then(|card| card.branch.as_deref()),
        Some(default) => first
            .map(|first| first.branch.as_str())
            .filter(|it| *it != default),
    };
    // Nothing left on a card that showed some, as when the last one waiting was called off: it shows nothing now, so the
    // thread's merging line lets go of it too.
    if shown.is_empty() && before.is_empty() {
        return Ok(());
    }
    if let Some(latest) = latest.filter(|_| !fresh)
        && latest.branch.as_deref() == branch
        && latest.rows == shown
    {
        return Ok(());
    }
    let content = content!(MergeLine;
        "key" => key,
        "branch" => or_null(branch),
        "rows" => Json::List(shown.iter().map(json_of).collect()),
    );
    match latest.filter(|_| !fresh) {
        Some(latest) => {
            update_item(writing, project_id, &latest.id, &content)?;
        }
        None => {
            add_item(writing, &At::of(project_id, thread_id), &content)?;
        }
    }
    Ok(())
}

impl Line {
    pub(super) async fn show_card(
        &self,
        (project_id, key): (&str, &str),
        here: Vec<Entry>,
        now: HashMap<String, Stands>,
        default_branch: Option<String>,
    ) {
        let (project, key) = (project_id.to_owned(), key.to_owned());
        let showing = move |writing: &Writing<'_>| {
            show(
                writing,
                (&project, &key),
                &here,
                &now,
                default_branch.as_deref(),
            )
        };
        if let Err(error) = self.ledger.write(None, showing).await {
            tracing::warn!(%error, "Could not show the merge line");
        }
    }
}
