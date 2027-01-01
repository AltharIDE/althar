//! The person's explicit choice of a task's review after its merge, over its project's rule (`choose` and `beforeChange`): kept as a
//! fact, read as the merge is heard. Merges heard before it are decided first, under what was said until then: a choice changes
//! none of them. Reviews saved of earlier changes stand.

use std::collections::HashSet;

use althar_domain::AggregateType;
use althar_kit::errors::MergeReviewRefusedWhy;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields};
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::answering::refused;
use super::deciding::{Named, reviewer_of};
use super::record::{Row, rows_of};
use super::{Inner, MergeReviews};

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

/// Refused while a review waits for its merge: it reads the task's choice as that merge lands, so changing it for another of the
/// task's changes now would change that one's too. Once its head is kept, its choice is its own.
fn none_waits(connection: &Connection, task_id: &str) -> Result<HashSet<String>, ActError> {
    let reviews = rows_of(connection, task_id)?;
    if reviews.iter().any(Row::waits_for_merge) {
        return Err(refused(MergeReviewRefusedWhy::SavedWaiting));
    }
    Ok(reviews.into_iter().map(|row| row.url).collect())
}

/// Whether the task's review after its merge can still be chosen as `review`: its project, its revision, and what it says now.
fn may_choose(
    connection: &Connection,
    task_id: &str,
    review: Option<&str>,
) -> Result<(String, i64, Option<String>), ActError> {
    let task = "SELECT project_id, revision FROM tasks WHERE id = ?1";
    let task: Option<(String, i64)> = first(connection, task, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let (project, revision) = task.ok_or_else(|| refused(MergeReviewRefusedWhy::TaskGone))?;
    let reviewed = matches!(reviewer_of(connection, task_id)?, Named::By(..));
    if review == Some("review") && !reviewed {
        return Err(refused(MergeReviewRefusedWhy::NoReviewer));
    }
    let saved = none_waits(connection, task_id)?;
    if !still_to_merge(connection, task_id, &saved)? {
        return Err(refused(MergeReviewRefusedWhy::Merged));
    }
    Ok((project, revision, said_after_merge(connection, task_id)?))
}

impl MergeReviews {
    /// Whether the task is reviewed after it merges, `review` or `none`, or as its project's rule says, by `actor_id`. `prepare` is
    /// written with it, so no merge is heard between the two.
    pub(crate) async fn choose(
        &self,
        task_id: &str,
        (review, actor_id): (Option<String>, String),
        prepare: impl FnOnce(&Writing<'_>) -> Result<(), ActError> + Send + 'static,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let task = task_id.to_owned();
        let choosing = Box::pin(async {
            let (of, asked) = (task.clone(), review.clone());
            let may = inner.write(move |writing| {
                writing.read(|connection| may_choose(connection, &of, asked.as_deref()).map(drop))
            });
            may.await?;
            inner.reconcile(&task).await?;
            let of = task.clone();
            let choosing = inner.write(move |writing| {
                let (project_id, revision, was) =
                    writing.read(|connection| may_choose(connection, &of, review.as_deref()))?;
                prepare(writing)?;
                if was != review {
                    writing.record(&Fact {
                        project_id: Some(&project_id),
                        aggregate_type: AggregateType::Task,
                        aggregate_id: &of,
                        revision,
                        kind: "task.after_merge_review_set",
                        payload: fields! { "review" => review.map_or(Json::Null, Json::from) },
                        actor_id: &actor_id,
                        command_id: None,
                    })?;
                }
                touch_task(writing, &of)
            });
            choosing.await
        });
        inner.decisions.with_lock(task_id, choosing).await
    }

    /// Writes a change of when a task's review reads, once the merges heard before it are decided as its plan was.
    pub(crate) async fn before_change<T: Send + 'static>(
        &self,
        task_id: &str,
        change: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        let inner = &self.0;
        let task = task_id.to_owned();
        let changing = Box::pin(async {
            inner.reconcile(&task).await?;
            let of = task.clone();
            let changing = inner.write(move |writing| {
                writing.read(|connection| none_waits(connection, &of).map(drop))?;
                change(writing)
            });
            changing.await
        });
        inner.decisions.with_lock(task_id, changing).await
    }
}

impl Inner {
    /// The task's merges an earlier launch may have heard without deciding what each owes, decided now.
    async fn reconcile(&self, task_id: &str) -> Result<(), ActError> {
        let task = task_id.to_owned();
        let merged = self.read(move |connection| {
            let merged = "SELECT url FROM external_links WHERE task_id = ?1 AND kind = 'change' AND state = 'merged'";
            rows(connection, merged, [task], |row| row.get::<_, String>(0))
        });
        for url in merged.await? {
            self.merged(task_id, &url).await?;
        }
        Ok(())
    }
}
