//! Open tasks looked at now for what already conflicts (`lookHere`, `resolveNow`, `sweep`, packages/runtime/src/workflow/
//! changes/changes.ts): as the person asks, and every few turns, when the errands that wait are reminded of too.

use std::time::Duration;

use althar_kit::background::contained;
use althar_record::rusqlite::Connection;
use althar_rt_read::standing::looked_for::{Unsent, here_of};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::Inner;
use super::askable::{Askable, Asking};
use super::conflicts::{BASE_TURNS, How, Stands, couldnt_merge, couldnt_read, no_folder};
use super::local_merge::conflicts_of;
use super::merging_here::{Repository, repositories_here};
use super::records::{Link, links_of};
use super::resolving::task_on;
use super::turns::Listening;
use crate::conflicts::words::Conflict;
use crate::errands::reminding::remind;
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
    pub(super) async fn listened_of(&self, task_id: &str) -> Result<Vec<Link>, ReadError> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| links_of(connection, &task));
        let mut links = links.await?;
        links.retain(|link| link.listening);
        Ok(links)
    }

    /// A task's conflicts here, for whoever has the task to itself: its repositories without a pull request are merged with
    /// their default branches without anything moving, and those that conflict start a round, as pressing Merge would. Where its
    /// lead isn't asked, or a branch can't be looked at here, why not is kept for its card.
    async fn look_here(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        let asking = Asking {
            force,
            targets: None,
        };
        let first = self.askable(task_id, None, asking).await?;
        if first == Askable::Resolving {
            return Ok(());
        }
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let all = self.read(move |connection| repositories_here(connection, &device, &task));
        let mut here = all.await?;
        here.retain(|one| !one.opened);
        // What it no longer listens to, or no longer has here, is said no more.
        let links = self.listened_of(task_id).await?;
        let mut still: Vec<String> = links.into_iter().map(|link| link.id).collect();
        still.extend(here.iter().map(|one| here_of(&one.slug, &one.base)));
        if self.looked_for().only(task_id, &still) {
            self.shows_again(task_id).await?;
        }
        if first == Askable::Checking {
            return Ok(());
        }
        // Turned off, a branch merging here is the person's: Merge says it conflicts, as ever. Pressed, why that went nowhere
        // stays while it conflicts.
        let off = matches!(first, Askable::Off | Askable::Why { off: true, .. });
        let (mut found, mut targets) = (Vec::new(), Vec::new());
        for one in &here {
            let about = here_of(&one.slug, &one.base);
            let of = (task_id, about.as_str());
            if off && !self.looked_for().is_pressed(task_id, &about) {
                self.forget_unsent(of).await?;
                continue;
            }
            let files = match self.files_here(one).await {
                Ok(files) => files,
                // Why it couldn't be looked at here: no conflict found isn't none there.
                Err(why) => {
                    if !off {
                        let unsent = Unsent::conflicts(why).checked(false).pressed(force);
                        self.not_sent(of, unsent).await?;
                    }
                    continue;
                }
            };
            if files.is_empty() {
                self.forget_unsent(of).await?;
            } else if !off {
                let conflict = self.conflict_here(one, files).await?;
                targets.push(conflict.target.clone());
                found.push((one, about, conflict));
            }
        }
        if found.is_empty() {
            return Ok(());
        }
        let asking = Asking {
            force,
            targets: Some(&targets),
        };
        let asked = self.askable(task_id, None, asking).await?;
        let mut its = Vec::new();
        for (one, about, conflict) in found {
            let (of, on) = (
                (task_id, about.as_str()),
                (one.worktree.as_path(), one.branch.as_str()),
            );
            if self.is_asked(of, asked.clone(), force).await?
                && self.is_resolvable(of, on, force).await?
            {
                its.push(conflict);
            }
        }
        let task = task_id.to_owned();
        let task = self
            .read(move |connection| task_on(connection, &task))
            .await?;
        match task.filter(|_| !its.is_empty()) {
            Some(task) => self.begin_round(task, None, its, None).await,
            None => Ok(()),
        }
    }

    /// What conflicts here in one of the task's repositories, as its lead is asked to resolve it.
    pub(super) async fn conflict_here(
        &self,
        one: &Repository,
        files: Vec<String>,
    ) -> Result<Conflict, Failed> {
        let (base, branch) = (
            format!("refs/heads/{}", one.base),
            format!("refs/heads/{}", one.branch),
        );
        Ok(Conflict {
            repository: one.slug.clone(),
            name: one.name.clone(),
            branch: one.base.clone(),
            reference: one.base.clone(),
            target: self.git.commit_of(&one.root, &base).await?,
            from: self.git.commit_of(&one.worktree, &branch).await?,
            pushed: None,
            files,
        })
    }

    /// The files a repository's branch conflicts in with its default branch here, or why it couldn't be looked at: the branch
    /// itself, whatever its folder is on.
    async fn files_here(&self, one: &Repository) -> Result<Vec<String>, String> {
        let branch = format!("refs/heads/{}", one.branch);
        let head = match self.git.commit_of(&one.worktree, &branch).await {
            Ok(head) => head,
            Err(failed) if one.worktree.exists() => {
                tracing::warn!(error = %failed, "Could not read the branch a task works on");
                return Err(couldnt_read(&failed));
            }
            Err(_) => return Err(no_folder(&one.base)),
        };
        let files = conflicts_of(&self.git, &one.root, &one.base, &head).await;
        files.ok_or_else(|| couldnt_merge(&one.base))
    }

    /// The same, one thing at a time on the task.
    async fn looks_here(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        let looking = Box::pin(self.look_here(task_id, force));
        self.locks.with_lock(task_id, looking).await
    }

    /// A task's conflicts, looked for now: here, then on its listened pull requests, asked about now, each merged here with its
    /// target fetched again.
    async fn conflicts_now(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let open = self.read(move |connection| {
            let is = "SELECT 1 FROM tasks WHERE id = ?1 AND state = 'open'";
            Ok(first(connection, is, [task], |_| Ok(()))?.is_some())
        });
        if !open.await? {
            return Ok(());
        }
        self.looks_here(task_id, force).await?;
        let now = self.now() as f64;
        let how = How {
            force,
            fresh: true,
            ..self.begins()
        };
        for link in self.listened_of(task_id).await? {
            if self.pace.is_let(&link, now) {
                self.listen_to(&link, now, how).await;
            }
        }
        Ok(())
    }

    /// The same, by its rules but where its person asks (`force`).
    pub(super) async fn conflicts_of_task(&self, task_id: &str, force: bool) {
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
        self.conflicts_of_task(task_id, true).await;
        self.looked_for().looked(task_id);
        self.shows_look(task_id).await;
    }

    async fn shows_look(&self, task_id: &str) {
        if let Err(error) = self.shows_again(task_id).await {
            tracing::warn!(%error, "Could not show a look for conflicts on its task’s card");
        }
    }

    /// What it goes into, fetched with the task let go, as it is known now.
    pub(super) async fn fetches_first(&self, (link_id, task_id): (&str, &str), how: How) {
        let links = self.listened_of(task_id).await.unwrap_or_default();
        if let Some(link) = links.iter().find(|link| link.id == link_id) {
            self.fetch_first(link, how).await;
        }
    }

    /// An open pull request merged here with its target as last fetched, or fetched where that was a while ago, without asking
    /// its host how it stands, for the sweep.
    pub(super) async fn merged_here(
        &self,
        (link_id, task_id): (&str, &str),
        how: How,
    ) -> Result<(), Failed> {
        // Read once it has the task's lock: a look that held it meanwhile may have heard more of it.
        let links = self.listened_of(task_id).await?;
        let Some(link) = links.iter().find(|link| link.id == link_id) else {
            return Ok(());
        };
        let seen = link.seen()?;
        let (Some(connection), Some(target)) = (&link.connection_id, seen.target()) else {
            return Ok(());
        };
        if !seen.is_open() {
            return Ok(());
        }
        let looking = Box::pin(async {
            let (_, adapters) = self.connections.adapters(connection).await?;
            let Some(host) = adapters.host else {
                return Ok(());
            };
            let repository = host.repository(&seen.repository()).await?;
            let now = Stands {
                url: seen.url(),
                target,
                conflicts: seen.conflicts(),
                head: seen.head_sha(),
            };
            let through = (host.as_ref(), &repository);
            self.look_for_conflict(link, now, through, (how, None))
                .await?;
            Ok(())
        });
        let looked = self.connections.while_there(connection, looking).await?;
        looked.unwrap_or(Ok(()))
    }
}

impl Inner {
    /// What the person's errands still wait for, reminded of in the same round.
    async fn remind_errands(&self) {
        let listening = &self.listening;
        let projects = listening.read(|connection| {
            let projects = "SELECT id FROM projects WHERE archived_at IS NULL";
            rows(connection, projects, [], |row| row.get::<_, String>(0))
        });
        let warn = |error: &dyn std::fmt::Display| {
            tracing::warn!(place = "Errands.remind", %error, "Could not remind of the errands that wait");
        };
        let projects = projects.await.inspect_err(|error| warn(error));
        for project in projects.unwrap_or_default() {
            let system = &listening.instance.system_id;
            let reminding = remind(&listening.ledger, system, &project);
            if let Some(Err(error)) = contained(reminding).await {
                warn(&error);
            }
        }
    }

    /// Every open task looked at for a conflict with its default branch: a listened pull request with what it goes into, a
    /// branch with none with its default branch here.
    pub(super) async fn sweep_conflicts(&self) {
        let listening = &self.listening;
        self.remind_errands().await;
        let warn = |error: &dyn std::fmt::Display| tracing::warn!(place = "Changes.sweep", %error, "Could not look for a conflict to resolve");
        let how = How {
            sweep: true,
            ..listening.begins()
        };
        let listened = listening.read(open_listened).await;
        for (link, task) in listened
            .inspect_err(|error| warn(error))
            .unwrap_or_default()
        {
            listening.fetches_first((&link, &task), how).await;
            let looking = Box::pin(listening.merged_here((&link, &task), how));
            let looked = contained(listening.locks.with_lock(&task, looking)).await;
            if let Some(Err(error)) = looked {
                warn(&error);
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
