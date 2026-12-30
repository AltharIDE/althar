//! `start_task`: a mini task, drafted and started in one go, with no plan for the person to look over (`startNow`,
//! packages/runtime/src/coordinator/coordinator.ts). One lead, no review, and nothing outside the project when it is done; the
//! person sees it as a card, already running. It is a plain task: its worktree has no branch until its lead changes the
//! repository. A lead's starts after the countdown, as any plan, so the person can hold it.

use althar_domain::AggregateType;
use althar_record::{Fact, fields};
use althar_rt_place::projects::tasks::CreatedTask;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane};
use althar_rt_workflow::course::shelve;
use althar_rt_workflow::plans::{Begun, On, Proposal};
use althar_rules::json::Json;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::drafting::Kind;
use super::planner::{Planner, Planning, parent_of, text};
use super::whereabouts::Placing;
use crate::picks::{Asked, Pick};

/// Where a plan works, as it keeps it.
pub(super) fn works_in(local: bool) -> Option<String> {
    Some(if local { "checkout" } else { "worktree" }.to_owned())
}

impl Planner {
    /// Puts a task the coordinator started on Scratch, off the board's lanes, until it takes a worktree or an output; one this
    /// session drafted before, under the same title, is put there now. Kept as one started at once, which an install or a run
    /// of its own makes a task.
    async fn puts_aside(&self, task_id: &str) -> Result<(), Failure> {
        let (task, instance) = (task_id.to_owned(), self.parts.instance.clone());
        let aside = self.write(move |writing| {
            shelve(writing, &task, true, &instance.coordinator_id)?;
            let row: Option<(String, i64)> = writing.read(|connection| {
                let row = "SELECT project_id, revision FROM tasks WHERE id = ?1";
                first(connection, row, [&task], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .map_err(ActError::from)
            })?;
            if let Some((project_id, revision)) = row {
                writing.record(&Fact {
                    project_id: Some(&project_id),
                    aggregate_type: AggregateType::Task,
                    aggregate_id: &task,
                    revision,
                    kind: "task.started_at_once",
                    payload: fields! {},
                    actor_id: &instance.system_id,
                    command_id: None,
                })?;
            }
            Ok(())
        });
        aside.await
    }

    async fn start_now(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let project_id = access.project_id.as_str();
        let pick = given.field("lead").unwrap_or(&Json::Null);
        // The lead is found first, so a model that can't be used drafts nothing.
        let asked = Pick::of(pick);
        let lead = self.picks.step_of(project_id, &asked, Asked::default());
        let lead = lead.await?;
        self.parts.not_a_review(&access).await?;
        // Where it runs, found first too.
        let placing = Self::placing_of(&given)?;
        let by_lead = parent_of(&access).is_some();
        let kind = Kind {
            plain: true,
            aside: !by_lead,
        };
        let created = self.drafting(&access, &given, kind).await?;
        // Called again, unsure the first worked, it doesn't start the same task twice.
        if self.task_of(&access, &created.task_id).await?.state != "draft" {
            return Ok(Answer::Text(format!(
                "{} has started already.",
                created.slug
            )));
        }
        let local = self
            .works_local(project_id, text(&given, "works_in"))
            .await?;
        let on_a_worker = placing.as_ref().and_then(|placing| placing.runs_on.clone());
        let plan = Proposal {
            project_id: project_id.to_owned(),
            task_id: created.task_id.clone(),
            steps: vec![lead.planned("implement")],
            reason: text(pick, "reason").map(str::to_owned),
            actor_id: self.parts.instance.coordinator_id.clone(),
            held: !by_lead,
            // It said nothing goes outside the project when it is done: nor does it once its lead writes and it has a branch.
            here: true,
            works_in: works_in(local),
            works_in_why: text(&given, "works_in_why").map(str::to_owned),
            // Placed on a worker, it runs there: nothing of it still goes up when it is done.
            workspace_only: on_a_worker.is_some().then_some(false),
            runs_on: on_a_worker.map(Some),
            ..Proposal::default()
        };
        let plan_id = self.plans.propose(plan).await;
        let plan_id = plan_id.map_err(|error| self.failed(error))?;
        if !by_lead {
            self.puts_aside(&created.task_id).await?;
        }
        // Placed where it can't start now, it stays held for the person, its card saying why.
        let problem = self.placed_problem(&plan_id, placing.as_ref()).await?;
        let words = match (by_lead, problem) {
            (true, problem) => counting_down(&created.slug, placing.as_ref(), problem),
            (false, Some(problem)) => format!(
                "Made {} on {}, but it can't start there now, so it is held for the person: {problem}",
                created.slug,
                named(placing.as_ref())
            ),
            (false, None) => {
                let by = &self.parts.instance.coordinator_id;
                let started = self.plans.start(&plan_id, by, On::AsPlaced).await;
                let started = started.map_err(|error| self.failed(error))?;
                let waits = matches!(started, Some(Begun::Waiting));
                self.started(&created, placing.as_ref(), (waits, local))
                    .await?
            }
        };
        Ok(Answer::Text(words))
    }

    /// What the coordinator is told of one it started: under way, or what it waits for.
    async fn started(
        &self,
        created: &CreatedTask,
        placing: Option<&Placing>,
        (waits, local): (bool, bool),
    ) -> Result<String, Failure> {
        let slug = &created.slug;
        if waits && local {
            return Ok(match self.taken_by(&created.task_id).await? {
                Some(taken) => format!(
                    "Started {slug} Local, but it waits for {taken}, which works in the person's checkout now. Its lead starts by itself once that is settled. Say so in a sentence."
                ),
                None => format!(
                    "Started {slug} Local, but Althar asks the person about their checkout first, as its card shows. Say so in a sentence."
                ),
            });
        }
        if waits {
            let busy = self.busy.clone();
            let now = self
                .parts
                .reads
                .run(Lane::Background, move |connection| busy.now(connection));
            let now = now.await.map_err(|error| self.failed(error))?;
            return Ok(format!(
                "Started {slug}, but it waits for a free agent: {} of the {} this computer runs at once are busy. Its lead starts on it by itself when one is free, with no review, and nothing goes outside the project when it is done. The person sees it as a card, waiting; say in a sentence what it does, and that it waits its turn.",
                now.busy, now.capacity.count
            ));
        }
        let on = placing.map_or_else(String::new, |placing| format!(", on {}", placing.name));
        Ok(format!(
            "Started {slug}: its lead is on it now{on}, with no review, and nothing goes outside the project when it is done. The person sees it as a card; say in a sentence what it does."
        ))
    }
}

fn named(placing: Option<&Placing>) -> String {
    placing.map_or_else(|| Placing::workspace().name, |placing| placing.name.clone())
}

/// What a lead is told of one it started: it counts down, or is held where it was placed.
fn counting_down(slug: &str, placing: Option<&Placing>, problem: Option<String>) -> String {
    if let Some(problem) = problem {
        return format!(
            "Planned {slug}, started from this task, on {}, which can't take it now, so it is held for the person rather than starting: {problem}",
            named(placing)
        );
    }
    let runs = placing.map_or_else(String::new, |placing| {
        format!(" It runs on {}.", placing.name)
    });
    format!(
        "Planned {slug}, started from this task: its lead starts in 25 seconds unless the person holds it, with no review, and nothing goes outside the project when it is done.{runs} The person sees it as a card, started by this task; say in a sentence what it does."
    )
}

/// `start_task`.
pub(super) async fn start_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.start_now(call).await
}
