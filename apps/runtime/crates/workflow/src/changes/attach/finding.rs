//! The pull request a task is asked to follow, found and read on its host: which of the task's repositories it is of, whether
//! the task can push to its branch, and whether another task's work goes there already.

use std::sync::Arc;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::json::Num;
use althar_connectors::model::{ChangeRequest, ChangeState, CodeHost, Repository};
use althar_connectors::products::LinkRef;
use althar_domain::ChangeTarget;
use althar_git::Target;
use althar_git::forks::work_remotes;
use althar_git::remotes::Which;
use althar_kit::errors::AttachRefusedWhy as Why;
use althar_kit::js::{self, patterns};
use althar_record::rusqlite::Connection;
use althar_rt_place::connections::HostOf;
use althar_rt_place::connections::git_target;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use super::super::guarded::others_build_on;
use super::super::reaching::own_sign_in;
use super::super::records::{Snapshot, same_path, word_of};
use super::super::turns::Listening;
use super::{Because, Place, Row, Task, named, refused};
use crate::failed::Failed;

patterns! {
    LINK = any_case(r"^https?://");
}

/// The pull request the task is to follow, as its host has it now, and where its branch is.
pub(super) struct Pull {
    pub host: Arc<dyn CodeHost>,
    pub connection_id: String,
    pub repository: Repository,
    pub now: ChangeRequest,
    /// The folder whose work goes to it.
    pub row: Row,
    /// Whether its branch is on a contributor's fork, which lets maintainers edit it.
    pub contributors: bool,
    /// Whether others build on its branch: attached all the same, what goes there is the person's to push.
    pub guarded: bool,
    /// Its head, as its branch has it: fetched here.
    pub tip: String,
}

impl Pull {
    /// As the host says it: PR #185.
    pub fn name(&self) -> String {
        self.snapshot().name()
    }

    /// As its task's link keeps it.
    pub fn snapshot(&self) -> Snapshot {
        let words = self.host.words();
        let mut seen = Snapshot::of(&self.now, &self.repository.path, &words, None, None);
        seen.set("headSha", self.tip.as_str());
        seen.set("attached", true);
        if self.contributors {
            seen.set("maintainerEdit", true);
        }
        if self.guarded {
            seen.set("guarded", true);
        }
        seen
    }
}

/// What a host said no to.
pub(super) fn host_said(failed: ConnectorFailed) -> Failed {
    match failed.reason {
        Reason::NotFound => refused(Why::NotThere, Because::default()),
        _ => {
            let because = Because {
                said: Some(failed.message.to_string()),
                ..Because::default()
            };
            refused(Why::HostSaid, because)
        }
    }
}

/// The task another pull request's address is taken by, by its slug: one that listens to it.
fn followed_by(
    connection: &Connection,
    task: &Task,
    url: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT k.slug FROM external_links x JOIN tasks k ON k.id = x.task_id
            WHERE x.project_id = ?1 AND x.kind = 'change' AND x.url = ?2 AND x.listening = 1
              AND x.task_id <> ?3 AND k.state IN ('open', 'draft') LIMIT 1",
        [&task.project_id, url, &task.id],
        |row| row.get(0),
    )
}

/// One another open task's work still goes to, listened to or not: its pushes would land on the same branch. One it was
/// attached to goes there only while it last saw it open; closed since, it publishes elsewhere, reopened or not.
fn sent_by(connection: &Connection, task: &Task, url: &str) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT k.slug FROM repository_changes c JOIN folders w ON w.id = c.folder_id JOIN tasks k ON k.id = w.task_id
            WHERE c.project_id = ?1 AND c.pull_request_url = ?2 AND w.task_id <> ?3
              AND k.state IN ('open', 'draft')
              AND c.id = (SELECT l.id FROM repository_changes l WHERE l.folder_id = c.folder_id ORDER BY l.created_at DESC, l.rowid DESC LIMIT 1)
              AND NOT EXISTS (SELECT 1 FROM external_links x WHERE x.task_id = w.task_id AND x.kind = 'change' AND x.url = c.pull_request_url
                AND json_extract(x.snapshot, '$.attached') = 1 AND x.state <> 'open')
            LIMIT 1",
        [&task.project_id, url, &task.id],
        |row| row.get(0),
    )
}

impl Listening {
    /// Each of the task's folders on a connected host, with where its pull requests are.
    pub(super) async fn places_of(&self, folders: &[Row]) -> Result<Vec<Place>, Failed> {
        let mut places = Vec::new();
        for row in folders.iter().filter(|row| row.path.exists()) {
            let remotes = self.git.named_remotes(&row.path, Which::Fetch).await;
            let remotes = remotes.unwrap_or_default();
            let fork = self.git.forks().fork_of(&remotes);
            let urls = match &fork {
                None => work_remotes(&remotes, &row.remotes),
                Some(fork) => vec![fork.fork.url.clone()],
            };
            let how = HostOf { from_cli: true };
            if let Some(found) = self.connections.host_of(&urls, how).await? {
                places.push(Place {
                    row: row.clone(),
                    fork,
                    found,
                });
            }
        }
        Ok(places)
    }

    /// The pull request asked for, by its link or its number: the repository of the task it is of, the path its host has it at,
    /// and its number there. A repository's first change stands for it; which change takes the pull request is worked out once
    /// it is read.
    pub(super) async fn chosen<'a>(
        &self,
        places: &'a [Place],
        asked: &str,
    ) -> Result<(&'a Place, Vec<String>, Num), Failed> {
        let mut repositories: Vec<&Place> = Vec::new();
        for place in places {
            let its = |one: &&Place| one.row.binding_id == place.row.binding_id;
            if !repositories.iter().any(its) {
                repositories.push(place);
            }
        }
        let asked = js::trim(asked);
        if LINK.test(asked) {
            let Some(linked) = self.connections.resolve(asked).await? else {
                return Err(refused(Why::LinkUnconnected, Because::default()));
            };
            let LinkRef::Change { path, number, .. } = linked.reference else {
                return Err(refused(Why::NotAPullRequest, Because::default()));
            };
            // On the host the repository is on, not one of the same path on another host Althar is connected to.
            let is_its = |place: &&&Place| {
                let above = place.fork.as_ref().map(|fork| &fork.upstream.path);
                place.found.connection_id == linked.connection_id
                    && (same_path(&place.found.path, &path)
                        || above.is_some_and(|above| same_path(above, &path)))
            };
            let Some(place) = repositories.iter().find(is_its) else {
                let because = Because {
                    path: Some(path.join("/")),
                    ..Because::default()
                };
                return Err(refused(Why::OtherRepository, because));
            };
            return Ok((*place, path, number));
        }
        let number = asked.strip_prefix('#').unwrap_or(asked);
        let digits = !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit());
        let number: Option<f64> = number.parse().ok().filter(|_| digits);
        let Some(number) = number else {
            return Err(refused(Why::NoNumber, Because::default()));
        };
        let place = match repositories[..] {
            [] => return Err(refused(Why::RepositoryUnconnected, Because::default())),
            [only] => only,
            _ => {
                let names = repositories.iter().map(|place| place.row.name.clone());
                let because = Because {
                    repositories: Some(names.collect()),
                    ..Because::default()
                };
                return Err(refused(Why::Several, because));
            }
        };
        // By its number, where the repository's pull requests open: the one a fork came from, where the project sends them there.
        let upwards = matches!(
            place.row.target,
            Some(ChangeTarget::Upstream | ChangeTarget::UpstreamBranch)
        );
        let path = match &place.fork {
            Some(fork) if upwards => &fork.upstream.path,
            _ => &place.found.path,
        };
        Ok((place, path.clone(), Num(number)))
    }

    /// The pull request read from its host: open, its branch one the task can push to, no other task's, and its head fetched.
    pub(super) async fn pull_of(
        &self,
        task: &Task,
        (place, folders): (&Place, &[Row]),
        (path, number): (Vec<String>, Num),
    ) -> Result<Pull, Failed> {
        let Place { found, fork, .. } = place;
        let host = &found.host;
        let repository = host.repository(&path).await.map_err(host_said)?;
        let now = host.change(&repository, number, false).await;
        let now = now.map_err(host_said)?;
        let path = &repository.path;
        let name = Snapshot::of(&now, path, &host.words(), None, None).name();
        if now.state != ChangeState::Open {
            let because = Because {
                state: Some(word_of(now.state).to_owned()),
                ..named(&name)
            };
            return Err(refused(Why::Closed, because));
        }
        // One whose branch is a change's own is that change's: recorded on it, in place of any open one it had, and the task
        // follows the rest as before (a task is a conversation plus parts).
        let own = folders.iter().find(|one| {
            one.binding_id == place.row.binding_id && one.branch == now.source && one.path.exists()
        });
        let row = own.unwrap_or(&place.row).clone();
        // Its branch is on the repository this clone pushes to, or on a contributor's fork that lets maintainers edit. Where the
        // project sends branches upstream (ADR-085), the upstream repository can have its own branches too. Where the host
        // doesn't say which repository it is on, a branch of the same name here may be another's: none is pushed to.
        let pushes = fork.as_ref().map_or(&found.path, |fork| &fork.fork.path);
        let head_path = match &now.head_repository {
            None => return Err(refused(Why::Unplaced, named(&name))),
            Some(Some(head)) if head.is_empty() => {
                return Err(refused(Why::ForkGone, named(&name)));
            }
            Some(head) => head.as_ref().unwrap_or(path),
        };
        let above = fork.as_ref().map(|fork| &fork.upstream.path);
        let branches_there = row.target == Some(ChangeTarget::UpstreamBranch)
            && above.is_some_and(|above| same_path(head_path, above));
        let outside = !same_path(head_path, pushes) && !(branches_there && repository.can_push);
        let contributors = outside && !same_path(head_path, path);
        let at = |path: &[String]| Because {
            path: Some(path.join("/")),
            ..named(&name)
        };
        if contributors {
            if now.maintainer_edits != Some(true) {
                return Err(refused(Why::EditsDisabled, at(head_path)));
            }
            if !repository.can_push {
                return Err(refused(Why::CantPush, at(path)));
            }
        } else if outside {
            let because = Because {
                branch: Some(now.source.clone()),
                pushes: Some(pushes.join("/")),
                ..at(head_path)
            };
            return Err(refused(Why::Elsewhere, because));
        }
        let own = match same_path(head_path, pushes) {
            true => pushes,
            false => head_path,
        };
        self.is_free(task, &name, &now.url).await?;
        let its_own = match same_path(own, path) {
            true => repository.clone(),
            false => host.repository(own).await.map_err(host_said)?,
        };
        let to = host.push_target(&its_own).await;
        let to = git_target(to.map_err(host_said)?);
        let guarded = others_build_on(host.as_ref(), &repository.path, &its_own, &now.source).await;
        let guarded = guarded.map_err(host_said)?;
        // Its head as its branch has it now, fetched here: what the task's branch must be on for its pushes to add to it.
        let tip = self.fetched(&row, (&to, contributors), &now.source).await;
        let Some(tip) = tip else {
            let because = Because {
                branch: Some(now.source.clone()),
                ..at(own)
            };
            return Err(refused(Why::Unfetched, because));
        };
        Ok(Pull {
            host: host.clone(),
            connection_id: found.connection_id.clone(),
            repository,
            now,
            row,
            contributors,
            guarded,
            tip,
        })
    }

    async fn is_free(&self, task: &Task, name: &str, url: &str) -> Result<(), Failed> {
        let (its, at) = (task.clone(), url.to_owned());
        let read = self.read(move |connection| {
            let followed = followed_by(connection, &its, &at)?;
            Ok((followed, sent_by(connection, &its, &at)?))
        });
        let (why, other) = match read.await? {
            (Some(other), _) => (Why::Followed, other),
            (None, Some(other)) => (Why::SentTo, other),
            (None, None) => return Ok(()),
        };
        let because = Because {
            task: Some(other),
            ..named(name)
        };
        Err(refused(why, because))
    }

    async fn fetched(
        &self,
        row: &Row,
        (to, contributors): (&Target, bool),
        source: &str,
    ) -> Option<String> {
        let into = format!("refs/althar/pull-request/{source}");
        let (git, path) = (&self.git, row.path.as_path());
        if !contributors {
            return git.fetch_into(path, to, source, &into).await;
        }
        let failed = match git.fetched_into(path, to, source, &into).await {
            Ok(tip) => return Some(tip),
            Err(failed) => failed,
        };
        let to = own_sign_in(true, to, &failed)?;
        git.fetch_into(path, &to, source, &into).await
    }
}
