//! The review after a merge (packages/runtime/src/workflow/reviews/mergeReviews.ts): that a pull request merged owes none,
//! where its task's plan names no reviewer for it. One that may owe a review is left undecided, for the runtime that can
//! run it.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

const NO_REVIEW_OWED: &str = "external_link.merge_review_not_owed";

/// Why a task's plan says a merge owes no review; none where it may owe one, or the plan can't be read, which is no evidence
/// that no reviewer was configured.
fn not_owed(connection: &Connection, task_id: &str) -> Result<Option<&'static str>, ReadError> {
    let plan: Option<String> = first(
        connection,
        "SELECT parameters FROM task_plans WHERE task_id = ?1 ORDER BY proposed_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(plan) = plan else {
        return Ok(Some("no_reviewer"));
    };
    let Ok(plan) = Json::parse(&plan) else {
        return Ok(None);
    };
    let Some(Json::List(steps)) = plan.get("steps") else {
        return Ok(None);
    };
    let is_true = |of: &Json, name: &str| of.get(name) == Some(&Json::Bool(true));
    let after_merge = is_true(&plan, "reviewAfterMerge");
    let review = steps
        .iter()
        .find(|step| step.text_of("key") == Some("review"));
    // Fast-lane plans deliberately skip the review before the merge while keeping their reviewer after it.
    let reviewed = review.is_some_and(|review| {
        review.text_of("agentId").is_some() && (after_merge || !is_true(review, "skipped"))
    });
    Ok(match (reviewed, after_merge) {
        (false, _) => Some("no_reviewer"),
        (true, false) => Some("before_ship"),
        (true, true) => None,
    })
}

/// A pull request of a task's merged. That no review is owed is a definitive decision, kept: choices made after must not
/// resurrect an earlier merge.
pub fn merged(
    writing: &Writing<'_>,
    system_id: &str,
    task_id: &str,
    url: &str,
) -> Result<(), ActError> {
    let decided: Option<(String, String, i64, &'static str)> = writing.read(|connection| {
        let owed = "SELECT 1 FROM merge_reviews WHERE url = ?1";
        let owed: Option<i64> = first(connection, owed, [url], |row| row.get(0))?;
        let link: Option<(String, String, i64, bool)> = first(
            connection,
            "SELECT id, project_id, revision, EXISTS (SELECT 1 FROM record_events
                WHERE aggregate_type = 'external_link' AND aggregate_id = l.id AND type = ?3) AS decided
                FROM external_links l WHERE task_id = ?1 AND kind = 'change' AND url = ?2 AND state = 'merged'
                ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [task_id, url, NO_REVIEW_OWED],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let why = not_owed(connection, task_id)?;
        Ok::<_, ActError>(match (owed, link, why) {
            (None, Some((id, project_id, revision, false)), Some(why)) => {
                Some((id, project_id, revision, why))
            }
            _ => None,
        })
    })?;
    if let Some((id, project_id, revision, reason)) = decided {
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type: AggregateType::ExternalLink,
            aggregate_id: &id,
            revision,
            kind: NO_REVIEW_OWED,
            payload: fields! { "url" => url, "reason" => reason },
            actor_id: system_id,
            command_id: None,
        })?;
    }
    Ok(())
}
