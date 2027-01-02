//! What a reviewer found of what merged (`report_review` on its thread): kept, said in the task's thread, and brought back to the
//! person where the rule says so. Its session goes once its turn is over, its copy with it, and the next owed starts.

use std::time::Duration;

use althar_git::GitFailed;
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::sql;
use althar_rt_place::policy::review_instructions::{instructions_of, of_merged};
use althar_rt_place::worktrees::review_copy::{MERGE_REVIEW, merge_copy_of};
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::record::{Row, row_of, rows_of, thread_of};
use super::{Inner, MergeReviews};
use crate::runs::tools::{NO_REVIEW, followed, refuses};

/// How long a reviewer done with its review may still take over its turn.
const TURN_ENDS: Duration = Duration::from_secs(2 * 60);

/// A review as its reviewer reported it.
pub(crate) struct Report {
    pub verdict: String,
    pub summary: String,
    /// Each with its severity, claim, title, and the file and line it is of, or null.
    pub findings: Vec<Json>,
}

/// The review its thread's reviewer is at now.
pub(super) fn running_on(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<Row>, ReadError> {
    let running = "SELECT r.url FROM merge_reviews r JOIN threads t ON t.task_id = r.task_id AND t.kind = 'step' AND t.node_key = ?2
      WHERE t.id = ?1 AND r.state = 'running' ORDER BY r.updated_at DESC LIMIT 1";
    let url: Option<String> = first(connection, running, [thread_id, MERGE_REVIEW], |row| {
        row.get(0)
    })?;
    url.map_or(Ok(None), |url| row_of(connection, &url))
}

impl MergeReviews {
    /// Keeps what the reviewer on `thread_id` reports from its session, and what it is answered.
    pub(crate) async fn reported(
        &self,
        (thread_id, session_id): (&str, &str),
        report: Report,
    ) -> Result<String, ActError> {
        let inner = &self.0;
        let (thread, device) = (thread_id.to_owned(), inner.instance.device_id.clone());
        let read = inner.read(move |connection| {
            let Some(row) = running_on(connection, &thread)? else {
                return Ok(None);
            };
            let from = of_merged(connection, &row.task_id, &row.url, &device)?;
            Ok(Some((row, from)))
        });
        let Some((row, repositories)) = read.await? else {
            return Err(refuses(NO_REVIEW));
        };
        let changes = report.verdict == "changes_requested";
        let mut severities = report
            .findings
            .iter()
            .filter_map(|one| one.text_of("severity"));
        let brings_back = match row.reviewer() {
            Some(reviewer) => reviewer.brings_back(severities),
            None => severities.any(|severity| matches!(severity, "blocking" | "major")),
        };
        let found = changes && brings_back;
        // What isn't brought back stays in the thread, quietly.
        let kept = changes && !found && !report.findings.is_empty();
        // The repository's own instructions its brief gave it, read as it read them. Where git can't read them the report fails as
        // where the store can't, and the reviewer tries again.
        let given = instructions_of(&inner.git, &repositories).await;
        let instructions = followed(given.map_err(ReadError::Git)?);
        let (of, session) = (row.clone(), session_id.to_owned());
        // Its state and its report in the task's thread together: where the report can't be kept, the review still waits for it.
        let keeping = inner.write(move |writing| {
            let Report {
                verdict,
                summary,
                findings,
            } = report;
            let (now, thread, ran) = writing.read(|connection| {
                let ran = "SELECT agent_id, model FROM provider_sessions WHERE id = ?1";
                let ran: Option<(String, Option<String>)> =
                    first(connection, ran, [&session], |row| Ok((row.get(0)?, row.get(1)?)))?;
                let thread = thread_of(connection, &of.task_id)?;
                Ok::<_, ActError>((row_of(connection, &of.url)?, thread, ran))
            })?;
            // Said twice at once, or stopped as it was being kept, it waits no more.
            if now.is_none_or(|now| now.state != "running") {
                return Ok(false);
            }
            let (agent, model) = ran.unzip();
            let findings = Json::List(findings);
            writing.run(
                sql!(
                    "UPDATE merge_reviews SET state = ?2, verdict = ?3, summary = ?4, findings = ?5, message = NULL, updated_at = ?6
                    WHERE url = ?1"
                ),
                (
                    &of.url,
                    if found { "found" } else { "clear" },
                    &verdict,
                    &summary,
                    findings.text(),
                    writing.timestamp()?,
                ),
            )?;
            if let Some(thread) = thread {
                let at = At {
                    session_id: Some(session),
                    ..At::of(&of.project_id, &thread)
                };
                let said = content!(StepResult;
                    "step" => "review",
                    "round" => 0,
                    "verdict" => verdict,
                    "summary" => summary,
                    "findings" => findings,
                    "instructions" if instructions,
                    "agentId" => agent,
                    "model" if model.flatten(),
                    "afterMerge" => fields! {
                        "url" => of.url.as_str(),
                        "words" => of.words(),
                        "kept" if kept.then_some(true),
                    },
                );
                add_item(writing, &at, &said)?;
            }
            touch_task(writing, &of.task_id)?;
            Ok(true)
        });
        if !keeping.await? {
            return Err(refuses(NO_REVIEW));
        }
        inner.done(
            self.clone(),
            row,
            (thread_id.to_owned(), Some(session_id.to_owned())),
        );
        Ok(if found {
            "Althar has your review. The change merged already: the person decides whether the lead fixes what you found."
        } else if kept {
            "Althar has your review. Nothing in it is blocking or major, so it stays in the thread for the person to read, and nothing waits on them."
        } else {
            "Althar has your review. The merged change passes."
        }
        .to_owned())
    }
}

impl Inner {
    /// The reviewer is done: it is let go of behind this.
    pub(super) fn done(&self, of: MergeReviews, row: Row, reviewer: (String, Option<String>)) {
        let letting_go = async move {
            if let Err(error) = of.0.done_with(&row, reviewer).await {
                tracing::warn!(%error, "Could not let a reviewer after a merge go");
            }
        };
        drop((self.background).fork("MergeReviews.done", &self.scope, letting_go));
    }

    /// Its session goes once its turn is over, its copy with it, and the next owed starts. Only its own session: by the time it is
    /// idle, the next review of the task's may have started on the thread, its reviewer at work there.
    async fn done_with(
        &self,
        row: &Row,
        (thread, session): (String, Option<String>),
    ) -> Result<(), ActError> {
        self.sessions.until_idle(&thread, TURN_ENDS).await;
        // Under the task's lock, which a review holds as it starts its reviewer: the session looked at is the one stopped.
        let letting_go = Box::pin(async {
            let on = self.sessions.on(&thread);
            if on.is_some_and(|on| Some(&on.session_id) == session.as_ref())
                && let Err(error) = self.sessions.stop_agent(&thread, None).await
            {
                tracing::warn!(%error, thread, "Could not stop a reviewer done with its review");
            }
            let (task, url) = (row.task_id.clone(), row.url.clone());
            let read = self.read(move |connection| {
                let again = row_of(connection, &url)?.is_some_and(|row| row.state == "running");
                let next = rows_of(connection, &task)?.into_iter();
                let next = next
                    .filter(|row| row.state == "owed")
                    .map(|row| row.url)
                    .next();
                Ok((again, next))
            });
            let (again, next) = read.await?;
            // Its copy goes, unless a review of the same pull request reads it again.
            if !again
                && let Some(place) = self.place(row).await?
                && let Some(dir) = place.git_dir().await
            {
                let copy = merge_copy_of(&place.path, row.number);
                let args = ["worktree", "remove", "--force", &copy.to_string_lossy()];
                let gone: Result<String, GitFailed> = self.git.git(&dir, args).await;
                if let Err(error) = gone {
                    tracing::debug!(%error, "A review’s copy wasn’t removed");
                }
            }
            match next {
                Some(url) => self.start(&url).await,
                None => Ok(()),
            }
        });
        self.decisions.with_lock(&row.task_id, letting_go).await
    }
}
