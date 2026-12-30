//! `start_artifact`: something the person wants to look at, made as an artifact (ADR-104, "Talking to an artifact"; `startArtifact`,
//! packages/runtime/src/coordinator/coordinator.ts). Its own chat, never a task on the board nor an aside, draws it and publishes
//! it, and it shows among the project's artifacts from the moment it starts, where the person opens it and talks to it. The same
//! title from the same session starts it once.

use althar_kit::js;
use althar_record::json::{Json as Kept, sha256_hex};
use althar_record::{Envelope, fields};
use althar_rt_place::projects::tasks::{CreatedTask, NewTask, Shelf};
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::task_title::TITLE_LENGTH;
use althar_rt_workflow::plans::{On, Proposal};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, text, turn_of};
use super::starting::{discarded_before, left_theirs};
use crate::picks::{Asked, Pick, Step};

/// An artifact's chat, made to start.
struct Drawn {
    created: CreatedTask,
    lead: Step,
    title: String,
}

impl Planner {
    async fn start_drawing(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let pick = Pick::of(given.field("lead").unwrap_or(&Json::Null));
        let lead = self
            .picks
            .step_of(&access.project_id, &pick, Asked::default());
        let lead = lead.await?;
        self.parts.not_a_review(&access).await?;
        let title = js::trim(text(&given, "title").unwrap_or_default());
        let title = js::slice_to(title, TITLE_LENGTH);
        if title.is_empty() {
            return Err(Failure::Refused(
                "Give the artifact a title: what it is, in a few words.".to_owned(),
            ));
        }
        let lower = title.to_lowercase();
        let digest = sha256_hex(&format!("{}\0artifact\0{lower}", access.session_id));
        let payload = fields! { "title" => lower, "artifact" => true };
        let envelope = Envelope {
            command_id: format!("cmd_{}", &digest[..32]),
            ..self.command("task.create", payload).await?
        };
        let command_id = envelope.command_id.clone();
        let request = text(&given, "request").map(str::to_owned);
        let chat = NewTask {
            description: request.clone(),
            request,
            draft: true,
            plain: true,
            shelf: Shelf::Artifact(None),
            ..NewTask::called(envelope, &access.project_id, &title)
        };
        let made = self.tasks.create(None, chat);
        let created = self.planning.with_lock(&command_id, made).await;
        let created = created.map_err(|error| self.failed(error))?;
        let (planning, task_id) = (self.planning.clone(), created.task_id.clone());
        let drawn = Drawn {
            created,
            lead,
            title,
        };
        let drawing = planning.with_lock(&task_id, self.draws(&access, &given, drawn));
        drawing.await.map(Answer::Text)
    }

    async fn draws(&self, access: &Access, given: &Json, drawn: Drawn) -> Result<String, Failure> {
        let Drawn {
            created,
            lead,
            title,
        } = drawn;
        match self.task_of(access, &created.task_id).await?.state.as_str() {
            "draft" => {}
            "abandoned" => return Ok(discarded_before(&title)),
            _ => {
                return Ok(format!("{title} is being drawn already, in its own chat."));
            }
        }
        // Called again, unsure the first worked, the plan it made stands, whatever the person did with it since; nor is one
        // they hold or changed replaced, or started.
        let asked = Json::Array(vec![
            Json::String(created.task_id.clone()),
            Json::String("start_artifact".to_owned()),
            given.clone(),
        ]);
        let proposal = sha256_hex(&written(&asked));
        if let Some(made) = self.plan_of_call(&created.task_id, &proposal).await? {
            return Ok(match made.held {
                true => format!(
                    "{title} is planned already, so nothing changed: it is held, and starts when the person starts it from its card."
                ),
                false => format!(
                    "{title} is planned already, so nothing changed: its chat starts when its countdown ends, unless the person holds or changes it."
                ),
            });
        }
        let by = &self.parts.instance.coordinator_id;
        let reason = given.field("lead").and_then(|lead| text(lead, "reason"));
        let plan = Proposal {
            project_id: access.project_id.clone(),
            task_id: created.task_id.clone(),
            steps: vec![lead.planned("implement")],
            reason: reason.map(str::to_owned),
            actor_id: by.clone(),
            here: true,
            aside: true,
            proposal: Some(proposal),
            ..Proposal::default()
        };
        let proposed = self.plans.propose_sparing(plan).await;
        let plan_id = (proposed.map_err(|error| self.failed(error))?)
            .map_err(|theirs| left_theirs(&title, theirs))?;
        let started = self.plans.start(&plan_id, by, On::AsPlaced).await;
        started.map_err(|error| self.failed(error))?;
        // The thread that started it shows it, as its chat draws it and once it is drawn (ADR-104). Of the turn that called
        // it, so it stands under what that turn says rather than in one of its own.
        let at = At {
            session_id: Some(access.session_id.clone()),
            delivery_id: turn_of(access).map(str::to_owned),
            ..At::of(&access.project_id, &access.thread_id)
        };
        let shown = content!(Artifact;
            "taskId" => created.task_id,
            "threadId" => created.thread_id,
            "projectId" => access.project_id.as_str(),
            "title" => title.as_str(),
            "version" => Kept::Null,
        );
        self.write(move |writing| add_item(writing, &at, &shown))
            .await?;
        Ok(format!(
            "Started the artifact {title}: its own chat draws it now. It shows in this thread as a picture, under what you say, and in the project's Artifacts, where the person opens it and talks to it. It is not a task or an aside. Say so in a sentence, without repeating its title or what it will show at length; don't draw it yourself."
        ))
    }
}

/// `start_artifact`.
pub(super) async fn start_artifact(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.start_drawing(call).await
}
