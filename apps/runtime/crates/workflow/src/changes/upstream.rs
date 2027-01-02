//! Where a task's pull request on its fork closed, and its work went on from the same branch into the repository the fork came
//! from, by hand or after the project said to send it there (`followUpstream`, packages/runtime/src/workflow/changes/
//! changePublishing.ts): the one pull request open there from that branch is followed as if attached, which says so in the
//! thread. None, or several, and nothing changes: the person attaches one. Nor where the task's branch has moved off its head:
//! attaching it starts from that head only on the person's word.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_connectors::dates::date_parse;
use althar_connectors::errors::Reason;
use althar_connectors::model::ChangeState;
use althar_domain::TaskState;
use althar_git::forks::Fork;
use althar_git::remotes::Which;
use althar_kit::errors::{AttachRefusedWhy as Why, ErrorCode};
use althar_record::rusqlite::Connection;
use althar_rt_store::follow_ups::{ChangeClosed, End, EndKind, Given};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::attach::Attaches;
use super::records::{Link, Snapshot, links_of, same_path};
use super::turns::Listening;
use super::{Changes, Inner};
use crate::failed::Failed;

/// How many times it is looked for, where its host can't say.
const LOOKS: u32 = 5;

/// The pull request that closed, and the folder its work went from.
struct Closed {
    link: Link,
    seen: Snapshot,
    path: PathBuf,
    branch: String,
}

/// What came of a look.
enum Looked {
    /// None is followed that wasn't.
    Over,
    Follows,
    /// Its host couldn't answer now: it is to be made again, once the host says it may be asked, where it said when.
    Again {
        retry_at: Option<String>,
    },
}

fn closed_as(
    connection: &Connection,
    device_id: &str,
    closed: &ChangeClosed,
) -> Result<Option<Closed>, ReadError> {
    // A task done, or abandoned, follows nothing more: its host isn't asked.
    let state = "SELECT state FROM tasks WHERE id = ?1";
    let state: Option<String> = first(connection, state, [&closed.task_id], |row| row.get(0))?;
    let open = [TaskState::Open, TaskState::Draft].map(TaskState::as_str);
    if !state.is_some_and(|state| open.contains(&state.as_str())) {
        return Ok(None);
    }
    let mut links = links_of(connection, &closed.task_id)?.into_iter();
    let link = links.find(|link| link.id == closed.link_id && link.connection_id.is_some());
    let Some(link) = link else {
        return Ok(None);
    };
    let seen = link.seen()?;
    // Reopened since, and followed again.
    if seen.state() != ChangeState::Closed {
        return Ok(None);
    }
    let folder: Option<(String, String)> = first(
        connection,
        "SELECT w.path, w.branch FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 AND w.device_id = ?3
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1",
        [seen.url(), &closed.task_id, device_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(folder.map(|(path, branch)| Closed {
        link,
        seen,
        path: path.into(),
        branch,
    }))
}

/// Whether it was on the fork, from a branch of the fork's own: one into the repository it came from already went where it goes.
fn is_of(seen: &Snapshot, fork: &Fork) -> bool {
    let its = &fork.fork.path;
    same_path(&seen.repository(), its)
        && !matches!(seen.head(), Some(Some(head)) if !same_path(&head, its))
}

impl Changes {
    /// What a pull request heard closed is looked at for, as what follows from it: under the task's lock, and one at a time with
    /// every other attaching.
    pub fn follow_closes(&self) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        (listening.follow_ups).after(
            "Changes.followUpstream",
            &[EndKind::ChangeClosed],
            &listening.scope,
            move |end, given| {
                let inner = inner.clone();
                async move {
                    match end {
                        End::ChangeClosed(closed) => inner.look_upstream(closed, &given).await,
                        _ => Ok(()),
                    }
                }
            },
        );
    }
}

impl Inner {
    /// Where the host couldn't say, it is looked for again, a few times, first as long after as listening waits after a failure
    /// and twice that each time after, or once the host says it may be asked. Handed on meanwhile, it stays owed: a restart looks
    /// again.
    async fn look_upstream(
        self: Arc<Self>,
        closed: ChangeClosed,
        given: &Given,
    ) -> Result<(), Failed> {
        let Some(retry_at) = self.look_once(&closed).await? else {
            return Ok(());
        };
        let (listening, inner) = (&self.listening, self.clone());
        let looking = async move { inner.look_again(closed, retry_at).await };
        let name = "Changes.followUpstreamAgain";
        let again = (listening.follow_ups).later(given, name, &listening.scope, looking);
        if let Err(error) = again {
            tracing::warn!(%error, "Could not look again for the pull request a fork’s branch went to");
        }
        Ok(())
    }

    /// Looks for it now; where the host couldn't say, when it may be asked again, as far as it said.
    async fn look_once(&self, closed: &ChangeClosed) -> Result<Option<Option<String>>, Failed> {
        match self.listening.look_upstream(closed).await? {
            Looked::Over => Ok(None),
            Looked::Follows => {
                self.wake.offer(Some(closed.task_id.clone()));
                Ok(None)
            }
            Looked::Again { retry_at } => Ok(Some(retry_at)),
        }
    }

    async fn look_again(
        &self,
        closed: ChangeClosed,
        mut retry_at: Option<String>,
    ) -> Result<(), Failed> {
        let listening = &self.listening;
        let mut waits = listening.every * 4.0;
        for _ in 1..LOOKS {
            let told = retry_at.as_deref().and_then(date_parse);
            let told = told.map_or(0, |at| at - listening.now());
            let told = Duration::from_millis(told.try_into().unwrap_or(0));
            let waited = told.max(Duration::from_secs_f64(waits / 1000.0));
            listening.clock.sleep(waited).await;
            match self.look_once(&closed).await? {
                None => return Ok(()),
                Some(once_more) => retry_at = once_more,
            }
            waits *= 2.0;
        }
        let task = &closed.task_id;
        tracing::warn!(%task, "Gave up following the pull request a fork’s branch went to, after {LOOKS} looks");
        Ok(())
    }
}

impl Listening {
    async fn look_upstream(&self, closed: &ChangeClosed) -> Result<Looked, Failed> {
        let following = Box::pin(self.follow_upstream(closed));
        let following = Box::pin(self.attaching.with_lock("", following));
        let looked = self.locks.with_lock(&closed.task_id, following).await;
        let task = &closed.task_id;
        let code = match looked {
            Ok(true) => return Ok(Looked::Follows),
            Ok(false) => return Ok(Looked::Over),
            Err(Failed::Host(failed))
                if matches!(failed.reason, Reason::Unreachable | Reason::RateLimited) =>
            {
                tracing::info!(%task, "Could not look for the pull request a fork’s branch went to: it is looked for again");
                let retry_at = failed.retry_at;
                return Ok(Looked::Again { retry_at });
            }
            Err(Failed::Act(ActError::Refused(code))) => code,
            Err(error) => return Err(error),
        };
        let ErrorCode::AttachRefused { why, .. } = *code else {
            return Err(Failed::Act(ActError::Refused(code)));
        };
        // Another task's, or this one over: nothing is said in the thread, and the log says why. The rest are said as a warning,
        // as something to look into; what the host or git couldn't do now is tried again.
        match why {
            Why::Followed | Why::SentTo | Why::TaskClosed => {
                tracing::info!(%task, ?why, "Not following the pull request a fork’s branch went to");
            }
            _ => {
                tracing::warn!(%task, ?why, "Not following the pull request a fork’s branch went to");
            }
        }
        Ok(match why {
            Why::Unfetched | Why::HostSaid | Why::NotThere => Looked::Again { retry_at: None },
            _ => Looked::Over,
        })
    }

    /// Whether it follows one now. Given again after a restart, one the task follows already is left as it is.
    async fn follow_upstream(&self, closed: &ChangeClosed) -> Result<bool, Failed> {
        let (of, device) = (closed.clone(), self.instance.device_id.clone());
        let read = self.read(move |connection| closed_as(connection, &device, &of));
        let Some(on) = read.await? else {
            return Ok(false);
        };
        let Some(connection_id) = on
            .link
            .connection_id
            .as_deref()
            .filter(|_| on.path.exists())
        else {
            return Ok(false);
        };
        let remotes = self.git.named_remotes(&on.path, Which::Fetch).await;
        let fork = self.git.forks().fork_of(&remotes.unwrap_or_default());
        let Some(fork) = fork.filter(|fork| is_of(&on.seen, fork)) else {
            return Ok(false);
        };
        let (_, adapters) = self.connections.adapters(connection_id).await?;
        let Some(host) = adapters.host else {
            return Ok(false);
        };
        let upstream = host.repository(&fork.upstream.path).await?;
        let from = host.repository(&on.seen.repository()).await?;
        let source = on.seen.source_or(&on.branch);
        let open = host.find_changes(&upstream, source, Some(&from)).await?;
        let [only] = open.as_slice() else {
            return Ok(false);
        };
        // Followed already: by the person, or by a look given before a restart that stopped before it was done.
        let (task, url) = (closed.task_id.clone(), only.url.clone());
        let followed = self.read(move |connection| {
            let sql = "SELECT 1 FROM external_links WHERE task_id = ?1 AND kind = 'change' AND url = ?2 LIMIT 1";
            first(connection, sql, [task, url], |_| Ok(()))
        });
        if followed.await?.is_some() {
            return Ok(false);
        }
        let attached = self.attach(&closed.task_id, &only.url, Attaches::Upstream);
        Ok(!Box::pin(attached).await?.asks)
    }
}
