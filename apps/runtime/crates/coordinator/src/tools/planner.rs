//! What the tools that make and plan tasks stand on, and what they share: the project's task an agent names, the task a
//! lead calls from, and what it may start from it (ADR-097).

use std::sync::{Arc, OnceLock};

use althar_domain::AggregateType;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_record::json::Json as Kept;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, sql};
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;
use althar_rt_place::connections::fetches::Fetches;
use althar_rt_place::launches::Launches;
use althar_rt_place::projects::tasks::{CreatedTask, Tasks};
use althar_rt_place::setups::Setups;
use althar_rt_place::workers::back::WorkBack;
use althar_rt_place::worktrees::local::Local;
use althar_rt_read::Queries;
use althar_rt_read::thread::end_of;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_store::cards::{touch_card, touch_task};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};
use althar_rt_workers::execution::Execution;
use althar_rt_workflow::automations::running::Automations;
use althar_rt_workflow::busy::Busy;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::plans::Plans;
use althar_rt_workflow::reviews::after_merge::MergeReviews;
use althar_rt_workflow::reviews::of_others::Reviews;
use althar_rt_workflow::runs::Runs;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Fault};
use althar_wire::generated::WorksIn;

use super::Parts;
use super::app::App;
use super::computer::Holding;
use super::goals::GoalsAsked;
use super::whereabouts::Placing;
use crate::canvases::look::Draws;
use crate::canvases::saves::CanvasSaves;
use crate::drafting::Drafting;
use crate::helpers::Helpers;
pub(super) use crate::moving::Named;
use crate::moving::{Moves, task_of};
use crate::picks::Picks;
use crate::saying::Coordinator;
use crate::settings::Settings;

/// How many tasks a lead may start: in one turn, and from its task in all.
const IN_A_TURN: i64 = 3;
const IN_ALL: i64 = 10;

/// What they stand on, made once the runtime has all of it. Cloning it shares it.
#[derive(Clone)]
pub struct Planner {
    pub parts: Parts,
    pub queries: Queries,
    pub tasks: Arc<Tasks>,
    pub local: Arc<Local>,
    pub plans: Plans,
    /// What starts work by itself, told of each change.
    pub automations: Automations,
    pub busy: Busy,
    pub sessions: Sessions,
    pub coordinator: Coordinator,
    pub drafting: Drafting,
    pub picks: Picks,
    pub runs: Runs,
    /// The reviews of its tasks' merges, in the tasks themselves.
    pub merge_reviews: MergeReviews,
    /// The reviews of others' pull requests.
    pub reviews: Reviews,
    pub goals: GoalsAsked,
    /// The agents a lead starts beside it.
    pub helpers: Helpers,
    /// A task is planned one call at a time, from looking for the plan this call already made to making one: a call repeated
    /// while its first is still being handled (the connection dropped, the agent asked again) waits, then finds that plan. So
    /// it is drafted, by the command that makes it.
    pub planning: Arc<KeyedLock>,
    /// What is done to a task as a whole, and the runtime's words for what of a change didn't go.
    pub moves: Moves,
    /// The settings, as an agent reads and changes them.
    pub settings: Settings,
    /// The setups of the folders work is done in, what runs in them, and what is fetched for them.
    pub setups: Setups,
    pub launches: Launches,
    pub fetches: Fetches,
    /// Tasks' work on their workers, and what is brought to it there.
    pub work_back: WorkBack,
    /// The workspace's workers, as an agent names them, and the task folders they have open, for a canvas's files to go into.
    pub workers: Execution,
    /// The app, where one hosts the runtime, for pages and this computer's apps, and the turns that hold those.
    pub app: Option<Arc<dyn App>>,
    pub computer: Holding,
    /// The canvases saved in repositories, told of each version published.
    pub saves: CanvasSaves,
    /// The app's window for screenshots.
    pub draws: Option<Arc<dyn Draws>>,
    pub says_change: fn(Failed) -> Fault,
    /// A lead's discard of its own task waits for its turn to end.
    pub background: Background,
    pub scope: Arc<Scope>,
}

/// The planner, once there is one: the tools are served before all it stands on is made. Cloning it shares it.
#[derive(Clone, Default)]
pub struct Planning(Arc<OnceLock<Planner>>);

impl Planning {
    /// The runtime has all of it.
    pub fn is(&self, planner: Planner) {
        // The runtime makes one; a second would change nothing.
        let _ = self.0.set(planner);
    }

    /// It, for a call.
    pub(super) fn get(&self) -> Result<Planner, Failure> {
        let starting = || Failure::Refused("Althar is still starting. Call it again.".to_owned());
        self.0.get().cloned().ok_or_else(starting)
    }
}

/// What only an app does, where there is one: refused at once, in these words, where there is none to ask.
pub(super) fn there<'a, T: ?Sized>(app: &'a Option<Arc<T>>, none: &str) -> Result<&'a T, Failure> {
    let refused = || Failure::Refused(none.to_owned());
    app.as_deref().ok_or_else(refused)
}

/// How many tasks a task's lead started: in all, and in a turn.
fn started(
    connection: &Connection,
    parent: &str,
    turn_id: Option<&str>,
) -> Result<(i64, i64), ReadError> {
    let count = "SELECT count(*),
        count(*) FILTER (WHERE created_at >= coalesce((SELECT requested_at FROM turn_deliveries WHERE id = ?2), '9999'))
      FROM tasks WHERE parent_task_id = ?1";
    let counted = first(
        connection,
        count,
        (parent, turn_id.unwrap_or_default()),
        |row| Ok((row.get(0)?, row.get(1)?)),
    );
    Ok(counted?.unwrap_or_default())
}

/// The task a lead works on, where a lead calls; none for the coordinator.
pub(super) fn parent_of(access: &Access) -> Option<&str> {
    let task_id = access.task_id.as_deref();
    task_id.filter(|_| access.role == Role::Lead)
}

/// The turn a call is made in.
pub(super) fn turn_of(access: &Access) -> Option<&str> {
    access.turn.as_ref()?.id.as_deref()
}

/// What was given by a name, where it is words.
pub(super) fn text<'a>(given: &'a Json, name: &str) -> Option<&'a str> {
    given.field(name).and_then(Json::text)
}

/// Why a task a lead starts isn't made.
pub(super) enum NotStarted {
    /// It started as many as it may, in the tool's words.
    Refused(String),
    Act(ActError),
}

impl<E: Into<ActError>> From<E> for NotStarted {
    fn from(error: E) -> Self {
        Self::Act(error.into())
    }
}

/// A task a lead starts, as its thread names it.
pub(super) struct Child<'a> {
    pub task_id: &'a str,
    pub slug: &'a str,
    pub thread_id: &'a str,
}

impl<'a> From<&'a CreatedTask> for Child<'a> {
    fn from(task: &'a CreatedTask) -> Self {
        Self {
            task_id: &task.task_id,
            slug: &task.slug,
            thread_id: &task.thread_id,
        }
    }
}

/// A lead may start only so many tasks: in one turn, and from its task in all, so a lead gone wrong can't fill the board.
/// Within them, each goes through the plan's countdown, so the person can hold it.
fn fans_out(all: i64, now: i64) -> Result<(), NotStarted> {
    if all >= IN_ALL {
        return Err(NotStarted::Refused(format!(
            "This task has started {all} tasks, as many as a lead may. Say in your report what else you would start, and the person or the coordinator starts it."
        )));
    }
    if now >= IN_A_TURN {
        return Err(NotStarted::Refused(format!(
            "You started {now} tasks in this turn, as many as a lead may in one. Tell the person what else you would start; they can ask you again."
        )));
    }
    Ok(())
}

impl Planner {
    pub(super) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, Failure> {
        self.parts.read(read).await
    }

    pub(super) async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, Failure> {
        let written = self.parts.ledger.write(None, write).await;
        written.map_err(|error| self.failed(error))
    }

    pub(super) fn failed(&self, error: impl Into<ActError>) -> Failure {
        self.parts.says.failed(error)
    }

    /// An error's own words, as a card says them.
    pub(super) fn words_of(&self, error: ActError) -> String {
        let fault = (self.parts.says.0)(error);
        fault.words.or(fault.message).unwrap_or_default()
    }

    /// A command of the coordinator's, a new one each call.
    pub(super) async fn command(
        &self,
        command_type: &'static str,
        payload: Kept,
    ) -> Result<Envelope, Failure> {
        let id = self.parts.ledger.making().id_as("cmd");
        Ok(Envelope {
            command_id: id.map_err(|error| self.failed(error))?,
            command_type,
            actor_id: self.parts.instance.coordinator_id.clone(),
            on_behalf_of: None,
            device_id: self.parts.instance.device_id.clone(),
            aggregate_id: None,
            payload,
        })
    }

    /// A task of this project, by its id or its slug.
    pub(super) async fn task_of(&self, access: &Access, reference: &str) -> Result<Named, Failure> {
        let (project, named) = (access.project_id.clone(), reference.to_owned());
        let task = self.read(move |connection| task_of(connection, &project, &named));
        task.await?.ok_or_else(|| {
            Failure::Refused(format!(
                "This project has no task {reference}. list_tasks shows them."
            ))
        })
    }

    /// What a lead starts, counted and made its own in the transaction that makes it: asked for side by side, no more are made
    /// than it may start. The task records the lead's task as its parent, its card says "started by" it, and the lead's thread
    /// has a line linking to it. Nothing where the coordinator makes it.
    pub(super) fn starts(
        access: &Access,
        title: &str,
    ) -> impl FnOnce(&Writing<'_>, Child<'_>) -> Result<(), NotStarted> + Send + use<> {
        let parent = parent_of(access).map(str::to_owned);
        let (turn, title) = (turn_of(access).map(str::to_owned), title.to_owned());
        let (project_id, thread_id) = (access.project_id.clone(), access.thread_id.clone());
        move |writing, child| {
            let Some(parent) = parent else {
                return Ok(());
            };
            let (all, now) = writing.read(|connection| {
                started(connection, &parent, turn.as_deref()).map_err(NotStarted::from)
            })?;
            fans_out(all, now)?;
            writing.run(
                sql!(
                    "UPDATE tasks SET parent_task_id = ?1 WHERE id = ?2 AND parent_task_id IS NULL"
                ),
                [parent.as_str(), child.task_id],
            )?;
            let notice = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Started “{title}”"),
                "description" => None::<String>,
                "task" => fields! {
                    "taskId" => child.task_id,
                    "slug" => child.slug,
                    "title" => title.as_str(),
                    "threadId" => child.thread_id,
                },
            );
            add_item(writing, &At::of(&project_id, &thread_id), &notice)?;
            touch_card(writing, child.task_id)?;
            // The lead's own thread moved too: its snapshot names each task it started, which a window on it reads again.
            Ok(touch_task(writing, &parent)?)
        }
    }

    /// How a task's work ends by the project's setting, as it stands.
    pub(super) async fn end_for(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Option<String>, Failure> {
        let (project, task) = (project_id.to_owned(), task_id.to_owned());
        (self.moves.changes).look_at_remotes(RemotesOf::Task(task.clone()));
        let read = self
            .queries
            .read_cards(Lane::Background, move |connection, reading| {
                end_of(connection, reading, (&project, &task))
            });
        read.await.map_err(|error| self.failed(error))
    }

    /// Whether a task planned works Local (ADR-091), as said (`asked`), else as the project's default has it.
    pub(super) async fn works_local(
        &self,
        project_id: &str,
        asked: Option<&str>,
    ) -> Result<bool, Failure> {
        if let Some(asked) = asked {
            return Ok(asked == "local");
        }
        let policy = self.parts.policies.current(project_id).await;
        let policy = policy.map_err(|error| self.failed(error))?;
        Ok(policy.rules.works_in() == WorksIn::Checkout)
    }

    /// The task that works in the person's checkout now, which one planned Local waits for: its title.
    pub(super) async fn taken_by(&self, task_id: &str) -> Result<Option<String>, Failure> {
        let taken = self.local.local_taken_for(task_id).await;
        let taken = taken.map_err(|error| self.failed(error))?;
        Ok(taken.map(|spot| spot.title))
    }

    /// What keeps a plan just placed from starting there, where something does, in its card's words.
    pub(super) async fn placed_problem(
        &self,
        plan_id: &str,
        placing: Option<&Placing>,
    ) -> Result<Option<String>, Failure> {
        if placing.is_none_or(|placing| placing.runs_on.is_none()) {
            return Ok(None);
        }
        let problem = self.plans.problem(plan_id).await;
        let problem = problem.map_err(|error| self.failed(error))?;
        Ok(problem.map(|problem| self.words_of(problem)))
    }

    /// Where a task drafted with runs_on runs, kept with the task as a fact of its own, so it holds through a restart: its
    /// first plan is placed there, unless propose_plan says another. A plan after it keeps where the one it replaces was
    /// placed, which the person may have changed on its card since.
    pub(super) async fn place_draft(
        &self,
        project_id: &str,
        task_id: &str,
        placing: &Placing,
    ) -> Result<(), Failure> {
        let (project, task, placing) = (project_id.to_owned(), task_id.to_owned(), placing.clone());
        let by = self.parts.instance.coordinator_id.clone();
        let placed = self.write(move |writing| {
            let revision = writing.read(|connection| {
                let revision = "SELECT revision FROM tasks WHERE id = ?1";
                first(connection, revision, [&task], |row| row.get(0)).map_err(ActError::from)
            })?;
            writing.record(&Fact {
                project_id: Some(&project),
                aggregate_type: AggregateType::Task,
                aggregate_id: &task,
                revision: revision.unwrap_or(1),
                kind: "task.draft_placed",
                payload: fields! { "runsOn" => placing.runs_on, "name" => placing.name },
                actor_id: &by,
                command_id: None,
            })?;
            Ok(())
        });
        placed.await
    }

    /// Where the task was drafted to run, before its first plan.
    pub(super) async fn draft_placing(&self, task_id: &str) -> Result<Option<Placing>, Failure> {
        let task = task_id.to_owned();
        let placed = self.read(move |connection| {
            let placed = "SELECT json_extract(e.payload, '$.runsOn'), json_extract(e.payload, '$.name') FROM record_events e
              WHERE e.aggregate_type = 'task' AND e.aggregate_id = ?1 AND e.type = 'task.draft_placed'
                AND NOT EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = ?1)
              ORDER BY e.sequence DESC LIMIT 1";
            first(connection, placed, [&task], |row| {
                let name: Option<String> = row.get(1)?;
                Ok(Placing {
                    runs_on: row.get(0)?,
                    name: name.unwrap_or_else(|| Placing::workspace().name),
                })
            })
        });
        placed.await
    }
}
