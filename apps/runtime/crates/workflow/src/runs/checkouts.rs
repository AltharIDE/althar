//! Local tasks (ADR-091) as their course goes on (packages/runtime/src/workflow/runs/runCheckouts.ts): a task moved between
//! its worktree and Local where the person asked, and what waits on a checkout, looked at again every few seconds: each one a
//! settled task still holds, given back where it can be now, and those a task took that was moved to a worktree while it waited
//! to start, and each plan's first step held for one (`placing`), and each
//! move that waits, those to a worker and back among them (`task_places`).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use althar_domain::{AggregateType, WorksIn};
use althar_kit::background::{Background, KeyedLock, Queue, Scope};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Cause, Fact, Ledger, Writing, fields, set};
use althar_rt_place::going::Going;
use althar_rt_place::setups::Setups;
use althar_rt_place::workers::back::WorkBack;
use althar_rt_place::worktrees::local::{
    CheckoutConsent, Kind, Local, MoveConsent, MoveWaiting, Moved, Placed, Settling, Spot, To,
    checkouts_held, moves_waiting, settled_holding, tasks_holding,
};
use althar_rt_read::standing::before_start;
use althar_rt_store::cards::touch_card;
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

use super::record::current_run;
use crate::course::Course;

/// How often what waits on a checkout is looked at again, while any does.
const EVERY: Duration = Duration::from_secs(5);

/// What tasks' checkouts are looked at with.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub local: Arc<Local>,
    pub setups: Setups,
    pub going: Arc<dyn Going>,
    pub course: Arc<Course>,
    pub work_back: WorkBack,
}

/// Where tasks work, as it changes under them. Cloning it shares it.
#[derive(Clone)]
pub struct Checkouts(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    local: Arc<Local>,
    setups: Setups,
    going: Arc<dyn Going>,
    course: Arc<Course>,
    work_back: WorkBack,
    /// One move of a task at a time, whoever asked for it.
    alone: KeyedLock,
    /// Settled tasks' checkouts Althar said stay on their branch, by folder: said once a launch.
    told: Mutex<HashSet<String>>,
    wake: Queue<()>,
    /// Who looks at the steps held for a checkout, which is made after.
    held: OnceLock<Arc<dyn LooksAtHeld>>,
}

/// Who looks again at the first steps held for a checkout.
pub trait LooksAtHeld: Send + Sync {
    /// Looks at each: whether there were any.
    fn look(&self) -> BoxFuture<'_, Result<bool, ActError>>;

    /// Tries again the moves between the workspace and its workers that wait for the lead's turn to end: whether there were any.
    fn places(&self) -> BoxFuture<'_, Result<bool, ActError>>;
}

/// A move the person asked for.
pub struct Asked<'a> {
    pub task_id: &'a str,
    pub to: To,
    /// The change of the task's it is, by name; its first without one.
    pub change: Option<&'a str>,
    /// Their word to switch their checkout off a branch of theirs.
    pub consent: Option<&'a MoveConsent>,
}

impl Checkouts {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            local: parts.local,
            setups: parts.setups,
            going: parts.going,
            course: parts.course,
            work_back: parts.work_back,
            alone: KeyedLock::new(),
            told: Mutex::default(),
            wake: Queue::sliding(1),
            held: OnceLock::new(),
        }))
    }

    /// Looks at what waits on a checkout, then again every few seconds while anything does, and as it is woken.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let inner = self.0.clone();
        background.run("Runs.checkouts", scope, move |checkouts| async move {
            checkouts.claim(&inner.wake);
            loop {
                // All a move may do is in one look: on the heap, as it is too much to hand from call to call on a stack.
                let looked = checkouts.round(Box::pin(inner.look())).await;
                let waits = looked.unwrap_or_else(|error| {
                    tracing::warn!(error = %error, "Could not look at the checkouts tasks work in");
                    true
                });
                // With no task Local here, there is nothing to look at until one is.
                let woken = if waits {
                    let within = checkouts.take_within(&inner.wake, EVERY).await;
                    within.map(drop)
                } else {
                    checkouts.take(&inner.wake).await
                };
                if woken.is_err() {
                    return;
                }
            }
        });
    }

    /// Something that holds a checkout, or waits for one, may have moved: it is looked at now.
    pub fn moved(&self) {
        self.0.wake.offer(());
    }

    /// Has the steps held for a checkout looked at with the rest, from here on; the first to say so does.
    pub fn looks_at_held(&self, held: Arc<dyn LooksAtHeld>) {
        let _ = self.0.held.set(held);
        self.moved();
    }

    /// Places a task where its plan says it works, as its first step begins.
    pub async fn place(
        &self,
        task_id: &str,
        works_in: WorksIn,
        consents: &[CheckoutConsent],
    ) -> Result<Placed, ActError> {
        let inner = &self.0;
        let told = |spot: &Spot| inner.told_once(spot);
        let at_work = || inner.course.stopping();
        let settling = Settling {
            told: &told,
            at_work: &at_work,
        };
        (inner.local.place(task_id, works_in, consents, &settling)).await
    }

    /// Whether a task that works Local isn't there yet: its folder never made, or its checkout, while no agent was on it (`led`),
    /// not looked at since it was placed.
    pub(super) async fn is_unplaced(&self, task_id: &str, led: bool) -> Result<bool, ActError> {
        let spots = self.0.local.spots(task_id).await?;
        let unplaced = |spot: &Spot| {
            spot.kind == Kind::Checkout
                && (spot.state == "preparing" || (!led && spot.state == "ready"))
        };
        Ok(spots.iter().any(unplaced))
    }

    /// Does something to where a task works with no other move of it under way.
    pub(super) async fn alone<T>(&self, task_id: &str, work: impl Future<Output = T>) -> T {
        self.0.alone.with_lock(task_id, work).await
    }

    /// Does something to where a task works unless another move of it is under way: that one is left to end.
    pub(super) async fn if_alone<T>(
        &self,
        task_id: &str,
        work: impl Future<Output = T>,
    ) -> Option<T> {
        self.0.alone.if_free(task_id, work).await
    }

    /// The course of the tasks these are looked at for.
    pub fn course(&self) -> &Course {
        &self.0.course
    }

    /// Moves a task's change where the person asked, between its lead's turns (`MoveTask`).
    pub async fn move_task(&self, cause: &Cause, asked: Asked<'_>) -> Result<Moved, ActError> {
        let task_id = asked.task_id.to_owned();
        let there = move |connection: &Connection| {
            let task = "SELECT 1 FROM tasks WHERE id = ?1";
            first(connection, task, [&task_id], |_| Ok(()))?
                .ok_or_else(|| ReadError::not_found("task", &task_id))
        };
        self.0.reads.run(Lane::Interactive, there).await?;
        let moved = self.0.moving(&asked, &cause.actor_id).await?;
        self.moved();
        Ok(moved)
    }

    /// Why a task can't work Local where it is now, as it works on a worker; none where it can.
    pub async fn local_refusal(&self, task_id: &str) -> Result<Option<ErrorCode>, ReadError> {
        self.0.work_back.local_refusal(task_id).await
    }

    /// Calls off a move that waits: the task stays where it works (`DropMove`).
    pub async fn drop_move(&self, task_id: &str) -> Result<(), ActError> {
        self.0.local.drop_move(task_id).await?;
        self.0.touch(task_id).await
    }
}

/// Whether a task's first step still waits, its plan moved to a worktree: the checkouts it took are the person's again.
fn leaves_local(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    if !before_start(connection, task_id)?.waits {
        return Ok(false);
    }
    Ok(current_run(connection, task_id)?.is_some_and(|run| !run.is_local()))
}

impl Inner {
    /// Whether a checkout's stay was told already; it is from now on.
    fn told_once(&self, spot: &Spot) -> bool {
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        !told.insert(spot.id.clone())
    }

    async fn touch(&self, task_id: &str) -> Result<(), ActError> {
        let id = task_id.to_owned();
        self.ledger
            .write(None, move |writing| touch_card(writing, &id))
            .await
    }

    /// Looks at what waits on a checkout (`lookAtCheckouts`): whether any of it is left, or any task holds a checkout here,
    /// which is what is looked at again, as the person commits or a task settles.
    async fn look(&self) -> Result<bool, ActError> {
        let device = self.instance.device_id.clone();
        let holding = self
            .reads
            .run(Lane::Background, move |connection| {
                settled_holding(connection, &device)
            })
            .await?;
        // Not while anything of its task is still at work: settling stops it first, read again under the checkout's lock.
        let working = self.course.stopping();
        for spot in holding {
            if working.contains(&spot.task_id) {
                continue;
            }
            let told = |spot: &Spot| self.told_once(spot);
            let at_work = || self.course.stopping();
            let settling = Settling {
                told: &told,
                at_work: &at_work,
            };
            if let Err(error) = self.local.give_back(&spot, &settling).await {
                tracing::warn!(error = %error, "Could not give a checkout back");
            }
        }
        self.leaves_unwanted().await?;
        let held_steps = match self.held.get() {
            Some(held) => held.look().await?,
            None => false,
        };
        // Moves that wait for a checkout to be free or clean, or for the lead's turn to end, are tried again.
        let device = self.instance.device_id.clone();
        let moves = self
            .reads
            .run(Lane::Background, move |connection| {
                moves_waiting(connection, &device)
            })
            .await?;
        let system = self.instance.system_id.clone();
        for MoveWaiting {
            task_id,
            to,
            change,
        } in &moves
        {
            let again = Asked {
                task_id,
                to: *to,
                change: change.as_deref(),
                consent: None,
            };
            if let Err(error) = self.moving(&again, &system).await {
                tracing::warn!(error = %error, "Could not move a task between a worktree and its checkout");
            }
        }
        let placed = match self.held.get() {
            Some(held) => held.places().await?,
            None => false,
        };
        let device = self.instance.device_id.clone();
        let held = self
            .reads
            .run(Lane::Background, move |connection| {
                checkouts_held(connection, &device)
            })
            .await?;
        Ok(held_steps || !moves.is_empty() || placed || held)
    }

    /// Gives back the checkouts of the tasks moved to a worktree while they wait to start.
    async fn leaves_unwanted(&self) -> Result<(), ActError> {
        let device = self.instance.device_id.clone();
        let unwanted = self.reads.run(Lane::Background, move |connection| {
            let mut unwanted = Vec::new();
            for task_id in tasks_holding(connection, &device)? {
                if leaves_local(connection, &task_id)? {
                    unwanted.push(task_id);
                }
            }
            Ok(unwanted)
        });
        for task_id in unwanted.await? {
            let id = task_id.clone();
            let still = self.reads.run(Lane::Background, move |connection| {
                leaves_local(connection, &id)
            });
            let still = async { still.await.map_err(ActError::from) };
            if let Err(error) = self.local.leave_checkouts(&task_id, still).await {
                tracing::warn!(error = %error, "Could not move a task that waits to start out of the checkout");
            }
        }
        Ok(())
    }

    /// Moves a task's change, between its lead's turns: its lead in one, the move waits for it to end. Moved, its plan says
    /// where it works now, its lead's next turn starts afresh in the new folder, and a new worktree is set up as any is.
    async fn moving(&self, asked: &Asked<'_>, actor_id: &str) -> Result<Moved, ActError> {
        let moving = self.moving_now(asked, actor_id);
        self.alone.with_lock(asked.task_id, moving).await
    }

    async fn moving_now(&self, asked: &Asked<'_>, actor_id: &str) -> Result<Moved, ActError> {
        let Asked {
            task_id,
            to,
            change,
            consent,
        } = *asked;
        let id = task_id.to_owned();
        let read = move |connection: &Connection| {
            let thread = "SELECT id, project_id, EXISTS (SELECT 1 FROM folders WHERE task_id = ?1 AND moving_to = 'checkout')
                FROM threads WHERE task_id = ?1 AND kind = 'task'";
            let of = |row: &Row<'_>| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?));
            let thread = first(connection, thread, [&id], of)?;
            thread.ok_or_else(|| ReadError::not_found("task", &id))
        };
        let found: (String, String, bool) = self.reads.run(Lane::Interactive, read).await?;
        let (thread_id, project_id, waited) = found;
        // On a worker, its work is in its folder there, and the person's checkout is here: it comes to the home first. A move to Local
        // that waited from before it went there is called off, said once.
        let refusal = match to {
            To::Checkout => self.work_back.local_refusal(task_id).await?,
            To::Worktree => None,
        };
        if let Some(refusal) = refusal {
            if waited {
                self.local.drop_move(task_id).await?;
                let said = self.work_back.says(&refusal);
                let title = format!("Didn’t move to Local: {said}");
                let notice = content!(Notice; "source" => "runtime", "severity" => "warning", "title" => title);
                let (at, id) = (At::of(&project_id, &thread_id), task_id.to_owned());
                let saying = move |writing: &Writing<'_>| {
                    add_item(writing, &at, &notice)?;
                    touch_card(writing, &id)
                };
                self.ledger.write(None, saying).await?;
            }
            let code = Box::new(refusal);
            let reason = "Invalid";
            return Err(ActError::Called { reason, code });
        }
        if self.going.at_turn(&thread_id) {
            let why = match to {
                To::Checkout => "Moves to Local once its lead’s turn ends.",
                To::Worktree => "Moves to a worktree once its lead’s turn ends.",
            };
            self.local.wait_move(task_id, change, to, why).await?;
            return Ok(Moved::Waits(why.to_owned()));
        }
        let moved = match to {
            To::Checkout => self.local.move_to_local(task_id, change, consent).await,
            To::Worktree => self.local.move_to_worktree(task_id, change).await,
        };
        // One that failed may have moved a folder, or given the checkout back: its lead starts afresh too, where its folder is
        // made again first. Told as soon as it moved, before its plan says so, as that may fail with the folder moved already.
        if !matches!(moved, Ok(Moved::Waits(_) | Moved::Asks { .. })) {
            self.going.moved(thread_id).await;
        }
        let moved = moved?;
        if moved == Moved::Moved {
            let (id, actor_id) = (task_id.to_owned(), actor_id.to_owned());
            self.ledger
                .write(None, move |writing| works_in(writing, &id, to, &actor_id))
                .await?;
        }
        // A new worktree is set up; so is one torn down to move, which stays after all.
        let again = match (&moved, to) {
            (Moved::Moved, to) => to == To::Worktree,
            _ => self.setups.is_undone(task_id).await?,
        };
        if again {
            self.setups.begin(task_id);
        }
        self.touch(task_id).await?;
        Ok(moved)
    }
}

/// Where a task's plan and run say it works: as the person's answer moved it (`moveTo`).
pub(super) fn works_in(
    writing: &Writing<'_>,
    task_id: &str,
    to: To,
    actor_id: &str,
) -> Result<(), ActError> {
    let kept: Vec<(bool, String, String, String)> = writing.read(|connection| {
        let kept = "SELECT 1, id, project_id, parameters FROM runs WHERE task_id = ?1 AND state IN ('running', 'suspended')
            UNION ALL
            SELECT 0, id, project_id, parameters FROM task_plans WHERE task_id = ?1 AND state = 'accepted'";
        let row = |row: &althar_record::rusqlite::Row<'_>| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        };
        rows(connection, kept, [task_id], row).map_err(ActError::from)
    })?;
    for (run, id, project_id, parameters) in kept {
        let mut parameters = Json::parse(&parameters)
            .map_err(|error| ReadError::unreadable("a task’s plan", error))?;
        parameters.set_before("worksIn", to.as_str(), &[]);
        parameters.set_before("worksInWhy", Json::Null, &[]);
        let (columns, aggregate_type, kind) = if run {
            let columns = set!("runs"; "parameters" => parameters.text());
            (columns, AggregateType::Run, "run.plan_changed")
        } else {
            let columns = set!("task_plans"; "parameters" => parameters.text());
            (columns, AggregateType::TaskPlan, "task_plan.changed")
        };
        let revision = writing.change(&id, &columns)?;
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type,
            aggregate_id: &id,
            revision,
            kind,
            payload: fields! { "worksIn" => to.as_str() },
            actor_id,
            command_id: None,
        })?;
    }
    Ok(())
}
