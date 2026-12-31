//! A project's repository, only on this computer, put on a host the person is connected to
//! (packages/runtime/src/workflow/changes/publish.ts): a repository made there, empty, under the owner they chose; `origin`
//! set to it; and the branch checked out pushed, followed from then on, as a clone's is. From then, Althar finds the host by
//! its remote, as it does any repository's, and its tasks open changes there.
//!
//! Made and not pushed, as where the network went meanwhile, `origin` stays: putting it on the host again finds the
//! repository it made, still with nothing on its branch, and pushes to it rather than making another. A repository with a
//! remote of any other kind is refused: it is on a host.

use std::path::Path;

use althar_connectors::errors::Reason;
use althar_connectors::model::{CodeHost, NewHostRepository, Repository};
use althar_git::forks::Remote;
use althar_git::remotes::{Push, Which};
use althar_git::{Git, GitFailed};
use althar_kit::errors::{ErrorCode, PublishRefusal};
use althar_rt_store::ActError;

use crate::connections::{ConnectionError, Connections};
use crate::connections::{HostOf, git_target};

/// A repository as its host has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    /// As the host names it: northwind/app.
    pub remote: String,
    pub web_url: String,
    pub branch: String,
}

/// Refused, with what the host or git said, for one of the host's own: which its words name.
fn refused(why: PublishRefusal, remote: String, on: Option<(&str, String)>) -> ConnectionError {
    let (host, said) = on.unzip();
    let host = host.map(str::to_owned);
    ConnectionError::refused(ErrorCode::PublishRefused { why, remote, host }, said)
}

fn unread(failed: GitFailed) -> ConnectionError {
    ActError::from(failed).into()
}

/// The repository made here before and not pushed to, which is picked up where it stopped: none where its remote is
/// anything else, which is a host's already.
async fn made_before(
    git: &Git,
    root: &Path,
    (connections, connection_id): (&Connections, &str),
    (host, branch): (&dyn CodeHost, &str),
    origin: &Remote,
) -> Result<Option<Repository>, ConnectionError> {
    let remotes = [origin.url.clone()];
    let found = connections.host_of(&remotes, HostOf::default());
    let found = found.await.ok().flatten();
    let Some(found) = found.filter(|found| found.connection_id == connection_id) else {
        return Ok(None);
    };
    let Ok(there) = host.repository(&found.path).await else {
        return Ok(None);
    };
    let target = git_target(host.push_target(&there).await?);
    let tip = git.asked_remote_tip(root, &target, branch).await;
    Ok(matches!(tip, Ok(None)).then_some(there))
}

/// Puts the repository at `root` on a connection's host, as `new` says it.
pub async fn publish_repository(
    git: &Git,
    connections: &Connections,
    root: &Path,
    connection_id: &str,
    new: &NewHostRepository,
) -> Result<Published, ConnectionError> {
    let (info, adapters) = connections.adapters(connection_id).await?;
    let host = adapters.host;
    let host = host.ok_or_else(|| ActError::not_found("connection", connection_id))?;
    let host = host.as_ref();
    let branch = git.current_branch(root).await;
    let branch = branch.unwrap_or_else(|| "main".to_owned());
    let remotes = git.named_remotes(root, Which::Fetch).await;
    let remotes = remotes.map_err(unread)?;
    let made = if let Some(first) = remotes.first() {
        let origin = remotes.iter().find(|remote| remote.name == "origin");
        let before = match origin {
            None => None,
            Some(origin) => {
                let reached = (connections, connection_id);
                made_before(git, root, reached, (host, &branch), origin).await?
            }
        };
        before.ok_or_else(|| {
            let url = origin.unwrap_or(first).url.clone();
            refused(PublishRefusal::HasRemote, url, None)
        })?
    } else {
        let made = host.create_repository(new).await.map_err(|failed| {
            if failed.reason != Reason::Rejected {
                return failed.into();
            }
            let named = format!("{}/{}", new.owner.id, new.name);
            refused(
                PublishRefusal::Taken,
                named,
                Some((&info.name, failed.message)),
            )
        })?;
        let target = host.push_target(&made).await?;
        let add = ["remote", "add", "origin", &target.url];
        git.git(root, add).await.map_err(unread)?;
        made
    };
    let target = git_target(host.push_target(&made).await?);
    let remote = made.path.join("/");
    let pushed = git.push_to(root, &target, &branch, Push::default()).await;
    pushed.map_err(|failed| {
        tracing::warn!(%failed, "A repository made on its host couldn't be pushed to it");
        let said = (info.name.as_str(), failed.stderr.clone());
        refused(PublishRefusal::PushFailed, remote.clone(), Some(said))
    })?;
    // Followed as a clone's branch is: its upstream, and where it is there, so the person's own git and Althar's agree on it.
    let there = format!("refs/remotes/origin/{branch}");
    let (follows, merges) = (
        format!("branch.{branch}.remote"),
        format!("branch.{branch}.merge"),
    );
    let head = format!("refs/heads/{branch}");
    for args in [
        ["update-ref", &there, "HEAD"],
        ["config", &follows, "origin"],
        ["config", &merges, &head],
    ] {
        git.git(root, args).await.map_err(unread)?;
    }
    let head = ["symbolic-ref", "refs/remotes/origin/HEAD", &there];
    let _ = git.git(root, head).await;
    Ok(Published {
        remote,
        web_url: made.web_url,
        branch,
    })
}
