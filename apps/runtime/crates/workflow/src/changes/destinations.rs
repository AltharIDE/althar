//! Where a task's pull requests are to go (packages/runtime/src/workflow/changes/destinations.ts). A change stacked on another
//! goes into that one's branch until that one's pull request merges: merged into it after, or once it was closed, its work goes
//! nowhere. So Merge refuses one its host still has going there, and a task isn't done by one that did.

use std::path::Path;

use althar_connectors::model::{ChangeRequest, ChangeState};
use althar_kit::errors::{ErrorCode, MergeRefusal};
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::reaching::Reached;
use super::records::Snapshot;
use super::turns::Listening;
use crate::failed::Failed;

/// A pull request one of the task's other changes in the repository has had.
struct Other {
    branch: String,
    url: String,
    toward: Option<String>,
}

/// The change a pull request is of: where it works, what it works toward, and its last pull request.
struct Own {
    folder_id: String,
    binding_id: String,
    toward: Option<String>,
    base: Option<String>,
    root: Option<String>,
    last: String,
}

/// Where one of the task's pull requests is to go.
struct Destination {
    /// The branch its work is to go into: what the task works toward, else its repository's default branch.
    into: String,
    default_branch: String,
    /// Whether that is one the task works toward by name. Where it isn't, one the person pointed elsewhere on its host may go
    /// there.
    named: bool,
    /// Whether it is its change's last pull request: one after it takes what it left.
    last: bool,
    /// The repository's own folder, where this device has it.
    root: Option<String>,
    others: Vec<Other>,
}

impl Destination {
    /// Whether merging into `target` would leave its work out of where it is to go.
    fn strays(&self, target: &str) -> bool {
        self.others.iter().any(|one| one.branch == target) || (self.named && target != self.into)
    }
}

/// None for one that is of no change of the task's.
fn destination_of(
    connection: &Connection,
    device_id: &str,
    (task_id, url): (&str, &str),
) -> Result<Option<Destination>, ReadError> {
    let own: Option<Own> = first(
        connection,
        "SELECT w.id, w.binding_id, w.toward, coalesce(b.default_base_ref, w.base_ref) AS base,
              (SELECT r.path FROM repository_locations r WHERE r.binding_id = b.id AND r.device_id = ?3) AS root,
              (SELECT pull_request_url FROM repository_changes WHERE folder_id = w.id AND pull_request_url IS NOT NULL
                ORDER BY created_at DESC, rowid DESC LIMIT 1) AS last
            FROM repository_changes c JOIN folders w ON w.id = c.folder_id JOIN repository_bindings b ON b.id = w.binding_id
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1",
        [url, task_id, device_id],
        |row| {
            Ok(Own {
                folder_id: row.get(0)?,
                binding_id: row.get(1)?,
                toward: row.get(2)?,
                base: row.get(3)?,
                root: row.get(4)?,
                last: row.get(5)?,
            })
        },
    )?;
    let Some(own) = own else {
        return Ok(None);
    };
    let others: Vec<Other> = rows(
        connection,
        "SELECT c.branch, c.pull_request_url, w.toward FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE w.task_id = ?1 AND w.binding_id = ?2 AND w.id <> ?3 AND w.reviewing IS NULL
              AND c.pull_request_url IS NOT NULL ORDER BY c.created_at DESC, c.rowid DESC",
        [task_id, &own.binding_id, &own.folder_id],
        |row| {
            Ok(Other {
                branch: row.get(0)?,
                url: row.get(1)?,
                toward: row.get(2)?,
            })
        },
    )?;
    // What it is stacked on has had its pull request: it goes where that one goes, from the first that has a place of its own.
    let mut toward = own.toward.as_deref();
    let mut passed: Vec<&str> = Vec::new();
    while let Some(below) = others
        .iter()
        .find(|one| Some(one.branch.as_str()) == toward)
    {
        let again = passed.contains(&below.branch.as_str());
        toward = below.toward.as_deref().filter(|_| !again);
        passed.push(&below.branch);
    }
    let base = own.base.unwrap_or_default();
    let default_branch = base.strip_prefix("origin/").unwrap_or(&base).to_owned();
    Ok(Some(Destination {
        into: toward.map_or_else(|| default_branch.clone(), str::to_owned),
        default_branch,
        named: toward.is_some(),
        last: own.last == url,
        root: own.root,
        others,
    }))
}

/// Whether Althar heard of one of a task's pull requests merging before another did.
fn merged_before(
    connection: &Connection,
    task_id: &str,
    (one, then): (&str, &str),
) -> Result<bool, ReadError> {
    let at = |url: &str| -> Result<Option<i64>, ReadError> {
        let heard: Option<Option<i64>> = first(
            connection,
            "SELECT min(i.sequence) FROM thread_items i JOIN threads t ON t.id = i.thread_id
                WHERE t.task_id = ?1 AND t.kind = 'task' AND json_extract(i.content, '$.kind') = 'merged'
                  AND json_extract(i.content, '$.url') = ?2",
            [task_id, url],
            |row| row.get(0),
        )?;
        Ok(heard.flatten())
    };
    Ok(match (at(one)?, at(then)?) {
        (Some(one), Some(then)) => one < then,
        _ => false,
    })
}

/// A merged pull request that went where its work isn't to go: where it is to, with its repository's own folder. None where
/// it is there or gone with the one it was merged into, and where it went into the repository's default branch or a pull
/// request since takes it.
fn stray(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
    (merged, seen): (&Snapshot, &[Snapshot]),
) -> Result<Option<(String, Option<String>)>, ReadError> {
    let mut at = merged;
    let mut passed: Vec<&str> = Vec::new();
    loop {
        let (to, target) = (
            destination_of(connection, device_id, (task_id, at.url()))?,
            at.target(),
        );
        let (Some(to), Some(target)) = (to, target) else {
            return Ok(None);
        };
        if !to.last || target == to.default_branch || !to.strays(target) {
            return Ok(None);
        }
        passed.push(at.url());
        let into = to.others.iter().filter(|one| one.branch == target);
        let below = into
            .filter_map(|one| {
                let merged = |other: &&Snapshot| other.state() == ChangeState::Merged;
                seen.iter()
                    .filter(merged)
                    .find(|other| other.url() == one.url)
            })
            .next();
        match below {
            Some(below)
                if !passed.contains(&below.url())
                    && merged_before(connection, task_id, (at.url(), below.url()))? =>
            {
                at = below;
            }
            _ => return Ok(Some((to.into, to.root))),
        }
    }
}

impl Listening {
    /// Refuses to merge one into a branch its work isn't to go into: another change's of the task's, as where the one beneath
    /// it merged and it couldn't be pointed on, or was closed. One its host has going elsewhere than the person saw is read
    /// first, so they look again.
    pub(super) async fn goes_home(&self, on: &Reached, read: &ChangeRequest) -> Result<(), Failed> {
        let (task, url) = (on.link.task_id.clone(), on.seen.url().to_owned());
        let device = self.instance.device_id.clone();
        let to = self
            .read(move |connection| destination_of(connection, &device, (&task, &url)))
            .await?;
        let target = read.target.as_str();
        let astray = to.as_ref().filter(|to| to.strays(target));
        let moved = on.seen.target().is_some_and(|seen| seen != target);
        let is_its_own = to
            .as_ref()
            .is_some_and(|to| target == to.into || target == to.default_branch);
        if moved && (astray.is_some() || !is_its_own) {
            self.look(&on.link).await?;
            return Err(ErrorCode::ChangedSinceSeen { what: None }.into());
        }
        match astray {
            None => Ok(()),
            Some(to) => Err(ErrorCode::CantMerge {
                why: MergeRefusal::Astray,
                into: Some(to.into.clone()),
                files: Vec::new(),
                detail: target.to_owned(),
                change: Some(on.seen.name()),
            }
            .into()),
        }
    }

    /// Where a task's pull request is to go, where merging it into `target` would leave its work out of there.
    pub(super) async fn strays_from(
        &self,
        (task_id, url): (&str, &str),
        target: &str,
    ) -> Result<Option<String>, ReadError> {
        let (task, url) = (task_id.to_owned(), url.to_owned());
        let device = self.instance.device_id.clone();
        let reading =
            self.read(move |connection| destination_of(connection, &device, (&task, &url)));
        let to = reading.await?.filter(|to| to.strays(target));
        Ok(to.map(|to| to.into))
    }

    /// Each of the task's merged pull requests whose work isn't where it is to go, in words. Where its branch is there by git's
    /// word, however it went in, it isn't one.
    pub(super) async fn astray(
        &self,
        task_id: &str,
        seen: Vec<Snapshot>,
    ) -> Result<Vec<String>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let strays = self
            .read(move |connection| {
                let mut strays = Vec::new();
                for one in &seen {
                    if one.state() == ChangeState::Merged
                        && let Some((into, root)) = stray(connection, &device, &task, (one, &seen))?
                    {
                        strays.push((one.clone(), into, root));
                    }
                }
                Ok(strays)
            })
            .await?;
        let mut astray = Vec::new();
        for (one, into, root) in strays {
            let landed = match (&root, one.head_sha()) {
                (Some(root), Some(head)) => {
                    let root = Path::new(root);
                    self.git.in_branch_or_its_remote(root, head, &into).await
                }
                _ => false,
            };
            if !landed {
                let went = one.target().unwrap_or_default();
                astray.push(format!("{} went into {went}, not {into}", one.name()));
            }
        }
        Ok(astray)
    }
}
