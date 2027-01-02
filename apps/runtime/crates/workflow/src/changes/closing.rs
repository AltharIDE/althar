//! What the person has done to a task's pull request on its host besides its commits (`markReady`, `close`, `seenNow`,
//! packages/runtime/src/workflow/changes/changeHost.ts). Each is an action outside Althar, asked for by a key of its own, so one
//! done before isn't done again (`outward.rs`).

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{ChangeRequest, ChangeState};
use althar_record::json::Json;
use althar_record::{Writing, fields, set, sql};
use althar_rt_store::{ActError, content};

use super::heard::{line, show};
use super::keeping::{keep_seen, nothing_else};
use super::kept::{settle_asked, stamp_merged};
use super::reaching::Reached;
use super::records::word_of;
use super::turns::Listening;
use crate::drafts::Came;
use crate::failed::Failed;
use crate::outward::Action;

/// Whose writes these are.
const MARKED: &str = "changeHost.markReady";
const SEEN: &str = "changeHost.seenNow";

const NOT_DELETED: &str = "Althar couldn’t delete the branch. Its log has the details.";

impl Reached {
    pub(super) fn action(&self, operation: &'static str, key: String, request: Json) -> Action {
        Action {
            project_id: self.link.project_id.clone(),
            subject: ("external_link", self.link.id.clone()),
            target: self.target(),
            operation,
            key,
            request,
            retryable: true,
            again: None,
        }
    }
}

impl Listening {
    /// Marks the task's draft ready for review.
    pub(super) async fn mark_ready(&self, task_id: &str, url: Option<&str>) -> Result<(), Failed> {
        let on = self.current(task_id, url).await?;
        if !on.seen.draft() || !on.seen.is_open() {
            return Ok(());
        }
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let read = host.change(repository, on.seen.number(), false).await?;
        if read.state != ChangeState::Open {
            return self.seen_now(&on, &read, None).await;
        }
        self.ready(&on, read).await.map(|_| ())
    }

    /// Marks an open one ready where its host has it as a draft, as `read` says, and keeps it so: it as its host has it then.
    pub(super) async fn ready(
        &self,
        on: &Reached,
        read: ChangeRequest,
    ) -> Result<ChangeRequest, Failed> {
        let (host, repository) = (on.host.as_ref(), &on.repository);
        // Marked ready on its host meanwhile, it is as the host has it. Put back in draft since it was marked ready here, marking
        // it again is another mark.
        let ready: ChangeRequest = if !read.draft {
            read
        } else {
            let request = fields! { "number" => on.seen.number().0 };
            let key = format!("mark_ready:{}:{}", on.link.id, read.updated_at);
            let marking = on.action("mark_ready", key, request);
            let asking = host.mark_ready(repository, &read);
            self.outside.act(marking, None, |_| true, asking).await?
        };
        let mut after = on.seen.clone();
        after.set("draft", ready.draft);
        after.set("state", word_of(ready.state));
        let (link, system) = (on.link.clone(), self.instance.system_id.clone());
        let keeping = move |writing: &Writing<'_>| {
            keep_seen(writing, &system, &link, &after, MARKED, nothing_else())
        };
        self.ledger.write(None, keeping).await?;
        Ok(ready)
    }

    /// Closes the task's pull request at `url` unmerged, as the person asked, through its host, and keeps what the host says
    /// after: one merged meanwhile stays merged. Its branch on the host goes too where they asked, once it is closed; what the
    /// host said to that is given.
    pub(super) async fn close(
        &self,
        task_id: &str,
        url: &str,
        delete_branch: bool,
    ) -> Result<Option<String>, Failed> {
        let on = self.current(task_id, Some(url)).await?;
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let number = on.seen.number();
        let read = host.change(repository, number, false).await?;
        let closed: ChangeRequest = if read.state != ChangeState::Open {
            read
        } else {
            // Reopened on the host since, closing it again is another close. Closing reads it first, so asking again closes it once.
            let key = format!("close:{}:{}", on.link.id, read.updated_at);
            let closing = on.action("close", key, fields! { "number" => number.0 });
            let asking = host.close_change(repository, &read);
            self.outside.act(closing, None, |_| true, asking).await?
        };
        self.seen_now(&on, &closed, None).await?;
        if !delete_branch || closed.state != ChangeState::Closed {
            return Ok(None);
        }
        let key = format!("delete_branch:{}:{}", on.link.id, closed.updated_at);
        let request = fields! { "number" => number.0, "branch" => closed.source.as_str() };
        let deleting = on.action("delete_branch", key, request);
        let asking = async { host.delete_branch(repository, &closed).await.map(|()| true) };
        match self.outside.act(deleting, None, |_| true, asking).await {
            Ok(_) => Ok(None),
            Err(Failed::Host(ConnectorFailed { message, .. })) => Ok(Some(message)),
            Err(error) => {
                tracing::warn!(%error, "Deleting branch failed");
                Ok(Some(NOT_DELETED.to_owned()))
            }
        }
    }

    /// A change as its host has it now, kept: said in the task's thread where it merged or closed since it was seen, and listened
    /// to no more; what the lead asked to push to it is closed, and a merge may settle its task. One merged is listened to until
    /// what follows it is done: a stop, or a host that can't be asked just now, leaves that to the next look. `said` is a line
    /// beside it.
    pub(super) async fn seen_now(
        &self,
        on: &Reached,
        read: &ChangeRequest,
        said: Option<String>,
    ) -> Result<(), Failed> {
        let before = &on.seen;
        let mut after = before.clone();
        after.set("state", word_of(read.state));
        after.set("draft", read.draft);
        after.set("title", read.title.as_str());
        if let Some(head) = &read.head_sha {
            after.set("headSha", head.as_str());
        }
        after.set("target", read.target.as_str());
        if read.queued == Some(true) {
            after.set("queued", true);
        }
        let merged = after.state() == ChangeState::Merged;
        let (link, system) = (on.link.clone(), self.instance.system_id.clone());
        let (seen, was) = (after.clone(), before.clone());
        let keeping = move |writing: &Writing<'_>| {
            let with = match seen.state() {
                ChangeState::Open => nothing_else(),
                ChangeState::Merged => set!("external_links"; "listening" => 1),
                ChangeState::Closed => set!("external_links"; "listening" => 0),
            };
            keep_seen(writing, &system, &link, &seen, SEEN, with)?;
            if let Some(said) = said {
                show(writing, &link, &line(said))?;
            }
            if seen.is_open() {
                return Ok(());
            }
            if seen.state() != was.state() {
                let arrival = content!(Arrival;
                    "source" => link.product.as_str(),
                    "kind" => word_of(seen.state()),
                    "from" => Json::Null,
                    "where" => was.name(),
                    "url" => was.url(),
                );
                show(writing, &link, &arrival)?;
            }
            settle_asked(writing, &link.task_id, was.url(), "closed")?;
            if merged && was.state() != ChangeState::Merged {
                stamp_merged(writing, &link, &was)?;
            }
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, keeping).await?;
        let landed = merged && before.state() != ChangeState::Merged;
        if landed {
            self.issues_follow(&on.link.task_id, Came::Merged, before);
            self.base_moved(&on.link.project_id);
        }
        if !after.is_open() {
            let of = (on.link.task_id.as_str(), on.link.id.as_str());
            self.forget_unsent(of).await?;
        }
        if !merged {
            return Ok(());
        }
        // Where git, the store or the host couldn't say all of it, the merge stands, and listening asks again.
        if let Err(error) = self.merge_follows(&on.link, &after, landed).await {
            tracing::warn!(%error, "Could not settle a merged task");
            return Ok(());
        }
        let link_id = on.link.id.clone();
        let ending = move |writing: &Writing<'_>| {
            writing.run(
                sql!("UPDATE external_links SET listening = 0 WHERE id = ?1"),
                [&link_id],
            )?;
            Ok::<_, ActError>(())
        };
        Ok(self.ledger.write(None, ending).await?)
    }
}
