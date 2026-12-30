//! `set_goal`: a goal set on a task, where the message of this turn it names asked for one (`setGoalTool`,
//! packages/runtime/src/coordinator/coordinator.ts). It is the person's, or a socket's, which it is kept as set by, as one a
//! socket sets on the task is: no agent sets one on its own. On a task already at work its lead takes it up now; on one whose
//! plan hasn't started, it waits for the plan, so the countdown and a hold still stand, and the lead takes it up from its first
//! turn. Said in the task's thread, as Althar's line, as one set there is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use althar_kit::js;
use althar_rt_sessions::goals::rounds::{AskingTurn, goal_asked_in};
use althar_rt_sessions::goals::{GOAL_ROUNDS, GoalSetter, plan_still_to_come};
use althar_rt_sessions::sessions::pursuing::GoalAsked;
use althar_rt_store::ActError;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use althar_wire::generated::{GoalControl, GoalControlSet, ThreadGoal};

use super::planner::{Planner, Planning, text, turn_of};

/// The live turn of a session, and the thread each message of it set a goal on.
#[derive(Default)]
struct OfTurn {
    turn_id: String,
    threads: HashMap<String, String>,
}

/// The task each message of a session's live turn set a goal on: a message asks for one goal, set again on that task as often as
/// it says, never on another. Only the live turn's are kept, by its session.
#[derive(Clone, Default)]
pub struct GoalsAsked(Arc<Mutex<HashMap<String, OfTurn>>>);

impl GoalsAsked {
    /// Whether a message set a goal on a thread other than this one.
    fn on_another(&self, (session, turn): (&str, &str), message: &str, thread: &str) -> bool {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let live = all.get(session).filter(|live| live.turn_id == turn);
        let earlier = live.and_then(|live| live.threads.get(message));
        earlier.is_some_and(|earlier| earlier != thread)
    }

    fn asked(&self, (session, turn): (&str, &str), message: &str, thread: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let live = all.entry(session.to_owned()).or_default();
        if live.turn_id != turn {
            *live = OfTurn {
                turn_id: turn.to_owned(),
                ..OfTurn::default()
            };
        }
        live.threads.insert(message.to_owned(), thread.to_owned());
    }
}

/// The turn a goal is asked for in.
fn asking(access: &Access) -> AskingTurn {
    let turn = access.turn.clone().unwrap_or_default();
    AskingTurn {
        reviewer: access.role == Role::Reviewer,
        turn_id: turn.id,
        by_person: turn.by_person,
        messages: turn.messages,
        socket_messages: turn.socket_messages,
    }
}

impl Planner {
    async fn sets_goal(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        // One at a time in a session, so two calls side by side never set the goal one message asks for on two tasks.
        let (planning, session) = (self.planning.clone(), access.session_id.clone());
        let setting = planning.with_lock(&session, self.sets_one(&access, &given));
        setting.await.map(Answer::Text)
    }

    async fn sets_one(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let message = text(given, "message").unwrap_or_default();
        let (turn, named) = (asking(access), message.to_owned());
        let setter = self.read(move |connection| goal_asked_in(connection, &turn, &named));
        let (Some(setter), Some(turn_id)) = (setter.await?, turn_of(access)) else {
            return Err(Failure::Refused(
                "A goal is set where a message in this turn asks for one: name it by its id from read_turn, one of messages or socketMessages.".to_owned(),
            ));
        };
        let task = self
            .task_of(access, text(given, "task").unwrap_or_default())
            .await?;
        let live = (access.session_id.as_str(), turn_id);
        if self.goals.on_another(live, message, &task.thread_id) {
            return Err(Failure::Refused(
                "That message set a goal on another task already: a message asks for one goal. Ask which task it is for.".to_owned(),
            ));
        }
        let objective = text(given, "objective").unwrap_or_default().to_owned();
        let asked = GoalAsked {
            thread_id: task.thread_id.clone(),
            control: GoalControl::Set(GoalControlSet {
                objective: objective.clone(),
                ..GoalControlSet::default()
            }),
            by: setter,
            lead: None,
        };
        let by = match access.role {
            Role::Coordinator => "The coordinator",
            _ => "A lead",
        };
        // Asked for from another connection, a socket's, the thread says so, as of one a socket sets on the task itself.
        let asked_as = match setter {
            GoalSetter::Socket => "as asked from another connection",
            _ => "as you asked",
        };
        let line = move |before: Option<&ThreadGoal>, goal: Option<&ThreadGoal>| {
            let did = before.map_or("set", |_| "replaced");
            let toward = goal.map_or(js::trim(&objective), |goal| goal.objective.as_str());
            format!("{by} {did} the goal, {asked_as}: {toward}")
        };
        let set = self.sessions.control_goal_saying(None, asked, line).await;
        let set = set.map_err(|error| match &error {
            ActError::Called { .. } => Failure::Refused(self.words_of(error)),
            _ => self.failed(error),
        })?;
        self.goals.asked(live, message, &task.thread_id);
        let slug = &task.slug;
        if !set.changed {
            return Ok(format!("{slug} already works toward that goal."));
        }
        let turns = set
            .goal
            .as_ref()
            .map_or(GOAL_ROUNDS, |goal| goal.round_limit);
        // One waiting for its plan, or set on a draft before its plan is made, is the plan's lead's to take up, from its first
        // turn: nothing starts a lead for it here.
        let thread = task.thread_id.clone();
        let drafted = self.read(move |connection| plan_still_to_come(connection, &thread));
        let waits = set.goal.as_ref().is_some_and(|goal| goal.waiting) || drafted.await?;
        if !waits {
            self.sessions.takes_up_goal(&task.thread_id, &set, None);
        }
        Ok(match waits {
            true => format!(
                "Set the goal on {slug}: it waits for its plan to start, and its lead works toward it from then, up to {turns} turns. Say so in a sentence."
            ),
            false => format!(
                "Set the goal on {slug}: its lead works toward it now, up to {turns} turns. Say so in a sentence."
            ),
        })
    }
}

/// `set_goal`.
pub(super) async fn set_goal(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.sets_goal(call).await
}
