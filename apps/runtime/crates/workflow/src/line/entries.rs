//! The merges kept in a project, as its line has them (`entriesOf`, `placeAt`, packages/runtime/src/coordinator/mergeLine.ts).

use std::sync::Arc;

use althar_connectors::json::Num;
use althar_connectors::model::{CodeHost, MergeMethod, Repository};
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::pull_request_places::places_of;
use althar_rt_read::standing::errands::{TaskWaits, task_waits};
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Line;
use crate::errands::PRESSED;
use crate::errands::taking::MERGE;
use crate::failed::{Failed, refused};

/// What a merge step binds, beside its pull request's link, head and target: the repository, and how.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub repository: String,
    pub number: Num,
    pub method: MergeMethod,
    pub now: bool,
    /// Its title when it was asked for, so the line's card names it before it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// One merge errand's waiting step, as the store has it.
#[derive(Clone, Debug)]
pub struct Entry {
    pub errand_id: String,
    pub step_key: String,
    pub thread_id: String,
    pub open: bool,
    pub created_at: String,
    pub task_id: Option<String>,
    pub target: String,
    pub head: String,
    pub branch: String,
    pub request: Request,
    /// What it asks, exactly as it is kept.
    pub raw: String,
    pub waits: Vec<Value>,
    /// Kept from the person's press of Merge when checks pass: Althar takes its steps itself, and sends it back where it can't.
    pub pressed: bool,
    /// The errand merges nothing else, as one of a task's several pull requests does.
    pub alone: bool,
}

impl Entry {
    /// The line it is in: its repository and the branch it goes into.
    pub fn line(&self) -> String {
        format!("{} {}", self.request.repository, self.branch)
    }

    /// What its step's notes are kept of.
    pub fn step(&self) -> String {
        format!("{}/{}", self.errand_id, self.step_key)
    }
}

/// Open and paused merge errands' waiting steps in a project: the person's "now" first, then in the order asked.
pub fn entries_of(connection: &Connection, project_id: &str) -> Result<Vec<Entry>, ReadError> {
    let kept: Vec<Option<Entry>> = rows(
        connection,
        "SELECT e.id, s.step_key, e.thread_id, e.state = 'open', e.created_at, s.task_id, s.target, s.head, s.target_branch,
            s.request, s.waits, e.message_id,
            (SELECT count(*) FROM errand_steps m WHERE m.errand_id = e.id AND m.tool = s.tool)
          FROM errands e JOIN errand_steps s ON s.errand_id = e.id
          WHERE e.project_id = ?1 AND e.state IN ('open', 'paused') AND s.tool = ?2 AND s.state = 'waiting'
            AND NOT EXISTS (SELECT 1 FROM errand_steps earlier WHERE earlier.errand_id = e.id
              AND earlier.position < s.position AND earlier.state <> 'done')
          ORDER BY e.created_at, e.rowid",
        [project_id, MERGE],
        |row| {
            let raw: String = row.get(9)?;
            let request = serde_json::from_str(&raw).ok();
            let (Some(request), Some(head), Some(branch)) = (request, row.get(7)?, row.get(8)?)
            else {
                return Ok(None);
            };
            Ok(Some(Entry {
                errand_id: row.get(0)?,
                step_key: row.get(1)?,
                thread_id: row.get(2)?,
                open: row.get(3)?,
                created_at: row.get(4)?,
                task_id: row.get(5)?,
                target: row.get(6)?,
                head,
                branch,
                request,
                raw,
                waits: serde_json::from_str(&row.get::<_, String>(10)?).unwrap_or_default(),
                pressed: row.get::<_, String>(11)?.starts_with(PRESSED),
                alone: row.get::<_, i64>(12)? == 1,
            }))
        },
    )?;
    let (mut first, rest): (Vec<Entry>, Vec<Entry>) = kept
        .into_iter()
        .flatten()
        .partition(|entry| entry.request.now);
    first.extend(rest);
    Ok(first)
}

/// Whether what a step waits for of its task has come.
pub fn is_ready(
    connection: &Connection,
    project_id: &str,
    entry: &Entry,
) -> Result<bool, ReadError> {
    Ok(task_waits(connection, project_id, &entry.waits)? == TaskWaits::Ready)
}

impl Line {
    pub(super) async fn entries(&self, project_id: &str) -> Result<Vec<Entry>, ReadError> {
        let project = project_id.to_owned();
        self.read(move |connection| entries_of(connection, &project))
            .await
    }

    /// Where a step's pull request is: the project's repository its step names (`github:meridian/api`), on the host Althar is
    /// connected to now, never read again from a link.
    pub(super) async fn place_at(
        &self,
        project_id: &str,
        named: &str,
    ) -> Result<(Arc<dyn CodeHost>, Repository), Failed> {
        let (product, path) = named.split_once(':').unwrap_or(("", named));
        let device = &self.instance.device_id;
        let places = places_of(
            &self.reads,
            &self.connections,
            &self.git,
            device,
            project_id,
        );
        let mut there = places.await?.places.into_iter().flatten();
        let there = there.find(|place| {
            place.host.product().as_str() == product
                && place.repository().to_lowercase() == path.to_lowercase()
        });
        let Some(place) = there else {
            return Err(refused(format!(
                "{path} isn’t one of the project’s repositories on a host Althar is connected to now. The person connects it in Settings."
            )));
        };
        let repository = place.host.repository(&place.path).await?;
        Ok((place.host, repository))
    }
}
