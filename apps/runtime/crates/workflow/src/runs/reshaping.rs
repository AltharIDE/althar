//! What a task's plan says beside its team, changed at any time (`reshape` and `declineReview`, packages/runtime/src/workflow/
//! runs/planChanges.ts): how it ends, whether its review waits for the merge, and whether it is a small change. Its plan, its
//! plan's run and its latest say the same after.

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, fields};
use althar_rt_read::thread::after_merge_now;
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;

use super::Runs;
use super::following::{Follows, planned};
use crate::changes::ship::parameters::is;

/// What changes of a plan: what isn't said stays.
#[derive(Clone, Debug, Default)]
pub struct Reshape {
    /// How it ends: `here`, `draft`, `ready` or `none`, or as nothing says, on its branch.
    pub end: Option<Option<String>>,
    /// Whether that is the person's choice, rather than the project's rule taken as it stood.
    pub chosen: Option<bool>,
    /// The review that reads it once it merged, as a plan's step; or no such review.
    pub after_merge: Option<Option<Json>>,
    pub small_change: Option<bool>,
}

/// How a plan ends, as its parameters say it; none where they say nothing.
pub(super) fn ending_of(plan: &Json) -> Option<&str> {
    plan.text_of("end").or(is(plan, "here").then_some("here"))
}

fn is_pull_request(end: Option<&str>) -> bool {
    matches!(end, Some("draft" | "ready"))
}

fn stays(end: Option<&str>) -> bool {
    matches!(end, Some("none" | "here"))
}

impl Reshape {
    /// Whether nothing of it would change on a plan that ends so already.
    fn is_same(&self, was: Option<&str>, chosen: bool) -> bool {
        let same_end = self.end.as_ref().is_none_or(|end| {
            end.as_deref() == was && self.chosen.is_none_or(|asked| asked == chosen)
        });
        same_end && self.after_merge.is_none() && self.small_change.is_none()
    }

    /// Its parameters so changed, which ended as `was`, at `now`.
    fn over(&self, before: &Json, was: Option<&str>, now: &str) -> Json {
        let mut plan = before.clone();
        let [here, end, chosen, after, ships, kept_open, reviews_from] = [
            "here",
            "end",
            "endChosen",
            "reviewAfterMerge",
            "ships",
            "keptOpen",
            "reviewsFrom",
        ]
        .map(|name| plan.remove(name));
        let mut put = |name: &str, value: Option<Json>| {
            if let Some(value) = value {
                plan.set_before(name, value, &[]);
            }
        };
        let asked = self.end.as_ref().map(Option::as_deref);
        // Here: nothing goes up until it ships; else its ending, with nothing more of staying here.
        match asked {
            None => {
                put("here", here);
                put("end", end);
            }
            Some(Some("here")) => {
                put("end", Some(Json::Null));
                put("here", Some(Json::Bool(true)));
            }
            Some(end) => put("end", Some(end.map_or(Json::Null, Json::from))),
        }
        let was_chosen = chosen == Some(Json::Bool(true));
        let chosen = asked.and(self.chosen).unwrap_or(was_chosen);
        put("endChosen", chosen.then_some(Json::Bool(true)));
        // A change stepped back from its pull request to its branch (into prototyping, or a chat) keeps that pull request as it
        // is: marked, so nothing pushes to it until it ends in one again. Back in one, its next review reads the whole change,
        // from where it started, not from what a review read before it stepped back.
        let asked = asked.flatten();
        let to_pull_request = is_pull_request(asked);
        let was_kept = kept_open == Some(Json::Bool(true));
        put(
            "keptOpen",
            match stays(asked) && is_pull_request(was) {
                true => Some(Json::Bool(true)),
                false => kept_open.filter(|_| !to_pull_request),
            },
        );
        put(
            "reviewsFrom",
            match to_pull_request && was_kept {
                true => Some(now.into()),
                false => reviews_from,
            },
        );
        put("ships", ships.map(|ships| self.ships_over(ships)));
        match &self.after_merge {
            None => put("reviewAfterMerge", after),
            Some(None) => {}
            // Its reviewer's row skipped, so nothing waits on it before the merge.
            Some(Some(step)) => {
                put("reviewAfterMerge", Some(Json::Bool(true)));
                let mut steps = match before.get("steps") {
                    Some(Json::List(steps)) => steps.clone(),
                    _ => Vec::new(),
                };
                steps.retain(|step| step.text_of("key") != Some("review"));
                let mut step = step.clone();
                step.set_before("key", "review", &[]);
                step.set_before("skipped", true, &[]);
                steps.push(step);
                put("steps", Some(steps.into()));
            }
        }
        let reads_after = matches!(self.after_merge, Some(Some(_))) && !is(before, "smallChange");
        let small = self.small_change.or(reads_after.then_some(false));
        put("smallChange", small.map(Json::Bool));
        plan
    }

    /// A Ship under way as its task comes to stay here sends nothing; one that goes back to ending elsewhere sends again.
    fn ships_over(&self, mut ships: Json) -> Json {
        let [stays, open_draft] = ["stays", "openDraft"]
            .map(|name| ships.remove(name) == Some(Json::Bool(true)) && self.end.is_none());
        if open_draft {
            ships.set_before("openDraft", true, &[]);
        }
        if stays
            || self
                .end
                .as_ref()
                .is_some_and(|end| end.as_deref() == Some("here"))
        {
            ships.set_before("stays", true, &[]);
        }
        ships
    }
}

/// A task's state; refused where it isn't there, or was abandoned.
pub(super) fn stands(writing: &Writing<'_>, task_id: &str) -> Result<String, ActError> {
    let state: Option<String> = writing.read(|connection| {
        let state = "SELECT state FROM tasks WHERE id = ?1";
        first(connection, state, [task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    match state.as_deref() {
        None => Err(ActError::not_found("task", task_id)),
        Some("abandoned") => Err(refused(TaskRefusal::Abandoned)),
        Some(_) => Ok(state.unwrap_or_default()),
    }
}

pub(super) fn refused(why: TaskRefusal) -> ActError {
    ErrorCode::TaskRefused { why }.into()
}

fn reshapes(
    writing: &Writing<'_>,
    (task_id, actor_id): (&str, &str),
    change: &Reshape,
) -> Result<Option<String>, ActError> {
    stands(writing, task_id)?;
    let plan = writing.read(|connection| planned(connection, task_id).map_err(ActError::from))?;
    let Some(plan) = plan else {
        return Err(refused(TaskRefusal::NoLead));
    };
    let before = plan.parameters()?;
    let was = ending_of(&before).map(str::to_owned);
    if change.is_same(was.as_deref(), is(&before, "endChosen")) {
        return Ok(was);
    }
    let now = writing.timestamp()?;
    let after = change.after_merge.clone().flatten();
    let said = || {
        fields! {
            "end" => change.end.clone().flatten(),
            "afterMerge" => after.clone(),
        }
    };
    let kept = |parameters: &Json| change.over(parameters, was.as_deref(), &now);
    plan.keeps(writing, &kept(&before), (actor_id, said()))?;
    let follow = writing.read(|connection| {
        Follows::of(connection, task_id, Some(&plan.id)).map_err(ActError::from)
    })?;
    for run in follow {
        let parameters = kept(&run.kept.parameters()?);
        run.kept.keeps(writing, &parameters, (actor_id, said()))?;
    }
    touch_card(writing, task_id)?;
    Ok(was)
}

impl Runs {
    /// Changes how a task ends, whether its review waits for the merge, or whether it is small: how it ended before.
    pub async fn reshape(
        &self,
        task_id: &str,
        actor_id: &str,
        change: Reshape,
    ) -> Result<Option<String>, ActError> {
        let (task, actor) = (task_id.to_owned(), actor_id.to_owned());
        let after = change.after_merge.is_some();
        let writes = move |writing: &Writing<'_>| reshapes(writing, (&task, &actor), &change);
        // When its review reads changes for the merges to come: those heard before are decided as its plan was.
        if after {
            return (self.0.merge_reviews).before_change(task_id, writes).await;
        }
        self.0.write(writes).await
    }

    /// The person's own word on whether a task is reviewed after it merges, `review` or `none`, or as its project's rule says.
    /// Reviewed after, its plan's review waits for the merge from now, and one under way before it stops. What holds for it now.
    pub async fn review_after_merge(
        &self,
        task_id: &str,
        review: Option<&str>,
        actor_id: &str,
    ) -> Result<String, ActError> {
        let (task, actor, asked) = (
            task_id.to_owned(),
            actor_id.to_owned(),
            review == Some("review"),
        );
        let prepares = move |writing: &Writing<'_>| {
            let plan =
                writing.read(|connection| planned(connection, &task).map_err(ActError::from))?;
            let Some(plan) = plan.filter(|_| asked) else {
                return Ok(());
            };
            let before = plan.parameters()?;
            if is(&before, "reviewAfterMerge") {
                return Ok(());
            }
            let Some(Json::List(steps)) = before.get("steps") else {
                return Ok(());
            };
            let Some(step) = steps
                .iter()
                .find(|step| step.text_of("key") == Some("review"))
            else {
                return Ok(());
            };
            let change = Reshape {
                after_merge: Some(Some(step.clone())),
                small_change: Some(is(&before, "smallChange")),
                ..Reshape::default()
            };
            reshapes(writing, (&task, &actor), &change).map(drop)
        };
        let choice = (review.map(str::to_owned), actor_id.to_owned());
        (self.0.merge_reviews)
            .choose(task_id, choice, prepares)
            .await?;
        let task = task_id.to_owned();
        let holds = self.0.read(move |connection| {
            let of = "SELECT project_id FROM tasks WHERE id = ?1";
            let project: Option<String> = first(connection, of, [&task], |row| row.get(0))?;
            after_merge_now(connection, (&project.unwrap_or_default(), &task))
        });
        let holds = holds.await?;
        if asked {
            // A command of its own, which no part of the person's is.
            let said = Envelope {
                command_id: self.0.ledger.making().id_as("cmd")?,
                command_type: "task.skip_review",
                actor_id: actor_id.to_owned(),
                on_behalf_of: None,
                device_id: self.0.instance.device_id.clone(),
                aggregate_id: None,
                payload: fields! { "taskId" => task_id },
            };
            self.skip_review(task_id, said).await?;
        }
        Ok(holds)
    }

    /// Turns down the review a task was offered: kept once, so it isn't offered again.
    pub async fn decline_review(&self, task_id: &str, actor_id: &str) -> Result<(), ActError> {
        let (task, actor) = (task_id.to_owned(), actor_id.to_owned());
        self.0
            .write(move |writing| {
                let (of, known) = writing.read(|connection| {
                    let of = "SELECT project_id, revision FROM tasks WHERE id = ?1";
                    let of: Option<(String, i64)> = first(connection, of, [&task], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })?;
                    let known = "SELECT 1 FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
                      AND type = 'task.review_offer_declined' LIMIT 1";
                    let known = first(connection, known, [&task], |_| Ok(()))?;
                    Ok::<_, ActError>((of, known))
                })?;
                let Some((project, revision)) = of else {
                    return Err(ActError::not_found("task", &task));
                };
                if known.is_some() {
                    return Ok(());
                }
                writing.record(&Fact {
                    project_id: Some(&project),
                    aggregate_type: AggregateType::Task,
                    aggregate_id: &task,
                    revision,
                    kind: "task.review_offer_declined",
                    payload: fields! {},
                    actor_id: &actor,
                    command_id: None,
                })?;
                touch_card(writing, &task)
            })
            .await
    }
}
