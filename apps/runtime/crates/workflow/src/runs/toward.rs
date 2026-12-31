//! Pointing a task at another branch to work toward, at whatever stage it is (`workToward`, `lookAtTowards`,
//! packages/runtime/src/workflow/runs/runCheckouts.ts; ADR-093). The ask is kept, reading nothing of the remote, and moved
//! behind the call, never under a turn of its lead's, whoever asked. Where the call waited a moment for it, it says how the
//! move went; else the task's thread does.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::Queue;
use althar_record::fields;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::turns::thread_moves::HeldForMove;
use althar_rt_store::cards::touch_card;
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use tokio::sync::oneshot;

use super::service::{Inner, Runs};
use crate::changes::{MovesToward, Retargeted};
use crate::failed::Failed;

/// How often an ask that waits for its lead's turn to end is looked at again.
const EVERY: Duration = Duration::from_secs(5);

/// How long a call waits on its move where its lead isn't at work, so it can say how it went: a moment, never git's or the
/// host's slowest. Past it, the thread says.
const ANSWERS_WITHIN: Duration = Duration::from_secs(15);

type Outcome = Result<Retargeted, Failed>;

/// The asks to work toward another branch, as they are moved to.
pub(super) struct Towards {
    /// Wakes what moves them: as one is asked.
    wake: Queue<()>,
    /// Those whose branch was fetched already, by id: once each, as it is asked.
    checked: Mutex<HashSet<String>>,
    /// Those a call still waits on, by id: given how the move went, which is said nowhere else then.
    waits: Mutex<HashMap<String, oneshot::Sender<Outcome>>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change of these is one call, so a panic while one was held left it whole.
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for Towards {
    fn default() -> Self {
        Self {
            wake: Queue::sliding(1),
            checked: Mutex::default(),
            waits: Mutex::default(),
        }
    }
}

/// A task to be pointed at another branch.
#[derive(Clone, Copy, Debug)]
pub struct Toward<'a> {
    pub task_id: &'a str,
    /// The branch; its repository's default with none.
    pub toward: Option<&'a str>,
    /// The change of the task's it is, by name; its first without one.
    pub change: Option<&'a str>,
    /// Its lead asked, in its own turn.
    pub by_lead: bool,
    pub actor_id: &'a str,
}

/// An ask here not moved to yet, each change's latest once, with what was asked.
#[derive(Clone, Debug)]
struct Waiting {
    task_id: String,
    change: Option<String>,
    asked: String,
    ask: String,
    at: At,
}

fn waiting(connection: &Connection, device_id: &str) -> Result<Vec<Waiting>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT w.task_id, w.name AS change, w.toward_asked, w.toward_asked_id AS ask,
            t.id AS thread_id, k.project_id
          FROM folders w JOIN tasks k ON k.id = w.task_id JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
          WHERE w.device_id = ?1 AND w.toward_asked_id IS NOT NULL",
        [device_id],
        |row| {
            let (thread, project): (String, String) = (row.get(4)?, row.get(5)?);
            Ok(Waiting {
                task_id: row.get(0)?,
                change: row.get(1)?,
                asked: row.get(2)?,
                ask: row.get(3)?,
                at: At::of(&project, &thread),
            })
        },
    )
}

/// A task whose changes were moved onto fresh branches, and those of its folders whose pull requests into the new one haven't
/// opened yet, as a restart left them.
struct Opening {
    task_id: String,
    at: At,
    folders: Vec<String>,
}

fn openings(connection: &Connection, device_id: &str) -> Result<Vec<Opening>, ReadError> {
    let found: Vec<(String, String, String, String)> = rows(
        connection,
        "SELECT w.id, w.task_id, t.id AS thread_id, w.project_id FROM folders w
          JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
          WHERE w.device_id = ?1 AND w.toward_opening = 1 AND w.toward_asked_id IS NULL",
        [device_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let mut openings: Vec<Opening> = Vec::new();
    for (folder, task_id, thread, project) in found {
        match openings.iter_mut().find(|one| one.task_id == task_id) {
            Some(one) => one.folders.push(folder),
            None => openings.push(Opening {
                at: At::of(&project, &thread),
                folders: vec![folder],
                task_id,
            }),
        }
    }
    Ok(openings)
}

impl Runs {
    /// Points a task's change at another branch to work toward, answering within moments. Where its lead is at work, its own
    /// word too, it answers at once and the thread says how it went. Its lead's own word between its turns waits a moment for
    /// the move to say how it went, and past that, the thread says.
    pub async fn work_toward(&self, asked: Toward<'_>) -> Result<Vec<String>, Failed> {
        let inner = &self.0;
        let task_id = asked.task_id;
        let id = task_id.to_owned();
        let at = inner.read(move |connection| {
            let thread = "SELECT k.project_id, t.id AS thread_id FROM tasks k
              JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1";
            let found = first(connection, thread, [&id], |row| {
                let (project, thread): (String, String) = (row.get(0)?, row.get(1)?);
                Ok(At::of(&project, &thread))
            })?;
            found.ok_or_else(|| ReadError::not_found("task", id))
        });
        let at = at.await?;
        let kept = inner
            .changes
            .ask_toward(task_id, asked.toward, asked.change, asked.actor_id)
            .await?;
        // Nothing new asked: what waits is looked at all the same, a pull request a restart left to open among it.
        let Some(kept) = kept else {
            inner.towards.wake.offer(());
            return Ok(Vec::new());
        };
        let running = inner.sessions.on(&at.thread_id);
        let at_work = running.is_some_and(|session| session.now().turn.is_some());
        if asked.by_lead && !at_work {
            let (tell, went) = oneshot::channel();
            held(&inner.towards.waits).insert(kept.id.clone(), tell);
            inner.towards.wake.offer(());
            tokio::pin!(went);
            let sleep = inner.background.clock().sleep(ANSWERS_WITHIN);
            let done = tokio::select! {
                biased;
                done = &mut went => Some(done),
                () = sleep => None,
            };
            // Taken up meanwhile, it is a moment from done; else the thread says how it went.
            let done = match done {
                Some(done) => Some(done),
                None if held(&inner.towards.waits).remove(&kept.id).is_none() => Some(went.await),
                None => None,
            };
            if let Some(done) = done {
                let done = done.map_err(|_| ReadError::unreadable("a move", "it was let go"))??;
                inner.touches(task_id).await?;
                return Ok(done.said);
            }
        }
        let whose = if asked.by_lead {
            "your"
        } else {
            "its lead’s"
        };
        let after = if at_work {
            format!(" once {whose} turn ends")
        } else {
            String::new()
        };
        let title = format!("Moving to work toward {}{after}", kept.branch);
        inner.notes(&at, "info", format!("{title}.")).await?;
        inner.towards.wake.offer(());
        inner.touches(task_id).await?;
        Ok(vec![format!(
            "{title}: the task’s thread says how it went."
        )])
    }

    /// Moves the tasks asked to work toward another branch, from here on: as each is asked, and again while any waits.
    pub(super) fn moves_towards(&self) {
        let runs = self.clone();
        let (background, scope) = (&self.0.background, &self.0.scope);
        background.run("Runs.towards", scope, move |towards| async move {
            let wake = &runs.0.towards.wake;
            towards.claim(wake);
            loop {
                let looked = towards.round(Box::pin(runs.0.looks_at_towards())).await;
                let waits = looked.unwrap_or_else(|error| {
                    tracing::warn!(%error, "Could not look at the tasks asked to work toward another branch");
                    true
                });
                let woken = if waits {
                    towards.take_within(wake, EVERY).await.map(drop)
                } else {
                    towards.take(wake).await
                };
                if woken.is_err() {
                    return;
                }
            }
        });
    }
}

impl Inner {
    async fn touches(&self, task_id: &str) -> Result<(), ActError> {
        let task = task_id.to_owned();
        self.write(move |writing| touch_card(writing, &task)).await
    }

    async fn notes(&self, at: &At, severity: &'static str, title: String) -> Result<(), ActError> {
        let at = at.clone();
        let say = move |writing: &Writing<'_>| {
            let notice = content!(Notice;
                "source" => "runtime",
                "severity" => severity,
                "title" => title,
            );
            add_item(writing, &at, &notice).map(drop)
        };
        self.write(say).await
    }

    async fn towards_waiting(&self) -> Result<Vec<Waiting>, ActError> {
        let device = self.instance.device_id.clone();
        self.read(move |connection| waiting(connection, &device))
            .await
    }

    /// Each ask to work toward another branch, looked at, then each pull request a restart left to open: true while any waits.
    async fn looks_at_towards(&self) -> Result<bool, ActError> {
        let mut waits = false;
        for one in self.towards_waiting().await? {
            let moved = self.moves_toward(&one).await;
            waits |= moved.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not move a task toward the branch it was asked to");
                true
            });
        }
        let device = self.instance.device_id.clone();
        let left = self.read(move |connection| openings(connection, &device));
        for one in left.await? {
            let opening = self.opens_toward(&one.task_id, &one.at, &one.folders);
            if let Err(error) = opening.await {
                tracing::warn!(%error, "Could not open the pull request into the new branch");
            }
        }
        // An ask made while this round moved another (a plan's choice, a later word) is looked at again in a few seconds.
        Ok(waits || !self.towards_waiting().await?.is_empty())
    }

    /// An ask to work toward another branch, looked at: the branch fetched first, holding nothing, so one its host hasn't got is
    /// said while its lead still works; then the change moved there, its lead's turns held from starting until it has, and
    /// another move of the task kept out. Whoever asked, it never moves under a turn. However that goes, the call that waits on
    /// it, or else the task's thread, hears it, and the ask is let go, unless a later one took its place. True while it waits.
    async fn moves_toward(&self, one: &Waiting) -> Result<bool, Failed> {
        let change = one.change.as_deref();
        let is_checked = held(&self.towards.checked).contains(&one.ask);
        if !is_checked {
            let checked = self.changes.check_toward(&one.task_id, change, &one.ask);
            if let Err(why) = checked.await {
                self.toward_done(one, Err(why)).await?;
                return Ok(false);
            }
            held(&self.towards.checked).insert(one.ask.clone());
        }
        let thread = one.at.thread_id.as_str();
        let hold = self.sessions.hold_for_move(thread);
        if hold == HeldForMove::Turn {
            return Ok(true);
        }
        let _letting_go = (hold == HeldForMove::Held).then(|| LetsGo { of: self, thread });
        // Committed first, as a work in progress, unless a call waits on it, whose caller can commit it and ask again.
        let moves = MovesToward {
            ask: &one.ask,
            commit_left: !held(&self.towards.waits).contains_key(&one.ask),
        };
        let moving = self.changes.retarget(&one.task_id, change, moves);
        let went = self.checkouts.alone(&one.task_id, moving).await;
        drop(_letting_go);
        // A later ask took its place: that one is moved to next.
        if matches!(&went, Ok(went) if went.superseded) {
            held(&self.towards.checked).remove(&one.ask);
            return Ok(true);
        }
        self.toward_done(one, went).await?;
        Ok(false)
    }

    /// An ask moved to, or given up: let go, unless a later one took its place, and said to the call that waits on it, else in the
    /// thread, before its new pull request opens; then a conflict goes to its lead, and the pull request opens.
    async fn toward_done(&self, one: &Waiting, went: Outcome) -> Result<(), Failed> {
        held(&self.towards.checked).remove(&one.ask);
        let change = one.change.as_deref();
        self.changes
            .toward_settled(&one.task_id, change, &one.ask)
            .await?;
        let waiter = held(&self.towards.waits).remove(&one.ask);
        let done = went.as_ref().ok().cloned();
        let is_heard = waiter.is_some();
        if let Some(waiter) = waiter {
            // Whoever asked may have gone since: then nobody hears it, as when it was told and went.
            let _ = waiter.send(went);
        } else {
            let asked = one.asked.as_str();
            let to = match asked.strip_prefix("refs/heads/").unwrap_or(asked) {
                "" => "its default branch",
                to => to,
            };
            match went {
                Err(why) => {
                    let why = (self.says)(why);
                    let title = format!("Didn’t move to work toward {to}: {why}");
                    self.notes(&one.at, "warning", title).await?;
                }
                Ok(went) if went.said.is_empty() => {
                    let title = format!("Works toward {to} already: nothing moved.");
                    self.notes(&one.at, "info", title).await?;
                }
                Ok(_) => {}
            }
        }
        if let Some(done) = done {
            self.follows_toward(one, done, is_heard).await?;
        }
        self.touches(&one.task_id).await?;
        Ok(())
    }

    /// What follows a change moved toward another branch: a conflict to its lead, where no call heard it, and a new pull request
    /// opened.
    async fn follows_toward(
        &self,
        one: &Waiting,
        done: Retargeted,
        is_heard: bool,
    ) -> Result<(), Failed> {
        if !done.conflicts.is_empty() && !is_heard {
            let body = format!(
                "The task works toward another branch now ({}) Resolve the conflicts in {}, then carry on: where a rebase stopped, `git add` them and `git rebase --continue`.",
                done.said.join(" "),
                done.conflicts.join(", ")
            );
            let thread = one.at.thread_id.as_str();
            let envelope = self.sends_by(fields! { "threadId" => thread }).await?;
            let message = Message {
                quiet: true,
                ..Message::of(envelope, thread, &body)
            };
            if let Err(error) = self.sessions.send(message).await {
                tracing::warn!(%error, "Could not tell the lead about a conflict on its new target");
            }
        }
        if !done.opens.is_empty() {
            self.opens_toward(&one.task_id, &one.at, &done.opens)
                .await?;
        }
        Ok(())
    }

    /// The pull request of each change moved onto a fresh branch, opened into the new one, and its mark let go once tried: where
    /// it couldn't open, the task's thread says why.
    async fn opens_toward(
        &self,
        task_id: &str,
        at: &At,
        folders: &[String],
    ) -> Result<(), ActError> {
        let task = task_id.to_owned();
        let run = self.read(move |connection| {
            let run = "SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1";
            first(connection, run, [&task], |row| row.get::<_, String>(0))
        });
        if let Some(run) = run.await? {
            let of = (at.project_id.as_str(), task_id, run.as_str());
            if let Err(why) = self.changes.open_toward(of, folders).await {
                let why = (self.says)(why);
                let title = format!("The pull request into the new branch didn’t open: {why}");
                self.notes(at, "warning", title).await?;
            }
        }
        let folders = folders.to_vec();
        self.write(move |writing| {
            for folder in &folders {
                let opened = sql!("UPDATE folders SET toward_opening = 0 WHERE id = ?1");
                writing.run(opened, [folder])?;
            }
            Ok(())
        })
        .await
    }
}

/// Lets a lead's turns start again as this goes, however its move went.
struct LetsGo<'a> {
    of: &'a Inner,
    thread: &'a str,
}

impl Drop for LetsGo<'_> {
    fn drop(&mut self) {
        self.of.sessions.move_done(self.thread);
    }
}
