//! How a task's screenshots stand on each of its open pull requests whose host takes them (`onChanges`,
//! packages/runtime/src/workflow/pullRequests/pullRequestScreenshots.ts, ADR-077): what a host does is its adapter's word,
//! read from the connection without asking it anything.

use std::collections::HashMap;

use althar_connectors::products::product_info;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::Value;

use super::branches::Link;
use super::facts::Facts;
use crate::json::{decoded, is_true, parse};
use crate::thread::gallery::gallery;
use crate::thread::screenshots::{Posted, shown_in, standing_of};

/// As each product's adapter says of its connections.
pub(crate) fn by_product(product: &str, api_url: &str, web_url: &str) -> bool {
    let hosting = product_info(product).and_then(|info| info.hosting);
    hosting.is_some_and(|its| (its.pictures)(api_url, web_url))
}

/// By address.
pub fn on_changes(facts: &Facts<'_>, task_id: &str) -> Result<HashMap<String, Value>, ReadError> {
    let connection = facts.connection;
    let found = rows(
        connection,
        "SELECT l.id, l.project_id, l.snapshot, l.listening, c.product, c.api_url, c.web_url FROM external_links l
            JOIN connections c ON c.id = l.connection_id AND c.state <> 'removed'
            WHERE l.task_id = ?1 AND l.kind = 'change' ORDER BY l.created_at",
        [task_id],
        |row| {
            let link = Link {
                id: row.get(0)?,
                project_id: row.get(1)?,
                listening: row.get::<_, i64>(3)? == 1,
                seen: parse(&row.get::<_, String>(2)?),
            };
            let product: String = row.get(4)?;
            let (api, web): (String, String) = (row.get(5)?, row.get(6)?);
            Ok((link, (facts.takes_pictures)(&product, &api, &web)))
        },
    )?;
    let open: Vec<Link> = (found.into_iter())
        .filter(|(link, takes)| *takes && link.is_open())
        .map(|(link, _)| link)
        .collect();
    let mut shown = HashMap::new();
    let Some(project_id) = open.first().map(|link| &link.project_id) else {
        return Ok(shown);
    };
    let thread: Option<String> = first(
        connection,
        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'",
        [task_id],
        |row| row.get(0),
    )?;
    let now = match thread {
        Some(thread) => gallery(connection, &thread)?.shots,
        None => Vec::new(),
    };
    let synced = is_true(&facts.rules(project_id)?, "postScreenshots");
    for link in &open {
        let kept = posted(facts, &link.id)?;
        let standing = standing_of(&now, kept.as_ref(), synced);
        shown.insert(link.url().to_owned(), standing);
    }
    Ok(shown)
}

/// What Althar keeps of a pull request's screenshots, by its link: nothing before they were first posted.
fn posted(facts: &Facts<'_>, link_id: &str) -> Result<Option<Posted>, ReadError> {
    first(
        facts.connection,
        "SELECT comment_id, comment_url, shown, left_out, failed FROM pull_request_pictures WHERE link_id = ?1",
        [link_id],
        |row| {
            let (shown, left_out): (String, String) = (row.get(2)?, row.get(3)?);
            Ok(Posted {
                comment_id: row.get(0)?,
                comment_url: row.get(1)?,
                shown: shown_in(&shown),
                left_out: decoded(Some(&parse(&left_out))).unwrap_or_default(),
                failed: row.get(4)?,
            })
        },
    )
}
