//! What the coordinator or a lead does of a task's own review, as its menu and its card do (packages/runtime/src/coordinator/
//! taskActions.ts, `skipReview`, `reviewAfterMerge` and `answerAfterMerge`): skips it, has it after the merge, or answers what
//! one after a merge found.

use althar_record::fields;
use althar_rt_workflow::changes::ship::rerouting::Rerouting;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::acting::threads_saying;
use super::planner::{Named, Planner, Planning, text};

/// What a task's review after its merge comes to, by what holds for it: of its own say, or of its project's rule.
fn after_merge_words(is_its_own: bool, holds: &str) -> String {
    let rule = match holds {
        "none" if is_its_own => return "it isn’t reviewed after it merges".to_owned(),
        "none" => return "the project’s rule requests no review after the merge".to_owned(),
        "all" => "any finding comes back",
        _ => "only blocking and major findings come back",
    };
    match is_its_own {
        true => format!("it is reviewed after it merges, and {rule}"),
        false => format!("requested after-merge reviews follow the project’s rule: {rule}"),
    }
}

impl Planner {
    /// Skips the review of a task's work under way.
    async fn skips_review(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let payload = fields! { "taskId" => task.id.as_str() };
        let by = self.actor_of(access);
        let said = self.moves.said("task.skip_review", payload, &by);
        let said = said.map_err(|error| self.failed(error))?;
        let skipped = Box::pin(self.runs.skip_review(&task.id, said)).await;
        skipped.map_err(|error| self.unchanged(slug, error))?;
        let what = format!("Skipped the review of “{}”", task.title);
        let line = (what, "skipped this task’s review");
        self.said_on(access, given, &task, line).await?;
        Ok(format!(
            "Skipped {slug}'s review: it is ready once its lead is done, with no review. {}.",
            threads_saying(access, &task)
        ))
    }

    /// Whether a task is reviewed after it merges, or by its project's rule.
    async fn reviews_after_merge(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let (slug, title) = (&task.slug, &task.title);
        let review = text(given, "review").filter(|review| *review != "project");
        let by = self.actor_of(access);
        let set = Box::pin(self.runs.review_after_merge(&task.id, review, &by)).await;
        let holds = set.map_err(|error| self.unchanged(slug, error))?;
        let line = match review {
            Some("none") => (
                format!("No review after “{title}” merges"),
                "dropped its review after the merge",
            ),
            Some(_) => (
                format!("A review after “{title}” merges"),
                "kept a review after the merge",
            ),
            None => (
                format!("“{title}”’s review after its merge goes by the project’s rule"),
                "left its review after the merge to the project’s rule",
            ),
        };
        self.said_on(access, given, &task, line).await?;
        Ok(format!(
            "{slug}: {}. {}.",
            after_merge_words(review.is_some(), &holds),
            threads_saying(access, &task)
        ))
    }

    /// Ships a fix of what a review after a merge found, once the turn that makes it is over: its route is read then, when what
    /// waits for Ship is the fix.
    async fn ships_fix(self, access: Access, task: Named) {
        let of = (access.project_id.as_str(), task.id.as_str());
        let route = self.agent_route(of, &Rerouting::default()).await;
        let shipped = match route {
            Ok(route) => {
                let (changes, cause) = (&self.moves.changes, self.caused(&access));
                Box::pin(changes.ship(cause, task.id.clone(), None, Some(route)))
                    .await
                    .map_err(|error| self.unchanged(&task.slug, error))
            }
            Err(failure) => Err(failure),
        };
        if let Err(failure) = shipped {
            tracing::warn!(?failure, "Could not ship a fix after a merge");
        }
    }

    /// Answers what a task's review after a merge found, as its Fix it and Leave it do.
    async fn answers_after_merge(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let (slug, title) = (&task.slug, &task.title);
        if text(given, "answer") == Some("leave") {
            let left = self.merge_reviews.leave(&task.id, None).await;
            left.map_err(|error| self.unchanged(slug, error))?;
            let what = format!("Left what the review after the merge found on “{title}”");
            let line = (what, "left what the review after the merge found");
            self.said_on(access, given, &task, line).await?;
            return Ok(format!(
                "Left what the review after the merge found on {slug}: its findings close, and stay in its thread. {}.",
                threads_saying(access, &task)
            ));
        }
        let ships = Box::pin(self.clone().ships_fix(access.clone(), task.clone()));
        let fixing = Box::pin(self.merge_reviews.fix(&task.id, None, ships)).await;
        fixing.map_err(|error| self.unchanged(slug, error))?;
        let what = format!("Fix it on what the review after the merge found on “{title}”");
        let line = (
            what,
            "asked its lead to fix what the review after the merge found",
        );
        self.said_on(access, given, &task, line).await?;
        Ok(format!(
            "{slug}'s lead has what the review after the merge found, as the person's word: once its turn is over, its fix ships as a new pull request after the merged one. {}.",
            threads_saying(access, &task)
        ))
    }
}

/// `skip_review`.
pub(super) async fn skip_review(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.skips_review(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `review_after_merge`.
pub(super) async fn review_after_merge(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.reviews_after_merge(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `answer_review_after_merge`.
pub(super) async fn answer_review_after_merge(
    planning: Planning,
    call: Call,
) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.answers_after_merge(&call.access, &given).await;
    said.map(Answer::Text)
}

#[cfg(test)]
mod tests {
    use super::after_merge_words;

    #[test]
    fn a_review_after_the_merge_is_said_by_whose_word_it_goes() {
        assert_eq!(
            after_merge_words(true, "major"),
            "it is reviewed after it merges, and only blocking and major findings come back"
        );
        assert_eq!(
            after_merge_words(true, "none"),
            "it isn’t reviewed after it merges"
        );
        assert_eq!(
            after_merge_words(false, "all"),
            "requested after-merge reviews follow the project’s rule: any finding comes back"
        );
        assert_eq!(
            after_merge_words(false, "none"),
            "the project’s rule requests no review after the merge"
        );
    }
}
