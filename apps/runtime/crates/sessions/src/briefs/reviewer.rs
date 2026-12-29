//! A reviewer's brief: the task, how to see the change, what it may do, the repository's own instructions, and how to
//! report. And a review task's lead's: someone else's pull request, where its copy is, and how it drafts.

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::instructions;
use althar_rt_place::policy::review_instructions::{
    Instructed, in_brief, instructions_of, of_change, of_merged, of_pull_request,
};
use althar_rt_place::reviewing::{Reviewed, review_brief as reviewing};
use althar_rt_store::ReadError;
use althar_rt_store::last_message::LAST_MESSAGE_REVIEWER;
use althar_rt_store::reads::first;

use super::asked_since::asked_since;
use super::parts::{listed, named, thread_so_far};
use super::{SessionBriefs, evidence_folder_of};
use crate::state::thread::{Merged, ReviewThread, TaskThread};
use crate::state::words::{asked_for, sections};

/// What the store has for a review task's lead.
struct ReviewTask {
    instructed: Vec<Instructed>,
    persons: Option<String>,
    since: Option<String>,
    so_far: Vec<String>,
}

/// What it has for a reviewer.
struct Reviewing {
    instructed: Vec<Instructed>,
    /// What the task's lead last reported.
    summary: String,
    lead_thread: Option<String>,
    on_worker: bool,
    since: Option<String>,
    so_far: Vec<String>,
}

fn last_summary(connection: &Connection, task_id: &str) -> Result<String, ReadError> {
    let report: Option<String> = first(
        connection,
        "SELECT i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id
      WHERE t.task_id = ?1 AND t.kind = 'task' AND i.kind = 'step_result'
      ORDER BY i.sequence DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(report) = report else {
        return Ok(String::new());
    };
    let report = Json::parse(&report)
        .map_err(|error| ReadError::unreadable("a lead's last report", error))?;
    Ok(report.text_of("summary").unwrap_or_default().to_owned())
}

/// Whether a task's accepted plan places it on a worker (packages/runtime/src/store/plans/workerExecution.ts).
fn on_worker(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let worker: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.workerId') AS worker_id FROM task_plans
    WHERE state = 'accepted' AND task_id = ?1
    ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(worker.flatten().is_some())
}

/// The base a review reads its change from.
fn from_base(base: Option<&String>) -> &str {
    base.map_or("HEAD~1", String::as_str)
}

fn lead_says(summary: &str) -> Option<String> {
    (!summary.is_empty()).then(|| format!("The lead says:\n{summary}"))
}

/// A review after a merge reads what merged, for the person, who decides what becomes of it.
fn after_merge(
    thread: &ReviewThread,
    merged: &Merged,
    read: Reviewing,
    instructions: Option<String>,
) -> String {
    let copy = thread.repositories.first();
    let place = copy.map_or(&thread.cwd, |copy| &copy.worktree);
    let base = from_base(copy.and_then(|copy| copy.base_commit.as_ref()));
    let told = [
        Some(format!("You are reviewing a change that merged already, as {}, in Althar. You only read: you may read \
            files, search, and run commands that only look, such as git diff. You change nothing; the person \
            reads what you find and decides whether the task's lead fixes it, in a change after this one.", merged.words)),
        Some(named("The task", &thread.asked)),
        asked_for(&thread.asked),
        read.since,
        Some(format!("What merged is in {place}: a copy at the merged head, which Althar throws away after. See what \
            merged that no review read before with `git diff {base}` there.")),
        lead_says(&read.summary),
        merged.only_major.then(|| "Only blocking and major findings come back to the person: those put the task in front of them, to \
            have its lead fix them or leave them. Minor findings and nits stay in the task's thread, where \
            they can read them, and ask for nothing. So report what really matters, rate each honestly, and \
            don't pad the review with small things to make it look thorough.".to_owned()),
        instructions,
        Some("Start from what the task asks: what it asks that the change misses or does only in part. Then try \
            to break what it does, and look for what would make it wrong or unsafe: bugs, missed cases, \
            broken behaviour, security, tests that don't test it. Not style the project doesn't ask for. Then \
            call Althar's report_review tool once: a verdict (pass, or changes_requested), a summary of a few \
            lines, and your findings, each with its severity (blocking, major, minor or nit), a title saying \
            what is wrong in one short line, where it is (the file and line), and what is wrong in full. With \
            no findings worth fixing, the verdict is pass.".to_owned()),
        Some(LAST_MESSAGE_REVIEWER.to_owned()),
    ];
    sections(told.into_iter().chain(read.so_far.into_iter().map(Some)))
}

/// How a reviewer sees the change.
fn to_see(thread: &ReviewThread) -> String {
    if let [only] = thread.repositories.as_slice() {
        // Named by no path: it starts in its copy, on the workspace or, its review on the task's worker, in one of its own
        // there.
        return format!(
            "The change is in the repository you start in: a copy of the lead's work as it stood when this \
            round began, which Althar throws away after; nothing you do there reaches the lead. See the \
            change with `git diff {}` there; new files are in it.",
            from_base(only.base_commit.as_ref())
        );
    }
    let list = listed(&thread.repositories, |repository| {
        let base = from_base(repository.base_commit.as_ref());
        format!(
            "- {}: {}, `git diff {base}`",
            repository.name, repository.worktree
        )
    });
    format!(
        "The change spans several repositories, each copied as the lead's work stood when this round began, \
        side by side in {}; Althar throws them away after, and nothing you do there reaches the lead. See \
        each one's change with git diff there; new files are in it:\n{list}",
        thread.cwd
    )
}

impl SessionBriefs {
    /// A review task's lead's brief: someone else's pull request, where its copy is, what it may do, the repository's own
    /// instructions for its reviewers, and how it drafts.
    pub(super) async fn review_task_brief(
        &self,
        thread: &TaskThread,
        review: &Reviewed,
    ) -> Result<String, ReadError> {
        let (task_id, project_id) = (thread.task_id.clone(), thread.project_id.clone());
        let (thread_id, device_id) = (thread.thread_id.clone(), self.instance.device_id.clone());
        let url = review.url.clone();
        // From its default branch; from where its change started where it had merged already, as that branch has the change
        // now.
        let merged_from = review.merged.then(|| review.base_commit.clone());
        let read = self
            .read(move |connection| {
                let merged_from = merged_from.as_deref();
                Ok(ReviewTask {
                    instructed: of_pull_request(
                        connection,
                        &task_id,
                        &url,
                        merged_from,
                        &device_id,
                    )?,
                    persons: instructions::in_brief(connection, &project_id)?,
                    since: asked_since(connection, &task_id)?,
                    so_far: thread_so_far(connection, &thread_id)?,
                })
            })
            .await?;
        let instructions = in_brief(instructions_of(&self.git, &read.instructed).await);
        let mut told = reviewing(&thread.cwd, review, thread.trust, instructions);
        // The person's own, as every lead has them: how they like to be talked with and worked for, whoever's change it is.
        // What they asked since, kept whole and first, ahead of the thread's replay, which the prompt's budget may cut.
        told.extend(
            [read.persons, asked_for(&thread.asked), read.since]
                .into_iter()
                .flatten(),
        );
        told.extend(read.so_far);
        Ok(told.join("\n\n"))
    }

    /// A reviewer's brief.
    pub(super) async fn review_brief(&self, thread: &ReviewThread) -> Result<String, ReadError> {
        let (task_id, thread_id) = (thread.task_id.clone(), thread.thread_id.clone());
        let device_id = self.instance.device_id.clone();
        let merged = thread.merged.as_ref().map(|merged| merged.url.clone());
        let read = self
            .read(move |connection| {
                // The repository's own instructions for its reviewers, from its default branch: never the change's, which may
                // rewrite them; after a merge, as that branch stood before the change, which it has now. Its report names
                // them read alike.
                let instructed = match &merged {
                    None => of_change(connection, &task_id, &device_id)?,
                    Some(url) => of_merged(connection, &task_id, url, &device_id)?,
                };
                Ok(Reviewing {
                    instructed,
                    summary: last_summary(connection, &task_id)?,
                    lead_thread: first(
                        connection,
                        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'",
                        [&task_id],
                        |row| row.get(0),
                    )?,
                    on_worker: on_worker(connection, &task_id)?,
                    since: asked_since(connection, &task_id)?,
                    so_far: thread_so_far(connection, &thread_id)?,
                })
            })
            .await?;
        let instructions = in_brief(instructions_of(&self.git, &read.instructed).await);
        // The lead's evidence, written beside the copies it reads: what it left uncommitted, or git keeps out, isn't in
        // them.
        let shown = match (&read.lead_thread, thread.repositories.first()) {
            (Some(lead), Some(first)) => {
                // A task's reviewer runs on its worker where it can, and reads nothing written here.
                let away = thread.merged.is_none() && read.on_worker;
                let folder = evidence_folder_of(&first.worktree);
                Some(self.needs.evidence(lead, &folder, away).await)
                    .filter(|shown| !shown.is_empty())
            }
            _ => None,
        };
        if let Some(merged) = &thread.merged {
            return Ok(after_merge(thread, merged, read, instructions));
        }
        let told = [
            Some("You are reviewing another agent's change, in Althar. You only read: you may read files, \
                search, and run commands that only look, such as git diff. You change nothing; the task's \
                lead settles what you find.".to_owned()),
            Some(named("The task", &thread.asked)),
            asked_for(&thread.asked),
            // What the person asked for after the task started, which a reviewer reads the work against as much as its first
            // ask.
            read.since,
            Some(to_see(thread)),
            lead_says(&read.summary),
            shown,
            instructions,
            Some("Start from what the task asks: what it asks that the change misses or does only in part. Then \
                try to break what it does, and look for what would make it wrong or unsafe to merge: bugs, \
                missed cases, broken behaviour, security, tests that don't test it. Not style the project \
                doesn't ask for. Where the lead's evidence leaves out something important the change should \
                be seen doing, say so as a minor finding; that alone doesn't fail a review. Then call \
                Althar's report_review tool once: a verdict (pass, or changes_requested), a summary of a few \
                lines, and your findings, each with its severity (blocking, major, minor or nit), a title \
                saying what is wrong in one short line, where it is (the file and line), and what is wrong in \
                full. With no findings worth fixing, the verdict is pass.".to_owned()),
            Some(LAST_MESSAGE_REVIEWER.to_owned()),
        ];
        Ok(sections(
            told.into_iter().chain(read.so_far.into_iter().map(Some)),
        ))
    }
}
