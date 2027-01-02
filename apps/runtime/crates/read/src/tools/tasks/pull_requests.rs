//! What a task's pull requests come to, as an agent is told of them ([`super::pull_request_words`]): what its card is built
//! from, and which host each is on (`pullRequestsOf`, packages/runtime/src/read/queries/kit.ts).

use althar_rt_place::host_places::Host;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::Value;

use super::pull_request_words::{MergedHere, On, PullRequests, Seen};
use crate::json::{text, text_or_none};
use crate::merge_needs::Change;
use crate::standing::branches::unshipped;
use crate::standing::facts::Facts;
use crate::standing::links::{links, said};
use crate::standing::trees::{Wants, on_git};
use crate::thread::host::hosts_for;

/// The host a pull request is on: the one whose address it is at, else the only one of its product; none where that can't be
/// told.
fn host_of(known: &[Host], change: &Change) -> Option<On> {
    let there = known.iter().find(|host| {
        let at = host.web_url.strip_suffix('/').unwrap_or(&host.web_url);
        (said(change, "url").strip_prefix(at)).is_some_and(|rest| rest.starts_with('/'))
    });
    let host = there.or_else(|| {
        let mut same =
            (known.iter()).filter(|host| host.product.as_str() == said(change, "product"));
        same.next().filter(|_| same.next().is_none())
    })?;
    Some(On {
        name: host.name.to_owned(),
        connected: host.connected,
    })
}

pub fn pull_requests(facts: &Facts<'_>, task_id: &str) -> Result<PullRequests, ReadError> {
    let connection = facts.connection;
    let project = "SELECT project_id FROM tasks WHERE id = ?1";
    let project: Option<String> = first(connection, project, [task_id], |row| row.get(0))?;
    let Some(project_id) = project else {
        return Ok(PullRequests::default());
    };
    let changes = links(facts, task_id)?.changes;
    let git = on_git(
        facts,
        task_id,
        Wants {
            here: true,
            ..Wants::default()
        },
    )?;
    let hosts = hosts_for(facts, &project_id, Some(task_id))?;
    let known: Vec<Host> = hosts.into_iter().flatten().collect();
    let updated: Vec<(String, String)> = rows(
        connection,
        "SELECT url, updated_at FROM external_links WHERE task_id = ?1 AND kind = 'change'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    // Commits after its last pull request merged or closed, in none yet (ADR-034).
    let unshipped = match changes.is_empty() {
        true => 0,
        false => unshipped(facts, task_id)?.commits,
    };
    // A Ship under way: what waits for it goes up as it ends.
    let shipping: Option<i64> = first(
        connection,
        "SELECT 1 FROM runs WHERE task_id = ?1 AND state IN ('running', 'suspended')
              AND json_extract(parameters, '$.ships') IS NOT NULL LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let seen = changes.into_iter().map(|change| {
        let url = said(&change, "url");
        Seen {
            seen_at: (updated.iter().find(|(of, _)| of == url)).map(|(_, at)| at.clone()),
            host: host_of(&known, &change),
            change: Value::Object(change),
        }
    });
    let merged = git.merged.iter().map(|one| MergedHere {
        name: text(one, "name").to_owned(),
        branch: text(one, "branch").to_owned(),
        remote: text_or_none(one, "remote").map(str::to_owned),
        ahead: one.get("ahead").and_then(Value::as_i64).unwrap_or_default(),
    });
    Ok(PullRequests {
        changes: seen.collect(),
        merged: merged.collect(),
        unmerged: git.here.len(),
        unshipped,
        shipping: shipping.is_some(),
    })
}
