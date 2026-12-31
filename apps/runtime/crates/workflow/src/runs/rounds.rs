//! A round of work: a run of its own a task opens once its last is over, whose steps and ending are its plan's (ADR-034;
//! `openRound` and `fromItsStart`, packages/runtime/src/workflow/runs/runShipping.ts). Talking to a lead is a turn, so the one
//! round that opens is the one a quick task is made a change in, and what that makes of its plan and its runs is here too
//! (`makeChange`, planChanges.ts).

use althar_domain::{AggregateType, RunState, TaskState, kinds};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::tasks::move_task;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::Runs;
use super::admission::Attempt;
use super::making::{NewRun, graph_of};
use super::quiet::round_of;
use super::record::{Run, current_run, implement_of, steps_of};
use super::service::Inner;
use super::worktrees::worktrees_of;

/// A quick task as it is made a change: who reviews it, a plan's step, or none, and how it ends.
#[derive(Clone, Debug)]
pub struct MadeChange {
    pub task_id: String,
    pub review: Option<Json>,
    pub end: Option<String>,
    pub actor_id: String,
    /// Where its work started ([`Runs::start_of_work`]).
    pub start: Json,
}

/// A task's last run, over, and the task as it stands, for a round after it.
struct Before {
    run: String,
    ended: RunState,
    version: String,
    project: String,
    was: TaskState,
    settled_at: Option<String>,
    /// Its plan's parameters, which its rounds go by.
    parameters: String,
}

/// What a round of a task's opens after; none where none opens: its run runs or is stopped, it is a draft or abandoned, its
/// project was removed, a conflict round is under way, which is its own course, or the session isn't its lead's.
fn before(
    connection: &Connection,
    task_id: &str,
    session_id: &str,
) -> Result<Option<Before>, ReadError> {
    let last = "SELECT r.id, r.state, r.workflow_version_id, r.parameters, k.state, k.settled_at, k.project_id
          FROM runs r JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = k.project_id
          WHERE r.task_id = ?1 AND p.archived_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state IN ('resolving', 'checking'))
            AND EXISTS (SELECT 1 FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
              WHERE s.id = ?2 AND t.task_id = k.id AND t.kind = 'task')
          ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1";
    let last = first(connection, last, (task_id, session_id), |row| {
        let states: (String, String) = (row.get(1)?, row.get(4)?);
        let before = Before {
            run: row.get(0)?,
            ended: RunState::Running,
            version: row.get(2)?,
            parameters: row.get(3)?,
            was: TaskState::Open,
            settled_at: row.get(5)?,
            project: row.get(6)?,
        };
        Ok((states, before))
    })?;
    let Some(((ended, was), mut before)) = last else {
        return Ok(None);
    };
    before.ended = match ended.as_str() {
        "succeeded" => RunState::Succeeded,
        "failed" => RunState::Failed,
        "cancelled" => RunState::Cancelled,
        _ => return Ok(None),
    };
    before.was = match was.as_str() {
        "open" => TaskState::Open,
        "done" => TaskState::Done,
        _ => return Ok(None),
    };
    // Its steps and ending are the plan's: a reviewed task's round has a review, whatever the last round skipped.
    let planned = "SELECT p.parameters FROM task_plans p JOIN runs r ON r.plan_id = p.id
          WHERE r.task_id = ?1 ORDER BY r.created_at, r.rowid LIMIT 1";
    if let Some(planned) = first(connection, planned, [task_id], |row| row.get(0))? {
        before.parameters = planned;
    }
    Ok(Some(before))
}

fn read_plan(parameters: &str) -> Result<Json, ActError> {
    let read = Json::parse(parameters);
    Ok(read.map_err(|error| ReadError::unreadable("a task’s plan", error))?)
}

/// A round just admitted.
struct Opened {
    run: Run,
    attempt: Attempt,
}

impl Inner {
    /// Where the task's worktrees were before any of its work, for a round it all counts in: their base, and nothing left
    /// uncommitted.
    async fn start_of_work(&self, task_id: &str) -> Result<Json, ActError> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let trees = self.read(move |connection| worktrees_of(connection, &device, &task));
        let (mut heads, mut uncommitted) = (Vec::new(), Vec::new());
        for tree in trees.await? {
            let base = tree.base.as_deref().unwrap_or("HEAD");
            let head = self.git.commit_of(tree.path.as_ref(), base).await;
            heads.push((tree.path.clone(), Json::from(head.unwrap_or_default())));
            uncommitted.push((tree.path, Json::List(Vec::new())));
        }
        Ok(fields! {
            "heads" => Json::Fields(heads),
            "uncommitted" => Json::Fields(uncommitted),
            "digest" => "",
        })
    }

    /// Opens a round for a task's lead, already at work in its turn on `session_id`: a run of its own, publishing as its plan's
    /// would, as the person asked, and its Implement step under way at once on that session. A merged task opens again for it.
    async fn opens_round(
        &self,
        task_id: &str,
        session_id: &str,
    ) -> Result<Option<Opened>, ActError> {
        let (task, session) = (task_id.to_owned(), session_id.to_owned());
        let reads = self.read(move |connection| before(connection, &task, &session));
        let Some(after) = reads.await? else {
            return Ok(None);
        };
        let start = self.start_of_work(task_id).await?;
        let (task, session, own) = (task_id.to_owned(), session_id.to_owned(), self.own());
        self.write(move |writing| {
            // Read again where it is written: another run, or the task moving meanwhile, opens none.
            let still = writing
                .read(|connection| before(connection, &task, &session).map_err(ActError::from))?;
            let Some(still) = still.filter(|now| now.run == after.run && now.was == after.was)
            else {
                return Ok(None);
            };
            opens(writing, &own.admitting(), &task, (still, start))
        })
        .await
    }
}

/// Writes a round of a task's: its run, its Implement step admitted, and the task open again where it was done.
fn opens(
    writing: &Writing<'_>,
    admitting: &super::admission::Admitting<'_>,
    task_id: &str,
    (after, start): (Before, Json),
) -> Result<Option<Opened>, ActError> {
    let system = admitting.instance.system_id.as_str();
    let mut plan = read_plan(&after.parameters)?;
    plan.set_before("publishes", true, &[]);
    let steps = steps_of(&plan);
    let Some(implement) = implement_of(&steps) else {
        return Ok(None);
    };
    let run_id = writing.id::<kinds::Run>()?;
    if after.was == TaskState::Done {
        let open = Move {
            to: TaskState::Open,
            set: set!("tasks"; "settled_at" => None::<String>),
            by: "runShipping.openRound",
        };
        let revision = move_task(writing, task_id, open)?;
        writing.record(&Fact {
            project_id: Some(&after.project),
            aggregate_type: AggregateType::Task,
            aggregate_id: task_id,
            revision,
            kind: "task.reopened",
            payload: fields! { "round" => run_id.as_str() },
            actor_id: system,
            command_id: None,
        })?;
    }
    let reviser = Reviser {
        instance: admitting.instance,
        actor_id: system,
    };
    let policy = reviser.current(writing, &after.project)?.id;
    NewRun {
        id: &run_id,
        project: &after.project,
        task: task_id,
        plan: None,
        version: &after.version,
        policy: &policy,
        parameters: &plan.text(),
        graph: graph_of(writing, &steps, true)?,
        device: &admitting.instance.device_id,
        launch: admitting.launch_id,
    }
    .make(
        writing,
        (system, "RunShipping.openRound"),
        fields! { "round" => true, "after" => after.run.as_str() },
    )?;
    let run =
        writing.read(|connection| current_run(connection, task_id).map_err(ActError::from))?;
    let Some(run) = run else {
        return Ok(None);
    };
    let input = fields! {
        "round" => fields! {
            "state" => after.was.as_str(),
            "settledAt" => after.settled_at,
            "ended" => after.ended.as_str(),
        },
        "start" => start,
    };
    let attempt = admitting.admit(writing, &run, ("implement", 0), implement, &input)?;
    Ok(attempt.map(|attempt| Opened { run, attempt }))
}

impl Runs {
    /// Where a task's work started, in each of its worktrees.
    pub async fn start_of_work(&self, task_id: &str) -> Result<Json, ActError> {
        self.0.start_of_work(task_id).await
    }

    /// A quick task's branch, made now whether or not its lead changed anything, so all it did is on one.
    pub async fn branches_change(&self, task_id: &str) -> Result<(), ActError> {
        self.0.changes.branches_change(task_id).await
    }

    /// Opens the round a quick task is made a change in, once its latest run is over: whether one did. One round opens at a
    /// time on a task.
    pub async fn made_round(&self, task_id: &str, session_id: &str) -> Result<bool, ActError> {
        let inner = &self.0;
        let opening = inner.opens_round(task_id, session_id);
        let Some(opened) = Box::pin(inner.changes.alone(task_id, opening)).await? else {
            return Ok(false);
        };
        let (run, attempt) = (&opened.run, &opened.attempt.id);
        let on = (session_id, run.thread.as_str());
        inner.begins(run, attempt, on, false).await?;
        inner.touch(task_id).await;
        Ok(true)
    }
}

/// A plan's or a run's parameters as its task's is made a change: its review in place of any it had, its ending, and nothing
/// more of staying here; `publishes`, for a round under way.
fn reshaped(parameters: &str, made: &MadeChange, publishes: bool) -> Result<Json, ActError> {
    let mut plan = read_plan(parameters)?;
    let mut steps = steps_of(&plan);
    steps.retain(|step| step.text_of("key") != Some("review"));
    steps.extend(made.review.clone());
    plan.remove("here");
    plan.remove("publishes");
    plan.set_before("steps", steps, &[]);
    plan.set_before("end", made.end.clone(), &[]);
    if publishes {
        plan.set_before("publishes", true, &[]);
    }
    Ok(plan)
}

/// One of a task's runs its plan's change is in.
struct Follows {
    id: String,
    project: String,
    plan: Option<String>,
    parameters: String,
    state: String,
    execution: String,
}

impl Follows {
    /// Its plan's, which the rounds after it copy, and the latest, a round of it or the same.
    fn of(
        connection: &Connection,
        task_id: &str,
        plan_id: Option<&str>,
    ) -> Result<Vec<Self>, ReadError> {
        rows(
            connection,
            "SELECT r.id, r.project_id, r.plan_id, r.parameters, r.state, e.id AS execution_id
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id
            WHERE r.task_id = ?1 AND (r.plan_id = ?2
              OR r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1))",
            (task_id, plan_id.unwrap_or_default()),
            |row| {
                Ok(Self {
                    id: row.get(0)?,
                    project: row.get(1)?,
                    plan: row.get(2)?,
                    parameters: row.get(3)?,
                    state: row.get(4)?,
                    execution: row.get(5)?,
                })
            },
        )
    }

    /// Its graph has the steps it has now, as a patch to it.
    fn patches(
        &self,
        writing: &Writing<'_>,
        parameters: &Json,
        round: bool,
    ) -> Result<(), ActError> {
        let revision: Option<i64> = writing.read(|connection| {
            let graph = "SELECT graph_revision FROM workflow_executions WHERE id = ?1";
            first(connection, graph, [&self.execution], |row| row.get(0)).map_err(ActError::from)
        })?;
        let next = revision.unwrap_or(1) + 1;
        writing.insert(&set!("execution_graph_revisions";
            "project_id" => self.project.clone(),
            "execution_id" => self.execution.clone(),
            "revision" => next,
            "graph" => graph_of(writing, &steps_of(parameters), round)?.text(),
            "cause" => "patch".to_owned(),
            "created_at" => writing.timestamp()?,
        ))?;
        writing.change(
            &self.execution,
            &set!("workflow_executions"; "graph_revision" => next),
        )?;
        Ok(())
    }

    /// A round's work is counted from where the task started: what its lead did before the person asked is the change's too.
    fn counts_from(&self, writing: &Writing<'_>, start: &Json) -> Result<(), ActError> {
        let attempts: Vec<(String, String)> = writing.read(|connection| {
            let attempts =
                "SELECT a.id, a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                  WHERE n.execution_id = ?1 AND n.node_key = 'implement'";
            let read = |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
            rows(connection, attempts, [&self.execution], read).map_err(ActError::from)
        })?;
        for (id, input) in attempts {
            if round_of(&input).is_none() {
                continue;
            }
            let mut input = read_plan(&input)?;
            input.set_before("start", start.clone(), &[]);
            writing.change(&id, &set!("node_attempts"; "input" => input.text()))?;
        }
        Ok(())
    }
}

/// Makes a quick task's plan a change's, and the runs that go by it: a run under way, or stopped by the person and to be
/// resumed, goes on to its review and its pull request from here. Whether one is; where none is, a round opens for it
/// ([`Runs::made_round`]).
pub fn make_change(writing: &Writing<'_>, made: &MadeChange) -> Result<bool, ActError> {
    let task = made.task_id.as_str();
    let said = || fields! { "review" => made.review.clone(), "end" => made.end.clone() };
    let fact = |project: &str, of: (AggregateType, &str, i64), kind| {
        let (aggregate_type, aggregate_id, revision) = of;
        writing.record(&Fact {
            project_id: Some(project),
            aggregate_type,
            aggregate_id,
            revision,
            kind,
            payload: said(),
            actor_id: &made.actor_id,
            command_id: None,
        })
    };
    let plan: Option<(String, String, String)> = writing.read(|connection| {
        let plan = "SELECT id, project_id, parameters FROM task_plans WHERE task_id = ?1 AND state IN ('proposed', 'accepted')
              ORDER BY proposed_at DESC LIMIT 1";
        let read = |row: &althar_record::rusqlite::Row<'_>| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        };
        first(connection, plan, [task], read).map_err(ActError::from)
    })?;
    if let Some((id, project, parameters)) = &plan {
        let parameters = reshaped(parameters, made, false)?.text();
        let revision = writing.change(id, &set!("task_plans"; "parameters" => parameters))?;
        let of = (AggregateType::TaskPlan, id.as_str(), revision);
        fact(project, of, "task_plan.made_change")?;
    }
    let plan_id = plan.as_ref().map(|(id, _, _)| id.as_str());
    let follow = writing
        .read(|connection| Follows::of(connection, task, plan_id).map_err(ActError::from))?;
    let mut under_way = false;
    for run in follow {
        let going = matches!(run.state.as_str(), "running" | "suspended");
        let round = run.plan.is_none() && going;
        under_way |= going;
        let parameters = reshaped(&run.parameters, made, round)?;
        let revision = writing.change(&run.id, &set!("runs"; "parameters" => parameters.text()))?;
        let of = (AggregateType::Run, run.id.as_str(), revision);
        fact(&run.project, of, "run.made_change")?;
        if going {
            run.patches(writing, &parameters, round)?;
        }
        if round {
            run.counts_from(writing, &made.start)?;
        }
    }
    Ok(under_way)
}
