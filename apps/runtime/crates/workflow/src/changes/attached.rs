//! Publishing to a pull request that is there already (`openFrom`, `attachedOf`, `publishAttached`, packages/runtime/src/
//! workflow/changes/changePublishing.ts): the one open from a repository's branch, whose commits go where it is, and one the
//! task was attached to, whose own branch the task's goes onto, whatever each is called (ADR-052).
//!
//! What goes there goes as a plain push, by its commit's id. Cut short between the push and the record, the same press finds
//! it there and keeps it then; its host not answering after the push keeps what went all the same.

use althar_connectors::model::ChangeState;
use althar_record::{Writing, set, sql};
use althar_rt_read::standing::Folder;
use althar_rt_store::ActError;
use althar_rt_store::evidence::{handed_as, handed_pictures};
use althar_rt_store::reads::first;

use super::keeping::keep_seen;
use super::opening::Opened;
use super::publishing::{Going, Of, Row};
use super::reaching::{Pushing, Reached};
use super::records::{Link, Snapshot, links_of};
use super::turns::Listening;
use crate::failed::Failed;

/// Whose write it is.
const BY: &str = "changePublishing.publishAttached";

/// The open pull request a repository of a task was attached to.
pub(super) struct Attached {
    /// The record of it, and the commit Althar last pushed there.
    record: String,
    sent: Option<String>,
    link: Link,
    seen: Snapshot,
}

impl Listening {
    /// The pull request open from a repository's branch in the task, as last seen, if there is one.
    pub(super) async fn open_from(
        &self,
        task_id: &str,
        row: &Row,
    ) -> Result<Option<Snapshot>, Failed> {
        let of = [task_id, &row.folder_id, &row.branch].map(str::to_owned);
        let read = self.read(move |connection| {
            let open: Option<(String, String)> = first(
                connection,
                "SELECT l.id, l.snapshot FROM repository_changes c
            JOIN external_links l ON l.task_id = ?1 AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE c.folder_id = ?2 AND c.branch = ?3 AND l.state = 'open'
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1",
                of,
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            open.map(|(id, kept)| Snapshot::read(&id, &kept)).transpose()
        });
        Ok(read.await?)
    }

    /// The open pull request a repository of the task was attached to, as its record and link keep it: the one its work goes to
    /// now.
    pub(super) async fn attached_of(
        &self,
        task_id: &str,
        folder_id: &str,
    ) -> Result<Option<Attached>, Failed> {
        let (task, folder) = (task_id.to_owned(), folder_id.to_owned());
        let read = self.read(move |connection| {
            let latest: Option<(String, Option<String>, String)> = first(
                connection,
                "SELECT c.id, c.head_commit AS head, l.id AS link FROM repository_changes c
            JOIN external_links l ON l.task_id = ?1 AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE c.folder_id = ?2 ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1",
                (&task, &folder),
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let Some((record, sent, its)) = latest else {
                return Ok(None);
            };
            let mut links = links_of(connection, &task)?.into_iter();
            let Some(link) = links.find(|link| link.id == its) else {
                return Ok(None);
            };
            let seen = link.seen()?;
            let follows = seen.is("attached") && seen.is_open();
            Ok(follows.then_some(Attached {
                record,
                sent,
                link,
                seen,
            }))
        });
        Ok(read.await?)
    }

    /// The files the lead left uncommitted in a repository. A screenshot it handed as evidence isn't left.
    pub(super) async fn left_by_lead(
        &self,
        task_id: &str,
        row: &Row,
    ) -> Result<Vec<String>, Failed> {
        let task = task_id.to_owned();
        let pictures = self.read(move |connection| handed_pictures(connection, &task));
        let pictures = pictures.await?;
        let mut left = self.local.left_in(&row.folder_id, &row.path).await?;
        left.retain(|file| !handed_as(&pictures, &row.path, file));
        Ok(left)
    }

    /// Publishes a repository to the open pull request it was attached to: its branch goes onto that pull request's own, only
    /// where it adds to what is there; where it wouldn't, it says so. That pull request is read again, and is what the task shows.
    pub(super) async fn publish_attached(
        &self,
        of: Of<'_>,
        row: &Row,
        attached: Attached,
        going: Going,
    ) -> Result<Opened, Failed> {
        let Attached {
            record,
            sent,
            link,
            seen,
        } = attached;
        let to = Pushing {
            on: Reached {
                link,
                seen,
                host: going.found.host,
                repository: going.repository,
            },
            folder: Folder {
                id: row.folder_id.clone(),
                path: row.path.clone(),
                branch: row.branch.clone(),
                base: going.target,
                held_at: None,
            },
            own: going.own,
            to: going.to,
            sent,
        };
        let tip = self.tip_before_push(&to).await?;
        let [sent, last] = to.known();
        let known = [row.base_commit.as_deref(), sent, last, tip.as_deref()];
        let credited = self
            .credited(of.task_id, &row.path, &row.branch, row.end(), &known)
            .await?;
        // Already there, nothing goes up.
        if tip.as_ref() != Some(&credited.head) {
            self.not_onto_theirs(of.task_id, &to).await?;
            if of.shipping.is_some() {
                self.out_of_queue(of.task_id, to.on.seen.url()).await?;
            }
            self.push_plain(&to, &credited.head).await?;
            self.lead.host_moved(of.project_id);
        }
        credited.settle().await;
        let (host, before) = (&to.on.host, &to.on.seen);
        let read = host.change(&to.on.repository, before.number(), false).await;
        let mut seen = match &read {
            Ok(read) => {
                let (path, checks) = (before.repository(), before.checks());
                Snapshot::of(read, &path, &host.words(), checks.as_ref(), Some(before))
            }
            Err(_) => before.clone(),
        };
        seen.set("headSha", credited.head.as_str());
        seen.set("attached", true);
        let listening = match &read {
            Ok(read) => read.state == ChangeState::Open,
            Err(_) => to.on.link.listening,
        };
        let (link, after, head) = (to.on.link.clone(), seen.clone(), credited.head);
        let system = self.instance.system_id.clone();
        let keeping = move |writing: &Writing<'_>| {
            writing.run(
                sql!(
                    "UPDATE repository_changes SET head_commit = ?1, updated_at = ?2, revision = revision + 1
            WHERE id = ?3"
                ),
                (&head, writing.timestamp()?, &record),
            )?;
            let set = set!("external_links"; "listening" => i64::from(listening));
            keep_seen(writing, &system, &link, &after, BY, set)?;
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, keeping).await?;
        self.pace.news(of.task_id, self.now() as f64);
        read?;
        Ok(Opened {
            seen,
            link_id: to.on.link.id,
            product: host.product(),
            listening,
            attached: true,
        })
    }
}
