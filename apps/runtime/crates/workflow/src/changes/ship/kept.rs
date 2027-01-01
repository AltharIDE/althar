//! The Ships a lead asks for in its own turn (`keepShip` and `dropKept`, packages/runtime/src/workflow/runs/runs.ts): kept, and
//! started once that turn is over and nothing else of the task is at work, as the lead was told. They are kept in memory
//! alone: one Althar closes on is asked for again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_domain::TaskState;
use althar_kit::background::{Loop, Queue};
use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_kit::js::trim;
use althar_record::Writing;
use althar_record::ledger::Cause;
use althar_record::rusqlite::Connection;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::pressing::{Asked, refused};
use super::{Changes, Inner, is_working};
use crate::failed::Failed;

/// How long a Ship its lead asked for in its turn waits for that turn, and what it left at work, to end, at most.
pub const AFTER_TURN_WAIT: Duration = Duration::from_secs(30 * 60);

/// How long it is kept once that turn is over, while the task is still at work (its plan's run going on, a review reading, a
/// turn Althar sent after it): it ships as soon as nothing is, within this.
const KEPT_WAIT: Duration = Duration::from_secs(12 * 60 * 60);

/// How often it looks again whether the task is still at work: soon at first, then less often, up to the most.
const FIRST: Duration = Duration::from_millis(250);
const MOST: Duration = Duration::from_secs(5);

const STARTING: &str = "Its Ship is starting just now, as it was asked before. Ask again in a moment: ship_task with review or far then changes the route of the Ship under way.";

/// One of a task's changes, or all of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Of {
    task: String,
    change: Option<String>,
}

/// One kept.
#[derive(Debug)]
struct Kept {
    id: u64,
    route: Option<Route>,
    /// How often it was asked for again: it goes by the route asked last.
    asked: u32,
    /// Admitted, or what only brings its base in pushing: it is let go of no more.
    claimed: bool,
    dropped: Queue<()>,
}

#[derive(Debug, Default)]
struct All {
    last: u64,
    kept: HashMap<Of, Kept>,
}

/// Those kept for after their lead's turn, until they are under way. Cloning it shares them.
#[derive(Clone, Debug, Default)]
pub struct KeptShips(Arc<Mutex<All>>);

impl KeptShips {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps one, where none of the change is: asked again before it starts, it is the same Ship, as far and with the review the
    /// lead said last.
    fn keep(&self, of: Of, route: Option<Route>) -> Result<Option<Place>, Failed> {
        let mut all = self.all();
        if let Some(already) = all.kept.get_mut(&of) {
            if already.claimed {
                return Err(Failed::Refused(STARTING.into()));
            }
            already.route = route;
            already.asked += 1;
            return Ok(None);
        }
        all.last += 1;
        let (id, dropped) = (all.last, Queue::sliding(1));
        let kept = Kept {
            id,
            route,
            asked: 0,
            claimed: false,
            dropped: dropped.clone(),
        };
        all.kept.insert(of.clone(), kept);
        Ok(Some(Place {
            ships: self.clone(),
            of,
            id,
            dropped,
        }))
    }

    /// Lets go of the task's that aren't under way, as the person stopped it: whether there were any. None of them is admitted
    /// after this, and one under way goes on as the person's own does, its run stopping with the task.
    pub fn let_go(&self, task_id: &str) -> bool {
        let mut any = false;
        self.all().kept.retain(|of, kept| {
            let goes = of.task == task_id && !kept.claimed;
            if goes {
                kept.dropped.offer(());
                any = true;
            }
            !goes
        });
        any
    }
}

/// The place of one among those kept, which it leaves as this is let go of.
struct Place {
    ships: KeptShips,
    of: Of,
    id: u64,
    dropped: Queue<()>,
}

impl Place {
    /// How it was asked for last; none once it was let go of.
    fn now(&self) -> Option<(Option<Route>, u32)> {
        let all = self.ships.all();
        let kept = all.kept.get(&self.of).filter(|kept| kept.id == self.id)?;
        Some((kept.route.clone(), kept.asked))
    }

    /// Refused before anything went up: it isn't under way.
    fn unclaimed(&self) {
        let mut all = self.ships.all();
        if let Some(kept) = all.kept.get_mut(&self.of).filter(|kept| kept.id == self.id) {
            kept.claimed = false;
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut all = self.ships.all();
        if all
            .kept
            .get(&self.of)
            .is_some_and(|kept| kept.id == self.id)
        {
            all.kept.remove(&self.of);
        }
    }
}

/// What a try claims as its work is admitted, at once: not where it was let go of, or asked for again since this try read its
/// route, which has it tried again by the route asked last.
#[derive(Clone, Debug)]
pub(crate) struct Claim {
    ships: KeptShips,
    of: Of,
    id: u64,
    asked: u32,
}

impl Claim {
    pub(crate) fn claims(&self) -> Result<(), ActError> {
        let mut all = self.ships.all();
        let kept = all.kept.get_mut(&self.of);
        let kept = kept.filter(|kept| kept.id == self.id && kept.asked == self.asked);
        let kept = kept.ok_or_else(|| refused(ShipRefusal::Working))?;
        kept.claimed = true;
        Ok(())
    }
}

/// A task's thread, with whose it is.
fn thread_of(connection: &Connection, task_id: &str) -> Result<Option<At>, ReadError> {
    let thread = "SELECT project_id, id FROM threads WHERE task_id = ?1 AND kind = 'task'";
    first(connection, thread, [task_id], |row| {
        let (project, thread): (String, String) = (row.get(0)?, row.get(1)?);
        Ok(At::of(&project, &thread))
    })
}

fn says(
    writing: &Writing<'_>,
    task_id: &str,
    (severity, title): (&'static str, String),
) -> Result<(), ActError> {
    let thread =
        writing.read(|connection| thread_of(connection, task_id).map_err(ActError::from))?;
    let Some(at) = thread else {
        return Ok(());
    };
    let notice = content!(Notice; "source" => "runtime", "severity" => severity, "title" => title);
    add_item(writing, &at, &notice).map(drop)
}

/// Says in a task's thread that the Ship its lead asked for goes with its stop.
pub(crate) fn says_let_go(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    let title = "The Ship its lead asked for won’t run: the task was stopped.";
    says(writing, task_id, ("info", title.to_owned()))
}

/// Whether the person stopped the task: its latest run suspended, or its lead's latest turn interrupted, not failed.
fn is_stopped(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    type Now = (Option<String>, Option<String>, Option<String>);
    let now: Option<Now> = first(
        connection,
        "SELECT (SELECT state FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run,
              d.state AS turn, d.error_class
            FROM threads t LEFT JOIN turn_deliveries d ON d.id = (SELECT id FROM turn_deliveries WHERE thread_id = t.id
              ORDER BY requested_at DESC, rowid DESC LIMIT 1)
            WHERE t.task_id = ?1 AND t.kind = 'task'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(now.is_some_and(|(run, turn, error)| {
        run.as_deref() == Some("suspended")
            || (turn.as_deref() == Some("interrupted") && error.is_none())
    }))
}

/// What a Ship asked for is of: the change named, as its Ship finds it (by its name or its branch), whose commits its lead's turn
/// may make yet. Refused only where it could never ship: a task not there, settled or with no run, or no change of that name.
fn asked_of(
    connection: &Connection,
    (device_id, task_id): (&str, &str),
    change: Option<&str>,
) -> Result<Result<Of, Failed>, ReadError> {
    let task: Option<(String, Option<String>, i64)> = first(
        connection,
        "SELECT k.state, p.archived_at AS archived, (SELECT count(*) FROM runs r WHERE r.task_id = k.id) AS runs
            FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((state, None, runs)) = task else {
        return Err(ReadError::not_found("task", task_id));
    };
    let ships = [TaskState::Open.as_str(), TaskState::Done.as_str()].contains(&state.as_str());
    if !ships || runs == 0 {
        return Ok(Err(refused(ShipRefusal::Nothing).into()));
    }
    let mut of = Of {
        task: task_id.to_owned(),
        change: None,
    };
    let Some(change) = change else {
        return Ok(Ok(of));
    };
    let named: Option<(Option<String>, String)> = first(
        connection,
        "SELECT name, branch FROM folders WHERE task_id = ?1 AND device_id = ?2
                AND access = 'write' AND reviewing IS NULL AND state = 'ready'
                AND (lower(coalesce(name, '')) = lower(?3) OR branch = ?3) LIMIT 1",
        [task_id, device_id, trim(change)],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((name, branch)) = named else {
        let why = format!("The task has no change “{change}” here.");
        return Ok(Err(Failed::Refused(why.into())));
    };
    of.change = Some(name.unwrap_or(branch).to_lowercase());
    Ok(Ok(of))
}

/// Whether what kept a Ship from starting may be over in a while: its task still at work, or its last work still on its worker.
fn may_go_later(failed: &Failed) -> bool {
    let elsewhere = |failed: &Failed| matches!(failed, Failed::Act(ActError::Refused(code)) if matches!(**code, ErrorCode::NotInWorkspace { .. }));
    is_working(failed) || elsewhere(failed)
}

impl Changes {
    /// Keeps the Ship a lead asks for in its own turn, and starts it once that turn is over and nothing else of the task is at
    /// work. What it then can't start is said on the task.
    pub async fn ship_after_turn(
        &self,
        cause: Cause,
        task_id: String,
        change: Option<String>,
        route: Option<Route>,
    ) -> Result<(), Failed> {
        let listening = &self.0.listening;
        let (task, device) = (task_id.clone(), listening.instance.device_id.clone());
        let named = change.clone();
        let read = listening.read(move |connection| {
            let of = asked_of(connection, (&device, &task), named.as_deref())?;
            Ok((of, thread_of(connection, &task)?))
        });
        let (of, thread) = read.await?;
        let Some(place) = self.0.ships.kept.keep(of?, route)? else {
            return Ok(());
        };
        let inner = self.0.clone();
        let thread = thread.map(|at| at.thread_id);
        (listening.background).run(
            "Ship.afterTurn",
            &listening.scope,
            move |turns| async move {
                let of = (task_id, thread, change);
                Box::pin(inner.ships_kept(cause, of, (place, turns))).await;
            },
        );
        Ok(())
    }
}

impl Inner {
    /// Starts one kept, once its task is quiet; what keeps it from starting is said on the task, unless it was let go of.
    async fn ships_kept(
        self: Arc<Self>,
        cause: Cause,
        (task, thread, change): (String, Option<String>, Option<String>),
        (place, turns): (Place, Loop),
    ) {
        turns.claim(&place.dropped);
        let clock = &self.listening.clock;
        if let Some(thread) = thread {
            let over = async {
                tokio::select! {
                    _ = self.listening.lead.until_idle(thread, AFTER_TURN_WAIT) => {}
                    _ = place.dropped.take() => {}
                }
            };
            turns.round(turns.outside(over)).await;
        }
        let over = clock.now_millis() + KEPT_WAIT.as_millis() as i64;
        let mut every = FIRST;
        while let Some(()) = turns
            .round(self.tries_kept(&cause, (&task, &change), (&place, over)))
            .await
        {
            if !matches!(turns.take_within(&place.dropped, every).await, Ok(None)) {
                return;
            }
            every = (every * 2).min(MOST);
        }
    }

    /// Tries it, by the route asked last: something where it is kept on for another try, as the task is still at work.
    async fn tries_kept(
        self: &Arc<Self>,
        cause: &Cause,
        (task_id, change): (&str, &Option<String>),
        (place, over): (&Place, i64),
    ) -> Option<()> {
        let (route, asked) = place.now()?;
        let claim = Claim {
            ships: place.ships.clone(),
            of: place.of.clone(),
            id: place.id,
            asked,
        };
        let trying = async {
            let asked = Asked {
                route,
                change: change.clone(),
                at: self.listening.heads_at_press(task_id).await?,
                claim: Some(claim),
                ..Asked::default()
            };
            self.presses(cause.clone(), task_id.to_owned(), asked).await
        };
        let Err(failed) = trying.await else {
            return None;
        };
        if self.cut().is_err() || place.now().is_none() {
            return None;
        }
        place.unclaimed();
        // Still at work after the turn, or its last work still on its worker: it waits for that too, rather than being
        // dropped as the lead's turn ends. Not past the person's Stop, which a request made before it keeps intact.
        if may_go_later(&failed) && !self.is_over(task_id, over).await {
            return Some(());
        }
        self.could_not_start(task_id, failed).await;
        None
    }

    /// Whether it is tried no more: the person stopped the task, or it was kept as long as one is.
    async fn is_over(&self, task_id: &str, over: i64) -> bool {
        let task = task_id.to_owned();
        let stopped = self
            .listening
            .read(move |connection| is_stopped(connection, &task));
        stopped.await.unwrap_or(true) || self.listening.clock.now_millis() >= over
    }

    /// A request that couldn't start still answers on the task.
    async fn could_not_start(&self, task_id: &str, failed: Failed) {
        let nothing = matches!(&failed, Failed::Act(ActError::Refused(code))
            if matches!(**code, ErrorCode::ShipRefused { why: ShipRefusal::Nothing }));
        let said = match (nothing, is_working(&failed)) {
            (true, _) => ("info", "Nothing was waiting to ship.".to_owned()),
            (_, true) => (
                "warning",
                "Shipping could not start. The task is still at work. Ship again once its turn ends."
                    .to_owned(),
            ),
            _ => ("warning", format!("Shipping could not start. {}", self.said(failed))),
        };
        let task = task_id.to_owned();
        let saying = move |writing: &Writing<'_>| says(writing, &task, said);
        if let Err(error) = self.listening.ledger.write(None, saying).await {
            tracing::warn!(%error, "Could not say why a task’s Ship didn’t start");
        }
    }
}
