//! A step's branch brought up to date by a merge of what it goes into (`bringUp`, packages/runtime/src/coordinator/
//! mergeLine.ts; `keepUpdate`, workflow/conflicts/branchUpdates.ts there), its host's own where it has one: never a rebase.

use althar_connectors::model::BranchUpdate;
use althar_kit::js::patterns;
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_store::ActError;
use althar_rt_store::reads::rows;

use super::Line;
use super::entries::Entry;
use super::look::{CHECKS_APPEAR, Look, or_null};
use super::words::{unstopped, update_refused};
use crate::changes::guarded::{is_kept_theirs, is_shared};
use crate::changes::heard::{Heard, hear};
use crate::changes::records::Link;
use crate::errands::seen_in;
use crate::failed::Failed;

/// How many times an errand brings its branch up to date, someone else writing to the target in between, before it waits for
/// the person.
const UPDATE_TRIES: usize = 3;

patterns! {
    HEAD_MOVED = any_case(r"expected head");
}

impl Line {
    pub(super) async fn bring_up(
        &self,
        project_id: &str,
        entry: &Entry,
        seen: &Look,
    ) -> Result<(), Failed> {
        let notes = self.notes(entry).await?;
        let tries = notes.all("updated").count();
        if tries >= UPDATE_TRIES {
            let (name, branch) = (&seen.name, &entry.branch);
            let why = format!(
                "{name} was brought up to date {tries} times, and {branch} moved on each time: someone else keeps writing to it. It waits for the person’s word."
            );
            return Ok(self.errands.pause(&entry.errand_id, &why).await?);
        }
        let (Some(from), Some(base)) = (seen.head(), seen.base.as_deref()) else {
            return Ok(());
        };
        // One its host hadn't landed when read back is given a while, not asked for again.
        let waits = notes.last("updated").is_some_and(|last| {
            last.text("to").is_none()
                && last.text("from") == Some(from)
                && last.text("base") == Some(base)
                && last.is_within(self.now(), CHECKS_APPEAR.as_millis() as i64)
        });
        if waits {
            return Ok(());
        }
        let (host, repository) = (&seen.host, &seen.repository);
        // Noted for the next read, which steps it out of line and says so once, as a conflict.
        let cannot = async |why: &str, passing: bool| {
            let id = format!("cannot:{from}:{base}:{}", self.timestamp());
            // In the host's words, which end where the line's sentence goes on.
            let why = unstopped(trim(why));
            let said =
                fields! { "head" => from, "base" => base, "reason" => why, "passing" => passing };
            let noted = self.note(project_id, entry.step(), "cannot", id, said);
            noted.await.map(drop)
        };
        // One from a branch others build on, as develop into main: a merge there is the person's to push.
        let of = (project_id.to_owned(), seen.change.url.clone());
        let kept = self.read(move |connection| is_kept_theirs(connection, &of.0, &of.1));
        let theirs = match kept.await? {
            true => Ok(true),
            false => is_shared(host.as_ref(), repository, &seen.change).await,
        };
        match theirs {
            Ok(false) => {}
            Ok(true) => {
                let source = &seen.change.source;
                let why = format!(
                    "it is from {source}, a default or protected branch, which only the person pushes to"
                );
                return cannot(&why, false).await;
            }
            Err(failed) => {
                let (why, passing) = update_refused(host.as_ref(), &failed);
                return cannot(&why, passing).await;
            }
        }
        // At the head read: a push meanwhile is never merged unseen.
        let updated = match host.update_branch(repository, &seen.change, from).await {
            Ok(updated) => updated,
            Err(failed) if failed.status == Some(422) && HEAD_MOVED.test(&failed.message) => {
                return Ok(());
            }
            Err(failed) => {
                let (why, passing) = update_refused(host.as_ref(), &failed);
                return cannot(&why, passing).await;
            }
        };
        match updated {
            BranchUpdate::Updated { head } => {
                // GitHub's lands in the background, and the head read after may be someone else's push: only the merge it made
                // from the head it had is Althar's.
                let landed = althar_connectors::model::ChangeRequest {
                    head_sha: head.clone(),
                    ..seen.change.clone()
                };
                let made = match host.made_from(repository, &landed, from, None) {
                    Some(made) if head.is_some() => made.await,
                    _ => Ok(true),
                };
                // Noted as asked for whether or not that could be read: unread, the next look reads it.
                let to = head.as_deref().filter(|_| matches!(made, Ok(true)));
                let update =
                    fields! { "from" => from, "base" => base, "head" => or_null(head.as_deref()) };
                self.keep_update(
                    project_id,
                    &seen.change.url,
                    (from, base, head.as_deref()),
                    update,
                )
                .await;
                let said = fields! { "from" => from, "base" => base, "to" => or_null(to) };
                let id = format!("updated:{from}:{base}");
                self.note(project_id, entry.step(), "updated", id, said)
                    .await?;
            }
            BranchUpdate::Conflict { files } => {
                let files = Json::List(files.iter().map(|file| file.as_str().into()).collect());
                let said = fields! { "head" => from, "base" => base, "files" => files };
                let id = format!("conflict:{from}:{base}");
                self.note(project_id, entry.step(), "conflict", id, said)
                    .await?;
            }
            BranchUpdate::NoAccess { reason } => return cannot(&reason, false).await,
            // Read again on the next sweep.
            BranchUpdate::Current | BranchUpdate::Moved { .. } => {}
        }
        Ok(())
    }

    /// Keeps an update Althar made of a pull request's branch on each task's link to it, so the merge it made counts as Althar's,
    /// not someone else's push.
    async fn keep_update(
        &self,
        project_id: &str,
        url: &str,
        (from, base, head): (&str, &str, Option<&str>),
        update: Json,
    ) {
        let (project, url) = (project_id.to_owned(), url.to_owned());
        let id = format!("updated:{from}:{base}:{}", head.unwrap_or_default());
        let system = self.instance.system_id.clone();
        let keeping = move |writing: &Writing<'_>| {
            let links = seen_in(writing, |connection| {
                rows(
                    connection,
                    "SELECT * FROM external_links WHERE project_id = ?1 AND url = ?2 AND kind = 'change'",
                    [&project, &url],
                    Link::from,
                )
            })?;
            let heard = Heard {
                kind: "branch_updated",
                id,
                payload: update,
            };
            for link in links {
                hear(writing, &system, &link, &heard, None)?;
            }
            Ok::<_, ActError>(())
        };
        if let Err(error) = self.ledger.write(None, keeping).await {
            tracing::warn!(%error, "Could not keep that Althar brought a branch up to date");
        }
    }
}
