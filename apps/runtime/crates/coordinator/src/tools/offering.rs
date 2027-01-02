//! `offer_review`: a review offered to a task whose work turned real with none (`offerReview`, packages/runtime/src/
//! coordinator/coordinator.ts; `offerable`, workflow/reviews/offer.ts): a line of the thread it is called from, with Add and
//! No thanks. Never by a rule, but where what the person said makes the work a real change. It adds nothing by itself.
//! Turned down, it isn't offered again; one that stands isn't offered twice.

use althar_domain::AggregateType;
use althar_record::json::Json as Kept;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields};
use althar_rt_place::agents::accounts::limits::{Choice, Ranking};
use althar_rt_read::standing::review_offered;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use serde_json::Value;

use super::planner::{Named, Planner, Planning, parent_of, text};
use crate::picks::{Asked, Pick, Step};

/// Where a task stands to be offered a review.
enum Stands {
    /// Its plan hasn't started: the person is shown its team as it is.
    Unstarted,
    Closed,
    /// It reviews another's pull request: it has no work of its own to review.
    Reads,
    /// It has one.
    Reviewed(Step),
    Merged,
    /// The person turned one down.
    Declined,
    /// One is offered already.
    Offered(Step),
    /// Nothing is in the way; who leads it.
    Free {
        lead: Step,
    },
}

fn step(kept: &Value) -> Step {
    let text = |name: &str| kept.get(name).and_then(Value::as_str).map(str::to_owned);
    Step {
        agent_id: text("agentId").unwrap_or_default(),
        model: text("model"),
        effort: text("effort"),
    }
}

/// The state its card shows of its pull requests: the open one's, else its latest's.
fn shown(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let states = "SELECT json_extract(snapshot, '$.state') FROM external_links WHERE task_id = ?1 AND kind = 'change'
      ORDER BY created_at, rowid";
    let states: Vec<Option<String>> = rows(connection, states, [task_id], |row| row.get(0))?;
    let mut states: Vec<String> = states.into_iter().flatten().collect();
    let open = states.iter().position(|state| state == "open");
    Ok(match open {
        Some(at) => Some(states.swap_remove(at)),
        None => states.pop(),
    })
}

fn stands(connection: &Connection, task: &Named) -> Result<Stands, ReadError> {
    let plan = "SELECT p.state = 'accepted', p.parameters, k.state = 'open' FROM task_plans p JOIN tasks k ON k.id = p.task_id
      WHERE p.task_id = ?1 AND p.state IN ('proposed', 'accepted') ORDER BY p.proposed_at DESC LIMIT 1";
    let plan: Option<(bool, String, bool)> = first(connection, plan, [&task.id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let Some((_, parameters, is_open)) = plan.filter(|(started, _, _)| *started) else {
        return Ok(Stands::Unstarted);
    };
    let parameters: Value = serde_json::from_str(&parameters).unwrap_or_default();
    let steps = parameters.get("steps").and_then(Value::as_array);
    let steps = steps.map(Vec::as_slice).unwrap_or_default();
    let is = |one: &Value, name: &str| one.get(name).and_then(Value::as_bool).unwrap_or(false);
    let keyed = |key: &str| {
        let mut all = steps.iter();
        all.find(|one| one["key"] == key && (key != "review" || !is(one, "skipped")))
    };
    if !is_open {
        return Ok(Stands::Closed);
    }
    if is(&parameters, "reads") {
        return Ok(Stands::Reads);
    }
    if let Some(review) = keyed("review") {
        return Ok(Stands::Reviewed(step(review)));
    }
    let shown = shown(connection, &task.id)?;
    if shown.as_deref() == Some("merged") {
        return Ok(Stands::Merged);
    }
    let Some(lead) = keyed("implement") else {
        return Ok(Stands::Closed);
    };
    let declined = "SELECT 1 FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
      AND type = 'task.review_offer_declined' LIMIT 1";
    if first(connection, declined, [&task.id], |_| Ok(()))?.is_some() {
        return Ok(Stands::Declined);
    }
    let offered = review_offered(connection, &task.id, steps, shown.as_deref())?;
    Ok(match offered {
        Some(offered) => Stands::Offered(step(&offered)),
        None => Stands::Free { lead: step(lead) },
    })
}

impl Stands {
    /// What the tool answers where none is to be offered; none where one is.
    fn told(&self, slug: &str, names: &ModelNames) -> Option<Result<Answer, Failure>> {
        let named = |step: &Step| names.of(&step.agent_id, step.model.as_deref());
        let refused = |words: String| Some(Err(Failure::Refused(words)));
        match self {
            Self::Unstarted => refused(format!(
                "{slug}'s plan hasn't started: its card shows its team to the person, and change_lead puts a review on it now."
            )),
            Self::Closed => refused(format!("{slug} isn't open.")),
            Self::Reads => refused(format!(
                "{slug} reviews someone else's pull request: it has no work of its own to review."
            )),
            Self::Reviewed(review) => refused(format!(
                "{slug} has a review already, by {}: change_lead changes its reviewer.",
                named(review)
            )),
            Self::Merged => refused(format!(
                "{slug} is merged: a review now is one after the merge."
            )),
            Self::Declined => refused(format!(
                "The person turned down a review of {slug}: it isn't offered again. Where they ask for one now, add it with change_lead."
            )),
            Self::Offered(review) => Some(Ok(Answer::Text(format!(
                "A review of {slug} by {} is offered already: it waits on the person.",
                named(review)
            )))),
            Self::Free { .. } => None,
        }
    }
}

/// The offer, as the task's record keeps it, and as its line in a thread holds it.
struct Offer {
    project_id: String,
    task: Named,
    review: Step,
    at: At,
    actor_id: String,
}

impl Offer {
    fn step(&self) -> Vec<(String, Kept)> {
        let step = fields! {
            "agentId" => self.review.agent_id.as_str(),
            "model" => self.review.model.clone(),
            "effort" if self.review.effort.clone(),
        };
        match step {
            Kept::Fields(fields) => fields,
            _ => Vec::new(),
        }
    }

    /// Makes it, where nothing came in its way since it was looked for; else how the task stands now.
    fn make(&self, writing: &Writing<'_>) -> Result<Stands, ActError> {
        let task = &self.task;
        let now = writing.read(|connection| {
            let revision = "SELECT revision FROM tasks WHERE id = ?1";
            let revision = first(connection, revision, [&task.id], |row| row.get(0))?;
            Ok::<_, ActError>((stands(connection, task)?, revision))
        })?;
        let (now @ Stands::Free { .. }, revision) = now else {
            return Ok(now.0);
        };
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type: AggregateType::Task,
            aggregate_id: &task.id,
            revision: revision.unwrap_or(1),
            kind: "task.review_offered",
            payload: Kept::Fields(self.step()),
            actor_id: &self.actor_id,
            command_id: None,
        })?;
        // The line stands where the person is talking: the task's own thread from its lead, the coordinator's from it.
        let title = match self.at.thread_id == task.thread_id {
            true => "Add a review?".to_owned(),
            false => format!("Add a review of “{}”?", task.title),
        };
        let mut offer: Vec<(String, Kept)> = vec![
            ("kind".to_owned(), "review".into()),
            ("projectId".to_owned(), self.project_id.as_str().into()),
            ("taskId".to_owned(), task.id.as_str().into()),
        ];
        offer.extend(self.step());
        let notice = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "offer" => Kept::Fields(offer),
        );
        add_item(writing, &self.at, &notice)?;
        touch_card(writing, &task.id)?;
        Ok(now)
    }
}

impl Planner {
    /// Who reads a task's work: the one named, else the best the project's rules leave beside its lead.
    async fn offered_by(
        &self,
        project_id: &str,
        pick: Option<&Json>,
        lead: &Step,
    ) -> Result<Step, Failure> {
        if let Some(pick) = pick {
            let used = Asked {
                used: Some("the review"),
                ..Asked::default()
            };
            return self.picks.step_of(project_id, &Pick::of(pick), used).await;
        }
        let ranking = Ranking {
            project_id: Some(project_id),
            other: Some(Choice {
                agent_id: &lead.agent_id,
                model: lead.model.as_deref(),
            }),
            ..Ranking::default()
        };
        let free = self.picks.limits.free(ranking).await.unwrap_or_default();
        let free = free.ok_or_else(|| {
            Failure::Refused(
                "No agent can review it now: each is out of usage or signed out.".to_owned(),
            )
        })?;
        Ok(Step {
            agent_id: free.agent_id,
            model: free.model,
            effort: None,
        })
    }

    async fn offers(&self, access: &Access, given: &Json) -> Result<Answer, Failure> {
        let reference = text(given, "task").or(parent_of(access));
        let reference = reference.ok_or_else(|| {
            Failure::Refused("Name the task: its slug, as list_tasks shows it.".to_owned())
        })?;
        let task = self.task_of(access, reference).await?;
        let names = ModelNames::read(&self.picks.limits).await;
        let names = names.map_err(|error| self.failed(error))?;
        let of = task.clone();
        let stands = self.read(move |connection| stands(connection, &of)).await?;
        if let Some(told) = stands.told(&task.slug, &names) {
            return told;
        }
        let Stands::Free { lead } = stands else {
            return Err(Failure::Refused(format!("{} isn't open.", task.slug)));
        };
        let project_id = access.project_id.as_str();
        let pick = given.field("review").filter(|pick| **pick != Json::Null);
        let review = self.offered_by(project_id, pick, &lead).await?;
        let (slug, by) = (
            task.slug.clone(),
            names.of(&review.agent_id, review.model.as_deref()),
        );
        let offer = Offer {
            project_id: project_id.to_owned(),
            task,
            review,
            at: At::of(project_id, &access.thread_id),
            actor_id: self.parts.instance.coordinator_id.clone(),
        };
        let made = self.write(move |writing| offer.make(writing)).await?;
        made.told(&slug, &names).unwrap_or_else(|| {
            Ok(Answer::Text(format!(
                "Offered {slug} a review by {by}: a line in your thread with Add and No thanks. Nothing is added until the person adds it."
            )))
        })
    }
}

/// `offer_review`.
pub(super) async fn offer_review(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let given = call.input.unwrap_or(Json::Null);
    planning.get()?.offers(&call.access, &given).await
}
