//! Where a project's or a task's repositories are hosted, by their remotes, and how a task there ends (`hostsFor` and
//! `endFor`, packages/runtime/src/workflow/changes/changes.ts), with the route its next Ship takes from it
//! (`taskShipRoute`, workflow/runs/shipRoute.ts).

use althar_rt_place::host_places::{Host, connections};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::ship::{self, Route, approval_short, planned_of};
use crate::Reading;
use crate::json::{decoded, parse, text_or_none};
use crate::standing::facts::Facts;

/// The settings key for the route every Ship takes unless the person picks another; no row, each task's own.
const SHIP_ROUTE: &str = "ship_route";

/// The hosts of a project's repositories, or of those a task changes, the first first: none for each on none Althar knows.
pub fn hosts_for(
    facts: &Facts<'_>,
    project_id: &str,
    task_id: Option<&str>,
) -> Result<Vec<Option<Host>>, ReadError> {
    let kept: Vec<String> = match task_id {
        None => rows(
            facts.connection,
            "SELECT remote_fingerprints AS remotes FROM repository_bindings WHERE project_id = ?1 AND detached_at IS NULL
                  ORDER BY created_at, rowid",
            [project_id],
            |row| row.get(0),
        )?,
        Some(task_id) => rows(
            facts.connection,
            "SELECT b.remote_fingerprints AS remotes FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
                  WHERE w.task_id = ?1 AND w.device_id = ?2 ORDER BY b.created_at, b.rowid",
            (task_id, &facts.instance.device_id),
            |row| row.get(0),
        )?,
    };
    if kept.is_empty() {
        return Ok(Vec::new());
    }
    let remotes = kept.iter().map(|kept| decoded(Some(&parse(kept))));
    let remotes = remotes.map(Option::unwrap_or_default).collect();
    let here = connections(facts.connection, &facts.instance.device_id)?;
    Ok(facts.asked.hosts(remotes, here))
}

/// Where a project's repository is hosted: on a connected instance, else on a service Althar knows; null when its remotes
/// name neither, as a local one doesn't.
pub fn host_for(facts: &Facts<'_>, project_id: &str) -> Result<Value, ReadError> {
    let hosts = hosts_for(facts, project_id, None)?;
    let known = || hosts.iter().flatten();
    let host = known()
        .find(|host| host.connected)
        .or_else(|| known().next());
    Ok(host.map_or(Value::Null, |host| {
        json!({
            "product": host.product.as_str(),
            "name": host.name,
            "webUrl": host.web_url,
            "connected": host.connected,
        })
    }))
}

/// How a task ends where its plan doesn't say: as the project says, where a host takes it; else, on a connected host, in a
/// draft.
pub fn end_for(
    facts: &Facts<'_>,
    project_id: &str,
    task_id: &str,
) -> Result<Option<String>, ReadError> {
    let rules = facts.rules(project_id)?;
    let wanted = text_or_none(&rules, "end");
    // Its branch pushed, or kept here: neither needs a host.
    if let Some(wanted @ ("none" | "here")) = wanted {
        return Ok(Some(wanted.to_owned()));
    }
    let hosts = hosts_for(facts, project_id, Some(task_id))?;
    let mut known = hosts.iter().flatten();
    Ok(match wanted {
        Some(wanted) => known.next().map(|_| wanted),
        None => known.any(|host| host.connected).then_some("draft"),
    }
    .map(str::to_owned))
}

/// The plan a Ship of the task goes by: its first run's plan, else its latest run's parameters, else the plan proposed or
/// accepted last.
fn ship_plan(facts: &Facts<'_>, task_id: &str) -> Result<Option<String>, ReadError> {
    for sql in [
        "SELECT p.parameters FROM task_plans p JOIN runs r ON r.plan_id = p.id
      WHERE r.task_id = ?1 ORDER BY r.created_at, r.rowid LIMIT 1",
        "SELECT parameters FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
        "SELECT parameters FROM task_plans WHERE task_id = ?1 AND state IN ('proposed', 'accepted')
      ORDER BY proposed_at DESC, rowid DESC LIMIT 1",
    ] {
        let found = first(facts.connection, sql, [task_id], |row| row.get(0))?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The task's own route for its next Ship, as its card offers it and a press without one takes it. Its ending is its
/// plan's, else the project's as it stands.
pub fn ship_route(facts: &Facts<'_>, project_id: &str, task_id: &str) -> Result<Value, ReadError> {
    let plan = ship_plan(facts, task_id)?;
    let plan = plan.and_then(|plan| planned_of(&plan));
    let ruled = match &plan {
        Some(plan) if plan.end.is_some() => plan.end.clone(),
        // Work kept here, by its plan or the project's, opens a draft once the person ships it.
        Some(plan) if plan.here => Some("draft".to_owned()),
        _ => end_for(facts, project_id, task_id)?,
    };
    let end = ruled.map(|end| {
        if end == "here" {
            "draft".to_owned()
        } else {
            end
        }
    });
    // What merging its open pull requests needs, as their hosts last said.
    let seen: Vec<String> = rows(
        facts.connection,
        "SELECT snapshot FROM external_links WHERE task_id = ?1 AND kind = 'change'",
        [task_id],
        |row| row.get(0),
    )?;
    let chosen: Option<String> = first(
        facts.connection,
        "SELECT value FROM settings WHERE key = ?1",
        [SHIP_ROUTE],
        |row| row.get(0),
    )?;
    Ok(ship::route_of(
        chosen.and_then(|chosen| Route::read(&parse(&chosen))),
        plan.is_some_and(|plan| plan.reviewable),
        end.as_deref(),
        seen.iter().any(|seen| approval_short(seen)),
    ))
}

/// How a task ends where its plan doesn't say, from a moment of the store alone.
pub fn end_of(
    connection: &Connection,
    reading: &Reading,
    (project_id, task_id): (&str, &str),
) -> Result<Option<String>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = Facts::new(connection, reading, now, &reading.asked, true);
    end_for(&facts, project_id, task_id)
}

/// Whether any repository a task changes is on a host Althar knows, from a moment of the store alone.
pub fn is_hosted(
    connection: &Connection,
    reading: &Reading,
    (project_id, task_id): (&str, &str),
) -> Result<bool, ReadError> {
    let now = reading.clock.now_millis();
    let facts = Facts::new(connection, reading, now, &reading.asked, true);
    let hosts = hosts_for(&facts, project_id, Some(task_id))?;
    Ok(hosts.iter().any(Option::is_some))
}

/// A project's code host by its name, from a moment of the store alone; none where it is on none Althar knows.
pub fn host_of(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<Option<String>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = Facts::new(connection, reading, now, &reading.asked, true);
    let host = host_for(&facts, project_id)?;
    Ok(text_or_none(&host, "name").map(str::to_owned))
}

/// A project's code host by its name, and whether it is connected, from a moment of the store alone.
pub fn host_and_connected(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<Option<(String, bool)>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = Facts::new(connection, reading, now, &reading.asked, true);
    let host = host_for(&facts, project_id)?;
    let connected = host["connected"] == Value::Bool(true);
    Ok(text_or_none(&host, "name").map(|name| (name.to_owned(), connected)))
}

/// The route a press without one takes, as the task's card offers it.
pub fn route_of(
    connection: &Connection,
    reading: &Reading,
    of: (&str, &str),
) -> Result<Option<Route>, ReadError> {
    Ok(route_and_reviewable(connection, reading, of)?.map(|(route, _)| route))
}

/// The same, with whether its plan has a reviewer to read the work before it goes up.
pub fn route_and_reviewable(
    connection: &Connection,
    reading: &Reading,
    (project_id, task_id): (&str, &str),
) -> Result<Option<(Route, bool)>, ReadError> {
    let now = reading.clock.now_millis();
    let facts = Facts::new(connection, reading, now, &reading.asked, true);
    let own = ship_route(&facts, project_id, task_id)?;
    let reviewable = own["reviewable"] == Value::Bool(true);
    Ok(Route::read(&own["route"]).map(|route| (route, reviewable)))
}
