//! What a task's branch conflicts with, looked for by merging it here without anything moving, rather than taken from its code
//! host, which works it out lazily and needn't say again when only the branch it goes into moved (`lookAt`, `baseOf`,
//! `notSent`, packages/runtime/src/workflow/conflicts/changeConflicts.ts): why its lead isn't asked, for its card.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use althar_connectors::model::{CodeHost, Repository};
use althar_git::GitFailed;
use althar_git::said::{git_line, git_summary};
use althar_kit::background::{Queue, contained};
use althar_record::rusqlite::Connection;
use althar_rt_read::standing::looked_for::{Clean, LookedFor, Unsent};
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::askable::{Askable, Asking};
use super::bases::{Bases, Began, Checkout};
use super::look::Look;
use super::pushed::sent_to;
use super::records::Link;
use super::resolving::task_on;
use super::turns::Listening;
use crate::conflicts::resolution::names;
use crate::conflicts::words::{Conflict, FailedChecks};
use crate::failed::Failed;

/// How often a default branch is fetched at most to look for conflicts with what goes into it: a few listening turns.
pub(super) const BASE_TURNS: f64 = 4.0;

/// How a look for conflicts is made; one that nothing more is asked of is what [`Listening::begins`] gives.
#[derive(Clone, Copy, Debug)]
pub(super) struct How {
    /// The person's Resolve now: past the rules, a stop and a round handed back.
    pub force: bool,
    /// What it goes into is fetched again, however lately it was.
    pub fresh: bool,
    /// Made by the sweep, which doesn't ask the host.
    pub sweep: bool,
    /// Where the look, or the turn or sweep it is part of, began: what was fetched, or couldn't be, since stands for it, and so
    /// does what was fetched lately then, however long it waits for its task.
    pub began: Began,
    /// When its host answered, where it was asked: what was fetched since is as new as what the host said.
    pub answered: Option<Began>,
    /// Whether it conflicts is left to a look after this one, once what it goes into is fetched with the task let go.
    pub apart: bool,
}

/// A pull request as its host has it, or last had it.
#[derive(Clone, Copy)]
pub(super) struct Stands<'a> {
    pub url: &'a str,
    pub target: &'a str,
    pub conflicts: Option<bool>,
    pub head: Option<&'a str>,
}

/// What looks for conflicts remember while Althar runs, beside what cards say of them ([`LookedFor`]).
pub(super) struct Looks {
    pub bases: Bases,
    /// The conflicts the sweep found, by their pull request's link: what it would merge, and from what. Handed to a look at the
    /// pull request first, which hears its checks with it; still there at the next sweep, the sweep goes on itself.
    swept: Mutex<HashMap<String, String>>,
    /// A default branch moved, as Althar saw: the next sweep is now.
    pub moved: Queue<()>,
}

impl Default for Looks {
    fn default() -> Self {
        Self {
            bases: Bases::default(),
            swept: Mutex::default(),
            moved: Queue::sliding(1),
        }
    }
}

fn locked<T>(kept: &Mutex<T>) -> MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Looks {
    /// Pull requests no longer listened to are forgotten.
    pub fn only(&self, listened: &[Link]) {
        locked(&self.swept).retain(|id, _| listened.iter().any(|link| link.id == *id));
        self.bases.only(listened);
    }
}

/// What git said of a failure, in a line and as a sentence, or how it ended where it said nothing.
pub(super) fn said_of(failed: &GitFailed) -> String {
    let mut line = git_line(&failed.stderr, None);
    if line.is_empty() {
        line = git_summary(failed, None);
    }
    if !line.ends_with(['.', '!', '?', '…']) {
        line.push('.');
    }
    line
}

/// A branch that couldn't be fetched to merge with a task's.
fn couldnt_fetch(target: &str, failed: &GitFailed) -> String {
    let said = said_of(failed);
    format!("Althar couldn’t fetch {target} to merge it with the branch here: {said}")
}

/// A task's branch that couldn't be read here.
pub(super) fn couldnt_read(failed: &GitFailed) -> String {
    format!("Althar couldn’t read the branch here: {}", said_of(failed))
}

pub(super) fn couldnt_merge(target: &str) -> String {
    format!("Git couldn’t merge {target} with the branch here.")
}

pub(super) fn no_folder(target: &str) -> String {
    format!("Its folder isn’t on this computer, so Althar can’t merge {target} into it here.")
}

/// A folder a pull request's branch is merged in, and that branch.
pub(super) struct Merges {
    path: PathBuf,
    branch: String,
    binding: String,
    /// The repository it is of, by its slug and its name.
    slug: String,
    name: String,
}

impl Merges {
    /// The clone what it goes into is fetched in.
    fn clone_of(&self) -> Checkout<'_> {
        Checkout {
            path: &self.path,
            binding: &self.binding,
        }
    }
}

/// The one it is from, else the task's first.
fn folder_for(
    connection: &Connection,
    device_id: &str,
    (task_id, url): (&str, &str),
) -> Result<Option<Merges>, ReadError> {
    first(
        connection,
        "SELECT w.path, w.branch, b.id, b.slug, b.display_name FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state <> 'cleaned'
            ORDER BY w.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?3 LIMIT 1) DESC,
              b.created_at, b.rowid
            LIMIT 1",
        [task_id, device_id, url],
        |row| {
            Ok(Merges {
                path: row.get::<_, String>(0)?.into(),
                branch: row.get(1)?,
                binding: row.get(2)?,
                slug: row.get(3)?,
                name: row.get(4)?,
            })
        },
    )
}

/// Whether a branch is one of the task's own changes'.
fn is_its_own(connection: &Connection, task_id: &str, branch: &str) -> Result<bool, ReadError> {
    let own: Option<i64> = first(
        connection,
        "SELECT 1 FROM folders WHERE task_id = ?1 AND branch = ?2 LIMIT 1",
        [task_id, branch],
        |row| row.get(0),
    )?;
    Ok(own.is_some())
}

impl Listening {
    /// What the cards say of looks.
    pub(super) fn looked_for(&self) -> &LookedFor {
        &self.queries.reading.looked_for
    }

    /// Has the task's card and its thread read again.
    pub(super) async fn shows_again(&self, task_id: &str) -> Result<(), ActError> {
        let task = task_id.to_owned();
        let touching = self
            .ledger
            .write(None, move |writing| touch_task(writing, &task));
        touching.await
    }

    /// A conflict wasn't asked of its lead, or a branch couldn't be looked at for one (not `checked`): why, logged, and on its
    /// task's card where the person is to see it. `about` is what it is of: a pull request's link, or a branch merging here
    /// ([`here_of`](althar_rt_read::standing::looked_for::here_of)).
    pub(super) async fn not_sent(
        &self,
        (task_id, about): (&str, &str),
        unsent: Unsent,
    ) -> Result<(), ActError> {
        let (why, checked) = (unsent.why.clone(), unsent.checked);
        let said = self.looked_for().say(task_id, about, unsent);
        if said.is_new {
            if checked {
                tracing::info!(task_id, "A conflict wasn’t sent to its lead: {why}");
            } else {
                tracing::info!(
                    task_id,
                    "A task couldn’t be looked at for a conflict: {why}"
                );
            }
        }
        // Its board card and its task say it too, not only its card in the conversation.
        if said.shows {
            self.shows_again(task_id).await?;
        }
        Ok(())
    }

    /// Nothing to say of it any more: it conflicts no more, or is handed back.
    pub(super) async fn forget_unsent(
        &self,
        (task_id, about): (&str, &str),
    ) -> Result<(), ActError> {
        if self.looked_for().forget(task_id, about) {
            self.shows_again(task_id).await?;
        }
        Ok(())
    }

    /// The same, unless they pressed Resolve now: why that went nowhere stays.
    pub(super) async fn forget_unless_pressed(&self, of: (&str, &str)) -> Result<(), ActError> {
        if self.looked_for().is_pressed(of.0, of.1) {
            return Ok(());
        }
        self.forget_unsent(of).await
    }

    /// What `askable` said of a conflict, done: whether its lead is to be asked. Where it isn't, why is kept.
    pub(super) async fn is_asked(
        &self,
        of: (&str, &str),
        asked: Askable,
        force: bool,
    ) -> Result<bool, Failed> {
        match asked {
            Askable::Yes => return Ok(true),
            Askable::Off => self.forget_unless_pressed(of).await?,
            Askable::Handed => self.forget_unsent(of).await?,
            Askable::Resolving | Askable::Checking => {}
            Askable::Why { why, shown, .. } => {
                let unsent = Unsent::conflicts(why).shown(shown).pressed(force);
                self.not_sent(of, unsent).await?;
            }
        }
        Ok(false)
    }

    /// Whether its lead, to be asked, can resolve it on `branch` in the folder at `path`: it would merge into whatever that is on.
    /// Where it can't, why is kept; where this runtime reaches no lead of its, that goes no further than the log.
    pub(super) async fn is_resolvable(
        &self,
        of: (&str, &str),
        (path, branch): (&Path, &str),
        force: bool,
    ) -> Result<bool, Failed> {
        if let Some(why) = self.cant_resolve_in(path, branch).await? {
            let unsent = Unsent::conflicts(why).pressed(force);
            self.not_sent(of, unsent).await?;
            return Ok(false);
        }
        let Some(says) = self.asks_nobody(of.0).await? else {
            return Ok(true);
        };
        // Pressed, what kept it from its lead stays said.
        if !(force && self.looked_for().is_said(of.0, of.1)) {
            let unsent = Unsent::conflicts(says).shown(false);
            self.not_sent(of, unsent).await?;
        }
        Ok(false)
    }

    /// A default branch of the project's moved, as Althar saw: each is fetched again, every open task looked at for a conflict
    /// with it now, and the project's coordinator reads it in its copies from its next turn.
    pub(super) fn base_moved(&self, project_id: &str) {
        self.looks.bases.moved();
        self.looks.moved.offer(());
        self.lead.host_moved(project_id);
    }

    /// Whether an open pull request conflicts with the branch it goes into: that is fetched, at most every few turns unless
    /// `fresh` or its host says it conflicts, and merged with the task's branch here. Where it conflicts, its lead is asked; where
    /// its lead isn't to resolve it, or it couldn't be looked at, why not is kept for its card. One that merges cleanly here is from before the branch moved, or
    /// merged here already and waiting for the person to push. A round waiting on the checks of the merge it pushed is looked
    /// past: what it merged moved on and conflicting again, it is over, and the new conflict a round of its own. Checks that failed
    /// on the pull request as it is, its lead's to see through (ADR-070), go in the same ask, `failed` where they were just heard,
    /// so the lead is asked once for both. Whether a round began.
    pub(super) async fn look_for_conflict(
        &self,
        link: &Link,
        now: Stands<'_>,
        (host, repository): (&dyn CodeHost, &Repository),
        (how, failed): (How, Option<FailedChecks>),
    ) -> Result<bool, Failed> {
        let Stands {
            url, target, head, ..
        } = now;
        let task_id = link.task_id.as_str();
        let of = (task_id, link.id.as_str());
        // Held for Ship, a conflict waits for it: what the person tried goes up first, and the look after brings the target in.
        let from = self.worktree_of(task_id, url).await?;
        if from.is_some_and(|folder| folder.held_at.is_some()) {
            return Ok(false);
        }
        let asking = Asking {
            force: how.force,
            targets: None,
        };
        let asked = self.askable(task_id, Some(url), asking).await?;
        let says = now.conflicts == Some(true);
        let mut off = false;
        match &asked {
            Askable::Off => {
                self.forget_unless_pressed(of).await?;
                return Ok(false);
            }
            Askable::Resolving => return Ok(false),
            // Turned off, nothing is merged here for it: where its host says it conflicts, its card says why it waits for the
            // person. Pressed, why that went nowhere stays while it conflicts: it is merged here all the same, and forgotten once
            // it is clean.
            Askable::Why { off: true, why, .. } => {
                if says {
                    self.not_sent(of, Unsent::conflicts(*why)).await?;
                    return Ok(false);
                }
                if !self.looked_for().is_pressed(of.0, of.1) {
                    self.forget_unsent(of).await?;
                    return Ok(false);
                }
                off = true;
            }
            _ => {}
        }
        // Where it can't be looked at here, that is said whatever its host says: a host saying it merges cleanly may be out of
        // date. A round waiting on the checks of its merge is under way all the same: it goes on, not the person's.
        let couldnt = async |why: String| {
            if asked != Askable::Checking && !off {
                let unsent = Unsent::conflicts(why).checked(says);
                self.not_sent(of, unsent.pressed(how.force)).await?;
            }
            Ok::<_, Failed>(false)
        };
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let at = url.to_owned();
        let folder = self.read(move |connection| folder_for(connection, &device, (&task, &at)));
        // Without its folder here, nothing can be merged: the card says why nothing happens.
        let Some(folder) = folder.await? else {
            return couldnt(no_folder(target)).await;
        };
        self.looks.bases.is_of(&link.id, repository);
        let path = folder.path.as_path();
        let clone = folder.clone_of();
        let fresh = how.fresh || says;
        let fetching = self.base_tip(clone, (host, repository), target, How { fresh, ..how });
        // Where either can't be had, the card says what git said, and the log keeps all of it.
        let mut tip = match fetching.await {
            Ok(tip) => tip,
            Err(Failed::Git(failed)) => {
                tracing::warn!(error = %failed, "Could not fetch the branch a pull request goes into");
                return couldnt(couldnt_fetch(target, &failed)).await;
            }
            Err(error) => return Err(error),
        };
        // The branch itself, whatever its folder is on: it may be on another change's by now, or in the middle of a rebase.
        let branch = format!("refs/heads/{}", folder.branch);
        let from = match self.git.commit_of(path, &branch).await {
            Ok(from) => from,
            Err(failed) => {
                tracing::warn!(error = %failed, "Could not read the branch a pull request comes from");
                return couldnt(couldnt_read(&failed)).await;
            }
        };
        let merging = async |tip: &str| {
            let quiet = [
                "merge-tree",
                "--write-tree",
                "-z",
                "--name-only",
                "--no-messages",
            ];
            let [merge, tree, whole, names, only] = quiet;
            let args = [merge, tree, whole, names, only, tip, &from];
            self.git.outcome(path, args).await
        };
        let mut merged = merging(&tip).await;
        // Its host says it conflicts, and it doesn't with what was fetched before the host answered: that branch may have
        // moved in between, so it is fetched once more, but where the two are known to differ on this head already.
        if merged.is_ok() && says && !self.looked_for().is_clean(&link.id, head) {
            let began = how.answered.unwrap_or_else(|| self.begins().began);
            let again = How {
                fresh: true,
                began,
                ..how
            };
            let fetching = self.base_tip(clone, (host, repository), target, again);
            if let Ok(now) = fetching.await
                && now != tip
            {
                merged = merging(&now).await;
                tip = now;
            }
        }
        if merged.is_ok() {
            let clean = Clean {
                head: head.map(str::to_owned),
                host_said: says,
            };
            if self.looked_for().merged(&link.id, Some(clean)) {
                self.shows_again(task_id).await?;
            }
            self.forget_unsent(of).await?;
            return Ok(false);
        }
        self.looked_for().merged(&link.id, None);
        // 1 is git's word for a merge that conflicts; anything else, one it couldn't work out.
        if merged.code != 1 {
            return couldnt(couldnt_merge(target)).await;
        }
        if off {
            return Ok(false);
        }
        // Found by the sweep, which doesn't ask the host, it goes to a look at the pull request first: that hears its checks
        // too, so checks that failed meanwhile are asked of the lead with it, once, not after it as the round's. Not taken up
        // there by the next sweep, the look couldn't ask, and it is asked from here; it is forgotten once a round begins.
        let found = format!("{tip}:{from}");
        if how.sweep {
            let was = locked(&self.looks.swept).insert(link.id.clone(), found.clone());
            if was.as_ref() != Some(&found) {
                if let Some(inner) = self.itself.upgrade() {
                    inner.wake.offer(Some(task_id.to_owned()));
                }
                return Ok(false);
            }
        }
        let targets = [tip];
        let asking = Asking {
            force: how.force,
            targets: Some(&targets),
        };
        let again = self.askable(task_id, Some(url), asking).await?;
        let on = (path, folder.branch.as_str());
        if !self.is_asked(of, again, how.force).await?
            || !self.is_resolvable(of, on, how.force).await?
        {
            return Ok(false);
        }
        // Their logs are read from its host, which takes a while: the person may have stopped its lead meanwhile.
        let failed = match failed {
            Some(failed) => Some(failed),
            None => {
                let look = Look {
                    of: self,
                    link,
                    host,
                    repository,
                    name: "",
                };
                look.failed_now().await?
            }
        };
        let still = self.askable(task_id, Some(url), asking).await?;
        if !self.is_asked(of, still, how.force).await? {
            return Ok(false);
        }
        // The round that waited on the checks of its merge is overtaken: what it merged moved on, and its checks are no longer
        // what counts.
        if asked == Askable::Checking {
            self.overtakes_round(task_id, url).await?;
        }
        let (task, project, at) = (task_id.to_owned(), link.project_id.clone(), url.to_owned());
        let reading = self.read(move |connection| {
            let sent = sent_to(connection, &project, &at)?;
            Ok((task_on(connection, &task)?, sent))
        });
        let (Some(task), sent) = reading.await? else {
            return Ok(false);
        };
        locked(&self.looks.swept).remove(&link.id);
        let [target_at] = targets;
        let conflict = Conflict {
            repository: folder.slug.clone(),
            name: folder.name.clone(),
            branch: target.to_owned(),
            reference: self.merged_as(path, repository, target).await,
            target: target_at,
            from,
            pushed: Some(head.map(str::to_owned).or(sent)),
            files: names(&merged.stdout).split_off(1),
        };
        self.begin_round(task, Some(url), vec![conflict], failed)
            .await?;
        Ok(true)
    }

    /// What a look at an open pull request fetches before it can say whether it conflicts, in this folder: none where nothing is
    /// looked for, or what it goes into was fetched lately, or where that branch is another change of the task's, pushed by what
    /// its remote was last seen at: the look fetches it, holding the task.
    pub(super) async fn fetch_due(
        &self,
        link: &Link,
        now: Stands<'_>,
        (_, repository): (&dyn CodeHost, &Repository),
        how: How,
    ) -> Result<Option<Merges>, Failed> {
        let (url, task_id) = (now.url, link.task_id.as_str());
        let from = self.worktree_of(task_id, url).await?;
        if from.is_some_and(|folder| folder.held_at.is_some()) {
            return Ok(None);
        }
        let asking = Asking {
            force: how.force,
            targets: None,
        };
        let says = now.conflicts == Some(true);
        let pressed = self.looked_for().is_pressed(task_id, &link.id);
        match self.askable(task_id, Some(url), asking).await? {
            Askable::Off | Askable::Resolving => return Ok(None),
            // Turned off, it is merged here only where the person pressed Resolve now, its host not saying it conflicts.
            Askable::Why { off: true, .. } if says || !pressed => return Ok(None),
            _ => {}
        }
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let (at, into) = (url.to_owned(), now.target.to_owned());
        let reading = self.read(move |connection| {
            let own = is_its_own(connection, &task, &into)?;
            Ok(folder_for(connection, &device, (&task, &at))?.filter(|_| !own))
        });
        let Some(folder) = reading.await? else {
            return Ok(None);
        };
        let fresh = how.fresh || says;
        let known = self.base_known(
            folder.clone_of(),
            repository,
            now.target,
            How { fresh, ..how },
        );
        Ok(known.await.is_none().then_some(folder))
    }

    /// The fetch a look at an open pull request needs before it can say whether it conflicts, made with the task let go: a
    /// remote that hangs keeps no push or Ship of its waiting. What couldn't be fetched the look says itself, as it finds that
    /// known. Left to the look where that branch is another change of the task's, pushed by what its remote was last seen at.
    pub(super) async fn fetch_first(&self, link: &Link, how: How) {
        let fetching = Box::pin(async {
            let Some(connection) = &link.connection_id else {
                return Ok(());
            };
            let fetching = Box::pin(self.fetch_through(link, connection, how));
            let fetched = self.connections.while_there(connection, fetching).await?;
            fetched.unwrap_or(Ok(()))
        });
        if let Some(Err(error)) = contained::<Result<(), Failed>>(fetching).await {
            tracing::debug!(%error, "Could not fetch what a pull request goes into before its look");
        }
    }

    async fn fetch_through(&self, link: &Link, connection: &str, how: How) -> Result<(), Failed> {
        let seen = link.seen()?;
        let Some(target) = seen.target().filter(|_| seen.is_open()) else {
            return Ok(());
        };
        let (_, adapters) = self.connections.adapters(connection).await?;
        let Some(host) = adapters.host else {
            return Ok(());
        };
        let repository = match self.looks.bases.repository(&link.id) {
            Some(known) => known,
            None => host.repository(&seen.repository()).await?,
        };
        let now = Stands {
            url: seen.url(),
            target,
            conflicts: seen.conflicts(),
            head: seen.head_sha(),
        };
        let through = (host.as_ref(), &repository);
        if let Some(folder) = self.fetch_due(link, now, through, how).await? {
            let fresh = how.fresh || seen.conflicts() == Some(true);
            self.base_tip(folder.clone_of(), through, target, How { fresh, ..how })
                .await?;
        }
        Ok(())
    }
}
