//! A task moved between the workspace and its workers, and between workers (`MoveTaskTo`, packages/runtime/src/workspace/workers/
//! taskPlaces.ts; ADR-103): between its lead's turns, one under way ending first (the move is kept on its plan, and tried again as its
//! lead finishes), with its work coming along. On a worker, every turn's end brings the work back already, and the move brings it once
//! more, so what the worker had at the end is in the workspace's worktree; from there the next place gets it as any task's start does.
//! Its plan says where it runs now, and its lead's next turn starts afresh there, handed the work so far. Where the lead's model isn't
//! offered there, the person picks one that is, and the fresh session starts on it.

use std::sync::Arc;

use althar_domain::AggregateType;
use althar_kit::errors::PlacementRefusedWhy as Why;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::worktrees::on_disk;
use althar_rt_read::placement::{
    Lead, Refusal, Requirements, model_unfit, plan_unfit, worker_unfit,
};
use althar_rt_read::workers::connected;
use althar_rt_sessions::turns::thread_moves::{HeldForMove, MovedLead};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::redact::redact_credentials;
use althar_rt_store::{ActError, ReadError, content};
use althar_rt_workers::enrolled::WorkersHere;
use althar_rt_workers::execution::{ClosedFolder, Execution};
use althar_rt_workers::placement::called;
use althar_rt_workers::runs::settled::Refused;
use althar_wire::generated::ProjectWorker;

use super::record::{implement_of, is_skipped, steps_of};
use super::service::{Inner, Runs};

/// The workspace, as a place a task runs.
pub const WORKSPACE: &str = "workspace";

/// What a move of a task did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskPlaced {
    /// It runs there now: what its thread says of it.
    Placed(String),
    /// Its lead is in a turn: it moves once that ends, as it says.
    Waits(String),
    /// It runs there already.
    Same,
}

/// Where a task is asked to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub task_id: String,
    /// The workspace, or one of its workers by id.
    pub to: String,
    /// The model and effort its lead starts on there, where its own isn't offered.
    pub lead: Option<MovedLead>,
    /// Where the worker it runs on can't bring its work back now: move from what its last turn brought back, as asked.
    pub from_last_turn: bool,
}

/// Whose move it is.
#[derive(Clone, Copy, Debug)]
struct By<'a> {
    actor_id: &'a str,
    /// Tried again as its lead's turn ended, rather than asked now: what refuses it then is said in the thread, and the move dropped.
    retry: bool,
}

/// What of a plan says where its task can run, led as `lead` says.
pub(crate) fn requirements<'a>(
    connection: &Connection,
    task_id: &str,
    parameters: &Json,
    lead: Option<Lead<'a>>,
) -> Result<Requirements<'a>, ReadError> {
    let says = |name: &str| matches!(parameters.get(name), Some(Json::Bool(true)));
    let count = "SELECT count(*) FROM task_repository_requirements WHERE task_id = ?1";
    let count: Option<i64> = first(connection, count, [task_id], |row| row.get(0))?;
    Ok(Requirements {
        workspace_only: match parameters.get("workspaceOnly") {
            Some(Json::Bool(only)) => *only,
            _ => says("here"),
        },
        reads: says("reads"),
        is_local: parameters.text_of("worksIn") == Some("checkout"),
        repositories: count.unwrap_or_default(),
        lead,
    })
}

/// Changes where a task's run and its accepted plan say it runs, in one write, so nothing is lost between two places
/// (`rewritePlacement`).
pub(crate) fn rewrite_placement(
    writing: &Writing<'_>,
    (task_id, actor_id): (&str, &str),
    update: impl Fn(&mut Json),
) -> Result<(), ActError> {
    type Placed = (bool, String, String, String);
    let placed: Vec<Placed> = writing.read(|connection| {
        let placed = "SELECT 1, id, project_id, parameters FROM runs WHERE task_id = ?1 AND state = 'running'
          UNION ALL
          SELECT 0, id, project_id, parameters FROM task_plans WHERE task_id = ?1 AND state = 'accepted'";
        let row = |row: &Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?));
        rows(connection, placed, [task_id], row).map_err(ActError::from)
    })?;
    for (is_run, id, project_id, parameters) in placed {
        let mut parameters = Json::parse(&parameters)
            .map_err(|error| ReadError::unreadable("where a task runs", error))?;
        update(&mut parameters);
        let revision = match is_run {
            true => writing.change(&id, &set!("runs"; "parameters" => parameters.text()))?,
            false => writing.change(&id, &set!("task_plans"; "parameters" => parameters.text()))?,
        };
        let (aggregate_type, kind) = match is_run {
            true => (AggregateType::Run, "run.plan_changed"),
            false => (AggregateType::TaskPlan, "task_plan.changed"),
        };
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type,
            aggregate_id: &id,
            revision,
            kind,
            payload: fields! { "workerId" => parameters.get("workerId").cloned() },
            actor_id,
            command_id: None,
        })?;
    }
    Ok(())
}

/// The moves that wait for their lead's turn to end (`placesWaiting`).
fn waiting(connection: &Connection) -> Result<Vec<Place>, ReadError> {
    let waits = "SELECT p.task_id, json_extract(p.parameters, '$.movingTo') FROM task_plans p JOIN tasks k ON k.id = p.task_id
      WHERE p.state = 'accepted' AND json_extract(p.parameters, '$.movingTo') IS NOT NULL AND k.state = 'open'";
    // One kept as anything else is none.
    let kept: Vec<(String, Option<String>)> = rows(connection, waits, [], |row| {
        Ok((row.get(0)?, row.get(1).unwrap_or_default()))
    })?;
    let read = |(task_id, kept): (String, Option<String>)| {
        Moving::read(&Json::parse(&kept?).ok()?)?.place(task_id)
    };
    Ok(kept.into_iter().filter_map(read).collect())
}

/// A move as a plan keeps it until its lead's turn ends (`MovingTo`).
#[derive(Clone, Debug, PartialEq)]
struct Moving {
    to: Option<String>,
    why: Option<String>,
    lead: Option<MovedLead>,
    from_last_turn: bool,
}

impl Moving {
    fn read(kept: &Json) -> Option<Self> {
        let text = |of: &Json, name: &str| of.text_of(name).map(str::to_owned);
        matches!(kept, Json::Fields(_)).then(|| Self {
            to: text(kept, "to"),
            why: text(kept, "why"),
            lead: kept.get("lead").map(|lead| MovedLead {
                model: text(lead, "model"),
                effort: text(lead, "effort"),
            }),
            from_last_turn: matches!(kept.get("fromLastTurn"), Some(Json::Bool(true))),
        })
    }

    fn place(self, task_id: String) -> Option<Place> {
        Some(Place {
            task_id,
            to: self.to?,
            lead: self.lead,
            from_last_turn: self.from_last_turn,
        })
    }

    /// Whether it is the move asked, whatever the task says of it meanwhile. No lead picked is one picked on nothing.
    fn is(&self, asked: &Place) -> bool {
        self.to.as_deref() == Some(&asked.to)
            && self.from_last_turn == asked.from_last_turn
            && self.lead.clone().unwrap_or_default() == asked.lead.clone().unwrap_or_default()
    }

    fn json(asked: &Place, why: &str) -> Json {
        let lead = asked.lead.as_ref().map(|lead| {
            fields! { "model" if lead.model.clone(), "effort" if lead.effort.clone() }
        });
        fields! {
            "to" => asked.to.as_str(),
            "why" => why,
            "lead" if lead,
            "fromLastTurn" if asked.from_last_turn.then_some(true),
        }
    }
}

/// A task as its move finds it.
struct Found {
    project_id: String,
    thread_id: String,
    is_open: bool,
    /// Its accepted plan's parameters.
    plan: Option<Json>,
    /// The agent and model its thread was on last.
    latest: Option<(String, Option<String>)>,
    /// Where its folders are here.
    worktrees: Vec<String>,
}

fn find(connection: &Connection, task_id: &str) -> Result<Found, ReadError> {
    let task = "SELECT k.project_id, t.id, k.state = 'open' FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.id = ?1";
    let task: Option<(String, String, bool)> = first(connection, task, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let (project_id, thread_id, is_open) =
        task.ok_or_else(|| ReadError::not_found("task", task_id))?;
    let plan = "SELECT parameters FROM task_plans WHERE task_id = ?1 AND state = 'accepted'
        ORDER BY decided_at DESC, rowid DESC LIMIT 1";
    let plan: Option<String> = first(connection, plan, [task_id], |row| row.get(0))?;
    let plan = plan.map(|plan| {
        Json::parse(&plan).map_err(|error| ReadError::unreadable("a task's plan", error))
    });
    let latest = "SELECT agent_id, model FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
    let latest = first(connection, latest, [&thread_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let worktrees = "SELECT path FROM folders WHERE task_id = ?1 AND access = 'write'";
    Ok(Found {
        plan: plan.transpose()?,
        latest,
        worktrees: rows(connection, worktrees, [task_id], |row| row.get(0))?,
        project_id,
        thread_id,
        is_open,
    })
}

/// A project's workers, as a move reads them: those connected now, and each place by its name.
struct Here {
    connected: Vec<ProjectWorker>,
    /// What it moves from and to, by name.
    from: String,
    to: String,
    /// The worker it moves from is connected to the workspace.
    from_is_connected: bool,
}

/// Lets a folder open again on the worker its task moved from, or stayed on.
struct Unbars {
    execution: Execution,
    worker_id: String,
    worktrees: Vec<String>,
}

impl Drop for Unbars {
    fn drop(&mut self) {
        for worktree in &self.worktrees {
            self.execution.unbars(&self.worker_id, worktree);
        }
    }
}

/// Lets a lead held for a move go on once it is over, however that went.
struct LetsGo<'a> {
    of: &'a Inner,
    thread_id: &'a str,
}

impl Drop for LetsGo<'_> {
    fn drop(&mut self) {
        self.of.sessions.move_done(self.thread_id);
    }
}

impl Runs {
    /// Moves a running task where the person asked: at once between its lead's turns, else once the one under way ends. Refused,
    /// with words, where it can't go: a worker that isn't ready for it, or a lead whose model isn't offered there.
    pub async fn place(&self, asked: Place, actor_id: &str) -> Result<TaskPlaced, ActError> {
        let by = By {
            actor_id,
            retry: false,
        };
        let placing = Box::pin(self.0.places_task(&asked, by));
        let placed = self.0.checkouts.alone(&asked.task_id, placing).await?;
        self.0.checkouts.moved();
        Ok(placed)
    }
}

impl Inner {
    /// Tries again each move that waited for its lead's turn to end: whether there were any.
    pub(super) async fn places_waiting(self: &Arc<Self>) -> Result<bool, ActError> {
        let moves = self.read(waiting).await?;
        let by = By {
            actor_id: &self.instance.system_id,
            retry: true,
        };
        for one in &moves {
            // Another move of it under way is left to end, and this one is looked at again after.
            let placing = Box::pin(self.places_task(one, by));
            let placed = self.checkouts.if_alone(&one.task_id, placing).await;
            if let Some(Err(error)) = placed {
                tracing::warn!(%error, "Could not move a task between the workspace and a worker");
            }
        }
        Ok(!moves.is_empty())
    }

    async fn places_task(&self, asked: &Place, by: By<'_>) -> Result<TaskPlaced, ActError> {
        let task_id = asked.task_id.clone();
        let found = self
            .read(move |connection| find(connection, &task_id))
            .await?;
        let Some(plan) = found.plan.as_ref().filter(|_| found.is_open) else {
            return Err(Refusal::of(Why::NotUnderWay).refused());
        };
        let from = plan.text_of("workerId").unwrap_or(WORKSPACE);
        // Tried again as it was read before this move had the task: called off or asked elsewhere since, it is that one's now.
        let moving = plan.get("movingTo").and_then(Moving::read);
        if by.retry && !moving.as_ref().is_some_and(|moving| moving.is(asked)) {
            return Ok(TaskPlaced::Same);
        }
        // Back where it is: a move that waited is called off.
        if from == asked.to {
            if moving.is_some() {
                self.rewrites(asked, by, |now| drop(now.remove("movingTo")))
                    .await?;
            }
            return Ok(TaskPlaced::Same);
        }
        let here = self.places_here(&found.project_id, from, &asked.to).await?;
        let at = Moved {
            asked,
            by,
            found: &found,
            from,
            here: &here,
        };
        // A fresh session taking the thread over: the lead that opens where it goes is that one, not yet known here, and a move now
        // would mark the session going out. It waits, and is judged by the incoming lead once that has the thread.
        if self.sessions.handing_over(&found.thread_id).is_some() {
            return self.move_waits(&at, moving.as_ref()).await;
        }
        let live = self.sessions.on(&found.thread_id);
        let on = live
            .as_ref()
            .map(|live| (live.agent.id.clone(), live.summary()));
        // Tried again while its lead's turn still runs: it goes on waiting as it was, judged once the turn is over, so a worker that is
        // full for a moment meanwhile doesn't drop it.
        let in_turn = on
            .as_ref()
            .is_some_and(|(_, on)| on.turn_started_at.is_some());
        if by.retry && in_turn {
            return self.move_waits(&at, moving.as_ref()).await;
        }
        if asked.to != WORKSPACE {
            // The lead that will open where it goes: the agent its session is on, on the model picked for there, else the one picked for
            // its next turn, else the one its session is on, as its handover starts it, else its plan's.
            let steps = steps_of(plan);
            let planned = implement_of(&steps);
            let latest = found.latest.as_ref();
            let agent_id = (on.as_ref().map(|(agent, _)| agent.as_str()))
                .or(latest.map(|(agent, _)| agent.as_str()))
                .or(planned.and_then(|step| step.text_of("agentId")));
            let next = on.as_ref().and_then(|(_, on)| on.next_lead.as_ref());
            let next = next.filter(|next| Some(next.agent_id.as_str()) == agent_id);
            let picked = asked.lead.as_ref().and_then(|lead| lead.model.as_deref());
            let model = picked
                .or(next.and_then(|next| next.model.as_deref()))
                .or_else(|| match latest {
                    Some((agent, model)) if Some(agent.as_str()) == agent_id => model.as_deref(),
                    _ => planned.and_then(|step| step.text_of("model")),
                });
            let leads = planned.filter(|step| !is_skipped(step)).is_some();
            let lead = agent_id
                .filter(|_| leads)
                .map(|agent_id| Lead { agent_id, model });
            if let Some(refusal) = self.unfit_to_move(&at, plan, lead).await? {
                return Err(self.not_moved(&at, refusal, None).await?);
            }
        }
        // Between its lead's turns, held so: no turn starts while it moves, so nothing the lead does lands in a folder the move brings
        // back and closes. What the person says meanwhile waits, and goes where it is once the move is over. One under way ends first,
        // and the move is tried again as it does.
        let held = self.sessions.hold_for_move(&found.thread_id);
        if held == HeldForMove::Turn {
            return self.move_waits(&at, moving.as_ref()).await;
        }
        let _letting_go = (held == HeldForMove::Held).then(|| LetsGo {
            of: self,
            thread_id: &found.thread_id,
        });
        self.moves_now(&at).await
    }

    async fn rewrites(
        &self,
        asked: &Place,
        by: By<'_>,
        update: impl Fn(&mut Json) + Send + 'static,
    ) -> Result<(), ActError> {
        let (task_id, actor_id) = (asked.task_id.clone(), by.actor_id.to_owned());
        self.write(move |writing| rewrite_placement(writing, (&task_id, &actor_id), update))
            .await
    }

    /// The project's workers as they are now, and what the two places are called.
    async fn places_here(&self, project_id: &str, from: &str, to: &str) -> Result<Here, ActError> {
        let (workers, project) = (self.execution.clone(), project_id.to_owned());
        let (from, to) = (from.to_owned(), to.to_owned());
        let read = on_disk(move || {
            let name = |place: &str| match place {
                WORKSPACE => "this workspace".to_owned(),
                worker => called(&workers, &project, worker),
            };
            let connected = connected(&workers, &project);
            Here {
                from_is_connected: is_connected(&workers, &project, &from),
                from: name(&from),
                to: name(&to),
                connected,
            }
        });
        let gone = || ReadError::unreadable("the workspace’s workers", "the read was let go");
        Ok(read.await.ok_or_else(gone)?)
    }

    /// Why the worker it goes to can't take it, as it will be led there.
    async fn unfit_to_move(
        &self,
        at: &Moved<'_>,
        plan: &Json,
        lead: Option<Lead<'_>>,
    ) -> Result<Option<Refusal>, ActError> {
        let (task_id, parameters) = (at.asked.task_id.clone(), plan.clone());
        let counted = self.read(move |connection| {
            let requires = requirements(connection, &task_id, &parameters, None)?;
            Ok(requires)
        });
        let requires = Requirements {
            lead,
            ..counted.await?
        };
        if let Some(refusal) = plan_unfit(&requires) {
            return Ok(Some(refusal));
        }
        let mut connected = at.here.connected.iter();
        let worker = connected.find(|one| one.worker_id == at.asked.to);
        let unfit = worker_unfit(worker, lead, requires.repositories, false)
            .or_else(|| model_unfit(worker?, lead?));
        // By the name the person knows it by, connected or not.
        Ok(unfit.map(|refusal| Refusal {
            name: refusal.name.as_ref().map(|_| at.here.to.clone()),
            ..refusal
        }))
    }

    /// The refusal of a move: asked now, its caller hears why; tried again as a turn ended, the thread says so, and the move goes.
    async fn not_moved(
        &self,
        at: &Moved<'_>,
        refusal: Refusal,
        said: Option<String>,
    ) -> Result<ActError, ActError> {
        let error = match (refusal.refused(), said) {
            (ActError::Called { code, .. }, Some(words)) => ActError::Said { code, words },
            (error, _) => error,
        };
        if at.by.retry {
            let why = match &error {
                ActError::Said { words, .. } => words.clone(),
                ActError::Called { code, .. } => self.work_back.says(code),
                error => error.to_string(),
            };
            let title = format!("Didn’t move to {}: {why}", at.here.to);
            let (place, task) = (at.at(), at.asked.task_id.clone());
            let actor = at.by.actor_id.to_owned();
            let drops = self.write(move |writing| {
                rewrite_placement(writing, (&task, &actor), |now| drop(now.remove("movingTo")))?;
                let said = content!(Notice; "source" => "runtime", "severity" => "warning", "title" => title);
                add_item(writing, &place, &said)?;
                touch_card(writing, &task)
            });
            drops.await?;
        }
        Ok(error)
    }

    /// Kept on its plan until its lead is between turns, and tried again then. Waiting as it was, nothing is written again: a long turn
    /// doesn't rewrite its plan and run each time the move is looked at.
    async fn move_waits(
        &self,
        at: &Moved<'_>,
        before: Option<&Moving>,
    ) -> Result<TaskPlaced, ActError> {
        let why = format!("Moves to {} once its lead’s turn ends.", at.here.to);
        let same =
            before.is_some_and(|before| before.is(at.asked) && before.why.as_ref() == Some(&why));
        if !same {
            let kept = Moving::json(at.asked, &why);
            let (task, actor) = (at.asked.task_id.clone(), at.by.actor_id.to_owned());
            let keeps = self.write(move |writing| {
                rewrite_placement(writing, (&task, &actor), |now| {
                    now.set_before("movingTo", kept.clone(), &[]);
                })?;
                touch_card(writing, &task)
            });
            keeps.await?;
        }
        Ok(TaskPlaced::Waits(why))
    }

    /// The move itself, its lead between turns and held there: its work brought along, its plan rewritten, said in the thread.
    async fn moves_now(&self, at: &Moved<'_>) -> Result<TaskPlaced, ActError> {
        let (asked, found, here) = (at.asked, at.found, at.here);
        // Its work comes along: from a worker, pushed from there by the worker itself and fetched into the workspace's copy, before
        // anything moves. Where it can't go, the task stays where it runs: with a worker that is connected, always, since its work
        // there is the task's own; with one that isn't, unless the person said to move from its branch as it was last pushed.
        let mut left = Left::default();
        // Placed elsewhere or not, its folder there may open again once this is over: on a later move back, or as it stays.
        let unbars = (at.from != WORKSPACE).then(|| {
            // Nothing more opens there from here on, as a lead started for a message sent meanwhile: it would open in a folder the move
            // is about to close.
            for worktree in &found.worktrees {
                self.execution.bars(at.from, worktree);
            }
            Unbars {
                execution: self.execution.clone(),
                worker_id: at.from.to_owned(),
                worktrees: found.worktrees.clone(),
            }
        });
        if at.from != WORKSPACE {
            left = match self.leaves_worker(at).await? {
                Ok(left) => left,
                Err(refusal) => {
                    let (refusal, said) = *refusal;
                    return Err(self.not_moved(at, refusal, said).await?);
                }
            };
        }
        let (to, lead) = (asked.to.clone(), asked.lead.clone());
        self.rewrites(asked, at.by, move |now| now_runs(now, &to, lead.as_ref()))
            .await?;
        // Where it works now, said before its old folder may open again: a start that read its old place doesn't open it there.
        let on = (asked.to != WORKSPACE).then_some(asked.to.as_str());
        self.execution.places(&found.worktrees, on);
        drop(unbars);
        // Its lead's next turn starts afresh where it runs now, on the model picked for there.
        self.sessions.moved(&found.thread_id, asked.lead.clone());
        // So does each of its helpers kept to be asked more: its session where it ran ends, so none of it works on where the task was,
        // and an ask starts it again from its thread.
        let task = asked.task_id.clone();
        let kept = self.read(move |connection| {
            let kept = "SELECT thread_id FROM helpers WHERE task_id = ?1 AND state = 'done' AND let_go_at IS NULL";
            rows(connection, kept, [&task], |row| row.get::<_, String>(0))
        });
        for thread_id in kept.await? {
            self.stops(&thread_id).await;
        }
        let mut said = format!("Moved to {}: its lead carries on there.", here.to);
        let from = &here.from;
        if left.behind {
            said.push_str(&format!(
                " Its work came along as its last turn on {from} brought it back, as asked. What it did there after that stays on {from}."
            ));
        }
        if left.stopped > 0 {
            said.push_str(&format!(
                " What it ran on {from} stopped with the move: run it again where it is now."
            ));
        }
        let severity = if left.behind { "warning" } else { "info" };
        let (place, task, title) = (at.at(), asked.task_id.clone(), said.clone());
        self.write(move |writing| {
            let said =
                content!(Notice; "source" => "runtime", "severity" => severity, "title" => title);
            add_item(writing, &place, &said)?;
            touch_card(writing, &task)
        })
        .await?;
        Ok(TaskPlaced::Placed(said))
    }

    /// Brings a task's work off the worker it leaves, and closes its folder there; or why it stays there with it.
    async fn leaves_worker(
        &self,
        at: &Moved<'_>,
    ) -> Result<Result<Left, Box<(Refusal, Option<String>)>>, ActError> {
        let (asked, from) = (at.asked, &at.here.from);
        let is_there = || self.is_connected_there(&at.found.project_id, at.from);
        let mut connected = at.here.from_is_connected;
        let mut left = Left::default();
        let named = |why: Why| Refusal {
            name: Some(from.clone()),
            ..Refusal::of(why)
        };
        // A push that failed: logged with the task and the worker, and the worker judged connected again, so one that dropped while it
        // was asked is told to reconnect, and may move from its branch as it was last pushed.
        if let Some(reason) = self.not_pushed(at).await? {
            connected = is_there().await;
            left.behind = true;
            if let Some(refusal) = stays_there(&named, connected, asked.from_last_turn, reason) {
                return Ok(Err(Box::new((refusal, None))));
            }
        }
        // What still runs there, as a run the person started, stops with the move, so nothing there writes once it is gone. Where
        // anything there isn't pushed, the task stays there with it, unless the person said to move from its last push off a worker that
        // isn't connected.
        for worktree in &at.found.worktrees {
            // Only off a worker that isn't connected: one that is closes with all of its work back, or not at all.
            let mut closed = self
                .closes_there(at, worktree, asked.from_last_turn && !connected)
                .await;
            // What it stopped there ran after the push above: its work goes up again, nothing running there now, and then the folder
            // closes.
            if let Ok(ClosedFolder {
                stopped,
                again: true,
            }) = &closed
            {
                left.stopped += stopped;
                if let Some(reason) = self.not_pushed(at).await? {
                    connected = is_there().await;
                    left.behind = true;
                    if let Some(refusal) =
                        stays_there(&named, connected, asked.from_last_turn, reason)
                    {
                        return Ok(Err(Box::new((refusal, None))));
                    }
                }
                closed = self
                    .closes_there(at, worktree, asked.from_last_turn && !connected)
                    .await;
            }
            match closed {
                Ok(closed) => left.stopped += closed.stopped,
                Err(refused) => {
                    // Connected as it failed, judged again: one that dropped while it closed is told to reconnect, not to try again.
                    let said = refused.to_string();
                    let then = match is_there().await {
                        true => "Try the move again.",
                        false => {
                            "Reconnect it and move it again, or move it from its branch as it was last pushed."
                        }
                    };
                    let words = format!("{said} {then}");
                    return Ok(Err(Box::new((named(Why::CloseFailed), Some(words)))));
                }
            }
        }
        Ok(Ok(left))
    }

    async fn closes_there(
        &self,
        at: &Moved<'_>,
        worktree: &str,
        from_last_push: bool,
    ) -> Result<ClosedFolder, Refused> {
        (self.execution)
            .closes_folder(at.from, worktree, from_last_push)
            .await
    }

    /// Brings its work from its worker: none where it came, else why not.
    async fn not_pushed(&self, at: &Moved<'_>) -> Result<Option<String>, ActError> {
        let task_id = at.asked.task_id.as_str();
        let Some(refused) = self.work_back.from_worker(task_id, None).await? else {
            return Ok(None);
        };
        let (why, reason) = (refused.why, redact_credentials(&refused.words));
        tracing::warn!(
            task = task_id,
            worker = at.from,
            ?why,
            reason,
            "A worker couldn’t bring a task’s work back"
        );
        Ok(Some(reason))
    }

    async fn is_connected_there(&self, project_id: &str, worker_id: &str) -> bool {
        let (workers, project, worker) = (
            self.execution.clone(),
            project_id.to_owned(),
            worker_id.to_owned(),
        );
        let read = on_disk(move || is_connected(&workers, &project, &worker));
        read.await.unwrap_or_default()
    }
}

/// Why a task whose work didn't come stays with its worker; none where it moves from its last push all the same, as asked.
fn stays_there(
    named: &impl Fn(Why) -> Refusal,
    connected: bool,
    from_last_turn: bool,
    reason: String,
) -> Option<Refusal> {
    if connected {
        return Some(Refusal {
            problem: Some(reason),
            ..named(Why::KeptThere)
        });
    }
    (!from_last_turn).then(|| named(Why::NotBroughtBack))
}

/// A worker connected to the workspace now, by its project's list or the workspace's of every worker it enrolled.
fn is_connected(workers: &Execution, project_id: &str, worker_id: &str) -> bool {
    let mut listed = workers.list(project_id).into_iter();
    let mut enrolled = workers.enrolled().unwrap_or_default().into_iter();
    listed.any(|one| one.live.worker_id == worker_id)
        || enrolled.any(|one| one.worker_id == worker_id && one.is_connected())
}

/// A plan's parameters once its task runs there: where it runs now is where it is chosen to run too, so held and started again it starts
/// there, not where it was.
fn now_runs(now: &mut Json, to: &str, lead: Option<&MovedLead>) {
    for gone in ["workerId", "movingTo", "runsOn"] {
        now.remove(gone);
    }
    if let Some(lead) = lead {
        leads_as(now, lead);
    }
    if to != WORKSPACE {
        now.set_before("workerId", to, &[]);
        now.set_before("runsOn", to, &[]);
    }
}

/// A plan's lead on the model and effort picked for where it goes, each where one is.
pub(crate) fn leads_as(parameters: &mut Json, lead: &MovedLead) {
    let Some(Json::List(steps)) = parameters.get_mut("steps") else {
        return;
    };
    let leads = (steps.iter_mut()).filter(|step| step.text_of("key") == Some("implement"));
    for step in leads {
        if let Some(model) = &lead.model {
            step.set_before("model", model.as_str(), &[]);
        }
        if let Some(effort) = &lead.effort {
            step.set_before("effort", effort.as_str(), &[]);
        }
    }
}

/// What a move left where it was.
#[derive(Clone, Copy, Debug, Default)]
struct Left {
    /// What it did there since its last push.
    behind: bool,
    /// How many commands and agents stopped there.
    stopped: usize,
}

/// A move under way.
struct Moved<'a> {
    asked: &'a Place,
    by: By<'a>,
    found: &'a Found,
    from: &'a str,
    here: &'a Here,
}

impl Moved<'_> {
    fn at(&self) -> At {
        At::of(&self.found.project_id, &self.found.thread_id)
    }
}
