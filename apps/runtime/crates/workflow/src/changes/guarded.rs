//! A branch only the person pushes to (`isGuarded`, `guardedNow`, `isOnlyTheirs`, packages/runtime/src/workflow/changes/
//! changeRecords.ts; `leftToThem`, changeHost.ts; `theirsOf`, shipping.ts): what others build on, as the branch of a pull request a task was attached
//! to can be, its repository's default (develop, into main) or one its host protects.

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeRequest, CodeHost, Repository};
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use super::ahead::Standing;
use super::keeping::{keep_seen, nothing_else};
use super::reaching::Pushing;
use super::records::{Link, Snapshot, same_path};
use super::turns::Listening;
use crate::course::letting_go::release_holds;
use crate::failed::Failed;

/// Whose write it is.
const BY: &str = "changeHost.leftToThem";

/// Whether a pull request into `into`, from `branch` of `own`, is from its own repository's default branch: a fork's is what
/// its author offered.
fn is_its_default(into: &[String], own: &Repository, branch: &str) -> bool {
    branch == own.default_branch && same_path(&own.path, into)
}

/// Whether others build on the branch a pull request is from: its own repository's default, or one its host protects, in a fork
/// too. One that is gone is neither.
pub(super) async fn others_build_on(
    host: &dyn CodeHost,
    into: &[String],
    own: &Repository,
    branch: &str,
) -> Result<bool, ConnectorFailed> {
    if is_its_default(into, own, branch) {
        return Ok(true);
    }
    match host.is_protected(own, branch) {
        Some(protected) => match protected.await {
            Err(failed) if failed.reason == Reason::NotFound => Ok(false),
            protected => protected,
        },
        None => Ok(false),
    }
}

/// The same of any pull request's, whoever's it is, as its host says now.
pub(crate) async fn is_shared(
    host: &dyn CodeHost,
    repository: &Repository,
    change: &ChangeRequest,
) -> Result<bool, ConnectorFailed> {
    let own = match change.head_repository.clone().flatten() {
        Some(gone) if gone.is_empty() => return Ok(false),
        Some(path) => &Repository {
            path,
            ..repository.clone()
        },
        None => repository,
    };
    others_build_on(host, &repository.path, own, &change.source).await
}

/// Whether a task that follows it keeps a pull request's branch as one only the person pushes to.
pub(crate) fn is_kept_theirs(
    connection: &Connection,
    project_id: &str,
    url: &str,
) -> Result<bool, ReadError> {
    let kept: Option<i64> = first(
        connection,
        "SELECT 1 AS one FROM external_links WHERE project_id = ?1
          AND kind = 'change' AND url = ?2 AND json_extract(snapshot, '$.guarded') = 1 LIMIT 1",
        [project_id, url],
        |row| row.get(0),
    )?;
    Ok(kept.is_some())
}

/// What a pull request's commits are, where only the person pushes to the branch it is from.
fn theirs_to_push(seen: &Snapshot, onto: &str) -> String {
    let name = seen.name();
    format!(
        "{name} is from {onto}, a default or protected branch, so its commits are yours to push."
    )
}

pub(super) fn nothing_went_up(why: &[String]) -> Failed {
    Failed::Refused(format!("Nothing went up: {}", why.join(" ")).into())
}

/// What waits on a branch only the person pushes to: the folder its commits are in, its pull request, and what they read of it.
pub(super) struct Theirs {
    pub folder: String,
    pub url: String,
    pub said: String,
}

impl Listening {
    /// Refuses a push Althar would make to a branch only the person pushes to.
    pub(super) async fn not_onto_theirs(&self, task_id: &str, of: &Pushing) -> Result<(), Failed> {
        match self.left_to_them(task_id, of).await? {
            true => Err(nothing_went_up(&[theirs_to_push(&of.on.seen, of.onto())])),
            false => Ok(()),
        }
    }

    /// Whether a pull request's branch is one only the person pushes to, left to them from then on: kept as one, and nothing
    /// held on its folder for a Ship, which never sends it. One attached before it was protected is asked about each time.
    async fn left_to_them(&self, task_id: &str, of: &Pushing) -> Result<bool, Failed> {
        let (seen, onto) = (&of.on.seen, of.onto());
        let into = &of.on.repository.path;
        let guarded = match seen.is("guarded") || is_its_default(into, &of.own, onto) {
            true => true,
            false if seen.is("attached") => {
                others_build_on(of.on.host.as_ref(), into, &of.own, onto).await?
            }
            false => false,
        };
        if !guarded {
            return Ok(false);
        }
        let (link, mut kept): (Link, Snapshot) = (of.on.link.clone(), seen.clone());
        let known = kept.is("guarded");
        kept.set("guarded", true);
        let (task, folder) = (task_id.to_owned(), of.folder.id.clone());
        let instance = self.instance.clone();
        let keeping = move |writing: &Writing<'_>| {
            if !known {
                keep_seen(
                    writing,
                    &instance.system_id,
                    &link,
                    &kept,
                    BY,
                    nothing_else(),
                )?;
            }
            release_holds(writing, &instance, &task, Some(&folder))
        };
        self.ledger.write(None, keeping).await?;
        Ok(true)
    }

    /// What waits on the branches only the person pushes to, of the folders `among` where given: a Ship sends the rest and leaves
    /// these. Its host is asked of each a task was attached to, not known to be one yet.
    pub(super) async fn theirs_of(
        &self,
        task_id: &str,
        among: Option<&[String]>,
    ) -> Result<Vec<Theirs>, Failed> {
        let mut theirs = Vec::new();
        for open in self.open_here(task_id).await? {
            let (seen, folder) = (&open.seen, &open.folder);
            let its = seen.is("attached") || seen.is("guarded");
            if !its || among.is_some_and(|among| !among.contains(&folder.id)) {
                continue;
            }
            if matches!(
                self.standing_of(&open).await?.1,
                Standing::Ahead { count: 0, .. }
            ) {
                continue;
            }
            // Known as theirs, with nothing held there: nothing more is asked or kept.
            if !seen.is("guarded") || folder.held_at.is_some() {
                let to = self.pushing_to(task_id, Some(seen.url())).await?;
                if !self.left_to_them(task_id, &to).await? {
                    continue;
                }
            }
            theirs.push(Theirs {
                folder: folder.id.clone(),
                url: seen.url().to_owned(),
                said: theirs_to_push(seen, seen.source_or(&folder.branch)),
            });
        }
        Ok(theirs)
    }
}
