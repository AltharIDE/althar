//! A branch only the person pushes to (`isGuarded`, `guardedNow`, `onlyTheirs`, packages/runtime/src/workflow/changes/
//! changeRecords.ts; `notOntoTheirs`, changeHost.ts): what others build on, as the branch of a pull request a task was attached
//! to can be, its repository's default (develop, into main) or one its host protects.

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{CodeHost, Repository};
use althar_record::Writing;

use super::keeping::{keep_seen, nothing_else};
use super::reaching::Pushing;
use super::records::{Link, Snapshot, same_path};
use super::turns::Listening;
use crate::course::letting_go::release_holds;
use crate::failed::Failed;

/// Whose write it is.
const BY: &str = "changeHost.notOntoTheirs";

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

fn only_theirs(seen: &Snapshot, onto: &str) -> Failed {
    let name = seen.name();
    Failed::Refused(
        format!("Nothing went up: {name} is from {onto}, a default or protected branch, so its commits are yours to push.")
            .into(),
    )
}

impl Listening {
    /// Refuses a push Althar would make to a branch only the person pushes to, and leaves it to them: kept as one, and nothing
    /// held on its folder for a Ship, which never sends it. One attached before it was protected is asked about each time.
    pub(super) async fn not_onto_theirs(&self, task_id: &str, of: &Pushing) -> Result<(), Failed> {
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
            return Ok(());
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
        Err(only_theirs(seen, onto))
    }
}
