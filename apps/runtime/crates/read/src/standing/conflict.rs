//! Where a task's latest conflict stands for its card (`conflictStanding`, packages/runtime/src/workflow/conflicts/
//! changeConflicts.ts): its lead at it, its merge's checks awaited, handed back to the person, about to go to its lead, or
//! not sent and why.

use std::path::PathBuf;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::Value;

use super::facts::{Facts, unless_off};
use super::looked_for::Unsent;
use crate::json::{parse, text, text_or_none};

/// How a round ended that was under way as Althar stopped, which wasn't its lead's to fail.
const STOPPED_MIDWAY: &str = "Althar stopped while the lead was resolving it.";

#[derive(Clone, Debug, PartialEq)]
pub enum Conflict {
    /// Its lead at it, fixing the checks on its merge where `checks`.
    Resolving {
        checks: bool,
    },
    /// Waiting on the checks of the merge it pushed.
    Checking,
    HandedBack(String),
    /// About to go to its lead as Althar next looks at it.
    Due,
    /// Not asked of its lead, and why.
    Unsent(String),
    /// Not looked at here for whether it conflicts, and why.
    Unchecked(String),
}

struct Round {
    id: String,
    state: String,
    url: Option<String>,
    conflicts: Vec<Value>,
    ended: Option<Vec<Value>>,
    failure: Option<String>,
    pushed: bool,
}

/// While a look the person asked for is under way, what kept the last one from looking, asking or resolving isn't said: it shows
/// as pressed until that look says.
pub fn standing(facts: &Facts<'_>, task_id: &str) -> Result<Option<Conflict>, ReadError> {
    let stands = round_standing(facts, task_id)?;
    let said_again = |stands: &Conflict| {
        !matches!(
            stands,
            Conflict::Unchecked(_) | Conflict::Unsent(_) | Conflict::HandedBack(_)
        ) || !facts.looked_for.is_asked(task_id)
    };
    Ok(stands.filter(said_again))
}

fn round_standing(facts: &Facts<'_>, task_id: &str) -> Result<Option<Conflict>, ReadError> {
    let list = |kept: &str| parse(kept).as_array().cloned();
    let round = first(
        facts.connection,
        "SELECT state, pull_request_url, conflicts, ended, failure, pushed_head IS NOT NULL, id FROM conflict_resolutions
            WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Round {
                state: row.get(0)?,
                url: row.get(1)?,
                conflicts: list(&row.get::<_, String>(2)?).unwrap_or_default(),
                ended: row.get::<_, Option<String>>(3)?.and_then(|ended| list(&ended)),
                failure: row.get(4)?,
                pushed: row.get(5)?,
                id: row.get(6)?,
            })
        },
    )?;
    if let Some(round) = round.as_ref().filter(|round| round.state == "resolving") {
        // Its lead's work on its worker not come in yet, nobody is resolving it: why, beside Look again.
        let waits = facts.looked_for.waits_back(task_id);
        return Ok(Some(match waits.filter(|(of, _)| *of == round.id) {
            Some((_, why)) => Conflict::Unchecked(why),
            None => Conflict::Resolving {
                checks: round.pushed,
            },
        }));
    }
    if let Some(Unsent { why, checked, .. }) = facts.looked_for.unsent(task_id) {
        let says = if checked {
            Conflict::Unsent
        } else {
            Conflict::Unchecked
        };
        return Ok(Some(says(why)));
    }
    let Some(round) = round else {
        return due(facts, task_id, None, false);
    };
    if round.state == "checking" {
        return Ok(Some(Conflict::Checking));
    }
    // One its lead couldn't see through is still the person's while the branches are as the lead left them.
    let still = round.state == "failed" && is_as_left(facts, task_id, &round)?;
    if let Some(failure) = round.failure.as_deref().filter(|_| still) {
        let couldnt = if round.pushed {
            "fix the checks on the merge".to_owned()
        } else {
            format!(
                "resolve the conflict with {}",
                where_it_is(&round.conflicts)
            )
        };
        let why = format!("The lead couldn’t {couldnt}. {failure}");
        return Ok(Some(Conflict::HandedBack(why)));
    }
    due(facts, task_id, Some(&round), still)
}

/// Whether each of the round's branches is where it ended.
fn is_as_left(facts: &Facts<'_>, task_id: &str, round: &Round) -> Result<bool, ReadError> {
    let Some(left) = &round.ended else {
        return Ok(false);
    };
    // With no word from git, as it was left.
    if !facts.details {
        return Ok(true);
    }
    let worktrees: Vec<(String, String)> = rows(
        facts.connection,
        "SELECT b.slug, w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'",
        (task_id, &facts.instance.device_id),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let head_of = |slug: &str| {
        let found = worktrees.iter().rev().find(|(own, _)| own == slug);
        found
            .and_then(|(_, path)| facts.asked.head(PathBuf::from(path)))
            .unwrap_or_default()
    };
    Ok(left.iter().all(|one| {
        let slug = text(one, "repository");
        let there = (round.conflicts.iter()).any(|conflict| text(conflict, "repository") == slug);
        there && head_of(slug) == text(one, "head")
    }))
}

/// Its open pull request conflicts, as its host last said, and no round is under way or handed back: whether its lead is
/// about to be asked, or why not, so its card never offers the person a button for it without saying why. Not where its
/// branch merged cleanly here as Althar last looked at its head, its host saying it conflicts all the same: nothing goes to
/// the lead then. Nor on a pull request Althar no longer listens to.
fn due(
    facts: &Facts<'_>,
    task_id: &str,
    latest: Option<&Round>,
    still: bool,
) -> Result<Option<Conflict>, ReadError> {
    let open: Option<(String, String, Option<String>)> = first(
        facts.connection,
        "SELECT id, url, json_extract(snapshot, '$.headSha') AS head FROM external_links WHERE task_id = ?1 AND kind = 'change'
              AND listening = 1 AND connection_id IS NOT NULL
              AND state = 'open' AND json_extract(snapshot, '$.conflicts') = 1
            ORDER BY created_at DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((link_id, url, head)) = open else {
        return Ok(None);
    };
    if facts.looked_for.is_clean(&link_id, head.as_deref()) {
        return Ok(None);
    }
    let task: Option<(String, String, Option<i64>, Option<String>)> = first(
        facts.connection,
        "SELECT k.project_id, k.state, k.resolve_conflicts,
              (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run
            FROM tasks k WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let Some((project_id, _, own, run)) = task.filter(|(_, state, _, _)| state == "open") else {
        return Ok(None);
    };
    let unsent = |why: &str| Ok(Some(Conflict::Unsent(why.to_owned())));
    match own {
        Some(1) => {}
        Some(0) => return unsent("“Resolve conflicts automatically” is off for this task."),
        Some(_) => {
            return unsent(
                "“Resolve merge conflicts automatically” is off in the project’s settings.",
            );
        }
        None if unless_off(&facts.rules(&project_id)?, "resolveConflicts") => {}
        None => {
            return unsent(
                "“Resolve merge conflicts automatically” is off in the project’s settings.",
            );
        }
    }
    match run.as_deref() {
        // Its run still going, its lead is at work: looked at again once it ends.
        Some("admitted" | "running") => return Ok(Some(Conflict::Due)),
        None => return unsent("It has no lead yet."),
        // Whoever stopped it, the person, a command they declined, or Althar: its card says which.
        Some("suspended") => return unsent("It’s stopped."),
        Some(_) => {}
    }
    // One the lead couldn't resolve stays the person's while its branches are as it left them.
    let handed = latest.is_some_and(|round| {
        let midway = round
            .failure
            .as_deref()
            .is_some_and(|why| why.starts_with(STOPPED_MIDWAY));
        still && round.url.as_deref() == Some(url.as_str()) && !midway
    });
    Ok((!handed).then_some(Conflict::Due))
}

fn named(files: Option<&Value>) -> String {
    let files = files.and_then(Value::as_array);
    let names: Vec<&str> = (files.into_iter().flatten().filter_map(Value::as_str))
        .map(|file| file.rsplit('/').next().unwrap_or(file))
        .collect();
    let shown = names.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    match names.len() {
        0..=3 => shown,
        many => format!("{shown} and {} more", many - 3),
    }
}

/// Where it conflicts, short for a card: files by name, three at most: "main in a.ts, b.ts and 3 more" (`shortWhereLine`).
fn where_it_is(conflicts: &[Value]) -> String {
    let line = |one: &Value| {
        let branch = text_or_none(one, "branch").unwrap_or_default();
        format!("{branch} in {}", named(one.get("files")))
    };
    if let [one] = conflicts {
        return line(one);
    }
    let each = conflicts
        .iter()
        .map(|one| format!("{}’s {}", text(one, "name"), line(one)));
    each.collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::where_it_is;

    #[test]
    fn names_where_it_conflicts() {
        let one = json!({ "name": "App", "branch": "main", "files": ["src/a.ts", "b.ts", "c.ts", "d/e.ts", "f.ts"] });
        let other = json!({ "name": "Site", "branch": "trunk", "files": ["index.html"] });
        assert_eq!(
            where_it_is(std::slice::from_ref(&one)),
            "main in a.ts, b.ts, c.ts and 2 more"
        );
        assert_eq!(
            where_it_is(&[one, other]),
            "App’s main in a.ts, b.ts, c.ts and 2 more; Site’s trunk in index.html"
        );
    }
}
