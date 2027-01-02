//! `change_lead`: a task's lead and reviewer put on other models, efforts or agents, as its team dialog does (`changeLead`,
//! packages/runtime/src/coordinator/coordinator.ts): from the lead's next turn, never in the one it is in; the reviewer until its
//! review round starts, from the next round during one, and once a review of it ran, for what ships next.

use althar_kit::errors::ErrorCode;
use althar_kit::js;
use althar_record::fields;
use althar_record::json::Json as Kept;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::state::words::passed_on;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_rt_workflow::plans::team_words::{TeamLine, team_changes};
use althar_rt_workflow::runs::carrying::{Picked, StepAnswer};
use althar_rt_workflow::runs::team::TeamAsked;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::acting::threads_saying;
use super::planner::{Named, Planner, Planning, parent_of, text};
use crate::picks::{Asked, Pick, Step};

/// Who is asked for: the lead, and the reviewer, or none.
struct Wanted {
    lead: Option<Step>,
    review: Option<Option<Step>>,
}

impl Planner {
    /// Whether a task's own step waits for a usage limit: the lead named takes that at once. A held review is the reviewer's, and
    /// the lead named for it changes from its next turn, as for any task at work.
    async fn is_held(&self, task_id: &str) -> Result<bool, Failure> {
        let task = task_id.to_owned();
        let held = self.read(move |connection| {
            let held = "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
              JOIN runs r ON r.id = e.run_id WHERE r.task_id = ?1 AND a.state = 'held' AND a.hold_reason = 'usage_limit'
              AND n.node_key <> 'review' LIMIT 1";
            first(connection, held, [&task], |_| Ok(()))
        });
        Ok(held.await?.is_some())
    }

    async fn wanted(&self, access: &Access, given: &Json) -> Result<Wanted, Failure> {
        let project = access.project_id.as_str();
        let lead = match given.field("lead") {
            None => None,
            Some(lead) => {
                let pick = Pick::of(lead);
                let step = self.picks.step_of(project, &pick, Asked::default());
                Some(step.await?)
            }
        };
        let review = match given.field("review") {
            None => None,
            Some(Json::Null) => Some(None),
            Some(review) => {
                let asked = Asked {
                    used: Some("the review"),
                    ..Asked::default()
                };
                Some(Some(
                    self.picks
                        .step_of(project, &Pick::of(review), asked)
                        .await?,
                ))
            }
        };
        Ok(Wanted { lead, review })
    }

    async fn releads(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let own = parent_of(&access).unwrap_or_default();
        let task = self
            .task_of(&access, text(&given, "task").unwrap_or(own))
            .await?;
        if given.field("lead").is_none() && given.field("review").is_none() {
            return Err(Failure::Refused(
                "Name the lead, the review, or both: what should change on the task.".to_owned(),
            ));
        }
        let Wanted { lead, review } = self.wanted(&access, &given).await?;
        let held = lead.is_some() && self.is_held(&task.id).await?;
        let mut said = Vec::new();
        let lead = match lead {
            Some(lead) if held => {
                said.push(self.hands_held(&access, &given, &task, lead).await?);
                None
            }
            lead => lead,
        };
        if lead.is_some() || review.is_some() {
            let wanted = Wanted { lead, review };
            said.extend(self.changes_team(&access, &given, &task, wanted).await?);
        }
        if said.is_empty() {
            said.push(format!(
                "Nothing changed: {} has that team already.",
                task.slug
            ));
        }
        self.tells_lead(&access, &given, &task).await?;
        Ok(Answer::Text(format!(
            "{} {}.",
            said.join(" "),
            threads_saying(&access, &task)
        )))
    }

    async fn names(&self) -> Result<ModelNames, Failure> {
        let names = ModelNames::read(&self.picks.limits).await;
        names.map_err(|error| self.failed(error))
    }

    /// The task's step held for a usage limit handed to the lead named, at once: what is said of it.
    async fn hands_held(
        &self,
        access: &Access,
        given: &Json,
        task: &Named,
        lead: Step,
    ) -> Result<String, Failure> {
        let to = (self.names().await?).of(&lead.agent_id, lead.model.as_deref());
        let picked = Picked {
            agent_id: lead.agent_id,
            account_id: None,
            model: lead.model,
            effort: lead.effort,
        };
        let payload = fields! {
            "taskId" => task.id.as_str(),
            "answer" => StepAnswer::Retry(picked.clone()).json(),
        };
        let command = self.command("task.hand_over_held", payload).await?;
        let handing = Box::pin(self.runs.hand_over_held(command, &task.id, picked));
        handing.await.map_err(|error| self.failed(error))?;
        let what = format!("Handed “{}” to {to}", task.title);
        let here = format!("handed this task’s held step to {to}");
        self.said_from(access, given, task, (what, &here), None)
            .await?;
        Ok(format!(
            "{}'s step, held for a usage limit, goes to {to} now.",
            task.slug
        ))
    }

    /// Changes who is on the task from its plan on: what is said of each change.
    async fn changes_team(
        &self,
        access: &Access,
        given: &Json,
        task: &Named,
        Wanted { lead, review }: Wanted,
    ) -> Result<Vec<String>, Failure> {
        let slug = &task.slug;
        let team = self.runs.team(&task.id, &task.thread_id).await;
        let Some(team) = team.map_err(|error| self.failed(error))? else {
            return Err(Failure::Refused(format!(
                "{slug} has no plan yet: propose_plan plans it, with its team."
            )));
        };
        let lead = lead.map(|lead| lead.planned("implement"));
        let review = match review {
            None => None,
            Some(Some(review)) => Some(review.planned("review")),
            Some(None) => team.review.map(|mut own: Kept| {
                own.set_before("skipped", true, &[]);
                own
            }),
        };
        let asked = TeamAsked {
            task_id: task.id.clone(),
            steps: lead.into_iter().chain(review).collect(),
            actor_id: self.parts.instance.coordinator_id.clone(),
            at_ship: false,
            word: true,
        };
        let changed = Box::pin(self.runs.change_team(asked)).await;
        let changed = changed.map_err(|error| self.not_changed(slug, error))?;
        let names = self.names().await?;
        let mut said = Vec::new();
        for line in team_changes(&changed, |step| {
            names.of(&step.agent_id, step.model.as_deref())
        }) {
            self.says_team(access, given, task, &line).await?;
            let did = line.said();
            let stop = if did.ends_with('.') { "" } else { "." };
            said.push(format!("{slug}: {did}{stop}"));
        }
        Ok(said)
    }

    /// Why its team stays as it is, in words where the runtime refused it.
    fn not_changed(&self, slug: &str, error: ActError) -> Failure {
        let refused = matches!(&error, ActError::Refused(code)
            if matches!(**code, ErrorCode::TaskRefused { .. } | ErrorCode::ReviewRefused { .. }));
        match refused {
            true => {
                let words = (self.parts.says.0)(error).words;
                Failure::Refused(format!("{slug}: {}", words.unwrap_or_default()))
            }
            false => self.failed(error),
        }
    }

    async fn says_team(
        &self,
        access: &Access,
        given: &Json,
        task: &Named,
        line: &TeamLine,
    ) -> Result<(), Failure> {
        let (verb, thing) = (line.verb(), &line.thing);
        let did = if line.removed { "Removed" } else { "Changed" };
        let what = format!("{did} {thing} on “{}”", task.title);
        let here = format!("{verb} {thing}");
        self.said_from(access, given, task, (what, &here), line.note)
            .await
    }

    /// What the new lead is told first goes to the thread after the change, so the lead that takes over reads it. Quiet, as
    /// message_lead's: its thread shows it as passed on once the lead reads it, never as something the person said.
    async fn tells_lead(&self, access: &Access, given: &Json, task: &Named) -> Result<(), Failure> {
        let body = js::trim(text(given, "message").unwrap_or_default());
        if body.is_empty() {
            return Ok(());
        }
        let from = self.own_title(access).await?;
        let words = passed_on(body, from.as_deref());
        let payload = fields! { "threadId" => task.thread_id.as_str(), "body" => body };
        let command = self.command("thread.send", payload).await?;
        let message = Message {
            quiet: true,
            ..Message::of(command, &task.thread_id, &words)
        };
        let sent = self.sessions.send(message).await;
        sent.map(drop).map_err(|_| {
            Failure::Refused(format!(
                "Althar couldn't pass that on to {}'s lead.",
                task.slug
            ))
        })
    }
}

/// `change_lead`.
pub(super) async fn change_lead(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.releads(call)).await
}
