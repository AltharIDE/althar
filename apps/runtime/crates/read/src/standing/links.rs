//! A task's issues and pull requests for its card, as their external links last saw them (`linksOf`, packages/runtime/src/
//! read/queries/kit.ts): with each open pull request, how its worktree stands to it, and what waits for it to be green
//! (`whenGreenOf`, packages/runtime/src/connections/codeHosts/whenGreen.ts).

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::{Value, json};

use super::branches::{Pushing, made_from, pushing};
use super::errand_words::{merge_goes, not_merged_words};
use super::errands::{Of, kept_steps};
use super::facts::Facts;
use super::keeping::Owner;
use super::on_git::AskedAgainst;
use super::pictures::on_changes;
use crate::change::{PRODUCTS, change_of};
use crate::json::{parse, text, text_or_none, text_or_null};
use crate::merge_needs::{Change, with_pushed};

/// How long a press on its way to the merge line is said to wait without its errand kept yet.
const PRESS_ON_ITS_WAY: i64 = 10 * 60_000;
/// How a message that is a press of the person's names it.
const PRESSED: &str = "press:";
/// Why an errand the person took back ended.
const CALLED_OFF: &str = "The person called it off.";

pub struct Links {
    /// The first issue it came from, and all of them where there are several, as its card names each.
    pub issue: Value,
    pub issues: Vec<Value>,
    pub changes: Vec<Change>,
}

impl Links {
    /// The pull request a card shows: the first still open, for the person to act on, else its latest.
    pub fn shown(&self) -> Option<usize> {
        let open = (self.changes.iter()).position(|change| state_of(change) == "open");
        open.or_else(|| self.changes.len().checked_sub(1))
    }
}

/// A change's text, empty where it says none.
pub fn said<'a>(change: &'a Change, key: &str) -> &'a str {
    change.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub fn state_of(change: &Change) -> &str {
    said(change, "state")
}

struct Link {
    kind: String,
    product: String,
    key: String,
    url: String,
    seen: Value,
    listening: bool,
    connection_id: Option<String>,
}

pub fn links(facts: &Facts<'_>, task_id: &str) -> Result<Links, ReadError> {
    let found = rows(
        facts.connection,
        "SELECT kind, product, key, url, snapshot, listening, connection_id FROM external_links WHERE task_id = ?1
        ORDER BY created_at, rowid",
        [task_id],
        |row| {
            let listening: i64 = row.get(5)?;
            Ok(Link {
                kind: row.get(0)?,
                product: row.get(1)?,
                key: row.get(2)?,
                url: row.get(3)?,
                seen: parse(&row.get::<_, String>(4)?),
                listening: listening == 1,
                connection_id: row.get(6)?,
            })
        },
    )?;
    let issues: Vec<Option<Value>> =
        (found.iter().filter(|link| link.kind == "issue").map(issue)).collect();
    let mut changes: Vec<Change> = (found.iter().filter(|link| link.kind == "change"))
        .filter_map(|link| change_of(&link.seen, &link.product, link.listening))
        .collect();
    if !changes.is_empty() {
        let pushing = pushing(facts, task_id)?;
        let pictures = on_changes(facts, task_id)?;
        for change in &mut changes {
            let pictures = pictures.get(said(change, "url")).cloned();
            stands(facts, task_id, change, &pushing, pictures)?;
        }
    }
    Ok(Links {
        issue: issues.first().cloned().flatten().unwrap_or_default(),
        issues: issues.into_iter().flatten().collect(),
        changes,
    })
}

/// An issue, as a card names it; none on a tracker Althar doesn't know.
fn issue(link: &Link) -> Option<Value> {
    if !PRODUCTS.contains(&link.product.as_str()) {
        return None;
    }
    let title = text_or_null(&link.seen, "title").unwrap_or_else(|| link.key.clone());
    let mut issue =
        json!({ "product": link.product, "key": link.key, "title": title, "url": link.url });
    if let Some(connection) = &link.connection_id {
        issue["connectionId"] = connection.as_str().into();
    }
    Some(issue)
}

/// Where a pull request stands here: its repository's folder, as the record of its push says; an open one, how far that
/// branch is ahead of it: commits the person hasn't pushed yet.
fn stands(
    facts: &Facts<'_>,
    task_id: &str,
    change: &mut Change,
    pushing: &[(String, Pushing)],
    pictures: Option<Value>,
) -> Result<(), ReadError> {
    let url = said(change, "url").to_owned();
    let open = state_of(change) == "open";
    let binding = first(
        facts.connection,
        "SELECT b.slug, c.folder_id, w.name,
                (SELECT coalesce(o.name, o.branch) FROM folders o WHERE o.id = w.waits_for) AS waits_for,
                (SELECT json_extract(l.snapshot, '$.words.short') || ' ' || json_extract(l.snapshot, '$.words.prefix') ||
                    json_extract(l.snapshot, '$.number')
                  FROM folders o JOIN repository_changes oc ON oc.folder_id = o.id
                  JOIN external_links l ON l.url = oc.pull_request_url AND l.kind = 'change' AND l.task_id = w.task_id
                  -- Its change below in the same repository, as Merge finds it: a branch of that name elsewhere isn't.
                  WHERE o.task_id = w.task_id AND o.binding_id = w.binding_id AND o.branch = w.toward AND o.id <> w.id
                    AND l.state = 'open'
                  ORDER BY l.created_at DESC LIMIT 1) AS below
              FROM repository_changes c JOIN repository_bindings b ON b.id = c.binding_id
              LEFT JOIN folders w ON w.id = c.folder_id
              WHERE c.pull_request_url = ?1 ORDER BY c.updated_at DESC LIMIT 1",
        [&url],
        |row| {
            let slug: String = row.get(0)?;
            let folder: Option<String> = row.get(1)?;
            let name: Option<String> = row.get(2)?;
            let (waits_for, below): (Option<String>, Option<String>) = (row.get(3)?, row.get(4)?);
            // The change it belongs to: everything hangs on the change, never on a folder.
            let of = folder.map(|folder| {
                let mut of = json!({ "id": folder, "name": name });
                for (key, one) in [("below", below), ("waitsFor", waits_for)] {
                    if let Some(one) = one.filter(|_| open) {
                        of[key] = one.into();
                    }
                }
                of
            });
            Ok((slug, of))
        },
    )?;
    if let Some((slug, of)) = binding {
        change.insert("slug".to_owned(), slug.into());
        if let Some(of) = of {
            change.insert("change".to_owned(), of);
        }
    }
    if !open {
        return Ok(());
    }
    if let Some((_, one)) = pushing.iter().find(|(of, _)| *of == url) {
        let mut held = json!({ "held": one.held });
        if one.ship {
            held["ship"] = true.into();
        }
        change.insert("pushing".to_owned(), held);
    }
    if let Some(pictures) = pictures {
        change.insert("screenshots".to_owned(), pictures);
    }
    let number = change
        .get("number")
        .map(Value::to_string)
        .unwrap_or_default();
    let short = format!("{}{number}", said(change, "prefix"));
    if let Some(green) = when_green(facts, &url, task_id, &short)? {
        change.insert("whenGreen".to_owned(), green);
    }
    if facts.details {
        against(facts, task_id, change, &url)?;
    }
    with_pushed(change);
    Ok(())
}

/// How its repository's worktree, as the record of the push says, stands to its head; the task's first, where it doesn't.
fn against(
    facts: &Facts<'_>,
    task_id: &str,
    change: &mut Change,
    url: &str,
) -> Result<(), ReadError> {
    let here: Option<(String, Option<String>, Option<String>, String)> = first(
        facts.connection,
        "SELECT w.path, (SELECT c.head_commit FROM repository_changes c WHERE c.pull_request_url = ?3
                      ORDER BY c.updated_at DESC LIMIT 1) AS head_commit, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base, w.project_id
                  FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
                  WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state = 'ready'
                    -- Switched to another change's branch, its folder says nothing of this one.
                    AND NOT EXISTS (SELECT 1 FROM folders a WHERE a.state = 'away'
                      AND a.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?3 LIMIT 1))
                  ORDER BY w.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?3 LIMIT 1) DESC,
                    b.created_at, b.rowid
                  LIMIT 1",
        (task_id, &facts.instance.device_id, url),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let Some((path, sent, base, project_id)) = here else {
        return Ok(());
    };
    let head = change
        .get("head")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let made_from = made_from(facts.connection, &[head.as_ref(), sent.as_ref()])?;
    let asked = AskedAgainst {
        path: path.into(),
        head,
        sent,
        base,
        made_from,
        owner: Owner {
            task_id: task_id.to_owned(),
            project_id,
        },
    };
    if let Some(found) = facts.asked.against(asked) {
        change.insert("localHead".to_owned(), found.local_head.into());
        change.insert("unpushed".to_owned(), found.unpushed.into());
        change.insert("diverged".to_owned(), found.diverged.unwrap_or_default());
    }
    Ok(())
}

/// Merge when checks pass: waiting while a merge errand of the line's waits on it, however it was asked for; sent back
/// where a press's came back without merging, or where one still kept can't go on, with why, until the next press.
fn when_green(
    facts: &Facts<'_>,
    url: &str,
    task_id: &str,
    short: &str,
) -> Result<Option<Value>, ReadError> {
    let kept = kept_steps(facts.connection, Of::PullRequest { url, task_id })?;
    let noted: Option<(Value, String)> = first(
        facts.connection,
        "SELECT payload, observed_at FROM observations WHERE subject_type = 'merge_line' AND subject_id = ?1
        AND kind = 'press' ORDER BY rowid DESC LIMIT 1",
        [format!("press {}", url.to_lowercase())],
        |row| Ok((parse(&row.get::<_, String>(0)?), row.get(1)?)),
    )?;
    let (last, at) = noted.unwrap_or_default();
    let press = text_or_none(&last, "press");
    let state = text(&last, "state");
    let said = |state: &str, reason: Option<&str>| {
        let mut said = json!({ "state": state });
        for (key, one) in [("reason", reason), ("press", press)] {
            if let Some(one) = one {
                said[key] = one.into();
            }
        }
        Ok(Some(said))
    };
    // Waiting, said to the person's latest press of it, which may have joined an errand kept before (its own or an agent's).
    if let Some(open) = kept.iter().rev().find(|errand| merge_goes(errand)) {
        let mut waiting = json!({ "state": "waiting", "errand": open.id });
        if let Some(head) = &open.head {
            waiting["head"] = head.as_str().into();
        }
        let press = press.filter(|_| state == "asked");
        if let Some(press) = press.or_else(|| open.message_id.strip_prefix(PRESSED)) {
            waiting["press"] = press.into();
        }
        return Ok(Some(waiting));
    }
    let stuck = kept
        .iter()
        .rev()
        .find_map(|errand| not_merged_words(errand, short));
    if let Some(stuck) = stuck {
        return said("sent_back", Some(&stuck));
    }
    if state == "asked" {
        // The errand the press kept, or joined: ended, its end is the press's, said to it.
        let ended: Option<(String, Option<String>)> = first(
            facts.connection,
            "SELECT state, reason FROM errands WHERE id = ?1 OR message_id = ?2 ORDER BY created_at DESC, rowid DESC LIMIT 1",
            (
                text(&last, "errand"),
                press.map(|press| format!("{PRESSED}{press}")),
            ),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if let Some((ended, reason)) = ended {
            let reason = reason.filter(|reason| {
                ["cancelled", "paused"].contains(&ended.as_str()) && reason != CALLED_OFF
            });
            return match reason {
                Some(reason) => said("sent_back", Some(&reason)),
                None => Ok(None),
            };
        }
        // A press on its way to the line, kept only so long: one a restart cut short is no longer said to wait.
        if facts.is_within(Some(&at), PRESS_ON_ITS_WAY) {
            return said("waiting", None);
        }
    }
    match text_or_none(&last, "reason") {
        Some(reason) if state == "sent_back" => said("sent_back", Some(reason)),
        _ => Ok(None),
    }
}
