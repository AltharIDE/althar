//! Open tasks looked at now for what already conflicts (`lookHere`, `resolveNow`, `sweep`, packages/runtime/src/workflow/
//! changes/changes.ts): as the person asks, and every few turns. The errands reminded of in the same round of the TypeScript's
//! come with them.

use std::time::Duration;

use althar_kit::background::contained;
use althar_record::rusqlite::Connection;
use althar_rt_read::standing::looked_for::Unsent;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

use super::Inner;
use super::askable::{Askable, Asking};
use super::conflicts::{BASE_TURNS, How, Stands, couldnt_merge, couldnt_read, no_folder};
use super::local_merge::conflicts_of;
use super::merging_here::repositories_here;
use super::records::{Link, links_of};
use super::turns::Listening;
use crate::failed::Failed;

/// The open tasks of a project, or of every one not archived: those without a folder here too, whose pull requests are looked
/// at all the same, to say why nothing can be merged here.
fn open_tasks(connection: &Connection, project_id: Option<&str>) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT k.id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.state = 'open'
              AND CASE WHEN ?1 IS NULL THEN k.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)
                ELSE k.project_id = ?1 END
            ORDER BY k.created_at, k.rowid",
        [project_id],
        |row| row.get(0),
    )
}

/// The open pull requests listened to, with their tasks, in projects not archived.
fn open_listened(connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        "SELECT id, task_id FROM external_links WHERE kind = 'change' AND listening = 1 AND state = 'open'
            AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL) ORDER BY created_at",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

impl Listening {
    async fn listened_of(&self, task_id: &str) -> Result<Vec<Link>, ReadError> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| links_of(connection, &task));
        let mut links = links.await?;
        links.retain(|link| link.listening);
        Ok(links)
    }

    /// A task's conflicts here, for whoever has the task to itself: its repositories without a pull request are merged with
    /// their default branches without anything moving. Where its lead isn't asked, or a branch can't be looked at here, why not
    /// is kept for its card.
    async fn look_here(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        let asking = Asking {
            force,
            targets: None,
        };
        // Turned off, a branch merging here is the person's: Merge says it conflicts, as ever.
        match self.askable(task_id, None, asking).await? {
            Askable::Off
            | Askable::Resolving
            | Askable::Checking
            | Askable::Why { off: true, .. } => return Ok(()),
            _ => {}
        }
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let all = self.read(move |connection| repositories_here(connection, &device, &task));
        let mut targets = Vec::new();
        // Why a branch couldn't be looked at here: no conflict found isn't none there.
        let mut couldnt = None;
        for one in all.await?.iter().filter(|one| !one.opened) {
            let head = match self.git.commit_of(&one.worktree, "HEAD").await {
                Ok(head) => head,
                Err(failed) => {
                    let is_there = one.worktree.exists();
                    if is_there {
                        tracing::warn!(error = %failed, "Could not read the branch a task works on");
                    }
                    couldnt.get_or_insert_with(|| match is_there {
                        true => couldnt_read(&failed),
                        false => no_folder(&one.base),
                    });
                    continue;
                }
            };
            match conflicts_of(&self.git, &one.root, &one.base, &head).await {
                None => {
                    couldnt.get_or_insert_with(|| couldnt_merge(&one.base));
                }
                Some(files) if files.is_empty() => {}
                Some(_) => {
                    let base = format!("refs/heads/{}", one.base);
                    targets.push(self.git.commit_of(&one.root, &base).await?);
                }
            }
        }
        if targets.is_empty() {
            // A task with a pull request too is said of as that is looked at, unless a branch here couldn't be: that, where it
            // says no conflict.
            let listened = !self.listened_of(task_id).await?.is_empty();
            let conflicts = || {
                let said = self.looked_for().unsent(task_id);
                said.is_some_and(|said| said.checked)
            };
            match couldnt {
                Some(_) if listened && conflicts() => {}
                Some(why) => {
                    let unsent = Unsent {
                        why,
                        checked: false,
                    };
                    self.not_sent(task_id, unsent, true).await?;
                }
                None if !listened => self.forget_unsent(task_id).await?,
                None => {}
            }
            return Ok(());
        }
        let asking = Asking {
            force,
            targets: Some(&targets),
        };
        let asked = self.askable(task_id, None, asking).await?;
        Ok(self.say_why(task_id, asked, force).await?)
    }

    /// The same, one thing at a time on the task.
    async fn looks_here(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        let looking = Box::pin(self.look_here(task_id, force));
        self.locks.with_lock(task_id, looking).await
    }

    /// A task's conflicts, looked for now: here, then on its listened pull requests, asked about now, each merged here with its
    /// target fetched again.
    async fn conflicts_now(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        self.looks_here(task_id, force).await?;
        let now = self.now() as f64;
        let how = How {
            force,
            fresh: true,
            sweep: false,
        };
        for link in self.listened_of(task_id).await? {
            if self.pace.is_let(&link, now) {
                self.listen_to(&link, now, how).await;
            }
        }
        Ok(())
    }

    async fn conflicts_of_task(&self, task_id: &str, force: bool) {
        let looked = contained(Box::pin(self.conflicts_now(task_id, force))).await;
        if let Some(Err(error)) = looked {
            tracing::warn!(%error, "Could not look for a conflict to resolve");
        }
    }

    /// Each open task of a project's, looked at now for what already conflicts.
    pub(super) async fn conflicts_in(&self, project_id: String) {
        let open = self.read(move |connection| open_tasks(connection, Some(&project_id)));
        match open.await {
            Ok(tasks) => {
                for task in &tasks {
                    self.conflicts_of_task(task, false).await;
                }
            }
            Err(error) => tracing::warn!(%error, "Could not look for conflicts to resolve"),
        }
    }

    /// A look the person asked for begins: its card says nothing of what kept the last one until it ends.
    pub(super) async fn looking(&self, task_id: &str) {
        self.looked_for().looking(task_id);
        self.shows_look(task_id).await;
    }

    /// One task, as its person's Resolve now: past the rules, a stop and a round handed back. Its card says again what was found.
    pub(super) async fn resolve_now(&self, task_id: &str) {
        self.looks.press(task_id);
        self.conflicts_of_task(task_id, true).await;
        self.looked_for().looked(task_id);
        self.shows_look(task_id).await;
    }

    async fn shows_look(&self, task_id: &str) {
        if let Err(error) = self.shows_again(task_id).await {
            tracing::warn!(%error, "Could not show a look for conflicts on its task’s card");
        }
    }

    /// An open pull request merged here with its target as last fetched, or fetched where that was a while ago, without asking
    /// its host how it stands; whether it is to be asked now.
    async fn sweep_one(&self, link_id: &str, task_id: &str) -> Result<bool, Failed> {
        // Read once it has the task's lock: a look that held it meanwhile may have heard more of it.
        let links = self.listened_of(task_id).await?;
        let Some(link) = links.iter().find(|link| link.id == link_id) else {
            return Ok(false);
        };
        let seen = link.seen()?;
        let (Some(connection), Some(target)) = (&link.connection_id, seen.target()) else {
            return Ok(false);
        };
        if !seen.is_open() {
            return Ok(false);
        }
        let looking = Box::pin(async {
            let (_, adapters) = self.connections.adapters(connection).await?;
            let Some(host) = adapters.host else {
                return Ok(false);
            };
            let repository = host.repository(&seen.repository()).await?;
            let now = Stands {
                url: seen.url(),
                target,
                conflicts: seen.conflicts(),
                head: seen.head_sha(),
            };
            let how = How {
                sweep: true,
                ..How::default()
            };
            self.look_for_conflict(link, now, (host.as_ref(), &repository), how)
                .await
        });
        let looked = self.connections.while_there(connection, looking).await?;
        looked.unwrap_or(Ok(false))
    }
}

impl Inner {
    /// Every open task looked at for a conflict with its default branch: a listened pull request with what it goes into, a
    /// branch with none with its default branch here.
    pub(super) async fn sweep_conflicts(&self) {
        let listening = &self.listening;
        let warn = |error: &dyn std::fmt::Display| tracing::warn!(%error, "Could not look for a conflict to resolve");
        let listened = listening.read(open_listened).await;
        for (link, task) in listened
            .inspect_err(|error| warn(error))
            .unwrap_or_default()
        {
            let looking = Box::pin(listening.sweep_one(&link, &task));
            let looked = contained(listening.locks.with_lock(&task, looking)).await;
            match looked {
                Some(Ok(true)) => {
                    self.wake.offer(Some(task));
                }
                Some(Err(error)) => warn(&error),
                _ => {}
            }
        }
        let open = listening.read(|connection| open_tasks(connection, None));
        for task in (open.await)
            .inspect_err(|error| warn(error))
            .unwrap_or_default()
        {
            if let Some(Err(error)) = contained(listening.looks_here(&task, false)).await {
                warn(&error);
            }
        }
    }
}

/// How long between two sweeps, in turns of `every` milliseconds.
pub(super) fn sweeps_every(every: f64) -> Duration {
    Duration::from_millis((every * BASE_TURNS) as u64)
}
