//! A thread's goal pursued (`setThreadGoal`, packages/runtime/src/api/threads.ts; `kickGoal`, `cancelGoalRound` and
//! `recoverGoals`, packages/runtime/src/sessions/sessions.ts): a control made of it and said in the thread, its own turn
//! under way stopped, and its lead woken, or started, to work toward it.

use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Writing};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError, content};
use althar_wire::generated::{GoalControl, ThreadGoal, ThreadGoalStatus};

use super::errors::SessionError;
use super::leading::Changing;
use super::running::{Held, Running};
use super::starting::{Asked, Starts};
use super::{Core, Sessions};
use crate::goals::rounds::{end_goal_round, pause_goal};
use crate::goals::words::goal_line;
use crate::goals::{
    Controlled, GoalLead, GoalSetter, control_goal, goal_launch_choice, goal_thread,
    plan_still_to_come, read_goal, runnable_goal,
};
use crate::lead_choice::LeadChoice;

/// A goal with no lead to start on it.
const NO_LEAD: &str = "Choose a lead, then resume the goal.";
/// One whose lead didn't start.
const NOT_STARTED: &str = "The lead could not start. Check its connection and resume the goal.";

/// What someone asks of a thread's goal.
#[derive(Clone, Debug)]
pub struct GoalAsked {
    pub thread_id: String,
    pub control: GoalControl,
    pub by: GoalSetter,
    /// The lead it is to start on.
    pub lead: Option<GoalLead>,
}

fn said_in(project_id: String, thread_id: &str) -> At {
    At {
        project_id,
        thread_id: thread_id.to_owned(),
        session_id: None,
        delivery_id: None,
    }
}

impl From<GoalLead> for LeadChoice {
    fn from(lead: GoalLead) -> Self {
        Self {
            agent_id: lead.agent_id,
            model: lead.model,
            effort: lead.effort,
        }
    }
}

impl Sessions {
    /// Sets, changes, pauses, resumes or clears a thread's goal, saying so in the thread, and has its lead work toward one
    /// that is under way: the goal as it stands after. One no lead can work toward here changes nothing.
    pub async fn control_goal(
        &self,
        cause: Option<Cause>,
        asked: GoalAsked,
    ) -> Result<Option<ThreadGoal>, ActError> {
        let (control, by) = (asked.control.clone(), asked.by);
        let line = move |before: Option<&ThreadGoal>, goal: Option<&ThreadGoal>| {
            goal_line(&control, before, goal, by)
        };
        let (thread_id, choice) = (asked.thread_id.clone(), asked.lead.clone());
        let done = self.control_goal_saying(cause, asked, line).await?;
        self.takes_up_goal(&thread_id, &done, choice);
        Ok(done.goal)
    }

    /// The same, said in the thread in the words `line` has for the goal before and after: what it did. Its lead isn't told to
    /// work toward it yet (`takes_up_goal`).
    pub async fn control_goal_saying(
        &self,
        cause: Option<Cause>,
        asked: GoalAsked,
        line: impl FnOnce(Option<&ThreadGoal>, Option<&ThreadGoal>) -> String + Send + 'static,
    ) -> Result<Controlled, ActError> {
        let core = &self.0;
        let can_run = core.may_run.may_run(&asked.thread_id).await;
        let thread_id = asked.thread_id.clone();
        let done = core.ledger.write(cause, move |writing| {
            let GoalAsked {
                thread_id,
                control,
                by,
                lead,
            } = &asked;
            let done = control_goal(writing, thread_id, control, *by, lead.as_ref())?;
            if !done.changed {
                return Ok(done);
            }
            if is_active(done.goal.as_ref()) {
                can_run?;
            }
            let content = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => line(done.before.as_ref(), done.goal.as_ref()),
            );
            add_item(
                writing,
                &said_in(done.project_id.clone(), thread_id),
                &content,
            )?;
            Ok::<_, ActError>(done)
        });
        let done = done.await?;
        if let Some(turn_id) = done.stopping.as_ref().filter(|_| done.changed) {
            core.cancel_goal_round(&thread_id, turn_id);
        }
        Ok(done)
    }

    /// Has the thread's lead, or `choice`, work toward a goal just set or changed, where it is under way.
    pub fn takes_up_goal(&self, thread_id: &str, done: &Controlled, choice: Option<GoalLead>) {
        let goal = done.goal.as_ref().filter(|_| done.changed);
        if let Some(goal) = goal.filter(|goal| is_active(Some(*goal))) {
            (self.0).kick_goal(thread_id.to_owned(), goal.revision, choice);
        }
    }

    /// Says in a thread how its goal stands (`/goal`).
    pub async fn say_goal(&self, cause: Option<Cause>, thread_id: &str) -> Result<(), ActError> {
        let thread = thread_id.to_owned();
        let said = self.0.ledger.write(cause, move |writing| {
            let read = |connection: &Connection| {
                let task = goal_thread(connection, &thread)?;
                Ok::<_, ActError>((task, read_goal(connection, &thread)?))
            };
            let (Some(task), goal) = writing.read(read)? else {
                return Ok(());
            };
            let title = match &goal {
                None => "Set an objective with /goal.".to_owned(),
                Some(goal) if goal.waiting => "Goal · waiting".to_owned(),
                Some(goal) => format!("Goal · {}", goal.status.as_str()),
            };
            let content = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => title,
                "description" if goal.map(|goal| goal.objective),
            );
            add_item(writing, &said_in(task.project_id, &thread), &content).map(drop)
        });
        said.await
    }

    /// Has the goals an earlier launch left under way worked toward again, but where a run goes on: its steps have their own
    /// recovery.
    pub fn recover_goals(&self) {
        let core = self.0.clone();
        let recovering = async move {
            let active = core.reads.run(Lane::Background, |connection| {
                let active = "SELECT g.thread_id, g.generation FROM thread_goals g JOIN threads t ON t.id = g.thread_id
                    WHERE g.status = 'active'
                      AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state = 'running')";
                let active = rows(connection, active, [], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })?;
                // One the coordinator set on a draft waits for the draft's plan still, as it did when it was set.
                let mut ready = Vec::with_capacity(active.len());
                for goal in active {
                    if !plan_still_to_come(connection, &goal.0)? {
                        ready.push(goal);
                    }
                }
                Ok(ready)
            });
            let active = active.await.unwrap_or_else(|error: ReadError| {
                tracing::warn!(%error, "Could not recover goals");
                Vec::new()
            });
            for (thread_id, revision) in active {
                // One no lead can work toward here stays as it is, for a runtime where one can.
                if let Err(error) = core.may_run.may_run(&thread_id).await {
                    tracing::info!(%error, thread = thread_id, "A goal isn't carried on here");
                    continue;
                }
                core.pursue(&thread_id, revision, None).await;
            }
        };
        (self.0.background).fork("Sessions.recoverGoals", &self.0.closing, recovering);
    }
}

fn is_active(goal: Option<&ThreadGoal>) -> bool {
    goal.is_some_and(|goal| goal.status == ThreadGoalStatus::Active)
}

impl Core {
    /// Has a goal worked toward, behind whoever set it.
    fn kick_goal(self: &Arc<Self>, thread_id: String, revision: i64, lead: Option<GoalLead>) {
        let core = self.clone();
        let kicking = async move { core.pursue(&thread_id, revision, lead).await };
        (self.background).fork("Sessions.kickGoal", &self.closing, kicking);
    }

    /// Has a goal worked toward as it stands at `revision`: by the lead on its thread, or one started for it. One whose lead
    /// can't start is blocked, saying so. A lead on its way out takes nothing up: once it has gone, another does.
    async fn pursue(self: &Arc<Self>, thread_id: &str, revision: i64, lead: Option<GoalLead>) {
        while let Some(going) = self.pursued(thread_id, revision, lead.clone()).await {
            going.ended.wait().await;
        }
    }

    /// The session on its way out that couldn't take the goal up, where one was.
    async fn pursued(
        self: &Arc<Self>,
        thread_id: &str,
        revision: i64,
        lead: Option<GoalLead>,
    ) -> Option<Arc<Running>> {
        let error = match self.pursues(thread_id, revision, lead.clone()).await {
            Ok(going) => return going,
            Err(error) => error,
        };
        let started = matches!(&error, SessionError::Act(ActError::Refused(code)) if **code == ErrorCode::SessionRunning);
        let pursued = async {
            if let Some(running) = self.on(thread_id) {
                return match started {
                    true => self.wakes_for_goal(&running, revision, lead).await,
                    false => Ok(None),
                };
            }
            // Althar closing is no failure: the next launch carries it on.
            if error.is_quit() || self.goal_now(thread_id).await? != Some(revision) {
                return Ok(None);
            }
            // Nor is a stop, which called the start off: it stands paused.
            if error.is_stopped() {
                self.pauses_goal(thread_id).await;
                return Ok(None);
            }
            tracing::warn!(%error, thread = thread_id, "Could not start the goal's lead");
            let ended = self.ends_goal(thread_id, revision, Some(NOT_STARTED));
            ended.await.map(|()| None)
        };
        pursued.await.unwrap_or_else(|error: ActError| {
            tracing::warn!(%error, thread = thread_id, "Could not go on with a goal");
            None
        })
    }

    /// Pauses the goal a thread works toward, as the person stops it. A stop goes on all the same where that can't be kept.
    pub(super) async fn pauses_goal(&self, thread_id: &str) {
        let thread = thread_id.to_owned();
        let paused = move |writing: &Writing<'_>| pause_goal(writing, &thread, None);
        let paused: Result<(), ActError> = self.ledger.write(None, paused).await;
        if let Err(error) = paused {
            tracing::error!(%error, thread = thread_id, "Could not pause the goal of a thread that was stopped");
        }
    }

    async fn pursues(
        self: &Arc<Self>,
        thread_id: &str,
        revision: i64,
        lead: Option<GoalLead>,
    ) -> Result<Option<Arc<Running>>, SessionError> {
        // A stop from here calls its lead's start off.
        let (_call, since) = self.calls.asked(thread_id);
        let thread = thread_id.to_owned();
        let read = move |connection: &Connection| runnable_goal(connection, &thread);
        let goal = self.reads.run(Lane::Interactive, read).await?;
        let Some(goal) = goal.filter(|goal| goal.revision == revision) else {
            return Ok(None);
        };
        if goal.rounds >= goal.round_limit {
            self.ends_goal(thread_id, revision, None).await?;
            return Ok(None);
        }
        if let Some(running) = self.on(thread_id) {
            return Ok(self.wakes_for_goal(&running, revision, lead).await?);
        }
        let starts = |lead: GoalLead| Starts {
            asked: Asked {
                thread_id: thread_id.to_owned(),
                agent_id: lead.agent_id,
                model: lead.model,
                effort: lead.effort,
                account_id: None,
            },
            goal_revision: Some(revision),
            since,
            ..Starts::default()
        };
        if let Some(lead) = lead {
            return self.start(starts(lead)).await.map(|_| None);
        }
        if (self.start_last(thread_id, None, Some(revision), false, since)).await? {
            return Ok(None);
        }
        // One accepted just before Althar stopped may have no session yet.
        let thread = thread_id.to_owned();
        let read = move |connection: &Connection| goal_launch_choice(connection, &thread);
        match self.reads.run(Lane::Interactive, read).await? {
            Some(lead) => drop(self.start(starts(lead)).await?),
            None => self.ends_goal(thread_id, revision, Some(NO_LEAD)).await?,
        }
        Ok(None)
    }

    /// The number of the goal a thread's lead works toward now.
    async fn goal_now(&self, thread_id: &str) -> Result<Option<i64>, ReadError> {
        let thread = thread_id.to_owned();
        let read = move |connection: &Connection| runnable_goal(connection, &thread);
        let goal = self.reads.run(Lane::Interactive, read).await?;
        Ok(goal.map(|goal| goal.revision))
    }

    async fn ends_goal(
        &self,
        thread_id: &str,
        revision: i64,
        why: Option<&'static str>,
    ) -> Result<(), ActError> {
        let thread = thread_id.to_owned();
        let ended = self.ledger.write(None, move |writing| {
            end_goal_round(writing, &thread, revision, why)
        });
        ended.await
    }

    /// Has the lead on a thread look at its goal, led from its next turn as the goal was set to be. One on its way out is
    /// given back: it takes nothing up.
    async fn wakes_for_goal(
        self: &Arc<Self>,
        running: &Arc<Running>,
        revision: i64,
        lead: Option<GoalLead>,
    ) -> Result<Option<Arc<Running>>, ActError> {
        let thread_id = running.thread_id();
        if self.goal_now(thread_id).await? != Some(revision) {
            return Ok(None);
        }
        let leaves = {
            let now = running.now();
            now.stopping || now.leaving
        };
        if leaves {
            return Ok(Some(running.clone()));
        }
        // A turn of the goal's own that waits for a service out of reach is tried again: the person asked for it.
        let held = {
            let now = running.now();
            now.held_turn
                .clone()
                .filter(|_| now.held == Some(Held::Transient))
        };
        if let Some(turn_id) = held {
            let of = turn_id.clone();
            let read = move |connection: &Connection| {
                let of_goal = "SELECT goal_round FROM turn_deliveries WHERE id = ?1";
                first(connection, of_goal, [of], |row| row.get::<_, bool>(0))
            };
            let of_goal = self.reads.run(Lane::Interactive, read).await? == Some(true);
            if of_goal && self.goal_now(thread_id).await? == Some(revision) {
                let mut now = running.now();
                if now.held_turn.as_ref() == Some(&turn_id) {
                    now.held = None;
                }
            }
        }
        // One that broke down in Althar is tried again too.
        running.now().broke_on = None;
        let picks = |lead: &GoalLead| {
            lead.agent_id != running.agent.id || lead.model.is_some() || lead.effort.is_some()
        };
        if let Some(lead) = lead.filter(picks) {
            let lead = LeadChoice::from(lead);
            let how = Changing {
                choice: Some(lead.clone()),
                goal: Some(revision),
                ..Changing::default()
            };
            self.change_lead(running, Some(lead), how).await?;
        }
        running.wake.offer(());
        Ok(None)
    }

    /// Stops the goal's own turn on a thread, once its agent has it: a goal changed, paused or cleared asks for it no more.
    fn cancel_goal_round(self: &Arc<Self>, thread_id: &str, turn_id: &str) {
        let Some(running) = self.on(thread_id) else {
            return;
        };
        if let Some(stopping) = running.goal_turn_to_stop(turn_id) {
            self.cancel_beside(&running, stopping);
        }
    }
}
