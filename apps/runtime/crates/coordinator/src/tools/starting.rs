//! `start_task`: a mini task, drafted and started in one go, with no plan for the person to look over (`startNow`,
//! packages/runtime/src/coordinator/coordinator.ts). One lead, no review, and nothing outside the project when it is done; the
//! person sees it as a card, already running. It is a plain task: its worktree has no branch until its lead changes the
//! repository. A lead's starts after the countdown, as any plan, so the person can hold it.

use althar_domain::AggregateType;
use althar_record::json::sha256_hex;
use althar_record::{Fact, fields};
use althar_rt_place::projects::tasks::CreatedTask;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane};
use althar_rt_workflow::course::shelve;
use althar_rt_workflow::plans::{Begun, Proposal, Theirs};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::drafting::Kind;
use super::planner::{Planner, Planning, parent_of, text};
use super::whereabouts::Placing;
use crate::picks::{Asked, Pick, Step};

/// Where a plan works, as it keeps it.
pub(super) fn works_in(local: bool) -> Option<String> {
    Some(if local { "checkout" } else { "worktree" }.to_owned())
}

/// One started before under the same title, which was discarded since: the same call would only find it again.
pub(super) fn discarded_before(named: &str) -> String {
    format!(
        "{named} was started before and discarded since, so nothing started. Where it should be done after all, give it another title."
    )
}

/// What the same call again is told of the plan it made, where that waits: held, or counting down until `who` starts.
pub(super) fn planned_already(named: &str, held: bool, who: &str) -> String {
    let how = match held {
        true => "it is held, and starts when the person starts it from its card.".to_owned(),
        false => {
            format!("{who} starts when its countdown ends, unless the person holds or changes it.")
        }
    };
    format!("{named} is planned already, so nothing changed: {how}")
}

/// Why a plan the person holds, or changed, isn't replaced, nor started.
pub(super) fn left_theirs(named: &str, theirs: Theirs) -> Failure {
    Failure::Refused(match theirs.held {
        true => format!(
            "{named} has a plan that is held, so nothing changed: it starts when the person starts it from its card. Tell them if it should start now."
        ),
        false => format!(
            "The person changed {named}'s plan, so nothing changed: it starts as they have it when its countdown ends. Tell them if it should be otherwise."
        ),
    })
}

/// A task made to start, and what its plan is made of.
struct Drafted {
    created: CreatedTask,
    lead: Step,
    placing: Option<Placing>,
    by_lead: bool,
}

impl Planner {
    /// Puts a task the coordinator started on Scratch, off the board's lanes, until it takes a worktree or an output; one this
    /// session drafted before, under the same title, is put there now. Kept as one started at once, which an install or a run
    /// of its own makes a task.
    ///
    /// Once: where the person moved it since, a repeat of the call (`again`) leaves it.
    async fn puts_aside(&self, task_id: &str, again: bool) -> Result<(), Failure> {
        let (task, instance) = (task_id.to_owned(), self.parts.instance.clone());
        let aside = self.write(move |writing| {
            let marked = "SELECT 1 FROM record_events
              WHERE aggregate_type = 'task' AND aggregate_id = ?1 AND type = 'task.started_at_once' LIMIT 1";
            let marked = writing.read(|connection| {
                first(connection, marked, [&task], |_| Ok(())).map_err(ActError::from)
            })?;
            if again && marked.is_some() {
                return Ok(());
            }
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
        let placing = self.placing_of(&access, &given).await?;
        let by_lead = parent_of(&access).is_some();
        let kind = Kind {
            plain: true,
            aside: !by_lead,
        };
        let (created, _) = self.drafting(&access, &given, kind).await?;
        let (planning, task_id) = (self.planning.clone(), created.task_id.clone());
        let drafted = Drafted {
            created,
            lead,
            placing,
            by_lead,
        };
        let started = planning.with_lock(
            &task_id,
            Box::pin(self.start_drafted(&access, &given, drafted)),
        );
        started.await.map(Answer::Text)
    }

    async fn start_drafted(
        &self,
        access: &Access,
        given: &Json,
        drafted: Drafted,
    ) -> Result<String, Failure> {
        let Drafted {
            created,
            lead,
            placing,
            by_lead,
        } = drafted;
        let (project_id, slug) = (access.project_id.as_str(), &created.slug);
        // Called again, unsure the first worked, it doesn't start the same task twice.
        match self.task_of(access, &created.task_id).await?.state.as_str() {
            "draft" => {}
            "abandoned" => return Ok(discarded_before(slug)),
            _ => return Ok(format!("{slug} has started already.")),
        }
        // Nor does the same call plan it twice: the plan it made stands, and what the person did with it since. The
        // coordinator's own, which nobody held, is started now, as it was to be: Althar stopped before it was, or its run
        // couldn't be made.
        let asked = Json::Array(vec![
            Json::String(created.task_id.clone()),
            Json::String("start_task".to_owned()),
            given.clone(),
        ]);
        let proposal = sha256_hex(&written(&asked));
        let made = self.plan_of_call(&created.task_id, &proposal).await?;
        if let Some(made) = made.as_ref().filter(|_| by_lead) {
            return Ok(planned_already(slug, made.held, "its lead"));
        }
        // Drafted before and held by the person as it was: what they hold is theirs to start.
        if made.is_none() && self.drafting.holds(&created.task_id) {
            return Err(Failure::Refused(format!(
                "The person holds {slug}, so it isn't started. Propose its plan with propose_plan: it comes held, for them to start."
            )));
        }
        let local = self
            .works_local(project_id, text(given, "works_in"))
            .await?;
        let pick = given.field("lead").unwrap_or(&Json::Null);
        let on_a_worker = placing.as_ref().and_then(|placing| placing.runs_on.clone());
        let plan = Proposal {
            project_id: project_id.to_owned(),
            task_id: created.task_id.clone(),
            steps: vec![lead.planned("implement")],
            reason: text(pick, "reason").map(str::to_owned),
            actor_id: self.parts.instance.coordinator_id.clone(),
            held: !by_lead,
            at_once: !by_lead,
            // It said nothing goes outside the project when it is done: nor does it once its lead writes and it has a branch.
            here: true,
            works_in: works_in(local),
            works_in_why: text(given, "works_in_why").map(str::to_owned),
            // Placed on a worker, it runs there: nothing of it still goes up when it is done.
            workspace_only: on_a_worker.is_some().then_some(false),
            runs_on: on_a_worker.map(Some),
            proposal: Some(proposal),
            ..Proposal::default()
        };
        // A plan it was given before, which the person holds or changed since, is theirs: it isn't replaced, nor started.
        let again = made.is_some();
        let plan_id = match made {
            Some(made) => made.plan_id,
            None => {
                let proposed = Box::pin(self.plans.propose_sparing(plan)).await;
                (proposed.map_err(|error| self.failed(error))?)
                    .map_err(|theirs| left_theirs(slug, theirs))?
            }
        };
        if !by_lead {
            self.puts_aside(&created.task_id, again).await?;
        }
        let held_now = || match again {
            true => planned_already(slug, true, "its lead"),
            false => format!(
                "Planned {slug}, which the person holds: it starts when they start it from its card."
            ),
        };
        // Held as it was being planned: held it stays.
        if self.drafting.takes_hold(&created.task_id) {
            let by = &self.parts.instance.person_id;
            let held = self.plans.hold(&plan_id, by).await;
            held.map_err(|error| self.failed(error))?;
            if !by_lead {
                return Ok(held_now());
            }
        }
        // Placed where it can't start now, it stays held for the person, its card saying why.
        let problem = self.placed_problem(&plan_id, placing.as_ref()).await?;
        match (by_lead, problem) {
            (true, problem) => Ok(counting_down(slug, placing.as_ref(), problem)),
            (false, Some(problem)) => Ok(format!(
                "Made {slug} on {}, but it can't start there now, so it is held for the person: {problem}",
                named(placing.as_ref())
            )),
            (false, None) => {
                let by = &self.parts.instance.coordinator_id;
                let started = Box::pin(self.plans.start_unless_theirs(&plan_id, by)).await;
                // Held, or changed, by the person since it was proposed, it is theirs to start.
                let Ok(started) = started.map_err(|error| self.failed(error))? else {
                    return Ok(held_now());
                };
                let waits = matches!(started, Some(Begun::Waiting));
                self.started(&created, placing.as_ref(), (waits, local))
                    .await
            }
        }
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
    Box::pin(planning.get()?.start_now(call)).await
}
