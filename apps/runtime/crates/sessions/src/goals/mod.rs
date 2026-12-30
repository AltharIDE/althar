//! A thread's goal: what its lead works toward by itself, turn after turn, until it is met, blocked or out of turns
//! (packages/runtime/src/sessions/threadGoals.ts, and the transition the window makes too,
//! packages/contracts/src/messages/goals.ts).

pub mod command;
pub mod rounds;
pub mod words;

use althar_kit::errors::{ErrorCode, GoalRefusedWhy};
use althar_kit::js::{length, trim};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::{GoalControl, ThreadGoal, ThreadGoalSetBy, ThreadGoalStatus};

/// How long an objective, or a report of one, may be.
pub const GOAL_LENGTH: usize = 4_000;
/// How many turns of its own a goal has before it stops for the person.
pub const GOAL_ROUNDS: i64 = 12;

/// The lead a goal is to start, where none has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalLead {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// Who said a goal's objective: the person, from their own window or a device paired to give their word, or a client on
/// the socket, which gives none of it. A socket's goal drives the lead as its messages do: its turns are Althar's, as every
/// goal's own turns are, and its lead isn't told the person set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalSetter {
    Window,
    PairedDevice,
    Socket,
}

impl GoalSetter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::PairedDevice => "paired_device",
            Self::Socket => "socket",
        }
    }

    fn named(word: &str) -> Option<Self> {
        let all = [Self::Window, Self::PairedDevice, Self::Socket];
        all.into_iter().find(|setter| setter.as_str() == word)
    }
}

/// A goal as its row has it: none of `goal` once it is cleared.
struct GoalRow {
    revision: i64,
    round_limit: i64,
    goal: Option<ThreadGoal>,
    lead: Option<GoalLead>,
    set_by: Option<String>,
    /// Nothing else holds the thread's lead now.
    available: bool,
}

const GOAL: &str = "
  SELECT g.generation, g.objective, g.status, g.rounds, g.round_limit, g.launch_agent, g.launch_model, g.launch_effort,
    g.progress, g.detail, g.set_by,
    (k.state IN ('draft', 'open') AND k.kept_at IS NULL AND p.archived_at IS NULL
      -- A plan not started yet, counting down or held: the goal waits for it, and its lead takes it up once it starts.
      AND NOT EXISTS (SELECT 1 FROM task_plans tp WHERE tp.task_id = k.id AND tp.state = 'proposed')
      AND NOT EXISTS (SELECT 1 FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open')
      AND NOT EXISTS (SELECT 1 FROM helpers h WHERE h.task_id = k.id AND h.state = 'working')
      AND NOT EXISTS (
        SELECT 1 FROM runs r JOIN workflow_executions e ON e.run_id = r.id
        JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
        WHERE r.task_id = k.id AND r.state = 'running' AND a.state IN ('admitted', 'running', 'held', 'waiting_attention')
          AND (a.state IN ('held', 'waiting_attention') OR n.node_key NOT IN ('implement', 'settle')))
      AND NOT EXISTS (
        SELECT 1 FROM runs r WHERE r.id = (
          SELECT latest.id FROM runs latest WHERE latest.task_id = k.id ORDER BY latest.created_at DESC, latest.rowid DESC LIMIT 1
        ) AND r.state = 'suspended')
    ) AS available
  FROM thread_goals g JOIN threads t ON t.id = g.thread_id
  JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = k.project_id
  WHERE g.thread_id = ?1";

fn status_of(word: &str) -> Option<ThreadGoalStatus> {
    let mut all = ThreadGoalStatus::ALL.iter().copied();
    all.find(|status| status.as_str() == word)
}

fn goal_row(connection: &Connection, thread_id: &str) -> Result<Option<GoalRow>, ReadError> {
    first(connection, GOAL, [thread_id], |row| {
        let status = status_of(&row.get::<_, String>(2)?);
        let set_by: Option<String> = row.get(10)?;
        let available = row.get::<_, Option<bool>>(11)?.unwrap_or(false);
        let agent_id: Option<String> = row.get(5)?;
        let (model, effort) = (row.get(6)?, row.get(7)?);
        let lead = agent_id.map(|agent_id| GoalLead {
            agent_id,
            model,
            effort,
        });
        let revision = row.get(0)?;
        let round_limit = row.get(4)?;
        // A socket's is another connection's, which gives none of the person's word; the window's, a paired device's, and
        // one set before who was kept, the person's.
        let by = if set_by.as_deref() == Some(GoalSetter::Socket.as_str()) {
            ThreadGoalSetBy::AnotherConnection
        } else {
            ThreadGoalSetBy::Person
        };
        let goal = match status {
            None => None,
            Some(status) => Some(ThreadGoal {
                revision,
                objective: row.get(1)?,
                status,
                rounds: row.get(3)?,
                round_limit,
                progress: row.get(8)?,
                detail: row.get(9)?,
                waiting: status == ThreadGoalStatus::Active && !available,
                set_by: Some(by),
                extra: Default::default(),
            }),
        };
        Ok(GoalRow {
            revision,
            round_limit,
            goal,
            lead,
            set_by,
            available,
        })
    })
}

/// Whether the thread's task is a draft whose plan is still to come, with no lead started on it nor chosen for its goal.
pub fn plan_still_to_come(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let draft = "SELECT 1 FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1 AND k.state = 'draft'
        AND NOT EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state IN ('proposed', 'accepted'))
        AND NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id)
        AND NOT EXISTS (SELECT 1 FROM thread_goals g WHERE g.thread_id = t.id AND g.launch_agent IS NOT NULL)";
    Ok(first(connection, draft, [thread_id], |_| Ok(()))?.is_some())
}

/// A thread's goal as its clients read it.
pub fn read_goal(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<ThreadGoal>, ReadError> {
    Ok(goal_row(connection, thread_id)?.and_then(|row| row.goal))
}

/// A goal its lead works toward now.
pub fn runnable_goal(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<ThreadGoal>, ReadError> {
    let row = goal_row(connection, thread_id)?.filter(|row| row.available);
    let goal = row.and_then(|row| row.goal);
    Ok(goal.filter(|goal| goal.status == ThreadGoalStatus::Active))
}

/// The lead a goal was set with: one accepted just before shutdown may have no session yet.
pub fn goal_launch_choice(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<GoalLead>, ReadError> {
    Ok(goal_row(connection, thread_id)?.and_then(|row| row.lead))
}

/// The task a goal's thread is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalTask {
    pub id: String,
    pub project_id: String,
    pub state: String,
}

/// The task of a thread that can have a goal: a task's own, in a project that is still there.
pub fn goal_thread(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<GoalTask>, ReadError> {
    first(
        connection,
        "SELECT k.id, k.project_id, k.state
        FROM threads t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = k.project_id
        WHERE t.id = ?1 AND t.kind = 'task' AND p.archived_at IS NULL",
        [thread_id],
        |row| {
            Ok(GoalTask {
                id: row.get(0)?,
                project_id: row.get(1)?,
                state: row.get(2)?,
            })
        },
    )
}

/// What a control makes of a goal: the one after, none where it is cleared.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// It stays as it is.
    Same,
    To(Option<ThreadGoal>),
}

/// The transition the runtime makes and the window's controls show at once (`nextGoal`). Who set it is the store's to say.
pub fn next_goal(current: Option<&ThreadGoal>, control: &GoalControl) -> Next {
    let changed = |change: &dyn Fn(&mut ThreadGoal)| match current {
        None => Next::Same,
        Some(current) => {
            let mut next = current.clone();
            next.revision += 1;
            next.detail = None;
            next.waiting = false;
            change(&mut next);
            Next::To(Some(next))
        }
    };
    let status = current.map(|goal| goal.status);
    match control {
        GoalControl::Clear(_) if current.is_none() => Next::Same,
        GoalControl::Clear(_) => Next::To(None),
        GoalControl::Set(set) => Next::To(Some(ThreadGoal {
            revision: current.map_or(0, |goal| goal.revision) + 1,
            objective: trim(&set.objective).to_owned(),
            status: ThreadGoalStatus::Active,
            rounds: 0,
            round_limit: GOAL_ROUNDS,
            progress: None,
            detail: None,
            waiting: false,
            set_by: None,
            extra: Default::default(),
        })),
        GoalControl::Edit(edit) => {
            let objective = trim(&edit.objective);
            if current.is_some_and(|goal| goal.objective == objective) {
                return Next::Same;
            }
            changed(&|goal| {
                objective.clone_into(&mut goal.objective);
                if goal.status != ThreadGoalStatus::Active {
                    goal.status = ThreadGoalStatus::Paused;
                }
                goal.rounds = 0;
                goal.progress = None;
            })
        }
        GoalControl::Pause(_) if status != Some(ThreadGoalStatus::Active) => Next::Same,
        GoalControl::Pause(_) => changed(&|goal| goal.status = ThreadGoalStatus::Paused),
        GoalControl::Resume(_) => match status {
            None | Some(ThreadGoalStatus::Active | ThreadGoalStatus::Complete) => Next::Same,
            Some(_) => changed(&|goal| {
                goal.status = ThreadGoalStatus::Active;
                if goal.rounds >= goal.round_limit {
                    goal.rounds = 0;
                }
            }),
        },
    }
}

/// What a control did.
#[derive(Clone, Debug, PartialEq)]
pub struct Controlled {
    pub goal: Option<ThreadGoal>,
    pub before: Option<ThreadGoal>,
    pub changed: bool,
    pub task_id: String,
    pub project_id: String,
    /// The goal's own turn under way, which whoever changed it stops.
    pub stopping: Option<String>,
}

/// A goal refused, as every client reads why.
pub fn goal_refused(why: GoalRefusedWhy) -> ActError {
    ActError::Called {
        reason: "Invalid",
        code: Box::new(ErrorCode::GoalRefused { why }),
    }
}

/// Sets, changes, pauses, resumes or clears a thread's goal, `by` whom. It is kept as set by who set or changed its
/// objective, and by a socket after anything a socket does to it: a goal the person paused, or one out of turns, that a
/// socket resumes goes on as the socket's, never as theirs. The person's own pause, resume or clear leaves it as it was.
pub fn control_goal(
    writing: &Writing<'_>,
    thread_id: &str,
    control: &GoalControl,
    by: GoalSetter,
    lead: Option<&GoalLead>,
) -> Result<Controlled, ActError> {
    let task =
        writing.read(|connection| goal_thread(connection, thread_id).map_err(ActError::from));
    let Some(task) = task? else {
        return Err(goal_refused(GoalRefusedWhy::NotTask));
    };
    let row = writing.read(|connection| goal_row(connection, thread_id).map_err(ActError::from))?;
    let current = row.as_ref().and_then(|row| row.goal.clone());
    let objective = match control {
        GoalControl::Set(set) => Some(&set.objective),
        GoalControl::Edit(edit) => Some(&edit.objective),
        _ => None,
    };
    if objective.is_some_and(|said| !(1..=GOAL_LENGTH).contains(&length(trim(said)))) {
        return Err(goal_refused(GoalRefusedWhy::Length));
    }
    let Next::To(next) = next_goal(current.as_ref(), control) else {
        return Ok(Controlled {
            goal: current.clone(),
            before: current,
            changed: false,
            task_id: task.id,
            project_id: task.project_id,
            stopping: None,
        });
    };
    let stopping = writing.read(|connection| {
        rounds::goal_round_in_progress(connection, thread_id).map_err(ActError::from)
    })?;
    let active = (next.as_ref()).is_some_and(|goal| goal.status == ThreadGoalStatus::Active);
    if active && matches!(task.state.as_str(), "abandoned" | "done") {
        return Err(goal_refused(GoalRefusedWhy::Closed));
    }
    let launch = lead.or(row.as_ref().and_then(|row| row.lead.as_ref()));
    let launch = launch.filter(|_| next.is_some());
    let kept_by = row.as_ref().and_then(|row| row.set_by.as_deref());
    let set_by = if objective.is_some() || by == GoalSetter::Socket {
        Some(by.as_str())
    } else {
        kept_by
    };
    let round_limit = next.as_ref().map(|goal| goal.round_limit);
    let next = next.as_ref();
    writing.run(
        sql!("INSERT INTO thread_goals (thread_id, generation, objective, status, rounds, round_limit, launch_agent, launch_model, launch_effort, progress, detail, set_by)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
          ON CONFLICT(thread_id) DO UPDATE SET generation = excluded.generation, objective = excluded.objective,
            status = excluded.status, rounds = excluded.rounds, round_limit = excluded.round_limit,
            launch_agent = excluded.launch_agent, launch_model = excluded.launch_model, launch_effort = excluded.launch_effort,
            progress = excluded.progress, detail = excluded.detail, set_by = excluded.set_by"),
        (
            thread_id,
            row.as_ref().map_or(0, |row| row.revision) + 1,
            next.map_or("", |goal| goal.objective.as_str()),
            next.map_or("cleared", |goal| goal.status.as_str()),
            next.map_or(0, |goal| goal.rounds),
            round_limit.or(row.as_ref().map(|row| row.round_limit)).unwrap_or(1),
            launch.map(|lead| lead.agent_id.as_str()),
            launch.and_then(|lead| lead.model.as_deref()),
            launch.and_then(|lead| lead.effort.as_deref()),
            next.and_then(|goal| goal.progress.as_deref()),
            next.and_then(|goal| goal.detail.as_deref()),
            set_by,
        ),
    )?;
    touch_task(writing, &task.id)?;
    let goal =
        writing.read(|connection| read_goal(connection, thread_id).map_err(ActError::from))?;
    Ok(Controlled {
        goal,
        before: current,
        changed: true,
        task_id: task.id,
        project_id: task.project_id,
        stopping,
    })
}
