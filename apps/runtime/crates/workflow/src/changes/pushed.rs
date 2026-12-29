//! What a pull request has of its task's work, and where its commits go (`sentTo`, `branchRepositoryOf`, `pushTargetOf`,
//! `behindAny`, packages/runtime/src/workflow/changes/changeHost.ts; `caughtUp`, listening.ts).

use std::path::Path;

use althar_connectors::errors::Reason;
use althar_connectors::json::Num;
use althar_connectors::model::{ChangeRequest, ChangeState, CodeHost, PushTarget, Repository};
use althar_git::address::parse_remote;
use althar_git::remotes::Which;
use althar_git::{Git, Target};
use althar_kit::errors::{ErrorCode, PushRefusal};
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::said_words::name_of;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::records::same_path;
use crate::failed::Failed;

/// The commit Althar last pushed to a pull request, as the record of its push keeps it.
pub fn sent_to(
    connection: &Connection,
    project_id: &str,
    url: &str,
) -> Result<Option<String>, ReadError> {
    let sent: Option<Option<String>> = first(
        connection,
        "SELECT head_commit FROM repository_changes WHERE pull_request_url = ?1 AND project_id = ?2 LIMIT 1",
        [url, project_id],
        |row| row.get(0),
    )?;
    Ok(sent.flatten())
}

/// Whether any of `commits` is one of `tips`, or behind one.
pub async fn behind_any(git: &Git, path: &Path, commits: &[&str], tips: &[&str]) -> bool {
    for commit in commits {
        for tip in tips {
            let args = ["merge-base", "--is-ancestor", commit, tip];
            if commit == tip || git.outcome(path, args).await.is_ok() {
                return true;
            }
        }
    }
    false
}

/// A pull request, for where its commits go: its branch, and the repository that is on, as its host last said.
#[derive(Clone, Debug)]
pub struct Pull {
    pub number: Num,
    pub source: String,
    pub head: Option<Option<Vec<String>>>,
}

/// The place git reaches a repository its host gave by, signed in as its connection.
pub fn git_target(target: PushTarget) -> Target {
    Target {
        header: target.header.map(|header| header.told().to_owned()),
        url: target.url,
    }
}

/// The repository a pull request's branch is on, where its commits are pushed, whatever the project says of the task's next
/// ones (ADR-085): where its host last said, else where it says now. Where it says the fork is gone, nowhere. Where it
/// doesn't say, the one repository of the clone's remotes whose branch of that name stands at the head the host gives now: a
/// branch's name or a saved head doesn't make it the pull request's, and a push for an open pull request never makes a new
/// one. The host unread or a remote unanswered settles nothing, so nothing goes.
pub async fn branch_repository_of(
    git: &Git,
    host: &dyn CodeHost,
    repository: &Repository,
    path: &Path,
    pull: &Pull,
) -> Result<Repository, Failed> {
    let words = host.words();
    let remote = name_of(words.short, words.prefix, pull.number);
    let refused = |why: PushRefusal| {
        Failed::from(ActError::from(ErrorCode::PushRefused {
            why,
            remote: remote.clone(),
            said: None,
            host: None,
            needs: None,
        }))
    };
    let unplaced = || refused(PushRefusal::Unplaced);
    let read = match pull.head {
        Some(_) => None,
        None => Some(host.change(repository, pull.number, false).await?),
    };
    let said = pull.head.clone();
    let head = said.or_else(|| read.as_ref()?.head_repository.clone());
    match head {
        Some(None) => return Ok(repository.clone()),
        Some(Some(head)) if head.is_empty() => return Err(refused(PushRefusal::ForkGone)),
        Some(Some(head)) if same_path(&head, &repository.path) => return Ok(repository.clone()),
        Some(Some(head)) => return Ok(host.repository(&head).await?),
        None => {}
    }
    let at = read.and_then(|read| read.head_sha).ok_or_else(unplaced)?;
    let remotes = git.named_remotes(path, Which::Fetch).await;
    let remotes = remotes.map_err(|_| unplaced())?;
    let places: Vec<_> = remotes
        .iter()
        .filter_map(|remote| parse_remote(&remote.url))
        .collect();
    // Its own remote says the name the clone knows this host by, which its web address may not.
    let own = places
        .iter()
        .find(|place| same_path(&place.path, &repository.path));
    let here = own
        .map(|place| place.host.clone())
        .or_else(|| Some(parse_remote(&repository.web_url)?.host));
    let mut candidates = vec![repository.clone()];
    let mut looked: Vec<&[String]> = vec![&repository.path];
    for place in places
        .iter()
        .filter(|place| Some(&place.host) == here.as_ref())
    {
        if looked.iter().any(|path| same_path(path, &place.path)) {
            continue;
        }
        looked.push(&place.path);
        match host.repository(&place.path).await {
            Ok(other) => candidates.push(other),
            Err(error) if error.reason == Reason::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let mut on = Vec::new();
    for candidate in candidates {
        let target = git_target(host.push_target(&candidate).await?);
        // A remote that doesn't answer may be the one with the branch, so none settles it then.
        let tip = git.asked_remote_tip(path, &target, &pull.source).await;
        if tip.map_err(|_| unplaced())?.as_ref() == Some(&at) {
            on.push(candidate);
        }
    }
    match (on.pop(), on.is_empty()) {
        (Some(only), true) => Ok(only),
        _ => Err(unplaced()),
    }
}

/// Where a pull request's commits are pushed: the repository its branch is on.
pub async fn push_target_of(
    git: &Git,
    host: &dyn CodeHost,
    repository: &Repository,
    path: &Path,
    pull: &Pull,
) -> Result<Target, Failed> {
    let on = branch_repository_of(git, host, repository, path, pull).await?;
    Ok(git_target(host.push_target(&on).await?))
}

/// A pull request's head as its host says, unless the host hasn't read Althar's last push to it yet: for a moment after a
/// push, GitHub still answers with the head before, behind what was pushed (`sent`). Where the remote's branch is on what was
/// pushed, that is its head; where it isn't, someone moved it back, and the host is right. `path` is its folder here.
pub async fn caught_up(
    git: &Git,
    host: &dyn CodeHost,
    repository: &Repository,
    read: &ChangeRequest,
    (sent, path): (&str, &Path),
) -> Option<String> {
    let said = read.head_sha.clone()?;
    if read.state != ChangeState::Open || sent == said {
        return Some(said);
    }
    if !behind_any(git, path, &[&said], &[sent]).await {
        return Some(said);
    }
    let pull = Pull {
        number: read.number,
        source: read.source.clone(),
        head: read.head_repository.clone(),
    };
    let Ok(target) = push_target_of(git, host, repository, path, &pull).await else {
        return Some(said);
    };
    let tip = git.remote_tip(path, &target, &read.source).await;
    Some(tip.filter(|tip| tip == sent).unwrap_or(said))
}
