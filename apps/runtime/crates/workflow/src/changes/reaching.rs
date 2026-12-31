//! A task's pull request, its host, and where a push of its commits goes (`current`, packages/runtime/src/workflow/changes/
//! changes.ts; `pushingTo`, `tipBeforePush`, `withContributorGit`, changeHost.ts).

use std::sync::Arc;

use althar_connectors::model::{ChangeState, CodeHost, Repository};
use althar_connectors::products::product_info;
use althar_git::{GitFailed, Target};
use althar_kit::errors::{ErrorCode, PushRefusal};
use althar_kit::js::patterns;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::push_failure::push_failure_of;
use althar_rt_place::connections::git_target;
use althar_rt_read::standing::Folder;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::pushed::{Pull, branch_repository_of, sent_to};
use super::records::{Link, Snapshot, links_of, same_path};
use super::turns::Listening;
use crate::failed::{Failed, PushRefused};

patterns! {
    /// The repository isn't there for this sign-in, as a host says of one it may not see.
    NOT_SEEN = any_case(r"repository not found|returned error: 404");
}

/// A task's pull request, and its host.
pub(super) struct Reached {
    pub link: Link,
    pub seen: Snapshot,
    pub host: Arc<dyn CodeHost>,
    pub repository: Repository,
}

impl Reached {
    /// Its host and repository, as the record names where something was done outside Althar.
    pub fn target(&self) -> String {
        let (product, path) = (self.link.product.as_str(), self.seen.repository());
        format!("{product}:{}", path.join("/"))
    }
}

/// Where a task's pull request takes its commits from and goes to.
pub(super) struct Pushing {
    pub on: Reached,
    pub folder: Folder,
    /// The repository its branch is on, which may be a fork, and where git pushes to it.
    pub own: Repository,
    pub to: Target,
    /// The commit Althar last pushed there.
    pub sent: Option<String>,
}

impl Pushing {
    /// The pull request's own branch, which for one attached to the task may be called otherwise (ADR-052).
    pub fn onto(&self) -> &str {
        self.on.seen.source_or(&self.folder.branch)
    }

    pub fn is_contributors(&self) -> bool {
        self.on.seen.is("maintainerEdit")
    }

    pub fn known(&self) -> [Option<&str>; 2] {
        [self.sent.as_deref(), self.on.seen.head_sha()]
    }
}

/// A connected token can be scoped to the repository a pull request goes into, where the person's own git can sign in to the
/// fork its branch is on: that, for one git failed at so.
pub(super) fn own_sign_in(contributors: bool, to: &Target, failed: &GitFailed) -> Option<Target> {
    if !contributors || to.header.is_none() {
        return None;
    }
    let why = push_failure_of(failed).map(|(why, _)| why);
    let refused = matches!(why, Some(PushRefusal::Denied | PushRefusal::Forbidden));
    (refused || NOT_SEEN.test(&failed.stderr)).then(|| Target::unsigned(&to.url))
}

/// The one of a task's pull requests its actions act on. In a task of several repositories, the one at `url`; without it,
/// the first open one, else its latest: a task whose pull request merged may have another since (ADR-034).
fn acted_on(links: Vec<Link>, url: Option<&str>) -> Option<Link> {
    let of = links.into_iter().map(|link| {
        let seen = link.seen().ok();
        (link, seen)
    });
    let of = of.filter(|(_, seen)| {
        url.is_none_or(|url| seen.as_ref().is_some_and(|seen| seen.url() == url))
    });
    let mut of: Vec<_> = of.collect();
    let is_open = |seen: &Option<Snapshot>| seen.as_ref().is_some_and(Snapshot::is_open);
    let reached = |link: &Link| link.connection_id.is_some();
    // The one it follows first: one attached since takes over from one still open before it (ADR-052).
    let at = of
        .iter()
        .position(|(link, seen)| reached(link) && is_open(seen) && link.listening)
        .or_else(|| {
            of.iter()
                .position(|(link, seen)| reached(link) && is_open(seen))
        })
        .or_else(|| of.iter().rposition(|(link, _)| reached(link)))
        .or_else(|| of.iter().position(|(_, seen)| is_open(seen)))
        .or_else(|| of.len().checked_sub(1))?;
    Some(of.swap_remove(at).0)
}

/// Whether a task's work is done on a worker, whose checkout is the task's own copy of it.
pub(super) fn on_worker(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let worker: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = ?1
            ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(worker.flatten().is_some())
}

impl Listening {
    /// The task's pull request at `url`, or the one it follows, with its host.
    pub(super) async fn current(
        &self,
        task_id: &str,
        url: Option<&str>,
    ) -> Result<Reached, Failed> {
        let task = task_id.to_owned();
        let links = self
            .read(move |connection| links_of(connection, &task))
            .await?;
        let Some(link) = acted_on(links, url) else {
            return Err(ActError::not_found("pull request", task_id).into());
        };
        self.reach(link).await
    }

    /// One of a task's pull requests, with its host.
    pub(super) async fn reach(&self, link: Link) -> Result<Reached, Failed> {
        let not_connected = || {
            let service = product_info(&link.product).map(|info| info.name.to_owned());
            Failed::from(ErrorCode::NotConnected { service })
        };
        let connection_id = link.connection_id.as_deref().ok_or_else(not_connected)?;
        let (_, adapters) = self.connections.adapters(connection_id).await?;
        let host = adapters.host.ok_or_else(not_connected)?;
        let seen = link.seen()?;
        let repository = host.repository(&seen.repository()).await?;
        Ok(Reached {
            link,
            seen,
            host,
            repository,
        })
    }

    /// Refuses a task whose work is done on a worker: that pushes it itself, which isn't here yet, and nothing of the copy here,
    /// behind it, goes.
    pub(super) async fn is_here(&self, task_id: &str) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let away = self
            .read(move |connection| on_worker(connection, &task))
            .await?;
        if away {
            return Err(ActError::owed("pushing a task’s work from its worker").into());
        }
        Ok(())
    }

    /// Where the task's pull request takes its commits from and goes to: its repository's worktree here, where a push of it goes
    /// on the host, and the commit Althar last pushed there.
    pub(super) async fn pushing_to(
        &self,
        task_id: &str,
        url: Option<&str>,
    ) -> Result<Pushing, Failed> {
        let on = self.current(task_id, url).await?;
        let Some(folder) = self.folder_of(task_id, on.seen.url(), true).await? else {
            return Err(ActError::not_found("task’s worktree", task_id).into());
        };
        self.on_its_branch(&folder.path, &folder.branch).await?;
        // A pull request from a fork into the repository it was forked from takes its commits on the fork.
        let pull = Pull {
            number: on.seen.number(),
            source: on.seen.source_or(&folder.branch).to_owned(),
            head: on.seen.head(),
        };
        let (host, path) = (on.host.as_ref(), folder.path.as_path());
        let own = branch_repository_of(&self.git, host, &on.repository, path, &pull).await?;
        let to = git_target(host.push_target(&own).await?);
        let (project, at) = (on.link.project_id.clone(), on.seen.url().to_owned());
        let sent = self
            .read(move |connection| sent_to(connection, &project, &at))
            .await?;
        Ok(Pushing {
            on,
            folder,
            own,
            to,
            sent,
        })
    }

    /// Where the remote's branch is, before a push to it; none where it doesn't say. A contributor can revoke maintainer edits,
    /// close the pull request or delete its branch after a task attaches: a push to theirs goes only where none did.
    pub(super) async fn tip_before_push(&self, of: &Pushing) -> Result<Option<String>, Failed> {
        let (path, onto) = (of.folder.path.as_path(), of.onto());
        if !of.is_contributors() {
            return Ok(self.git.remote_tip(path, &of.to, onto).await);
        }
        let remote = of.on.seen.name();
        let refused = |why| Err(PushRefused::unsent(why, &remote).into());
        let host = of.on.host.as_ref();
        let now = host
            .change(&of.on.repository, of.on.seen.number(), false)
            .await?;
        if now.state != ChangeState::Open || now.source != onto {
            return Err(ErrorCode::ChangedSinceSeen { what: None }.into());
        }
        if now.maintainer_edits != Some(true) {
            return refused(PushRefusal::MaintainerEditsDisabled);
        }
        if !of.on.repository.can_push {
            return refused(PushRefusal::Forbidden);
        }
        match now.head_repository.flatten() {
            Some(head) if head.is_empty() => return refused(PushRefusal::ForkGone),
            Some(head) if same_path(&head, &of.own.path) => {}
            _ => return refused(PushRefusal::Unplaced),
        }
        if onto == of.own.default_branch {
            return refused(PushRefusal::Protected);
        }
        let mut tip = self.git.asked_remote_tip(path, &of.to, onto).await;
        if let Err(failed) = &tip
            && let Some(own) = own_sign_in(true, &of.to, failed)
        {
            tip = self.git.asked_remote_tip(path, &own, onto).await;
        }
        let tip = tip.map_err(|failed| PushRefused::of(&remote, &failed, None))?;
        if tip.is_none() {
            return Err(PushRefused {
                said: Some("the contributor’s branch is gone".to_owned()),
                ..PushRefused::unsent(PushRefusal::Refused, &remote)
            }
            .into());
        }
        Ok(tip)
    }
}
