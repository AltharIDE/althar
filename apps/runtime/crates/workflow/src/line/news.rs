//! What the merge line tells the threads that kept its errands (`wake`, `redWatch`, `ownedBy`, packages/runtime/src/
//! coordinator/mergeLine.ts): news, quietly, as a turn of its own, never the person's word. Where nobody runs those turns,
//! nothing is kept as told, so whoever does later hears it.

use std::time::Duration;

use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::checks::checks_of;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::Line;
use super::entries::Entry;
use super::look::{Look, Next};
use super::notes::note;
use super::words::short;
use crate::changes::heard::line;
use crate::errands::seen_in;
use crate::failed::Failed;

/// How long after a merge of the line's the branch is still watched for going red.
const WATCHED_AFTER: Duration = Duration::from_secs(60 * 60);

/// Whoever runs the turns of the threads errands are kept in: the coordinator's, and the tasks' leads'.
pub trait Hears: Send + Sync {
    /// Whether they can be told here.
    fn hears(&self) -> bool;

    /// Tells a thread its news, starting its agent again where it has no session.
    fn wake(&self, thread_id: String, body: String) -> BoxFuture<'_, Result<(), ActError>>;
}

/// No agent's turns are run here.
pub struct NobodyHears;

impl Hears for NobodyHears {
    fn hears(&self) -> bool {
        false
    }

    fn wake(&self, _: String, _: String) -> BoxFuture<'_, Result<(), ActError>> {
        Box::pin(async { Ok(()) })
    }
}

/// What each thread is to hear once a sweep is through, in the order it came up.
#[derive(Default)]
pub struct Wakes(Vec<(String, Vec<String>)>);

impl Wakes {
    pub fn push(&mut self, thread_id: &str, said: String) {
        match self.0.iter_mut().find(|(thread, _)| thread == thread_id) {
            Some((_, all)) => all.push(said),
            None => self.0.push((thread_id.to_owned(), vec![said])),
        }
    }
}

impl Line {
    pub(super) async fn tell(&self, wakes: Wakes) {
        for (thread_id, said) in wakes.0 {
            let body = format!(
                "Althar's merge line (news, not the person's word):\n{}\nTake only these steps, and what can be undone; say anything else to the person in a line.",
                said.join("\n")
            );
            if let Err(error) = self.hears.wake(thread_id, body).await {
                tracing::warn!(%error, "Could not wake a thread for its merges");
            }
        }
    }

    /// Says once for each head why a step can't go on by itself: to the lead that kept it, or to whoever passes it on.
    pub(super) async fn say_stopped(
        &self,
        project_id: &str,
        entry: &Entry,
        seen: &Look,
        wakes: &mut Wakes,
    ) -> Result<(), Failed> {
        if !self.hears.hears() {
            return Ok(());
        }
        let head = seen.head().unwrap_or("null");
        let base = seen.base.as_deref().unwrap_or_default();
        let id = match seen.next {
            Next::Red { .. } => format!("red:{head}:{}", seen.why),
            Next::Conflict => format!("conflict:{head}:{base}"),
            _ => format!("stuck:{head}:{base}"),
        };
        if !self
            .note(project_id, entry.step(), "said", id, fields! {})
            .await?
        {
            return Ok(());
        }
        let own = self.is_own(entry).await?;
        let (errand, why, branch) = (&entry.errand_id, seen.said(), &entry.branch);
        let said = match seen.next {
            Next::Red { queue, .. } => {
                let then = match (entry.task_id.is_some(), own) {
                    (false, _) => "",
                    (true, true) if queue => {
                        ", and find out why the queue’s build failed (read_checks); it goes back in only on their fresh word, with merge_pull_request on their message"
                    }
                    (true, true) if !seen.missing.is_empty() => {
                        ", and find out why they don’t run (read_checks)"
                    }
                    (true, true) => ", and fix it on your branch (read_checks shows what failed)",
                    (true, false) => ", and to its task’s lead (message_lead)",
                };
                format!(
                    "- {why} Errand {errand} waits meanwhile, with no step to take: say so to the person in a line{then}."
                )
            }
            _ => {
                let then = match seen.next {
                    Next::Stuck { passing: true } => String::new(),
                    _ if !own => ", and to its task’s lead (message_lead)".to_owned(),
                    _ => format!(
                        ", and merge {branch} into your branch yourself, never by a rebase: it goes back in once its head moves"
                    ),
                };
                format!(
                    "- {why} Errand {errand} waits meanwhile: say so to the person in a line{then}."
                )
            }
        };
        wakes.push(&entry.thread_id, said);
        Ok(())
    }

    /// Whether an errand was kept by its own task's lead, in that task's thread: the one to see to what holds it.
    async fn is_own(&self, entry: &Entry) -> Result<bool, ReadError> {
        let Some(task) = entry.task_id.clone() else {
            return Ok(false);
        };
        let thread = entry.thread_id.clone();
        let its = "SELECT 1 FROM threads WHERE id = ?1 AND task_id = ?2";
        let read = move |connection: &althar_record::rusqlite::Connection| {
            first(connection, its, [thread, task], |row| row.get::<_, i64>(0))
        };
        Ok(self.read(read).await?.is_some())
    }

    /// A branch the line merged into lately, read for going red: a write by someone else between the last read and a merge
    /// landing shows so. Said once for each head, in the coordinator's thread.
    pub(super) async fn red_watch(
        &self,
        project_id: &str,
        key: &str,
        wakes: &mut Wakes,
    ) -> Result<(), Failed> {
        let notes = self.notes_on(key.to_owned()).await?;
        let lately = WATCHED_AFTER.as_millis() as i64;
        let last = notes.last("landed").and_then(|last| last.age(self.now()));
        if last.is_none_or(|age| age > lately) {
            return Ok(());
        }
        let (repository, branch) = key.split_once(' ').unwrap_or((key, ""));
        let (host, repository) = self.place_at(project_id, repository).await?;
        let head = host.branch_head(&repository, branch).await?;
        let sum = checks_of(&head, &host.checks(&repository, &head, false).await?);
        if sum.failed == 0 {
            return Ok(());
        }
        let (failed, at) = (sum.failing.join(", "), short(Some(&head)).to_owned());
        // For the person: what is wrong, and what to do. The agent's news keeps the detail.
        let said = format!("{branch} is red at {at}: {failed} failed. Fixing it is a task.");
        let (project, key) = (project_id.to_owned(), key.to_owned());
        let person = self.instance.person_id.clone();
        let saying = move |writing: &Writing<'_>| {
            let red = fields! { "head" => head.as_str() };
            if !note(
                writing,
                (&project, &key),
                "red",
                &format!("red:{head}"),
                red,
            )? {
                return Ok(None);
            }
            let thread: Option<String> = seen_in(writing, |connection| {
                let coordinators = "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' AND owner_actor_id = ?2";
                first(connection, coordinators, [&project, &person], |row| {
                    row.get(0)
                })
            })?;
            if let Some(thread) = &thread {
                add_item(writing, &At::of(&project, thread), &line(said))?;
            }
            Ok::<_, ActError>(thread)
        };
        if let Some(thread) = self.ledger.write(None, saying).await?
            && self.hears.hears()
        {
            let path = repository.path.join("/");
            wakes.push(&thread, format!("- Main is red: {path}’s {branch} is red at {at}: {failed} failed. Read its checks (read_default_branch_checks), investigate the cause, and say what you find; a fix is a task."));
        }
        Ok(())
    }
}
