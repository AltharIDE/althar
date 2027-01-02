//! News of issues: those the coordinator drafted, the changes to issues on cards in its thread, and those Althar moved as
//! their tasks started.

use althar_record::json::Json;
use althar_record::rusqlite::params;
use althar_rt_store::ReadError;
use althar_rt_store::items::change_words::{Entry, change_words};
use althar_rt_store::items::changes_sent::{self, still_there};
use althar_rt_store::reads::{first, rows};

use super::{Since, each_once, read_json, text};

/// An event on a draft or a card: its id, what happened and who did it.
struct Heard {
    id: String,
    kind: String,
    actor_id: String,
}

/// The project's events of `aggregate`, of the kinds given (their names after its own, as SQL lists them).
fn heard(since: Since<'_>, aggregate: &str, kinds: &str) -> Result<Vec<Heard>, ReadError> {
    let sql = format!(
        "SELECT aggregate_id, type, actor_id FROM record_events
      WHERE project_id = ?1 AND aggregate_type = '{aggregate}' AND sequence > ?2 AND type IN ({kinds})
      ORDER BY sequence"
    );
    rows(
        since.connection,
        &sql,
        params![since.project_id, since.sequence],
        |row| {
            Ok(Heard {
                id: row.get(0)?,
                kind: row.get(1)?,
                actor_id: row.get(2)?,
            })
        },
    )
}

struct Draft {
    title: String,
    state: String,
    container: String,
    tracker: String,
    key: Option<String>,
    url: Option<String>,
    error: Option<String>,
    drafted: Option<String>,
    doubted: bool,
}

fn draft_of(since: Since<'_>, draft_id: &str) -> Result<Option<Draft>, ReadError> {
    first(
        since.connection,
        "SELECT d.title, d.state, d.container_name, d.tracker_name, d.issue_key, d.issue_url, d.error,
          (SELECT json_extract(payload, '$.title') FROM record_events WHERE aggregate_id = d.id AND type = 'issue_draft.drafted') AS drafted,
          -- Whether a try to file it ever ended unsure: that issue may be on the tracker, whatever became of the draft since.
          EXISTS (SELECT 1 FROM record_events WHERE aggregate_id = d.id AND type = 'issue_draft.uncertain') AS doubted
        FROM issue_drafts d WHERE d.id = ?1
          -- A lead's drafts are its own: it hears of them, and the coordinator didn't draft them.
          AND d.thread_id IN (SELECT id FROM threads WHERE kind = 'coordinator')",
        [draft_id],
        |row| {
            Ok(Draft {
                title: row.get(0)?,
                state: row.get(1)?,
                container: row.get(2)?,
                tracker: row.get(3)?,
                key: row.get(4)?,
                url: row.get(5)?,
                error: row.get(6)?,
                drafted: row.get(7)?,
                doubted: row.get(8)?,
            })
        },
    )
}

impl Draft {
    /// Its line, as it now stands; changed by the person, it is told by what it says now, and what it said when drafted.
    /// None where nothing of it is news.
    fn line(self, changed: bool) -> Option<String> {
        let Self { title, tracker, .. } = &self;
        let was = (self.drafted.as_ref())
            .filter(|drafted| changed && *drafted != title)
            .map_or_else(String::new, |drafted| {
                format!(" (you drafted it as “{drafted}”)")
            });
        let edited = if changed {
            " The person changed it before filing it."
        } else {
            ""
        };
        let error = self.error.as_deref().unwrap_or_default();
        Some(match self.state.as_str() {
            "filed" => {
                let key = self.key.as_deref().unwrap_or_default();
                let url = self.url.as_deref().unwrap_or_default();
                format!(
                    "- The issue “{title}”{was} is filed on {tracker}, in {}, as {key}: {url}.{edited}",
                    self.container
                )
            }
            "discarded" if self.doubted => format!(
                "- The person discarded the issue “{title}”{was} without filing it again. An earlier try may \
                have reached {tracker} before its answer was lost, so it may be there; Althar doesn’t know."
            ),
            "discarded" => {
                format!("- The person discarded the issue “{title}”{was}: nothing was filed.")
            }
            "failed" => format!(
                "- The issue “{title}”{was} couldn’t be filed on {tracker}: {error} The person can file it \
                again from its card."
            ),
            "uncertain" => format!(
                "- The issue “{title}”{was} may or may not be on {tracker}: {error} The person decides once \
                they have looked."
            ),
            _ if changed => format!(
                "- The person changed the issue you drafted{was}: it now reads “{title}”, and waits on them to \
                file it."
            ),
            _ => return None,
        })
    }
}

/// What became of the issues the coordinator drafted, a line for each: the person changed one, filed it, or discarded it; or
/// filing it failed, or may have.
pub(super) fn drafted(since: Since<'_>) -> Result<Vec<String>, ReadError> {
    let kinds = "'issue_draft.changed', 'issue_draft.filed', 'issue_draft.failed', 'issue_draft.uncertain', 'issue_draft.discarded'";
    let events = heard(since, "issue_draft", kinds)?;
    let mut lines = Vec::new();
    for draft_id in each_once(events.iter().map(|event| event.id.as_str())) {
        let Some(draft) = draft_of(since, draft_id)? else {
            continue;
        };
        let changed = events.iter().any(|event| {
            event.id == draft_id
                && event.kind == "issue_draft.changed"
                && event.actor_id != since.instance.coordinator_id
        });
        lines.extend(draft.line(changed));
    }
    Ok(lines)
}

struct Card {
    changes: String,
    note: Option<String>,
    state: String,
    error: Option<String>,
    by_althar: bool,
}

/// A card's changes, as it keeps them.
fn entries_of(kept: &str) -> Result<Vec<Json>, ReadError> {
    let kept =
        Json::parse(kept).map_err(|error| ReadError::unreadable("changes to issues", error))?;
    Ok(match kept {
        Json::List(entries) => entries,
        _ => Vec::new(),
    })
}

/// What became of the changes to issues in the coordinator's thread, a line for each card, as it now stands. Its own it
/// heard as it proposed them, and what applied at once then; Althar's are said as they are offered. A lead's are its own.
pub(super) fn changed(since: Since<'_>) -> Result<Vec<String>, ReadError> {
    let kinds = "'issue_change.proposed', 'issue_change.applied', 'issue_change.failed', 'issue_change.discarded'";
    let events = heard(since, "issue_change", kinds)?;
    let mut lines = Vec::new();
    for changes_id in each_once(events.iter().map(|event| event.id.as_str())) {
        let card = first(
            since.connection,
            "SELECT c.changes, c.note, c.state, c.error, c.proposed_by FROM issue_changes c
        WHERE c.id = ?1 AND c.thread_id IN (SELECT id FROM threads WHERE kind = 'coordinator')",
            [changes_id],
            |row| {
                Ok(Card {
                    changes: row.get(0)?,
                    note: row.get(1)?,
                    state: row.get(2)?,
                    error: row.get(3)?,
                    by_althar: row.get::<_, String>(4)? == "althar",
                })
            },
        )?;
        // What it did itself, it heard from its tool.
        let own = (events.iter())
            .filter(|event| event.id == changes_id)
            .all(|event| event.actor_id == since.instance.coordinator_id);
        let Some(card) = card.filter(|_| !own) else {
            continue;
        };
        let entries = entries_of(&card.changes)?;
        let said = change_words(&entries.iter().map(Entry::of).collect::<Vec<_>>());
        let note = (card.note.as_ref()).map_or_else(String::new, |note| format!(" ({note})"));
        let error = card.error.as_deref().unwrap_or_default();
        let (whose, capital) = if card.by_althar {
            let whose = format!("Althar's change{note}");
            (whose.clone(), whose)
        } else {
            ("your change".to_owned(), "Your change".to_owned())
        };
        lines.extend(match card.state.as_str() {
            "applied" => Some(format!("- {capital} to issues is applied: {said}.")),
            "discarded" => {
                let there = still_there(
                    since.connection,
                    changes_sent::Card {
                        id: changes_id,
                        project_id: since.project_id,
                        entries: &entries.iter().collect::<Vec<_>>(),
                    },
                )?;
                let there = if there.is_empty() { " Nothing changed." } else { &there };
                Some(format!("- The person discarded {whose} to issues: {said}.{there}"))
            }
            "failed" => Some(format!("- {capital} to issues didn't all apply: {error} The person can apply it again from its card.")),
            _ if card.by_althar => Some(format!("- Althar offers, on a card in your thread: {said}{note}. It waits on the person; don't \
                propose it again.")),
            _ => None,
        });
    }
    Ok(lines)
}

/// What Althar did with the issues tasks came from as they started: moved one to In Progress, or couldn't.
pub(super) fn started(
    since: Since<'_>,
    tracker: &(dyn Fn(&str) -> String + Sync),
) -> Result<Vec<String>, ReadError> {
    let events: Vec<(String, String, String, String, String)> = rows(
        since.connection,
        "SELECT e.type, e.payload, x.product, k.slug, k.title FROM record_events e
      JOIN external_links x ON x.id = e.aggregate_id JOIN tasks k ON k.id = x.task_id
      WHERE e.project_id = ?1 AND e.aggregate_type = 'external_link' AND e.sequence > ?2
        AND e.type IN ('external_link.issue_started', 'external_link.issue_start_failed')
      ORDER BY e.sequence",
        params![since.project_id, since.sequence],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    let mut lines = Vec::new();
    for (kind, payload, product, slug, title) in events {
        let said = read_json("an issue's move", &payload)?;
        let key = text(&said, "key").unwrap_or_default();
        let tracker = tracker(&product);
        if kind != "external_link.issue_started" {
            let error = text(&said, "error").unwrap_or_default();
            lines.push(format!("- {slug} ({title}): Althar couldn’t move its issue {key} to In Progress on {tracker}: \
                {error}. It is as it was; the person can move it themselves."));
        } else if said.get("moved").and_then(serde_json::Value::as_bool) == Some(true) {
            // One someone had started already, or finished, was left as it was: nothing to tell.
            let status = said.get("status").and_then(|status| text(status, "name"));
            let status = status.unwrap_or("In Progress");
            lines.push(format!("- {slug} ({title}): as it started, Althar moved its issue {key} to {status} on {tracker}. \
                Don’t ask the person to."));
        }
    }
    Ok(lines)
}
