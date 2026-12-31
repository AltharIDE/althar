//! Stopping, holding, restarting and settling a task, and answering the step of it that needs the person.

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, fields};
use althar_rt_read::standing::built_nothing;
use althar_rt_read::thread::course::Course;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workflow::changes::lead_stopped::{Stopped, StoppedOf};
use althar_rt_workflow::changes::ship::recovery::StuckAnswer;
use althar_rt_workflow::course::Done;
use althar_rt_workflow::plans::On;
use althar_rt_workflow::runs::admission::Begun;
use althar_rt_workflow::runs::answering::{Answering, StuckSaid};
use althar_rt_workflow::runs::carrying::StepAnswer;
use althar_rt_workflow::tasks;

use super::words::plan_moved;
use super::{Given, Kind, Moves, Named, NotMoved, Outcome, TaskMove, stuck_of};

/// What a move of the whole task is recorded with.
fn of_task(task: &Named) -> Json {
    fields! { "taskId" => task.id.as_str() }
}

/// The task's plan waiting to start, by its id and its revision.
type Waiting = Option<(String, i64)>;

/// Whether what the task's plan would do changed after `at`: proposed again, or changed; not held, placed in line or started.
fn plan_changed_since(connection: &Connection, task_id: &str, at: &str) -> Result<bool, ReadError> {
    let changed = "SELECT 1 FROM task_plans p JOIN record_events e ON e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id
      WHERE p.task_id = ?1 AND e.occurred_at > ?2
        AND e.type NOT IN ('task_plan.held', 'task_plan.starts_at_once', 'task_plan.accepted', 'task_plan.declined')
      LIMIT 1";
    Ok(first(connection, changed, [task_id, at], |_| Ok(()))?.is_some())
}

fn can(standing: &Course, action: &str) -> bool {
    // Neither what waits for Ship nor what merged is asked: only settling one turns on it.
    standing.actions(false, false).contains(&action)
}

impl Moves {
    /// Its step cut short and its agents stopped: one with nothing to stop is told so.
    pub(super) async fn stops(&self, task: &Named, actor_id: &str) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        if !can(&self.standing(&task.id).await?, "stop") {
            return Ok(Outcome::Nothing(format!(
                "{slug} isn’t running: there is nothing to stop."
            )));
        }
        let said = self.said("task.stop", of_task(task), actor_id)?;
        self.checkouts.course().stop(said, &task.id).await?;
        (self.changes)
            .lead_stopped(StoppedOf::Task(&task.id), Stopped::Stopped)
            .await;
        Ok(Outcome::Done(format!(
            "Stopped {slug}: its step is cut short and its agents stopped. Restarting carries it on."
        )))
    }

    /// Its lead's turn alone, which then waits for the next message.
    pub(super) async fn stops_turn(&self, task: &Named) -> Result<Outcome, NotMoved> {
        let (slug, thread) = (&task.slug, task.thread_id.as_str());
        let lead = self.sessions.summary(thread);
        if lead.is_none_or(|lead| lead.turn_started_at.is_none()) {
            // A turn Althar asked of it waits for a place, up next: let go, its words read with the lead's next turn.
            if self.plans.lets_turns_go(&self.sessions, &task.id).await? > 0 {
                return Ok(Outcome::Done(format!(
                    "Cancelled the turn {slug}’s lead waited to take: it is out of Up next, and reads what it would have been told with its next turn."
                )));
            }
            return Ok(Outcome::Nothing(format!(
                "{slug}’s lead isn’t in a turn, nor waiting to take one: there is nothing to stop."
            )));
        }
        (self.changes)
            .lead_stopped(StoppedOf::Thread(thread), Stopped::Interrupted)
            .await;
        let stopped = (self.sessions).interrupt(thread, Some(TurnStopper::TaskStop), false);
        stopped.await?;
        Ok(Outcome::Done(format!(
            "Stopped the lead’s turn on {slug}: it waits for the next message."
        )))
    }

    /// The task's latest plan in a state, and whether it counts down.
    async fn plan(
        &self,
        task_id: &str,
        state: &'static str,
    ) -> Result<Option<(String, bool)>, ActError> {
        let task = task_id.to_owned();
        let plan = self.read(move |connection| {
            let plan =
                "SELECT id, starts_at IS NOT NULL FROM task_plans WHERE task_id = ?1 AND state = ?2
              ORDER BY proposed_at DESC LIMIT 1";
            first(connection, plan, [task.as_str(), state], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        });
        Ok(plan.await?)
    }

    pub(super) async fn holds(&self, task: &Named, actor_id: &str) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        let standing = self.standing(&task.id).await?;
        if let Some((plan_id, counts)) = self.plan(&task.id, "proposed").await? {
            if !counts {
                return Ok(Outcome::Nothing(format!(
                    "{slug} is held already: it waits until it is started."
                )));
            }
            self.plans.hold(&plan_id, actor_id).await?;
            return Ok(Outcome::Done(format!(
                "Held {slug}: its plan waits until it is started."
            )));
        }
        // Started, but its first step still waits for a free agent or its checkout: it leaves the line.
        if let Some((plan_id, _)) = self.plan(&task.id, "accepted").await?
            && self.plans.hold(&plan_id, actor_id).await?
        {
            return Ok(Outcome::Done(format!(
                "Held {slug}: it is out of the line, and its plan waits until it is started."
            )));
        }
        Ok(Outcome::Nothing(match can(&standing, "stop") {
            true => format!("{slug} has started: there is no plan to hold. Stop it instead."),
            false => format!("{slug} has no plan waiting to start."),
        }))
    }

    pub(super) async fn restarts(
        &self,
        task: &Named,
        actor_id: &str,
        given: Given,
    ) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        let (id, shown_at) = (task.id.clone(), given.shown_at.clone());
        let waiting = self.read(move |connection| {
            let changed = shown_at.map(|at| plan_changed_since(connection, &id, &at));
            let plan =
                "SELECT id, revision FROM task_plans WHERE task_id = ?1 AND state = 'proposed'
              ORDER BY proposed_at DESC LIMIT 1";
            let plan: Waiting = first(connection, plan, [&id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            Ok((plan, changed.transpose()?.unwrap_or(false)))
        });
        let (plan, changed) = waiting.await?;
        if changed {
            return Ok(Outcome::Nothing(plan_moved(slug)));
        }
        let standing = self.standing(&task.id).await?;
        if standing.state == "abandoned" {
            // Cut short when it was discarded, it carries on as a stopped one does: where its runs can't yet, it isn't opened.
            self.runs.can_resume(&task.id).await?;
            let said = self.said("task.reopen", of_task(task), actor_id)?;
            Box::pin(self.checkouts.course().reopen(said, &task.id)).await?;
            if can(&self.standing(&task.id).await?, "resume") {
                self.resumes(task, actor_id).await?;
            }
            return Ok(Outcome::Done(format!(
                "Restarted {slug}: it is open again, on its worktree and branch."
            )));
        }
        if can(&standing, "start") {
            let Some((plan_id, revision)) = plan else {
                return Ok(Outcome::Nothing(format!(
                    "{slug} has no plan waiting to start."
                )));
            };
            // A card's starts the plan as it was read above, and none changed since.
            let started = match given.shown_at {
                Some(_) => {
                    Box::pin(self.plans.start_as_shown(&plan_id, actor_id, revision)).await?
                }
                None => Box::pin(self.plans.start(&plan_id, actor_id, On::AsPlaced)).await?,
            };
            return Ok(match started {
                None => Outcome::Nothing(format!("{slug}’s plan no longer stood to start.")),
                Some(Begun::Waiting) => Outcome::Done(format!(
                    "Started {slug}: it waits for a place among the agents at work."
                )),
                Some(Begun::Running) => Outcome::Done(format!("Started {slug}.")),
            });
        }
        if can(&standing, "resume") {
            self.resumes(task, actor_id).await?;
            return Ok(Outcome::Done(format!(
                "Restarted {slug}: it carries on from the step it was on, with its last lead."
            )));
        }
        Ok(Outcome::Nothing(match standing.state.as_str() {
            "done" => format!("{slug} is settled. Writing to its lead opens it again."),
            _ => format!(
                "{slug} isn’t stopped, held or discarded: there is nothing to restart. Message its lead to change what it does."
            ),
        }))
    }

    /// Its run carried on with its last lead.
    async fn resumes(&self, task: &Named, actor_id: &str) -> Result<(), NotMoved> {
        let said = self.said("task.resume", of_task(task), actor_id)?;
        Ok(Box::pin(self.runs.resume(said, &task.id, None)).await?)
    }

    pub(super) async fn settles_done(
        &self,
        task: &Named,
        actor_id: &str,
        given: Given,
    ) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        let nothing = |said: String| Ok(Outcome::Nothing(said));
        let standing = self.standing(&task.id).await?;
        match standing.state.as_str() {
            "done" => return nothing(format!("{slug} is done already: it is in Settled.")),
            "abandoned" => return nothing(format!("{slug} is discarded: restart it first.")),
            _ => {}
        }
        let kind = self.kind(&task.id).await?;
        // A review posted and answered since is finished as a quick task is; one with a draft settles as it is posted. One with
        // nothing drafted to post, as where its draft couldn't be saved, settles once its lead has finished.
        if kind.reviews && kind.drafted && (!kind.answered || standing.state != "open") {
            return nothing(format!(
                "{slug} reviews a pull request: it settles once its draft is posted, which the person does, or discards, on its draft. To set it aside, keep it for later instead."
            ));
        }
        // A change that built nothing, no commits and no pull request, has nothing to merge: Done settles it as its card's does,
        // once its lead has finished. One that built something is done once it merges.
        if kind.change && !self.built_nothing(&task.id).await {
            return nothing(format!(
                "{slug} is a change: it is done once its pull request merges. Merge it, or discard it to settle it without."
            ));
        }
        given.stands().await?;
        let said = self.said("task.mark_done", of_task(task), actor_id)?;
        let course = self.checkouts.course();
        let settled = course.mark_done(said, &task.id, Done::Waits).await?;
        if !settled {
            return nothing(format!(
                "{slug} can’t be marked done yet: it is still at work, or something on it waits on the person."
            ));
        }
        self.checkouts.moved();
        Ok(Outcome::Done(format!(
            "Marked {slug} done: it is in Settled, and what it left running stops."
        )))
    }

    pub(super) async fn keeps(&self, task: &Named, actor_id: &str) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        let nothing = |said: String| Ok(Outcome::Nothing(said));
        let standing = self.standing(&task.id).await?;
        // Any kind keeps, a prototype or a chat ending on its branch included, commits held for Ship too; one with its pull
        // request open waits on that.
        if self.kind(&task.id).await?.pull_open {
            return nothing(format!(
                "{slug} has its pull request open: it waits on that, so there is nothing to keep."
            ));
        }
        if standing.state != "open" {
            return nothing(format!("{slug} is settled already."));
        }
        let (said, id) = (
            self.said("task.keep", of_task(task), actor_id)?,
            task.id.clone(),
        );
        let kept = self.write(move |writing| tasks::keep(writing, &said, &id));
        Ok(match kept.await? {
            true => Outcome::Done(format!(
                "Kept {slug} for later: out of Needs you as it is, under Kept for later. Writing to it brings it back."
            )),
            false => Outcome::Nothing(format!("{slug} is kept for later already.")),
        })
    }

    pub(super) async fn discards(&self, task: &Named, actor_id: &str) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        let standing = self.standing(&task.id).await?;
        match standing.state.as_str() {
            "abandoned" => {
                return Ok(Outcome::Nothing(format!("{slug} is discarded already.")));
            }
            // Merged, with commits after its pull requests in none yet: discarding leaves those out, as its menu's Abandon does.
            "done" => {
                let before = self.revision(&task.id).await?;
                let cause = Cause {
                    actor_id: actor_id.to_owned(),
                    command_id: Some(self.ledger.making().id_as("cmd").map_err(ActError::from)?),
                };
                Box::pin(self.changes.leave_out(cause, task.id.clone())).await?;
                return Ok(match before == self.revision(&task.id).await? {
                    true => Outcome::Nothing(format!(
                        "{slug} merged: it is done, and there is nothing to discard."
                    )),
                    false => Outcome::Done(format!(
                        "Left out the commits {slug} made after its pull request: it stays merged, and they stay on its branch."
                    )),
                });
            }
            _ => {}
        }
        let said = self.said("task.abandon", of_task(task), actor_id)?;
        self.checkouts.course().abandon(said, &task.id).await?;
        self.checkouts.moved();
        Ok(Outcome::Done(format!(
            "Discarded {slug}: it is in Settled, its agents stopped, and its worktree and branch stay. Restarting opens it again."
        )))
    }

    pub async fn kind(&self, task_id: &str) -> Result<Kind, ActError> {
        let task = task_id.to_owned();
        let kind = self.read(move |connection| Kind::read(connection, &task));
        Ok(kind.await?)
    }

    /// Whether a change's lead built nothing, as git says now; one git can't tell of may have.
    async fn built_nothing(&self, task_id: &str) -> bool {
        let task = task_id.to_owned();
        let built = (self.queries).read_afresh(Lane::Interactive, move |connection, reading| {
            built_nothing(connection, reading, &task)
        });
        built.await.unwrap_or(false)
    }

    async fn revision(&self, task_id: &str) -> Result<Option<i64>, ReadError> {
        let task = task_id.to_owned();
        let revision = "SELECT revision FROM tasks WHERE id = ?1";
        self.read(move |connection| first(connection, revision, [&task], |row| row.get(0)))
            .await
    }

    /// Answers the step of the task that needs the person, as its card's buttons do.
    pub(super) async fn answers_stuck(
        &self,
        (task, asked, actor_id): (&Named, TaskMove, &str),
        given: Given,
    ) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        let id = task.id.clone();
        let call = self
            .read(move |connection| stuck_of(connection, &id))
            .await?;
        let named = |id: &str| {
            given
                .attention_id
                .as_deref()
                .is_none_or(|named| named == id)
        };
        let Some(call) = call.filter(|call| named(&call.id)) else {
            return Ok(Outcome::Nothing(format!(
                "{slug} has no stuck step waiting on the person any more."
            )));
        };
        let Some(answer) = given.answer.clone() else {
            return Ok(Outcome::Nothing(format!(
                "Althar couldn’t tell what to answer {slug}’s stuck step."
            )));
        };
        given.stands().await?;
        let step = call.info.step();
        let payload = fields! { "attentionId" => call.id.as_str(), "answer" => answer.json() };
        let envelope = self.said("attention.answer_stuck", payload, actor_id)?;
        // A Ship's that couldn't go up is told of it; a plan's own, its pull request too, carries on with its run.
        if self.runs.asks_of_a_ship(&call.id).await? {
            let answer = match &answer {
                StuckSaid::Waits => StuckAnswer::Wait,
                StuckSaid::Goes(StepAnswer::Abandon) => StuckAnswer::Abandon(answer.json()),
                StuckSaid::Goes(_) => StuckAnswer::Retry(answer.json()),
            };
            let answered = self.changes.answer_stuck(envelope, None, call.id, answer);
            answered.await?;
        } else {
            let answering = Answering {
                from: DecidedFrom::of(None, &envelope),
                envelope,
                attention_id: call.id,
                said: answer.clone(),
                sender: None,
                again: false,
            };
            Box::pin(self.runs.answer_stuck(answering)).await?;
        }
        let step = step.as_str();
        Ok(Outcome::Done(match asked {
            TaskMove::AsIs => format!(
                "Accepted {slug} as it is: the task goes on without another review, and is ready."
            ),
            TaskMove::SkipReview => {
                format!("Skipped {slug}’s review: the task goes on without it, and is ready.")
            }
            TaskMove::Again => format!("{slug}’s {step} step starts again on the agent it had."),
            _ => {
                let to = match &answer {
                    StuckSaid::Goes(StepAnswer::Retry(picked)) => match &picked.model {
                        Some(model) => format!("{} on {model}", picked.agent_id),
                        None => picked.agent_id.clone(),
                    },
                    _ => "another agent".to_owned(),
                };
                format!("{slug}’s {step} step goes to {to}.")
            }
        }))
    }
}
