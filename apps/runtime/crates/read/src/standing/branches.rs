//! What a task's branches hold back from their pull requests, for its card (packages/runtime/src/workflow/changes/
//! {changeHost,changePublishing,shipping}.ts): the worktree a pull request is from, whether its lead's commits go up on
//! their own or wait, and why.

use std::path::PathBuf;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::Value;

use super::BETWEEN_AGENTS;
use super::asked::Question;
use super::facts::{Facts, unless_off};
use super::keeping::Owner;
use super::on_git::{Ahead, AskedAhead};
use super::unshipped::{Building, Seen, Shipping, Unshipped};
use crate::json::{parse, text_or_none, text_or_null};

/// A task's pull request, as its link keeps it.
pub struct Link {
    pub id: String,
    pub project_id: String,
    pub listening: bool,
    pub seen: Value,
}

impl Link {
    pub fn url(&self) -> &str {
        text_or_none(&self.seen, "url").unwrap_or_default()
    }

    pub fn is_open(&self) -> bool {
        text_or_none(&self.seen, "state") == Some("open")
    }

    fn head(&self) -> Option<String> {
        text_or_none(&self.seen, "headSha").map(str::to_owned)
    }
}

/// A task's pull requests, oldest first (`linksOf`, workflow/changes/changes.ts).
pub fn links_of(connection: &Connection, task_id: &str) -> Result<Vec<Link>, ReadError> {
    rows(
        connection,
        "SELECT id, project_id, snapshot, listening FROM external_links
            WHERE task_id = ?1 AND kind = 'change' ORDER BY created_at",
        [task_id],
        |row| {
            let snapshot: String = row.get(2)?;
            Ok(Link {
                id: row.get(0)?,
                project_id: row.get(1)?,
                listening: row.get::<_, i64>(3)? == 1,
                seen: parse(&snapshot),
            })
        },
    )
}

/// The worktree a pull request is from.
#[derive(Clone, Debug)]
pub struct Folder {
    pub id: String,
    pub path: PathBuf,
    pub branch: String,
    /// The branch its work goes into.
    pub base: String,
    /// Since when what is on it waits for Ship, or what is beneath it does.
    pub held_at: Option<String>,
}

/// The worktree of the repository a pull request is from; the task's first, where the record doesn't say. None where its folder
/// was switched to another change's branch: what is in it is that one's. With `left`, that folder all the same.
pub fn worktree_of(
    facts: &Facts<'_>,
    task_id: &str,
    url: &str,
    left: bool,
) -> Result<Option<Folder>, ReadError> {
    let found = first(
        facts.connection,
        "SELECT w.id, w.path, w.branch, coalesce(w.toward, b.default_base_ref, w.base_ref, '') AS base, w.held_at,
              EXISTS (SELECT 1 FROM folders s WHERE s.task_id = w.task_id AND s.binding_id = w.binding_id AND s.branch = w.toward
                AND s.id <> w.id AND s.reviewing IS NULL) AS stacked
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'
              AND (?4 OR NOT EXISTS (SELECT 1 FROM folders a WHERE a.task_id = w.task_id AND a.state = 'away'
                AND (a.id = w.id OR a.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?3 LIMIT 1))))
            ORDER BY w.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?3 LIMIT 1) DESC,
              b.created_at, b.rowid
            LIMIT 1",
        (task_id, &facts.instance.device_id, url, left),
        |row| {
            let folder = Folder {
                id: row.get(0)?,
                path: row.get::<_, String>(1)?.into(),
                branch: row.get(2)?,
                base: row.get(3)?,
                held_at: row.get(4)?,
            };
            Ok((folder, row.get::<_, bool>(5)?))
        },
    )?;
    let Some((mut folder, stacked)) = found else {
        return Ok(None);
    };
    // Held by what waits beneath it, it goes up only with the Ship that ships that too.
    if folder.held_at.is_none() && stacked {
        folder.held_at = held_below(facts, task_id, &folder.id, &folder.path, 0)?;
    }
    Ok(Some(folder))
}

/// Since when a change is held by the one it is stacked on, whose commits that wait for Ship it carries: a push sends a
/// branch's whole history.
pub fn held_below(
    facts: &Facts<'_>,
    task_id: &str,
    above: &str,
    path: &std::path::Path,
    depth: usize,
) -> Result<Option<String>, ReadError> {
    if depth > 8 {
        return Ok(None);
    }
    let below = first(
        facts.connection,
        "SELECT w.id, w.path, w.branch, w.held_at, w.project_id FROM folders w JOIN folders a ON a.id = ?2
            WHERE w.task_id = ?1 AND w.binding_id = a.binding_id AND w.branch = a.toward AND w.id <> a.id
              AND w.reviewing IS NULL AND w.state <> 'cleaned'
            LIMIT 1",
        (task_id, above),
        |row| {
            let path = PathBuf::from(row.get::<_, String>(1)?);
            let (id, branch): (String, String) = (row.get(0)?, row.get(2)?);
            let held_at: Option<String> = row.get(3)?;
            Ok((id, path, branch, held_at, row.get::<_, String>(4)?))
        },
    )?;
    let Some((below, its, branch, held_at, project_id)) = below else {
        return Ok(None);
    };
    let held = match held_at {
        Some(held) => Some(held),
        None => held_below(facts, task_id, &below, &its, depth + 1)?,
    };
    let Some(held) = held else {
        return Ok(None);
    };
    let open: Option<(String, Option<String>)> = first(
        facts.connection,
        "SELECT l.url, json_extract(l.snapshot, '$.headSha') AS head FROM repository_changes c
            JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
            WHERE c.folder_id = ?1 ORDER BY l.created_at DESC LIMIT 1",
        [&below],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    // Never sent, all the branch below has waits with it.
    let sent = match open {
        Some((url, head)) => sent_to(facts.connection, &project_id, &url)?.or(head),
        None => None,
    };
    let carries = facts.asked.is(Question::Carries {
        path: path.to_owned(),
        branch,
        sent,
    });
    Ok(carries.then_some(held))
}

/// The commit Althar last pushed to a pull request, as the record of its push keeps it.
fn sent_to(
    connection: &Connection,
    project_id: &str,
    url: &str,
) -> Result<Option<String>, ReadError> {
    let sent: Option<Option<String>> = first(
        connection,
        "SELECT head_commit AS head FROM repository_changes WHERE pull_request_url = ?1 AND project_id = ?2 LIMIT 1",
        (url, project_id),
        |row| row.get(0),
    )?;
    Ok(sent.flatten())
}

/// What crediting made each of these commits from (connections/codeHosts/credit.ts).
pub fn made_from(
    connection: &Connection,
    commits: &[Option<&String>],
) -> Result<Vec<(String, String)>, ReadError> {
    let mut made = Vec::new();
    for commit in commits.iter().flatten() {
        let originals: Vec<String> = rows(
            connection,
            "SELECT original FROM credited_commits WHERE credited = ?1",
            [commit],
            |row| row.get(0),
        )?;
        made.extend(
            originals
                .into_iter()
                .map(|original| ((*commit).clone(), original)),
        );
    }
    Ok(made)
}

/// How a pull request's branch stands to what it is known to have: none where git can't tell.
fn ahead(facts: &Facts<'_>, link: &Link, path: PathBuf) -> Result<Option<Ahead>, ReadError> {
    let sent = sent_to(facts.connection, &link.project_id, link.url())?;
    let head = link.head();
    let made_from = made_from(facts.connection, &[sent.as_ref(), head.as_ref()])?;
    Ok(facts.asked.ahead(AskedAhead {
        path,
        known: [sent, head].into_iter().flatten().collect(),
        made_from,
    }))
}

/// When each of a task's worktrees that is held for Ship first was, the first of them (`holdsOf`).
pub fn first_hold(facts: &Facts<'_>, task_id: &str) -> Result<Option<String>, ReadError> {
    first(
        facts.connection,
        "SELECT held_at FROM folders
            WHERE task_id = ?1 AND device_id = ?2 AND held_at IS NOT NULL ORDER BY held_at, rowid",
        (task_id, &facts.instance.device_id),
        |row| row.get(0),
    )
}

/// Whether the open pull request of a change that Althar follows doesn't have all its branch does.
pub fn is_ahead_of_open(
    facts: &Facts<'_>,
    task_id: &str,
    url: &str,
    path: PathBuf,
) -> Result<bool, ReadError> {
    let links = links_of(facts.connection, task_id)?;
    let Some(link) = links.iter().find(|link| link.url() == url) else {
        return Ok(false);
    };
    let ahead = ahead(facts, link, path)?;
    Ok(matches!(ahead, Some(Ahead::By(by)) if by > 0))
}

/// How many commits wait on the branches of a task's open pull requests that Althar follows (`shipToOpen`, unsent).
pub fn ahead_of_open(facts: &Facts<'_>, task_id: &str) -> Result<u64, ReadError> {
    let mut count = 0;
    for link in links_of(facts.connection, task_id)? {
        if !link.listening || !link.is_open() {
            continue;
        }
        let Some(folder) = worktree_of(facts, task_id, link.url(), false)? else {
            continue;
        };
        if let Some(Ahead::By(by)) = ahead(facts, &link, folder.path)? {
            count += by;
        }
    }
    Ok(count)
}

/// How a pull request stands for its lead's commits: why they wait for the person, or none as they go up.
#[derive(Clone, Debug, PartialEq)]
pub struct Pushing {
    pub held: Option<String>,
    pub ship: bool,
}

/// How each of a task's pull requests stands for its lead's commits (`pushingOf`, ADR-072), by address, read from the
/// record: held for Ship; else, where the project's rules push them on their own, going up as its lead's turn ends, or held
/// where Althar kept why since anything last went up.
pub fn pushing(facts: &Facts<'_>, task_id: &str) -> Result<Vec<(String, Pushing)>, ReadError> {
    let connection = facts.connection;
    let links = links_of(connection, task_id)?;
    let mut shown: Vec<(String, Pushing)> = Vec::new();
    if first_hold(facts, task_id)?.is_some() {
        for link in links.iter().filter(|link| link.is_open()) {
            let folder = worktree_of(facts, task_id, link.url(), false)?;
            let Some(folder) = folder.filter(|folder| folder.held_at.is_some()) else {
                continue;
            };
            let waits = !matches!(
                ahead(facts, link, folder.path)?,
                None | Some(Ahead::Gone | Ahead::By(0))
            );
            if waits {
                let held = Some("Held for Ship".to_owned());
                shown.push((link.url().to_owned(), Pushing { held, ship: true }));
            }
        }
    }
    let project: Option<String> = first(
        connection,
        "SELECT project_id FROM tasks WHERE id = ?1 AND state = 'open'",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(project) = project else {
        return Ok(shown);
    };
    if !unless_off(&facts.rules(&project)?, "pushCommits") {
        return Ok(shown);
    }
    let lead: Option<(String, Option<String>)> = first(
        connection,
        "SELECT h.id, (SELECT max(d.ended_at) FROM turn_deliveries d WHERE d.thread_id = h.id)
            FROM threads h WHERE h.task_id = ?1 AND h.kind = 'task'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let at_work = lead.as_ref().is_some_and(|(thread_id, _)| {
        let mut sessions = facts.minding.now().sessions().into_iter();
        sessions.any(|on| on.in_turn && on.thread_id == *thread_id)
    });
    let ended = lead.and_then(|(_, ended)| ended);
    let going = at_work || facts.is_within(ended.as_deref(), BETWEEN_AGENTS);
    for link in &links {
        if shown.iter().any(|(url, _)| url == link.url()) {
            continue;
        }
        // As its lead works, what it commits goes up with its turn's end, whatever held the last.
        let held: Option<Option<String>> = if at_work {
            None
        } else {
            first(
            connection,
            "SELECT json_extract(h.payload, '$.why') AS why FROM observations h
                  WHERE h.subject_type = 'external_link' AND h.subject_id = ?1 AND h.kind = 'push_held'
                    AND h.observed_at >= coalesce((SELECT max(p.observed_at) FROM observations p WHERE p.subject_type = 'external_link'
                      AND p.subject_id = ?1 AND p.kind = 'pushed'), '')
                  ORDER BY h.observed_at DESC, h.rowid DESC LIMIT 1",
            [&link.id],
            |row| row.get(0),
        )?
        };
        if held.is_some() || going {
            let held = held.flatten();
            shown.push((link.url().to_owned(), Pushing { held, ship: false }));
        }
    }
    Ok(shown)
}

/// What the task's branches have after their last pull request merged or closed (`unshippedOf`).
pub fn unshipped(facts: &Facts<'_>, task_id: &str) -> Result<Unshipped, ReadError> {
    let found = shipping(facts, task_id)?;
    if found.is_empty() {
        return Ok(Unshipped::default());
    }
    Ok(facts.asked.unshipped(found))
}

/// The task's worktrees that have had a pull request, whose commits after the last count.
pub fn shipped(facts: &Facts<'_>, task_id: &str) -> Result<Vec<Shipping>, ReadError> {
    let mut found = shipping(facts, task_id)?;
    found.retain(|one| one.seen.is_some());
    Ok(found)
}

/// The task's worktrees that write, each with its last pull request.
pub fn shipping(facts: &Facts<'_>, task_id: &str) -> Result<Vec<Shipping>, ReadError> {
    let mut found = rows(
        facts.connection,
        "SELECT w.id AS folder_id, w.path, w.branch, w.base_commit, w.base_ref, b.remote_fingerprints AS remotes,
              coalesce(w.toward, b.default_base_ref) AS default_base, c.head_commit AS sent, c.branch AS change_branch,
              l.snapshot, l.listening, w.project_id,
              (SELECT r.path FROM repository_locations r WHERE r.binding_id = b.id AND r.device_id = ?2) AS root
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            LEFT JOIN repository_changes c ON c.id = (SELECT id FROM repository_changes WHERE folder_id = w.id
              AND pull_request_url IS NOT NULL ORDER BY created_at DESC, rowid DESC LIMIT 1)
            LEFT JOIN external_links l ON l.task_id = w.task_id AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state = 'ready'
            ORDER BY b.created_at, b.rowid",
        (task_id, &facts.instance.device_id),
        |row| {
            let remotes: Option<String> = row.get(5)?;
            let snapshot: Option<String> = row.get(9)?;
            let listening = row.get::<_, Option<i64>>(10)? == Some(1);
            let remotes = remotes.map_or(Value::Null, |remotes| parse(&remotes));
            let seen = snapshot.map(|snapshot| {
                let seen = parse(&snapshot);
                Seen {
                    open: text_or_none(&seen, "state") == Some("open"),
                    head: text_or_null(&seen, "headSha"),
                    listening,
                }
            });
            Ok(Shipping {
                folder_id: row.get(0)?,
                path: row.get::<_, String>(1)?.into(),
                root: row.get::<_, Option<String>>(12)?.map(PathBuf::from),
                branch: row.get(2)?,
                base_commit: row.get(3)?,
                base_ref: row.get(4)?,
                default_base: row.get(6)?,
                sent: row.get(7)?,
                change_branch: row.get(8)?,
                seen,
                remotes: (remotes.as_array().into_iter().flatten())
                    .filter_map(|remote| remote.as_str().map(str::to_owned))
                    .collect(),
                hosts: Vec::new(),
                owner: Owner {
                    task_id: task_id.to_owned(),
                    project_id: row.get(11)?,
                },
            })
        },
    )?;
    if found.iter().any(|one| one.seen.is_none()) {
        let hosts = connected_hosts(facts)?;
        for one in found.iter_mut().filter(|one| one.seen.is_none()) {
            one.hosts.clone_from(&hosts);
        }
    }
    Ok(found)
}

/// The code hosts this device's connections are to, by the names their addresses have.
fn connected_hosts(facts: &Facts<'_>) -> Result<Vec<String>, ReadError> {
    let found: Vec<String> = rows(
        facts.connection,
        "SELECT web_url FROM connections WHERE device_id = ?1 AND state <> 'removed'
            AND product IN ('github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc')",
        [&facts.instance.device_id],
        |row| row.get(0),
    )?;
    let hosts = found.iter().filter_map(|url| {
        let after = url
            .split_once("://")
            .map_or(url.as_str(), |(_, after)| after);
        let host = after.split(['/', '?', '#']).next()?;
        let host = host.rsplit('@').next()?.split(':').next()?;
        (!host.is_empty()).then(|| host.to_lowercase())
    });
    Ok(hosts.collect())
}

/// Whether a task without an open or merged pull request has nothing on any of its branches: what Done would settle
/// (`nothingBuiltOf`).
pub fn nothing_built(facts: &Facts<'_>, task_id: &str) -> Result<bool, ReadError> {
    let states: Vec<Option<String>> = rows(
        facts.connection,
        "SELECT state FROM external_links WHERE task_id = ?1 AND kind = 'change'",
        [task_id],
        |row| row.get(0),
    )?;
    if states
        .iter()
        .any(|state| state.as_deref() != Some("closed"))
    {
        return Ok(false);
    }
    let worktrees = rows(
        facts.connection,
        "SELECT w.path, w.branch, w.base_commit, w.base_ref, l.path AS root, coalesce(w.toward, b.default_base_ref, w.base_ref) AS default_base
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state = 'ready'",
        (task_id, &facts.instance.device_id),
        |row| {
            Ok(Building {
                path: row.get::<_, String>(0)?.into(),
                branch: row.get(1)?,
                base_commit: row.get(2)?,
                base_ref: row.get(3)?,
                root: row.get::<_, Option<String>>(4)?.map(PathBuf::from),
                default_base: row.get(5)?,
            })
        },
    )?;
    if worktrees.is_empty() {
        return Ok(false);
    }
    let pictures = althar_rt_store::evidence::handed_pictures(facts.connection, task_id)?;
    Ok(facts.asked.nothing_built(worktrees, pictures))
}
