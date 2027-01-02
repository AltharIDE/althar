//! `propose_plan`: who does a drafted task, how it ends and where it works, on its way to starting by itself (`propose` and
//! `proposeLocked`, packages/runtime/src/coordinator/coordinator.ts).

use std::time::Duration;

use althar_kit::errors::ErrorCode;
use althar_kit::js;
use althar_record::json::{Json as Kept, sha256_hex};
use althar_rt_place::projects::towards::set_toward;
use althar_rt_place::projects::waits::{Came, Waited, wait_for};
use althar_rt_place::worktrees::local::Kind;
use althar_rt_read::thread::after_merge_now;
use althar_rt_sessions::worker_wait::worker_name;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::plans::{AsPreset, Proposal, held_for_them};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::planner::{Named, Planner, Planning, parent_of, text};
use super::starting::works_in;
use super::whereabouts::Placing;
use crate::picks::{Asked, Pick};

/// What a plan waits for, as the coordinator is told of it.
fn waits_said(waits: &[Waited]) -> String {
    let words = |one: &Waited| match &one.came {
        Came::Refused(why) => format!(" It doesn't wait for {}: {why}", one.on),
        Came::Added | Came::Waits => String::new(),
        Came::Merged => format!(" {} has merged already: nothing to wait for.", one.on),
    };
    let rest: String = waits.iter().map(words).collect();
    let on: Vec<&str> = (waits.iter())
        .filter(|one| matches!(one.came, Came::Added | Came::Waits))
        .map(|one| one.on.as_str())
        .collect();
    if on.is_empty() {
        return rest;
    }
    let have = if on.len() == 1 { "it has" } else { "they have" };
    format!(
        " It waits for {}, and starts once {have} merged.{rest}",
        on.join(" and ")
    )
}

/// Who reads a small change, and when, as its plan has it.
fn reviewed(parameters: &Kept, after: &str) -> &'static str {
    let after_merge = matches!(parameters.get("reviewAfterMerge"), Some(Kept::Bool(true)));
    let steps = match parameters.get("steps") {
        Some(Kept::List(steps)) => steps.as_slice(),
        _ => &[],
    };
    let reads = |step: &&Kept| {
        let skipped = matches!(step.get("skipped"), Some(Kept::Bool(true)));
        step.text_of("key") == Some("review") && (!skipped || after_merge)
    };
    match (steps.iter().any(|step| reads(&step)), after_merge, after) {
        (false, _, _) => "This task has no reviewer",
        (true, false, _) => "Its reviewer reads the work before it ships",
        (true, true, "none") => "The project's rule has no review after it merges",
        (true, true, "all") => {
            "It is reviewed after it merges, and any finding comes back to the person"
        }
        (true, true, _) => {
            "It is reviewed after it merges, and only blocking and major findings come back to the person"
        }
    }
}

/// How the plan a call made stands.
pub(super) struct Made {
    pub plan_id: String,
    /// It still waits to start, rather than having gone through.
    waits: bool,
    pub held: bool,
}

/// Whether a preset is what refused a plan, there being none or its not fitting.
fn is_presets(error: &ActError) -> bool {
    match error {
        ActError::Refused(code) => matches!(**code, ErrorCode::ChangeRefused { .. }),
        ActError::Read(ReadError::NotFound { kind, .. }) => *kind == "preset",
        _ => false,
    }
}

impl Planner {
    async fn propose(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "task").unwrap_or_default();
        let task = self.task_of(&access, named).await?;
        let planning = self.planning.clone();
        let proposed =
            planning.with_lock(&task.id, Box::pin(self.proposes(&access, &given, named)));
        proposed.await.map(Answer::Text)
    }

    /// The same call again, as when its answer was lost to a closed connection: the plan it made stands, whatever became of it
    /// since (held, changed by the person, started), and nothing is proposed twice. A different call is a new plan, as ever.
    async fn proposed_already(
        &self,
        task: &Named,
        proposal: &str,
    ) -> Result<Option<String>, Failure> {
        let made = self.plan_of_call(&task.id, proposal).await?;
        let slug = &task.slug;
        Ok(made.map(|made| match made.waits {
            true if made.held => format!(
                "Planned {slug}: this plan is already proposed, so nothing changed. It is held, and starts when the person starts it from its card."
            ),
            true => format!(
                "Planned {slug}: this plan is already proposed, so nothing changed. It starts when its countdown ends unless the person holds or changes it; they see it as a card."
            ),
            false => format!("Planned {slug}: this plan went through and {slug} has started. Nothing changed."),
        }))
    }

    /// How the plan a call made of a task stands, where it made one that still waits or went through.
    pub(super) async fn plan_of_call(
        &self,
        task_id: &str,
        proposal: &str,
    ) -> Result<Option<Made>, Failure> {
        let (id, proposal) = (task_id.to_owned(), proposal.to_owned());
        let made = self.read(move |connection| {
            let made = "SELECT id, state = 'proposed', starts_at IS NULL FROM task_plans
              WHERE task_id = ?1 AND state IN ('proposed', 'accepted') AND json_extract(parameters, '$.proposal') = ?2
              LIMIT 1";
            first(connection, made, [&id, &proposal], |row| {
                Ok(Made {
                    plan_id: row.get(0)?,
                    waits: row.get(1)?,
                    held: row.get(2)?,
                })
            })
        });
        made.await
    }

    /// Who does each step, its lead first.
    async fn steps(&self, project_id: &str, given: &Json) -> Result<Vec<Kept>, Failure> {
        let mut steps = Vec::new();
        for (key, asked) in [("implement", "lead"), ("review", "review")] {
            let Some(pick) = given
                .field(asked)
                .filter(|pick| !matches!(pick, Json::Null))
            else {
                continue;
            };
            let pick = Pick::of(pick);
            let step = self.picks.step_of(project_id, &pick, Asked::default());
            steps.push(step.await?.planned(key));
        }
        Ok(steps)
    }

    /// Points a task at the branch it works toward, as said now; blank for the default one.
    async fn points(&self, task_id: &str, toward: &str) -> Result<(), Failure> {
        let toward = Some(toward).filter(|toward| !js::trim(toward).is_empty());
        let pointed = self.local.pointed_at(task_id, toward).await;
        let pointed = pointed.map_err(|error| match &error {
            ActError::Refused(code) => match &**code {
                ErrorCode::BranchNotFound { repository, branch } => Failure::Refused(format!(
                    "{repository} has no branch {branch} on its remote, so the plan wasn't proposed. Check the name with the person."
                )),
                _ => self.failed(error),
            },
            _ => self.failed(error),
        })?;
        let system = self.parts.instance.system_id.clone();
        self.write(move |writing| set_toward(writing, &system, &pointed))
            .await
    }

    /// What it waits for, recorded before its plan, so no countdown can start it first.
    async fn waits(
        &self,
        access: &Access,
        task_id: &str,
        given: &Json,
    ) -> Result<Vec<Waited>, Failure> {
        let named = given.field("waits_for").and_then(Json::array);
        let mut on = Vec::new();
        for one in named.unwrap_or_default().iter().filter_map(Json::text) {
            on.push(self.task_of(access, one).await?.id);
        }
        if on.is_empty() {
            return Ok(Vec::new());
        }
        let (task, by) = (
            task_id.to_owned(),
            self.parts.instance.coordinator_id.clone(),
        );
        self.write(move |writing| wait_for(writing, &task, &on, &by))
            .await
    }

    /// Whether the task has a plan the person held.
    async fn has_held(&self, task_id: &str) -> Result<bool, Failure> {
        let (task, instance) = (task_id.to_owned(), self.parts.instance.clone());
        let held = self.read(move |connection| held_for_them(connection, &task, &instance));
        held.await
    }

    async fn parameters(&self, plan_id: &str) -> Result<Kept, Failure> {
        let plan = plan_id.to_owned();
        let parameters = self.read(move |connection| {
            let parameters = "SELECT parameters FROM task_plans WHERE id = ?1";
            first(connection, parameters, [&plan], |row| {
                row.get::<_, String>(0)
            })
        });
        let parameters = parameters.await?.unwrap_or_default();
        Ok(Kept::parse(&parameters).unwrap_or(Kept::Null))
    }

    /// Why a plan isn't as a preset has it.
    fn not_as(&self, preset: &str, error: ActError) -> Failure {
        Failure::Refused(match &error {
            ActError::Refused(_) => format!(
                "The plan is proposed as you gave it, but not as {preset}: {}",
                self.words_of(error)
            ),
            _ => format!(
                "The plan is proposed as you gave it: there's no preset “{preset}”. list_presets names them."
            ),
        })
    }

    /// Where a plan runs that kept the place of the one it replaced, where it has one.
    async fn kept_placing(&self, project_id: &str, parameters: &Kept) -> Option<Placing> {
        let worker = parameters.text_of("runsOn")?;
        // A worker gone since keeps its id on the plan, and its card says so.
        let gone = || Placing {
            runs_on: Some(worker.to_owned()),
            name: worker_name(worker, Default::default()),
        };
        let placing = self.placing_in(project_id, worker).await;
        Some(placing.unwrap_or_else(|_| gone()))
    }

    /// What a task planned Local is told of its checkout: who works there now, which it waits for.
    async fn local_line(&self, task_id: &str, local: bool) -> Result<String, Failure> {
        if !local {
            return Ok(String::new());
        }
        Ok(match self.taken_by(task_id).await? {
            None => " It works Local, in the person’s checkout.".to_owned(),
            Some(taken) => format!(
                " It works Local, so it waits for {taken}, which works there now; with works_in: worktree it would start beside it."
            ),
        })
    }

    /// Where it works, as it was drafted.
    async fn drafted_local(&self, task_id: &str) -> Result<bool, Failure> {
        let spots = self.local.spots(task_id).await;
        let spots = spots.map_err(|error| self.failed(error))?;
        Ok(spots.iter().any(|spot| spot.kind == Kind::Checkout))
    }

    async fn proposes(
        &self,
        access: &Access,
        given: &Json,
        named: &str,
    ) -> Result<String, Failure> {
        let project_id = access.project_id.as_str();
        let task = self.task_of(access, named).await?;
        let slug = &task.slug;
        let asked = Json::Array(vec![Json::String(task.id.clone()), given.clone()]);
        let proposal = sha256_hex(&written(&asked));
        if let Some(already) = self.proposed_already(&task, &proposal).await? {
            return Ok(already);
        }
        let runs_on = text(given, "runs_on");
        if let "abandoned" | "done" = task.state.as_str() {
            let how = if task.state == "done" {
                "done"
            } else {
                "discarded"
            };
            return Err(Failure::Refused(format!(
                "{slug} is {how}, so there is no plan to make for it. Where there is more to do, draft a new task with draft_task."
            )));
        }
        if task.state != "draft" {
            let moved = runs_on.map_or("", |_| ", or move it with change_part (folder, runs_on)");
            return Err(Failure::Refused(format!(
                "{slug} has started already; message its lead instead{moved}."
            )));
        }
        // Where it runs: as said now, else as it was drafted; found before anything changes, so a worker that can't be used
        // plans nothing.
        let placing = match runs_on {
            Some(said) => Some(self.placing_in(project_id, said).await?),
            None => self.draft_placing(&task.id).await?,
        };
        // A lead plans the tasks it drafted; the coordinator any.
        if parent_of(access).is_some_and(|parent| task.parent.as_deref() != Some(parent)) {
            return Err(Failure::Refused(format!(
                "{slug} isn't a task you drafted: the coordinator or the person plans it. Tell the person, or message its lead."
            )));
        }
        let steps = self.steps(project_id, given).await?;
        let lead_model = (steps.first()).and_then(|lead| lead.text_of("model").map(str::to_owned));
        // Size changes the countdown, not review timing. The configured reviewer reads before Ship unless explicitly set
        // otherwise.
        let small = matches!(given.field("small_change"), Some(Json::Bool(true)));
        // What it works toward, as said now; as it was drafted without it (ADR-093).
        if let Some(toward) = text(given, "toward") {
            self.points(&task.id, toward).await?;
        }
        // Where it works: as said now, else as it was drafted, else the project's default (ADR-091).
        let works = match text(given, "works_in") {
            Some(asked) => Some(asked),
            None => (self.drafted_local(&task.id).await?).then_some("local"),
        };
        let local = self.works_local(project_id, works).await?;
        let held = self.has_held(&task.id).await?;
        let waits = waits_said(&self.waits(access, &task.id, given).await?);
        let end = self.end_for(project_id, &task.id).await?;
        // The person held it while it was drafted: it comes held, a small change too, whatever the window is doing.
        let held_while_drafted = self.drafting.takes_hold(&task.id);
        let reason = given.field("lead").and_then(|lead| text(lead, "reason"));
        let plan = Proposal {
            project_id: project_id.to_owned(),
            task_id: task.id.clone(),
            steps,
            reason: reason.map(str::to_owned),
            actor_id: self.parts.instance.coordinator_id.clone(),
            end: end.clone(),
            works_in: works_in(local),
            works_in_why: text(given, "works_in_why").map(str::to_owned),
            proposal: Some(proposal),
            small_change: small.then_some(true),
            held: held_while_drafted,
            runs_on: placing.clone().map(|placing| placing.runs_on),
            ..Proposal::default()
        };
        // Planned from a preset: its parts replace the plan's, and its card names it, from the moment it is proposed.
        let preset = text(given, "preset").filter(|preset| !js::trim(preset).is_empty());
        let from = Proposal {
            preset: preset.map(|preset| AsPreset {
                named: preset.to_owned(),
                project_end: end,
            }),
            // A plan the person held stays held; otherwise a small change starts at once.
            starts_in: (small && !held && !held_while_drafted).then_some(Duration::ZERO),
            ..plan.clone()
        };
        let (proposed, not_as) = match Box::pin(self.plans.propose(from)).await {
            // With no such preset it is as it was given, after the countdown: what was asked of it is still to be put right.
            Err(error) if is_presets(&error) => {
                (Box::pin(self.plans.propose(plan)).await, Some(error))
            }
            proposed => (proposed, None),
        };
        let plan_id = proposed.map_err(|error| {
            // Its hold is still to be answered: the plan proposed after this one comes held.
            if held_while_drafted {
                self.drafting.keeps_hold(&task.id);
            }
            self.failed(error)
        })?;
        // Held as it was being proposed: held now.
        let held_since = !held_while_drafted && self.drafting.takes_hold(&task.id);
        if held_since {
            let by = &self.parts.instance.person_id;
            let held = self.plans.hold(&plan_id, by).await;
            held.map_err(|error| self.failed(error))?;
        }
        if let Some(error) = not_as {
            return Err(self.not_as(preset.unwrap_or_default(), error));
        }
        let parameters = self.parameters(&plan_id).await?;
        let preset = match (preset, parameters.text_of("preset")) {
            (Some(_), Some(named)) => format!(" As {named}."),
            _ => String::new(),
        };
        // Where it runs: as asked, or where the plan it replaced was placed, which it keeps.
        let placed = match placing {
            Some(placing) => Some(placing),
            None => self.kept_placing(project_id, &parameters).await,
        };
        let problem = self.placed_problem(&plan_id, placed.as_ref()).await?;
        let runs = match (&placed, &problem) {
            (None, _) => String::new(),
            (Some(placed), None) => format!(" It runs on {}.", placed.name),
            (Some(placed), Some(problem)) => format!(
                " It is placed on {}, which can't take it as it stands: {problem}",
                placed.name
            ),
        };
        let checkout = self.local_line(&task.id, local).await?;
        let place = format!("{preset}{checkout}{runs}{waits}");
        if held {
            return Ok(format!(
                "Changed {slug}'s plan.{place} It stays held until the person starts it; they see it as a card, so there's no need to describe the plan again."
            ));
        }
        if problem.is_some() {
            return Ok(format!(
                "Planned {slug}.{place} So it is held for the person rather than starting; they see it as a card, with why, so there's no need to describe the plan again."
            ));
        }
        if held_while_drafted || held_since {
            return Ok(format!(
                "Planned {slug}.{place} The person held it meanwhile, so it starts when they start it from its card; there's no need to describe the plan again."
            ));
        }
        if small {
            // A preset may replace these parts, and a small plan can explicitly have no reviewer.
            let (project, id) = (project_id.to_owned(), task.id.clone());
            let after = self.read(move |connection| after_merge_now(connection, (&project, &id)));
            let reviewed = reviewed(&parameters, &after.await?);
            let model = lead_model.as_deref().unwrap_or("its lightest model");
            return Ok(format!(
                "Planned {slug} as a small change: {place} It starts at once, on {model}, with no countdown. {reviewed}; the card in its thread says what it skipped, so there's no need to repeat it."
            ));
        }
        Ok(format!(
            "Planned {slug}.{place} It starts in 25 seconds unless the person holds or changes it; they see it as a card, so there's no need to describe the plan again."
        ))
    }
}

/// `propose_plan`.
pub(super) async fn propose_plan(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.propose(call)).await
}
