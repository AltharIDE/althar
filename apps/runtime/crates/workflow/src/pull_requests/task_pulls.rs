//! A task's pull requests, read from their hosts now, as an errand's steps act on them (`errandTaskPulls`, packages/runtime/src/
//! workflow/pullRequests/errandTask.ts).

use std::collections::BTreeSet;
use std::sync::Arc;

use althar_connectors::json::Num;
use althar_connectors::model::{ChangeRequest, CodeHost, Repository};
use althar_kit::js::patterns;
use althar_record::rusqlite::{Connection, params};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Lane, ReadError};
use serde_json::Value;

use super::places::{Projects, Unplaced, says};
use crate::errands::taking::MERGE;
use crate::failed::Failed;

patterns! {
    NUMBERED = new(r"\/[^/]+\/\d+\/?$");
}

/// One of them, as its host has it now.
#[derive(Clone)]
pub(crate) struct Pulled {
    pub host: Arc<dyn CodeHost>,
    pub repository: Repository,
    pub number: Num,
    /// By the address its task follows it at.
    pub url: String,
    pub change: ChangeRequest,
}

impl Pulled {
    /// Whether it is on a repository of a host's.
    pub fn is_on(&self, host: &dyn CodeHost, repository: &Repository) -> bool {
        self.host.product() == host.product() && self.repository.path == repository.path
    }
}

/// A pull request's repository, as its address begins: what two of the same repository share.
fn repository_in(url: &str) -> String {
    NUMBERED.without_first(url).to_lowercase()
}

/// A pull request the task opened or follows, as its link keeps it.
struct Link {
    url: String,
    listening: bool,
    merged: bool,
    /// The change it is of: its folder, else its repository by the project's name for it, else by its address.
    change: String,
}

/// Which are a task's, in the order its card shows them: those it follows, and, where it follows none of a repository any more,
/// the last that merged there, so a step after the merge (a tag) still finds the one that landed. Once an errand's merges name
/// theirs, its later steps keep to those, and to what had landed already as they were named, even if the task goes on; while one
/// of its merges still names only the task, what that one has yet to merge is counted too. None where there is no such task.
fn addresses(
    connection: &Connection,
    (project_id, reference): (&str, &str),
    errand: Option<&str>,
) -> Result<Option<Vec<String>>, ReadError> {
    let task = "SELECT id FROM tasks WHERE project_id = ?1 AND (id = ?2 OR slug = ?2)";
    let task: Option<String> = first(connection, task, [project_id, reference], |row| row.get(0))?;
    let Some(task) = task else {
        return Ok(None);
    };
    let merges: Vec<(String, String)> = match errand {
        None => Vec::new(),
        Some(errand) => rows(
            connection,
            "SELECT s.target, s.step_key FROM errand_steps s JOIN errands e ON e.id = s.errand_id
              WHERE e.project_id = ?1 AND e.id = ?2 AND s.task_id = ?3 AND s.tool = ?4 ORDER BY s.position",
            [project_id, errand, &task, MERGE],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?,
    };
    let bound = merges.iter().map(|(target, _)| target);
    let bound: Vec<String> = (bound.filter(|target| !target.starts_with("task:")))
        .cloned()
        .collect();
    let mut noted: Vec<(i64, String)> = Vec::new();
    if !bound.is_empty() {
        for (_, step) in &merges {
            let subject = format!("{}/{step}", errand.unwrap_or_default());
            noted.extend(rows(
                connection,
                "SELECT rowid, payload FROM observations WHERE subject_type = 'merge_line' AND kind = 'bound' AND subject_id = ?1",
                [subject],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?);
        }
        noted.sort_unstable();
    }
    let mut urls: Vec<String> = Vec::new();
    for (_, payload) in noted {
        let said: Value = serde_json::from_str(&payload).unwrap_or_default();
        let landed = said.get("landed").and_then(Value::as_array);
        let landed = landed.into_iter().flatten().filter_map(Value::as_str);
        urls.extend(landed.map(str::to_owned));
    }
    urls.extend(bound.iter().cloned());
    if !bound.is_empty() && bound.len() == merges.len() {
        return Ok(Some(urls));
    }
    let opened: Vec<Link> = rows(
        connection,
        "SELECT l.url, l.listening, l.state, c.folder_id, b.slug FROM external_links l
          LEFT JOIN repository_changes c ON c.id = (SELECT o.id FROM repository_changes o WHERE o.pull_request_url = l.url
            ORDER BY o.updated_at DESC LIMIT 1)
          LEFT JOIN repository_bindings b ON b.id = c.binding_id
          WHERE l.project_id = ?1 AND l.task_id = ?2 AND l.kind = 'change' ORDER BY l.created_at, l.rowid",
        params![project_id, task],
        |row| {
            let url: String = row.get(0)?;
            let (folder, slug): (Option<String>, Option<String>) = (row.get(3)?, row.get(4)?);
            Ok(Link {
                listening: row.get(1)?,
                merged: row.get::<_, Option<String>>(2)?.as_deref() == Some("merged"),
                change: folder.or(slug).unwrap_or_else(|| repository_in(&url)),
                url,
            })
        },
    )?;
    // In the order its card shows them, closed ones counted: one that replaces another stands in its place.
    let mut order: Vec<String> = Vec::new();
    for one in &opened {
        if !order.contains(&one.change) {
            order.push(one.change.clone());
        }
    }
    let links = order.iter();
    let links = links.flat_map(|change| opened.iter().filter(move |one| one.change == *change));
    let links: Vec<&Link> = links.filter(|one| one.listening || one.merged).collect();
    let followed = links.iter().filter(|one| one.listening).map(|one| &one.url);
    let places: BTreeSet<String> = (followed.clone().chain(&bound))
        .map(|url| repository_in(url))
        .collect();
    let mut kept: BTreeSet<&String> = followed.collect();
    let mut left: Vec<&Link> = links.iter().rev().copied().collect();
    left.retain(|one| !one.listening);
    // The last that merged in each repository it follows none of any more.
    let mut seen = places;
    for one in left {
        if seen.insert(repository_in(&one.url)) {
            kept.insert(&one.url);
        }
    }
    for one in links {
        let there = |url: &String| url.to_lowercase() == one.url.to_lowercase();
        if kept.contains(&one.url) && !urls.iter().any(there) {
            urls.push(one.url.clone());
        }
    }
    Ok(Some(urls))
}

impl Projects {
    /// The pull requests of the task `reference` names, by its id or its slug, for the errand `errand` or none; none where it has
    /// none.
    pub(crate) async fn task_pulls(
        &self,
        project_id: &str,
        reference: &str,
        errand: Option<&str>,
    ) -> Result<Vec<Pulled>, Failed> {
        let (project, task) = (project_id.to_owned(), reference.to_owned());
        let errand = errand.map(str::to_owned);
        let read = self.reads.run(Lane::Background, move |connection| {
            addresses(connection, (&project, &task), errand.as_deref())
        });
        let Some(urls) = read.await? else {
            let words = format!("This project has no task {reference}. list_tasks shows them.");
            return Err(Failed::Refused(words.into()));
        };
        let mut pulls = Vec::new();
        for url in urls {
            let place = self.place_of(project_id, &url, false).await;
            let place = place.map_err(Unplaced::act)?;
            let host = place.host;
            let repository = host.repository(&place.path).await.map_err(says)?;
            let change = host.change(&repository, place.number, true).await;
            pulls.push(Pulled {
                change: change.map_err(says)?,
                host,
                repository,
                number: place.number,
                url,
            });
        }
        Ok(pulls)
    }
}
