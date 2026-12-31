//! What the person says of one task over its project's rules: whether its lead resolves its pull requests' conflicts
//! (packages/runtime/src/workflow/changes/changes.ts, `setResolveConflicts`), and whether it is reviewed after it merges
//! (workflow/reviews/mergeReviews.ts, `choose`).

use std::collections::HashSet;

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, MergeReviewRefusedWhy};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_read::thread::after_merge_now;
use althar_rt_store::cards::{touch_card, touch_task};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use crate::runs::reshaping::{Reshape, reshapes};

/// The task's own say on its lead resolving conflicts, or none for its project's. Whether it is newly on, so what conflicts now
/// is to be resolved (`Changes::resolves_conflicts`).
pub fn resolve_conflicts(
    writing: &Writing<'_>,
    by: &Reviser<'_>,
    envelope: &Envelope,
    task_id: &str,
    resolves: Option<bool>,
) -> Result<bool, ActError> {
    let found: Option<(String, Option<bool>)> = writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, resolve_conflicts FROM tasks WHERE id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let (project_id, was) = found.ok_or_else(|| ActError::not_found("task", task_id))?;
    if was == resolves {
        return Ok(false);
    }
    let rules = by.current(writing, &project_id)?.rules;
    let revision = writing.change(task_id, &set!("tasks"; "resolve_conflicts" => resolves))?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.conflicts_set",
        payload: fields! { "resolveConflicts" => resolves.map_or(Json::Null, Json::from) },
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    touch_card(writing, task_id)?;
    Ok(!rules.resolves_conflicts_for(was) && rules.resolves_conflicts_for(resolves))
}

/// Whether a review after the merge has a reviewer to do it: the task's latest plan names one, its step not skipped, or
/// kept for after the merge.
fn has_reviewer(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let sql = "SELECT parameters FROM task_plans WHERE task_id = ?1 ORDER BY proposed_at DESC, rowid DESC LIMIT 1";
    let kept: Option<String> = first(connection, sql, [task_id], |row| row.get(0))?;
    let Some(plan) = kept.and_then(|kept| Json::parse(&kept).ok()) else {
        return Ok(false);
    };
    let Some(Json::List(steps)) = plan.get("steps") else {
        return Ok(false);
    };
    let reviews = |step: &&Json| step.text_of("key") == Some("review");
    let on = |json: &Json, name: &str| json.get(name) == Some(&Json::Bool(true));
    Ok(steps.iter().find(reviews).is_some_and(|step| {
        step.text_of("agentId").is_some() && (!on(step, "skipped") || on(&plan, "reviewAfterMerge"))
    }))
}

/// Whether what the task ships next can still be told: one of its repositories' latest pull requests isn't merged, and has
/// no review saved.
fn still_to_merge(
    connection: &Connection,
    task_id: &str,
    saved: &HashSet<String>,
) -> Result<bool, ReadError> {
    let links: Vec<(String, String)> = rows(
        connection,
        "SELECT url, snapshot FROM external_links WHERE task_id = ?1 AND kind = 'change' ORDER BY created_at, rowid",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if links.is_empty() {
        return Ok(saved.is_empty());
    }
    // Each repository's open pull request, else its newest.
    let mut current: Vec<(String, String, Option<String>)> = Vec::new();
    for (url, snapshot) in links {
        let snapshot = Json::parse(&snapshot)
            .map_err(|error| ReadError::unreadable("a pull request's snapshot", error))?;
        let repository = match snapshot.get("repository") {
            Some(Json::List(parts)) => {
                let text = |part: &Json| match part {
                    Json::Text(part) => part.clone(),
                    _ => String::new(),
                };
                let parts: Vec<String> = parts.iter().map(text).collect();
                parts.join("/").to_lowercase()
            }
            _ => url.clone(),
        };
        let state = snapshot.text_of("state").map(str::to_owned);
        match current.iter_mut().find(|one| one.0 == repository) {
            Some(one) if one.2.as_deref() != Some("open") => *one = (repository, url, state),
            Some(_) => {}
            None => current.push((repository, url, state)),
        }
    }
    let mutable = |one: &(String, String, Option<String>)| {
        one.2.as_deref() != Some("merged") && !saved.contains(&one.1)
    };
    Ok(current.iter().any(mutable))
}

/// What the task says of its review after the merge, its latest word; none where it leaves it to its project.
fn said_after_merge(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let sql =
        "SELECT payload FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
        AND type = 'task.after_merge_review_set' ORDER BY sequence DESC LIMIT 1";
    let kept: Option<String> = first(connection, sql, [task_id], |row| row.get(0))?;
    let said = kept.and_then(|kept| Json::parse(&kept).ok());
    let review = said.as_ref().and_then(|said| said.text_of("review"));
    let known = review.filter(|review| matches!(*review, "review" | "none"));
    Ok(known.map(str::to_owned))
}

/// The reviewer of a task's latest plan, where it reads the work before the merge: what a review asked for after it waits for
/// instead. With whether the change is small, which it stays.
fn before_the_merge(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<(Json, bool)>, ReadError> {
    let sql = "SELECT parameters FROM task_plans WHERE task_id = ?1 ORDER BY proposed_at DESC, rowid DESC LIMIT 1";
    let kept: Option<String> = first(connection, sql, [task_id], |row| row.get(0))?;
    let Some(kept) = kept else {
        return Ok(None);
    };
    let plan = Json::parse(&kept).map_err(|error| ReadError::unreadable("a plan", error))?;
    let on = |name: &str| plan.get(name) == Some(&Json::Bool(true));
    let Some(Json::List(steps)) = plan.get("steps") else {
        return Ok(None);
    };
    let review = steps
        .iter()
        .find(|step| step.text_of("key") == Some("review"));
    let review = review.filter(|_| !on("reviewAfterMerge"));
    Ok(review.map(|review| (review.clone(), on("smallChange"))))
}

/// Whether a task is reviewed after it merges, whatever its project's rule, or as that says; what holds for it now. Asking for
/// one has a plan reviewed before its merge reviewed after it instead, in the same write, so a merge heard meanwhile never
/// finds the one without the other. One merged already is looked at under what was said before: the reviews' own, refused for
/// now. A review under way is stopped after ([`crate::runs::Runs::set_review_after_merge`]).
pub(crate) fn review_after_merge(
    writing: &Writing<'_>,
    actor_id: &str,
    task_id: &str,
    review: Option<&str>,
) -> Result<String, ActError> {
    let refused = |why| ActError::from(ErrorCode::MergeReviewRefused { why });
    let (project_id, revision, was) = writing.read(|connection| {
        let task: Option<(String, i64)> = first(
            connection,
            "SELECT project_id, revision FROM tasks WHERE id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let (project_id, revision) = task.ok_or_else(|| refused(MergeReviewRefusedWhy::TaskGone))?;
        if review == Some("review") && !has_reviewer(connection, task_id)? {
            return Err(refused(MergeReviewRefusedWhy::NoReviewer));
        }
        let reviews: Vec<(String, bool)> = rows(
            connection,
            "SELECT url, head IS NULL AND state IN ('owed', 'running') FROM merge_reviews WHERE task_id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if reviews.iter().any(|(_, waits)| *waits) {
            return Err(refused(MergeReviewRefusedWhy::SavedWaiting));
        }
        let saved = reviews.into_iter().map(|(url, _)| url).collect();
        if !still_to_merge(connection, task_id, &saved)? {
            return Err(refused(MergeReviewRefusedWhy::Merged));
        }
        let merged = "SELECT 1 FROM external_links WHERE task_id = ?1 AND kind = 'change' AND state = 'merged'";
        if first(connection, merged, [task_id], |_| Ok(()))?.is_some() {
            return Err(ActError::owed("a merge heard under what was said before"));
        }
        Ok((project_id, revision, said_after_merge(connection, task_id)?))
    })?;
    if review == Some("review")
        && let Some((step, is_small)) = writing
            .read(|connection| before_the_merge(connection, task_id).map_err(ActError::from))?
    {
        let change = Reshape {
            after_merge: Some(Some(step)),
            small_change: Some(is_small),
            ..Reshape::default()
        };
        reshapes(writing, (task_id, actor_id), &change)?;
    }
    if was.as_deref() != review {
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type: AggregateType::Task,
            aggregate_id: task_id,
            revision,
            kind: "task.after_merge_review_set",
            payload: fields! { "review" => review.map_or(Json::Null, Json::from) },
            actor_id,
            command_id: None,
        })?;
    }
    touch_task(writing, task_id)?;
    writing.read(|connection| {
        after_merge_now(connection, (&project_id, task_id)).map_err(ActError::from)
    })
}
