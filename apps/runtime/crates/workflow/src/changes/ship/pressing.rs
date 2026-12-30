//! The person's Ship (`ship`, `shipNext`, packages/runtime/src/workflow/runs/runShipping.ts; `shipPressed`, planChanges.ts):
//! what waits on the task's branches goes up, in a run of its own with no Implement step, each branch up to the commit it was
//! on as they pressed. The press is answered once that run is admitted, or with why it can't be; what follows shows on the task.
//!
//! One whose review comes first needs its reviewer, so it is refused, as owed, before anything of it begins.

use std::time::Duration;

use althar_domain::{AggregateType, RunState, TaskState, kinds};
use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::runs::new_run;
use althar_record::states::tasks::move_task;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::worktrees::first_write::unbranched;
use althar_rt_read::standing::built_nothing;
use althar_rt_read::thread;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use super::again::ship_waits;
use super::parameters::{has_review, plan_of, reviews_before, route_json};
use super::records::{Run, current_run};
use crate::changes::guarded::nothing_went_up;
use crate::changes::holding::{is_held, kept_open};
use crate::changes::open_change::is_coming;
use crate::changes::records::{Snapshot, seen_of};
use crate::changes::shipping::Heads;
use crate::changes::turns::Listening;
use crate::failed::Failed;
use crate::runs::retire_run;

/// Whose moves these are.
const BY: &str = "runShipping.ship";

/// How often a change that ships after another looks whether its task is at work still, and how many times.
pub const NEXT_SHIP_EVERY: Duration = Duration::from_millis(500);
pub(super) const NEXT_SHIP_TRIES: u32 = 240;

/// What a Ship is asked to do.
#[derive(Clone, Debug, Default)]
pub(super) struct Asked {
    /// Its route, as the person chose it for this one; without it, the task's own.
    pub route: Option<Route>,
    /// One of the task's changes, by name: it ships alone, with what waits beneath it in its stack.
    pub change: Option<String>,
    /// The changes still to ship after the one before, each its folders' ids joined by commas: the next is shipped now.
    pub queued: Option<Vec<String>>,
    /// The commit each of those was at as the person pressed Ship, by folder.
    pub queued_heads: Heads,
    /// The commit each open pull request was at as the person pressed Ship, by address, for those queued.
    pub seen: Option<Heads>,
    /// A new pull request opens a draft, whatever the task's ending.
    pub open_draft: bool,
    /// What each change was at as the person pressed, by folder, read before the press waited for its turn.
    pub at: Heads,
    /// The person's own press, which may take the committed work of a stopped run, without resuming it.
    pub pressed: bool,
}

pub(super) fn refused(why: ShipRefusal) -> ActError {
    ErrorCode::ShipRefused { why }.into()
}

/// A task's last run.
#[derive(Clone)]
struct Last {
    id: String,
    state: String,
    version: String,
    parameters: String,
}

impl Last {
    fn is_under_way(&self) -> bool {
        ["running", "suspended"].contains(&self.state.as_str())
    }
}

/// What a Ship reads of its task first.
struct Task {
    state: String,
    project: String,
    threads: Vec<String>,
    last: Option<Last>,
    unbranched: bool,
    /// How many changes of its own it has here: its folders of one name count as one.
    changes: i64,
    held: bool,
    kept_open: bool,
    /// Its first run's plan, whose steps and ending are the Ship's.
    planned: Option<String>,
}

fn last_of(connection: &Connection, task_id: &str) -> Result<Option<Last>, ReadError> {
    first(
        connection,
        "SELECT id, state, workflow_version_id, parameters FROM runs WHERE task_id = ?1
              ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Last {
                id: row.get(0)?,
                state: row.get(1)?,
                version: row.get(2)?,
                parameters: row.get(3)?,
            })
        },
    )
}

fn task_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Option<Task>, ReadError> {
    let task: Option<(String, String)> = first(
        connection,
        "SELECT k.state, k.project_id FROM tasks k JOIN projects p ON p.id = k.project_id
              JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1 AND p.archived_at IS NULL",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((state, project)) = task else {
        return Ok(None);
    };
    let changes: Option<i64> = first(
        connection,
        "SELECT count(DISTINCT coalesce(name, '')) AS n FROM folders
              WHERE task_id = ?1 AND access = 'write' AND reviewing IS NULL AND state = 'ready'",
        [task_id],
        |row| row.get(0),
    )?;
    let planned = first(
        connection,
        "SELECT p.parameters FROM task_plans p JOIN runs r ON r.plan_id = p.id
              WHERE r.task_id = ?1 ORDER BY r.created_at, r.rowid LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let threads = "SELECT id FROM threads WHERE task_id = ?1";
    Ok(Some(Task {
        state,
        project,
        threads: rows(connection, threads, [task_id], |row| row.get(0))?,
        last: last_of(connection, task_id)?,
        unbranched: unbranched(connection, device_id, task_id)?,
        changes: changes.unwrap_or_default(),
        held: is_held(connection, device_id, task_id)?,
        kept_open: kept_open(connection, task_id)?,
        planned,
    }))
}

/// Whether a task's last run stopped, so a fresh press may take what it committed, without resuming it. A new message of the
/// person's, a turn asked for, or a publication under way, is work still on its way; once publishing was admitted, its stop
/// can't prove its host call ended, and that run is the one to try again. A Ship that couldn't go up and waits for the person did
/// end: a fresh press takes its place, on what waits now.
fn is_stopped(connection: &Connection, task_id: &str, last: &Last) -> Result<bool, ReadError> {
    let now = last_of(connection, task_id)?;
    if now.is_none_or(|now| now.id != last.id || now.state != last.state) {
        return Ok(false);
    }
    let turn: Option<(String, Option<String>, Option<String>)> = first(
        connection,
        "SELECT d.state, d.error_class, d.ended_at FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
                WHERE t.task_id = ?1 AND t.kind = 'task' ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let interrupted = matches!(&turn, Some((state, None, _)) if state == "interrupted");
    let over = turn.is_none_or(|(_, _, ended)| ended.is_some());
    let waits = ship_waits(connection, &last.id)?;
    if (!waits && last.state != "suspended" && !interrupted) || !over {
        return Ok(false);
    }
    let waiting: Option<i64> = first(
        connection,
        "SELECT 1 AS one FROM threads h WHERE h.task_id = ?1 AND (
                  EXISTS (SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                    WHERE i.thread_id = h.id AND i.state = 'queued' AND a.kind = 'person')
                  OR EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = h.id
                    AND d.state IN ('pending', 'delivered') AND d.ended_at IS NULL))
                UNION ALL SELECT 1 AS one FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                  JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ?2
                    AND n.node_key = 'publish' AND NOT ?3 LIMIT 1",
        (task_id, &last.id, waits),
        |row| row.get(0),
    )?;
    Ok(waiting.is_none())
}

pub(super) fn texts(all: &Heads) -> Json {
    let all = all.iter();
    Json::Fields(
        all.map(|(name, value)| (name.clone(), Json::from(value.clone())))
            .collect(),
    )
}

/// A merged task whose new work ships is open again, until that merges too.
pub(super) fn reopened_to_ship(
    writing: &Writing<'_>,
    (project_id, task_id): (&str, &str),
    actor: &str,
    by: &'static str,
) -> Result<(), ActError> {
    let state: Option<String> = writing.read(|connection| {
        let state = "SELECT state FROM tasks WHERE id = ?1";
        first(connection, state, [task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    if state.as_deref() != Some(TaskState::Done.as_str()) {
        return Ok(());
    }
    let open = Move {
        to: TaskState::Open,
        set: set!("tasks"; "settled_at" => None::<String>),
        by,
    };
    let revision = move_task(writing, task_id, open)?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.reopened",
        payload: fields! { "shipped" => true },
        actor_id: actor,
        command_id: None,
    })?;
    Ok(())
}

/// A Ship to admit.
struct Admitting {
    device: String,
    launch: String,
    actor: String,
    task: String,
    project: String,
    policy: String,
    last: Last,
    /// The last run is stopped, and this takes its place.
    replaces: bool,
    parameters: Json,
}

impl Admitting {
    /// In one write: its run and what it is to do, with its task open while it is under way, and the run it takes the place of
    /// over. A stop after it has one Ship to carry on, or to end; before it, none.
    fn admit(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let (task, project, last) = (&self.task, &self.project, &self.last);
        // Read again where it is written: another run, or work begun meanwhile, admits none.
        let still = writing.read(|connection| {
            let is_coming = is_coming(connection, task)?;
            let stands = match self.replaces {
                true => is_stopped(connection, task, last)?,
                false => last_of(connection, task)?
                    .is_some_and(|now| now.id == last.id && !now.is_under_way()),
            };
            Ok::<_, ActError>(stands && !is_coming)
        })?;
        if !still {
            return Err(refused(ShipRefusal::Working));
        }
        let run = writing.id::<kinds::Run>()?;
        if self.replaces {
            let of = (last.id.as_str(), task.as_str(), project.as_str());
            let why = fields! { "replacedByShip" => run.as_str() };
            retire_run(writing, of, &why, &self.actor, BY)?;
        }
        reopened_to_ship(writing, (project, task), &self.actor, BY)?;
        let at = writing.timestamp()?;
        let columns = set!("runs";
            "id" => run.clone(),
            "project_id" => project.clone(),
            "task_id" => task.clone(),
            "plan_id" => None::<String>,
            "workflow_version_id" => last.version.clone(),
            "policy_id" => self.policy.clone(),
            "parameters" => self.parameters.text(),
            "created_at" => at.clone(),
        );
        new_run(writing, RunState::Running, columns, "RunShipping.ship")?;
        writing.insert(&set!("run_attempts";
            "id" => writing.id::<kinds::RunAttempt>()?,
            "project_id" => project.clone(),
            "run_id" => run.clone(),
            "attempt_number" => 1,
            "device_id" => self.device.clone(),
            "controller_generation" => 1,
            "controller_instance_id" => self.launch.clone(),
            "state" => "active".to_owned(),
            "started_at" => at.clone(),
        ))?;
        let execution = writing.id::<kinds::WorkflowExecution>()?;
        writing.insert(&set!("workflow_executions";
            "id" => execution.clone(),
            "project_id" => project.clone(),
            "run_id" => run.clone(),
            "workflow_version_id" => last.version.clone(),
            "graph_revision" => 1,
            "state" => "running".to_owned(),
            "created_at" => at.clone(),
        ))?;
        let steps = match self.parameters.get("steps") {
            Some(Json::List(steps)) => {
                let steps = steps
                    .iter()
                    .filter(|step| !super::parameters::is(step, "skipped"));
                steps.cloned().collect()
            }
            _ => Vec::new(),
        };
        let graph = fields! { "steps" => steps, "round" => true, "ships" => true };
        writing.insert(&set!("execution_graph_revisions";
            "project_id" => project.clone(),
            "execution_id" => execution,
            "revision" => 1,
            "graph" => graph.text(),
            "cause" => "materialized".to_owned(),
            "created_at" => at,
        ))?;
        writing.record(&Fact {
            project_id: Some(project),
            aggregate_type: AggregateType::Run,
            aggregate_id: &run,
            revision: 1,
            kind: "run.admitted",
            payload: fields! { "round" => true, "ships" => true, "after" => last.id.as_str() },
            actor_id: &self.actor,
            command_id: None,
        })?;
        touch_card(writing, task)
    }
}

/// What came of a press.
pub(super) enum Pressed {
    /// What waited only brought the base branch in, and went as it is: how far it goes from there.
    Sent(String),
    /// Its run, under way.
    Admitted(Box<Run>),
}

impl Listening {
    pub(super) fn is_at_work(&self, threads: &[String]) -> bool {
        threads.iter().any(|thread| self.going.at_turn(thread))
    }

    /// Admits a Ship, with the task's lock held.
    pub(super) async fn admits(
        &self,
        task_id: &str,
        actor: &str,
        asked: &Asked,
    ) -> Result<Pressed, Failed> {
        let nothing = || Failed::from(refused(ShipRefusal::Nothing));
        let working = || Failed::from(refused(ShipRefusal::Working));
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let Some(found) = task_of(connection, &device, &task)? else {
                return Ok(None);
            };
            let stopped = match &found.last {
                Some(last) => is_stopped(connection, &task, last)?,
                None => false,
            };
            Ok(Some((found, stopped, is_coming(connection, &task)?)))
        });
        let Some((task, stopped, coming)) = read.await? else {
            return Err(ActError::not_found("task", task_id).into());
        };
        if ![TaskState::Open, TaskState::Done]
            .iter()
            .any(|state| state.as_str() == task.state)
        {
            return Err(nothing());
        }
        let Some(last) = task.last.clone() else {
            return Err(nothing());
        };
        let replaces = last.is_under_way() && asked.pressed && stopped;
        if (last.is_under_way() && !replaces) || coming || self.is_at_work(&task.threads) {
            return Err(working());
        }
        if task.unbranched {
            return Err(nothing());
        }
        self.is_here(task_id).await?;
        let at = self.at_press(task_id, &asked.at).await?;
        // A move onto a next branch that a stop kept from the record is taken up first, and a base a history rewrite pruned is
        // found again: what waits, and its push, are read from them. What is in a folder on another branch isn't its change's.
        self.take_up_in(task_id).await?;
        self.bases_found(task_id).await?;
        self.on_its_branches(task_id).await?;
        let unpushed = self.waits_on_open(task_id, None).await? > 0;
        let after = self.unshipped_of(task_id).await?;
        if !task.held && !unpushed && after.is_empty() {
            return Err(nothing());
        }
        let of = (task.project.clone(), task_id.to_owned());
        let route = match &asked.route {
            Some(route) => route.clone(),
            None => {
                let own =
                    self.queries
                        .read_afresh(Lane::Interactive, move |connection, reading| {
                            thread::route_of(connection, reading, (&of.0, &of.1))
                        });
                own.await?.ok_or_else(nothing)?
            }
        };
        let base_only = after.is_empty()
            && asked.change.is_none()
            && asked.queued.is_none()
            && !task.kept_open
            && self.only_base_waits(task_id).await?;
        // To merge, it is a Ship of its own, with no review: its push has its checks run again, which its merge stop waits on. As is
        // one that takes the place of a Ship that couldn't go up, so the one before ends with it.
        let over_waiting = replaces && last.state == RunState::Running.as_str();
        if base_only && route.far != "merge" && !over_waiting {
            self.send_base_only(task_id).await?;
            return Ok(Pressed::Sent(route.far));
        }
        let (groups, left) = self.groups_of(task_id, asked, task.changes > 1).await?;
        let (only, next) = match groups.split_first() {
            None => (None, Vec::new()),
            Some((only, rest)) => {
                let rest = rest.iter().map(|group| group.join(","));
                (Some(only.clone()), rest.collect::<Vec<_>>())
            }
        };
        let plan = plan_of(task.planned.as_deref().unwrap_or(&last.parameters))?;
        let kept = Route {
            review: route.review && !base_only && reviews_before(&plan),
            far: route.far,
        };
        let mut parameters = plan;
        if asked.open_draft {
            parameters.set_before("end", "draft", &[]);
        }
        let after_merge = super::parameters::is(&parameters, "reviewAfterMerge");
        if let Some(Json::List(steps)) = parameters.get_mut("steps") {
            for step in steps {
                let skipped = match step.text_of("key") {
                    Some("implement") => true,
                    Some("review") => after_merge || !kept.review,
                    _ => false,
                };
                if skipped {
                    step.set_before("skipped", true, &[]);
                }
            }
        }
        // Its review reads first, by an agent: with nothing to read, or no one to, it goes up at once.
        if has_review(&parameters) {
            let task = task_id.to_owned();
            let built = self
                .queries
                .read_afresh(Lane::Interactive, move |connection, reading| {
                    built_nothing(connection, reading, &task)
                });
            if !built.await? {
                return Err(ActError::owed("the review before a Ship").into());
            }
        }
        let from = self.review_marks(task_id, only.as_deref()).await?;
        // What each change was at as the person pressed: one that ships after another goes no further than that.
        let shipped: Option<Vec<String>> = only.is_some().then(|| groups.concat());
        let heads = self.ship_heads(task_id, shipped.as_deref()).await?;
        let mut heads = self.up_to_press(task_id, &at, heads).await?;
        for (folder, pressed) in &asked.queued_heads {
            match heads.iter_mut().find(|(one, _)| one == folder) {
                Some((_, head)) => head.clone_from(pressed),
                None => heads.push((folder.clone(), pressed.clone())),
            }
        }
        let (heads, next_heads): (Heads, Heads) = heads
            .into_iter()
            .partition(|(folder, _)| only.as_ref().is_none_or(|only| only.contains(folder)));
        let seen = match &asked.seen {
            Some(seen) => seen.clone(),
            None => self.seen_open(task_id).await?,
        };
        let ships = fields! {
            "from" => texts(&from),
            "openDraft" if asked.open_draft.then_some(true),
            "heads" => texts(&heads),
            "route" => route_json(&kept),
            "only" if only.clone(),
            "next" if only.is_some().then_some(next),
            "nextHeads" if (groups.len() > 1).then(|| texts(&next_heads)),
            "left" if (!left.is_empty()).then_some(left),
            "seen" => texts(&seen),
        };
        parameters.set_before("ships", ships, &[]);
        if self.is_at_work(&task.threads) {
            return Err(working());
        }
        let policy = self.policies.current(&task.project).await?.id;
        let admitting = Admitting {
            device: self.instance.device_id.clone(),
            launch: self.outside.launch_id.clone(),
            actor: actor.to_owned(),
            task: task_id.to_owned(),
            project: task.project,
            policy,
            last,
            replaces,
            parameters,
        };
        self.ledger
            .write(None, move |writing: &Writing<'_>| admitting.admit(writing))
            .await?;
        let task = task_id.to_owned();
        let run = self
            .read(move |connection| current_run(connection, &task))
            .await?;
        run.map(|run| Pressed::Admitted(Box::new(run)))
            .ok_or_else(working)
    }

    /// The commit each open pull request of the task's is at, as the person sees it now, by address.
    pub(super) async fn seen_open(&self, task_id: &str) -> Result<Heads, Failed> {
        let task = task_id.to_owned();
        let seen = self.read(move |connection| seen_of(connection, &task));
        let open = seen.await?.into_iter().filter(Snapshot::is_open);
        let at = |one: Snapshot| Some((one.url().to_owned(), one.head_sha()?.to_owned()));
        Ok(open.filter_map(at).collect())
    }

    /// What ships now and what after it, each the folders of one change; none for a task of one, which ships whole. A change is
    /// its folders of one name, one in each repository it changes: shipped as one, the bottom of a stack first. One named, with
    /// what waits beneath it. Beside them, the folders of those only the person pushes to: left to them, and the rest go.
    async fn groups_of(
        &self,
        task_id: &str,
        asked: &Asked,
        several: bool,
    ) -> Result<(Vec<Vec<String>>, Vec<String>), Failed> {
        if let Some(queued) = &asked.queued {
            let folders = |group: &String| group.split(',').map(str::to_owned).collect();
            return Ok((queued.iter().map(folders).collect(), Vec::new()));
        }
        if !several && asked.change.is_none() {
            return Ok((Vec::new(), Vec::new()));
        }
        let (waiting, left) = self
            .waiting_changes(task_id, asked.change.as_deref())
            .await?;
        if waiting.is_empty() {
            if !left.is_empty() {
                let theirs = self.theirs_of(task_id, Some(&left)).await?;
                let why: Vec<String> = theirs.into_iter().map(|one| one.said).collect();
                if !why.is_empty() {
                    return Err(nothing_went_up(&why));
                }
            }
            return Err(refused(ShipRefusal::Nothing).into());
        }
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for (folder, name) in waiting {
            let name = name.unwrap_or_default();
            match groups.iter_mut().find(|(one, _)| *one == name) {
                Some((_, group)) => group.push(folder),
                None => groups.push((name, vec![folder])),
            }
        }
        Ok((groups.into_iter().map(|(_, group)| group).collect(), left))
    }
}
