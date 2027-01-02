//! A task's lead resolving a conflict on its own, where the project's rules say to (`beginRound`, `askLead`, `roundsWaiting`,
//! packages/runtime/src/workflow/conflicts/changeConflicts.ts; docs/architecture/06, "Resolving a conflict"). Found by merging
//! here or said by a pull request's host, a conflict is the lead's: it merges the branch it conflicts with into its own, settles
//! each conflict and commits. Once it is done, Althar looks at the branch, not at what it said ([`settling`]), pushes the merge to
//! its pull request ([`sending`]), and sees the checks there through ([`checking`]); one that isn't resolved is asked once more,
//! then it is the person's.
//!
//! A round is one row, moved on under its task's lock. What Althar pushes for one goes by its commit's id: a stop between the push
//! and its record leaves the next launch to find it there already.
//!
//! On a worker, what the lead is to merge is brought to its checkout there first, and what it did comes back from there before its
//! round is looked at: until it does, the round waits for it.

mod checking;
mod sending;
mod settling;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use althar_kit::background::contained;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_read::standing::line::queue::{Order, Waiter, Waits};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workers::runs::files::Ref;
use futures_util::future::BoxFuture;

pub(super) use self::settling::{STOPPED_MIDWAY, Settling};
use super::lead::Told;
use super::turns::Listening;
use super::{Changes, Inner};
use crate::busy::{Entering, Hold, Starts};
use crate::conflicts::keeping::{self, Beginning, Notice, Task};
use crate::conflicts::rounds::{Round, left_resolving, place_of, round_of, unheard};
use crate::conflicts::words::{Conflict, FailedChecks, note_for};
use crate::failed::Failed;

/// What rounds remember while Althar runs.
#[derive(Default)]
pub(super) struct Rounds {
    /// The tries of each round whose lead went on its own and was asked again, by round and attempt: once for each.
    lost_on: Mutex<HashSet<String>>,
    /// Those that wait for a place, which nothing here asks their lead for: they stay where they are.
    left: Mutex<HashSet<String>>,
}

fn locked(kept: &Mutex<HashSet<String>>) -> MutexGuard<'_, HashSet<String>> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Rounds {
    /// Whether this try's lead hadn't gone before.
    fn first_lost(&self, round: &Round) -> bool {
        let tried = format!("{}:{}", round.id, round.attempt);
        locked(&self.lost_on).insert(tried)
    }
}

/// What a round asks its lead now.
struct Ask {
    /// What asks it, for the record.
    by: &'static str,
    attempt: i64,
    body: String,
    /// What the record says of it besides.
    why: Json,
}

/// The task a conflict is of, with its lead's thread.
pub(super) fn task_on(connection: &Connection, task_id: &str) -> Result<Option<Task>, ReadError> {
    let sql = "SELECT k.project_id, t.id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1";
    first(connection, sql, [task_id], |row| {
        Ok(Task {
            project_id: row.get(0)?,
            task_id: task_id.to_owned(),
            thread_id: row.get(1)?,
        })
    })
}

impl Listening {
    /// Why a conflict that is its lead's to resolve isn't asked of it by this runtime; none where it is.
    pub(super) fn asks_nobody(&self) -> Option<&'static str> {
        let hears = self.lead.hears();
        (!hears).then_some("It is its lead’s to resolve, whom nothing here asks yet.")
    }

    /// A round as it stands now, for whoever has its task to itself; none where it isn't one.
    async fn round_now(&self, id: &str) -> Result<Option<Round>, Failed> {
        let id = id.to_owned();
        let read = self.read(move |connection| round_of(connection, &id));
        Ok(read.await?)
    }

    /// A round's pull request, as its lines name it; none for one merging here.
    async fn place_of(&self, task_id: &str, url: Option<&str>) -> Result<Option<String>, Failed> {
        let (task, url) = (task_id.to_owned(), url.map(str::to_owned));
        let read = self.read(move |connection| place_of(connection, &task, url.as_deref()));
        Ok(read.await?)
    }

    /// A conflict its lead is to resolve: recorded, said in the thread, and asked of it, once it has a place among the agents at
    /// work on this computer; until then the round keeps its ask, and waits. With `failed`, checks that failed there too, it is
    /// asked for both at once. For whoever has the task to itself.
    pub(super) async fn begin_round(
        &self,
        task: Task,
        url: Option<&str>,
        conflicts: Vec<Conflict>,
        failed: Option<FailedChecks>,
    ) -> Result<(), Failed> {
        self.looked_for().only(&task.task_id, &[]);
        let place = self.place_of(&task.task_id, url).await?;
        let failed = failed.filter(|failed| !failed.failing.is_empty() && url.is_some());
        let body = note_for(&conflicts, place.as_deref(), None, failed.as_ref());
        let (busy, system) = (self.busy.clone(), self.instance.system_id.clone());
        let (url, asks) = (url.map(str::to_owned), body.clone());
        let beginning = move |writing: &Writing<'_>| {
            // A conflict put to the lead is the work of a task under way.
            let asked = Entering {
                order: Order::Underway,
                ..Entering::first(&task.task_id)
            };
            let place_at_work = busy.enter(writing, &asked)?;
            let begins = Beginning {
                task: &task,
                url: url.as_deref(),
                place: place.as_deref(),
                conflicts: &conflicts,
                failing: failed.as_ref().map(|failed| failed.failing.as_slice()),
                body: &asks,
            };
            let id = keeping::begin(writing, &system, &begins, place_at_work.is_some())?;
            Ok::<_, ActError>((id, place_at_work))
        };
        let (id, place) = self.ledger.write(None, beginning).await?;
        let Some(_place) = place else {
            self.busy.wake();
            return Ok(());
        };
        let ask = Ask {
            by: "at once",
            attempt: 1,
            body,
            why: fields! {},
        };
        self.ask_lead(&id, ask).await
    }

    /// On a worker, what the lead is asked to merge is brought to its checkout there first, as its start was: the workspace fetched
    /// it, and the checkout there shares none of the workspace's refs. Each at the commit the workspace has it at now. One that
    /// can't go is said in the thread, with why.
    async fn bring_conflicts(&self, round: &Round) -> Result<(), Failed> {
        if self.work_back.worker_of(&round.task_id).await?.is_none() {
            return Ok(());
        }
        let conflicts = round.on()?;
        let slugs = conflicts.iter().map(|one| one.repository.clone()).collect();
        let folders = self.folders_of(&round.task_id, slugs).await?;
        for (conflict, folder) in conflicts.iter().zip(folders) {
            let Some(folder) = folder else { continue };
            let reference = conflict.reference.as_str();
            let named = ["rev-parse", "--symbolic-full-name", reference];
            let name = self.git.git(&folder, named).await.unwrap_or_default();
            let name = name.trim();
            let brought = if name.starts_with("refs/") {
                let commit = self.git.commit_of(&folder, reference).await;
                let refs = [Ref {
                    name: name.to_owned(),
                    commit: commit.unwrap_or_else(|_| conflict.target.clone()),
                }];
                let bringing = self.work_back.bring(&round.task_id, &folder, &refs);
                bringing.await.map(drop)
            } else {
                Err(format!("{reference} isn't a branch here."))
            };
            if let Err(why) = brought {
                let title = format!(
                    "Althar couldn’t bring {reference} to the lead’s checkout on its worker."
                );
                let said = Notice::warning(title).saying(why);
                self.say_of(round, said).await?;
            }
        }
        Ok(())
    }

    /// Asks the lead: quietly, as Althar does, since the thread says it in a notice; one that isn't running is started for it, on
    /// the agent last on the thread, apart, so what holds the task isn't held while an agent starts. The round keeps which of the
    /// thread's messages asked it. Asked again by a launch that found it still to be asked, it is the same message.
    async fn ask_lead(&self, id: &str, ask: Ask) -> Result<(), Failed> {
        let Some(round) = self.round_now(id).await? else {
            return Ok(());
        };
        if let Err(error) = self.bring_conflicts(&round).await {
            tracing::warn!(place = "Changes.bringConflicts", %error, "Could not bring what conflicts to a lead’s worker");
        }
        // By what it was asked last: told and not kept so as a stop came, it is asked by the same again.
        let last = round.asked_sequence.unwrap_or_default();
        let by = sha256_hex(&format!("round\0{}\0{}\0{last}", round.id, ask.attempt));
        let told = Told {
            command_id: format!("cmd_{}", &by[..32]),
            // By the person, whose rules have their leads do so.
            actor_id: Some(self.instance.person_id.clone()),
            thread_id: round.thread_id.clone(),
            about: ("resolving", round.id.clone()),
            attempt: Some(ask.attempt),
            body: ask.body,
            note: false,
        };
        let input_id = match self.lead.tell(told).await {
            Ok(input_id) => input_id,
            // Never left as though it were at it.
            Err(error) => return self.settle_unasked(&round.id, Err(error)).await,
        };
        let mut said = fields! { "attempt" => ask.attempt, "by" => ask.by };
        for (name, value) in ask.why.fields().unwrap_or_default() {
            said.set_before(name, value.clone(), &[]);
        }
        let (system, of) = (self.instance.system_id.clone(), round.clone());
        let asking = move |writing: &Writing<'_>| {
            let sequence = writing.read(|connection| {
                let sql = "SELECT sequence FROM user_inputs WHERE id = ?1";
                Ok::<_, ActError>(first(connection, sql, [&input_id], |row| {
                    row.get::<_, i64>(0)
                })?)
            })?;
            let sequence = sequence.ok_or_else(|| ActError::not_found("message", &input_id))?;
            keeping::asked(writing, &system, &of, (ask.attempt, sequence), said)
        };
        self.ledger.write(None, asking).await?;
        if !self.lead.running(&round.thread_id) {
            self.start_lead(round);
        }
        Ok(())
    }

    fn start_lead(&self, round: Round) {
        let itself = self.itself.clone();
        let starting = async move {
            let Some(inner) = itself.upgrade() else {
                return;
            };
            let listening = &inner.listening;
            let started = listening.lead.start_last(round.thread_id.clone()).await;
            // One started meanwhile reads it too.
            if matches!(started, Ok(true)) || listening.lead.running(&round.thread_id) {
                return;
            }
            let settling = Box::pin(listening.settle_unasked(&round.id, started));
            let settled = listening.locks.with_lock(&round.task_id, settling).await;
            if let Err(error) = settled {
                tracing::warn!(%error, "Could not settle a conflict no lead was started for");
            }
        };
        (self.background).fork("Changes.startLead", &self.scope, starting);
    }

    /// Nobody was asked: it is settled as it stands, saying so.
    async fn settle_unasked(&self, id: &str, started: Result<bool, Failed>) -> Result<(), Failed> {
        let why = match started {
            Ok(_) => "There was no lead to ask.".to_owned(),
            Err(error) => {
                let why = (self.says)(error);
                format!("The lead couldn't start. {why}")
                    .trim_end()
                    .to_owned()
            }
        };
        self.settle_round(id, Settling::because(why)).await
    }

    /// A round that waited for a place, asked of its lead now it has one; nothing where it no longer waits, as one the person
    /// stopped.
    async fn ask_waiting(&self, id: &str) -> Result<(), Failed> {
        if self.asks_nobody().is_some() {
            locked(&self.rounds.left).insert(id.to_owned());
            return Ok(());
        }
        let round = self.round_now(id).await?;
        let Some(round) = round.filter(Round::is_resolving) else {
            return Ok(());
        };
        let Some(waits) = round.waits()? else {
            return Ok(());
        };
        // Since when it waited says whether it waited from its start, or as a try again after checks failed.
        let mut why = waits.why;
        why.set_before("waitedSince", waits.since, &[]);
        let ask = Ask {
            by: "given a place",
            attempt: waits.attempt,
            body: waits.body,
            why,
        };
        self.ask_lead(&round.id, ask).await
    }

    /// A round an earlier launch left, taken up under its task's lock: `heard` where its pull request is still listened to. One
    /// that can't be waits for the next launch, and keeps none of the others from theirs.
    async fn take_round_up(&self, id: &str, task_id: &str, heard: bool) {
        let taking = Box::pin(async {
            match heard {
                true => self.resume_round(id).await,
                false => self.unfollow_round(id).await,
            }
        });
        let taking = Box::pin(self.locks.with_lock(task_id, taking));
        if let Some(Err(error)) = contained(taking).await {
            tracing::warn!(place = "Changes.sweep", %error, "Could not look at a conflict a lead was resolving");
        }
    }

    /// At launch: a round an earlier one left under way has no lead on it now, so what the branch holds says how it ended. One
    /// that waited for a place to ask its lead still waits, and is asked once it has one. One waiting for checks on a pull request
    /// no longer listened to, nothing would end.
    pub(super) async fn take_rounds_up(&self) {
        let read = self.read(|connection| Ok((left_resolving(connection)?, unheard(connection)?)));
        let (left, unheard) = match read.await {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "Could not look at the conflicts leads were resolving");
                return;
            }
        };
        for (id, task_id) in &left {
            self.take_round_up(id, task_id, true).await;
        }
        if !left.is_empty() {
            self.busy.wake();
        }
        for (id, task_id) in &unheard {
            self.take_round_up(id, task_id, false).await;
        }
    }
}

/// The rounds that wait for a place to ask their leads.
struct Waiting(Weak<Inner>);

impl Starts for Waiting {
    /// One whose ask can't be read is left out, and the rest still wait.
    fn takes(&self, waiter: &Waiter) -> bool {
        let left = |inner: Arc<Inner>| locked(&inner.listening.rounds.left).contains(&waiter.id);
        !waiter.since.is_empty() && !self.0.upgrade().is_none_or(left)
    }

    fn start(&self, waiter: Waiter, place: Hold) -> BoxFuture<'static, Result<(), ActError>> {
        let inner = self.0.upgrade();
        Box::pin(async move {
            let _place = place;
            let Some(inner) = inner else {
                return Ok(());
            };
            let task_id = &waiter.agent.task_id;
            let asking = Box::pin(inner.listening.ask_waiting(&waiter.id));
            match inner.listening.locks.with_lock(task_id, asking).await {
                Err(Failed::Act(error)) => Err(error),
                Err(error) => {
                    tracing::warn!(%error, "Could not ask a lead that waited for a place");
                    Ok(())
                }
                Ok(()) => Ok(()),
            }
        })
    }
}

impl Changes {
    /// Asks the leads of the rounds that wait for a place as each gets one, from here on.
    pub(super) fn starts_rounds(&self) {
        let rounds = Arc::new(Waiting(Arc::downgrade(&self.0)));
        self.0.listening.busy.starts(Waits::Round, rounds);
    }
}
