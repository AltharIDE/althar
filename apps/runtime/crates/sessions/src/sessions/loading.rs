//! The thread a session is for, read of the store as it stands now (`loadThread`, packages/runtime/src/sessions/
//! sessions.ts): a task's lead in its worktrees, the coordinator over its copies, a reviewer over a copy of the lead's, or a
//! helper in the change it was handed.

use std::path::Path;

use althar_git::Git;
use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_record::rusqlite::{Connection, Row, params};
use althar_rt_place::worktrees::coordinator_folder::CoordinatorFolder;
use althar_rt_place::worktrees::diffs::{review_base_of, target_ref_of};
use althar_rt_place::worktrees::review_copy::{merge_copy_of, review_copy_of};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use super::Core;
use crate::briefs::reviewing_of;
use crate::state::thread::{
    Asked, CoordinatorThread, Helper, Merged, RepositoryCopy, ReviewThread, TaskRepository,
    TaskThread, ThreadContext, start_in,
};

const REPOSITORY: &str = "b.display_name, b.role, w.path, w.branch, w.branched_at IS NOT NULL, w.base_ref, w.base_commit,
    coalesce(b.default_base_ref, w.base_ref), w.toward, b.folder, w.kind IS 'checkout', w.name";

fn repository(row: &Row<'_>) -> Result<TaskRepository, althar_record::rusqlite::Error> {
    Ok(TaskRepository {
        name: row.get(0)?,
        role: row.get(1)?,
        worktree: row.get(2)?,
        branch: row.get(3)?,
        branched: row.get(4)?,
        base_ref: row.get(5)?,
        base_commit: row.get(6)?,
        default_branch: row.get(7)?,
        toward: row.get(8)?,
        within: row.get(9)?,
        local: row.get(10)?,
        change: row.get(11)?,
    })
}

/// A task's thread before its folders are read, as each kind of one is.
struct OfTask {
    project_id: String,
    task_id: String,
    asked: Asked,
}

fn task_of(connection: &Connection, thread_id: &str) -> Result<Option<OfTask>, ReadError> {
    first(
        connection,
        "SELECT t.project_id, t.task_id, k.title, k.description, k.request FROM threads t JOIN tasks k ON k.id = t.task_id
        WHERE t.id = ?1",
        [thread_id],
        |row| {
            Ok(OfTask {
                project_id: row.get(0)?,
                task_id: row.get(1)?,
                asked: Asked {
                    title: row.get(2)?,
                    description: row.get(3)?,
                    request: row.get(4)?,
                },
            })
        },
    )
}

/// No agent starts, and nothing is said to one, in a project removed from Althar: a window that hadn't heard yet is told
/// it's gone.
pub fn in_live_project(connection: &Connection, thread_id: &str) -> Result<(), ReadError> {
    let removed: Option<String> = first(
        connection,
        "SELECT p.id FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1 AND p.archived_at IS NOT NULL",
        [thread_id],
        |row| row.get(0),
    )?;
    match removed {
        Some(project) => Err(ReadError::not_found("project", project)),
        None => Ok(()),
    }
}

/// An abandoned task has no agent on it until it is reopened.
pub fn not_abandoned(connection: &Connection, thread_id: &str) -> Result<(), ActError> {
    let abandoned: Option<String> = first(
        connection,
        "SELECT k.id FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1 AND k.state = 'abandoned'",
        [thread_id],
        |row| row.get(0),
    )?;
    match abandoned {
        Some(_) => Err(ErrorCode::TaskRefused {
            why: TaskRefusal::Abandoned,
        }
        .into()),
        None => Ok(()),
    }
}

/// A review after a merge, where the thread is one's (workflow/reviews/mergeReviews.ts): its copy is at the merged head, and
/// the change is what merged since what the last review read.
fn merged_review(
    connection: &Connection,
    device_id: &str,
    thread_id: &str,
) -> Result<Option<ReviewThread>, ReadError> {
    type Review = (Option<i64>, Option<String>, String, Option<String>);
    let review: Option<Review> = first(
        connection,
        "SELECT r.number, r.base, r.url, json_extract(r.reviewer, '$.bringsBack')
        FROM threads t JOIN merge_reviews r ON r.task_id = t.task_id
        WHERE t.id = ?1 AND t.kind = 'step' AND t.node_key = 'merge_review' AND r.state IN ('running', 'owed')
        ORDER BY r.state = 'running' DESC, r.updated_at DESC LIMIT 1",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let Some((number, base, url, brings_back)) = review else {
        return Ok(None);
    };
    let sql = format!(
        "SELECT {REPOSITORY} FROM threads t
        JOIN folders w ON w.task_id = t.task_id AND w.device_id = ?2
        JOIN repository_bindings b ON b.id = w.binding_id
        LEFT JOIN repository_changes c ON c.folder_id = w.id AND c.pull_request_url = ?3
        WHERE t.id = ?1 ORDER BY c.id IS NULL, b.created_at, b.rowid LIMIT 1"
    );
    let found = first(
        connection,
        &sql,
        params![thread_id, device_id, url],
        repository,
    )?;
    let task = task_of(connection, thread_id)?;
    let (Some(task), Some(mut only)) = (task, found) else {
        return Err(ReadError::not_found("review after a merge", thread_id));
    };
    only.worktree = said(&merge_copy_of(Path::new(&only.worktree), number));
    only.base_commit = base.or(only.base_commit);
    only.change = None;
    let repositories = vec![only];
    Ok(Some(ReviewThread {
        merged: Some(Merged {
            url,
            words: number.map_or("the pull request".to_owned(), |number| format!("#{number}")),
            only_major: brings_back.as_deref() != Some("all"),
        }),
        thread_id: thread_id.to_owned(),
        project_id: task.project_id,
        task_id: task.task_id,
        asked: task.asked,
        cwd: start_in(&repositories),
        repositories,
        leads: None,
    }))
}

/// A helper's thread, as its session reads it: its task, its change's worktree, and what it was asked.
fn helper_thread(
    connection: &Connection,
    device_id: &str,
    thread_id: &str,
) -> Result<Option<TaskThread>, ReadError> {
    type Handed = (String, String, Option<String>, Option<String>, bool);
    let helper: Option<Handed> = first(
        connection,
        "SELECT name, brief, folder_id, copy_path, writes FROM helpers WHERE thread_id = ?1",
        [thread_id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    let Some((name, brief, folder_id, copy_path, writes)) = helper else {
        return Ok(None);
    };
    let sql = format!(
        "SELECT {REPOSITORY} FROM threads t
        JOIN folders w ON w.task_id = t.task_id AND w.device_id = ?2 AND w.state = 'ready' AND w.access = 'write'
        JOIN repository_bindings b ON b.id = w.binding_id
        WHERE t.id = ?1 AND (?3 IS NULL OR w.id = ?3) ORDER BY b.created_at, b.rowid LIMIT 1"
    );
    let found = first(
        connection,
        &sql,
        params![thread_id, device_id, folder_id],
        repository,
    )?;
    let task = task_of(connection, thread_id)?;
    let (Some(task), Some(found)) = (task, found) else {
        return Err(ReadError::not_found(
            "helper with a ready worktree",
            thread_id,
        ));
    };
    // One given no change works in a copy of its own, its only folder (ADR-087, task 6).
    let copied = copy_path.is_some();
    let copy_of = copied.then(|| found.worktree.clone());
    let only = TaskRepository {
        worktree: copy_path.unwrap_or_else(|| found.worktree.clone()),
        ..found
    };
    let helper = Helper {
        name,
        brief,
        change: only.change.clone(),
        copy: copied,
        copy_of,
        writes: copied && writes,
    };
    Ok(Some(TaskThread {
        thread_id: thread_id.to_owned(),
        project_id: task.project_id,
        task_id: task.task_id,
        asked: task.asked,
        worktree: only.worktree.clone(),
        branch: only.branch.clone(),
        base_ref: only.base_ref.clone(),
        base_commit: only.base_commit.clone(),
        default_branch: only.default_branch.clone(),
        cwd: only.worktree.clone(),
        repositories: vec![only],
        review: None,
        trust: None,
        helper: Some(helper),
    }))
}

/// What a thread is before its folders are looked at.
enum Kind {
    Coordinator {
        project_id: String,
        name: String,
    },
    /// Whole already: a review after a merge, or a helper's.
    Whole(Box<ThreadContext>),
    /// A task's lead's, or a step's.
    Task {
        step: bool,
    },
}

fn kind_of(connection: &Connection, device_id: &str, thread_id: &str) -> Result<Kind, ReadError> {
    let found: Option<(String, String, String)> = first(
        connection,
        "SELECT t.kind, t.project_id, p.name FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((kind, project_id, name)) = found else {
        return Err(ReadError::not_found(
            "task thread with a ready worktree",
            thread_id,
        ));
    };
    if kind == "coordinator" {
        return Ok(Kind::Coordinator { project_id, name });
    }
    let step = kind == "step";
    if step {
        if let Some(merged) = merged_review(connection, device_id, thread_id)? {
            return Ok(Kind::Whole(Box::new(ThreadContext::Reviewer(merged))));
        }
        if let Some(helped) = helper_thread(connection, device_id, thread_id)? {
            return Ok(Kind::Whole(Box::new(ThreadContext::Task(Box::new(helped)))));
        }
    }
    Ok(Kind::Task { step })
}

/// A task's lead's thread, with its repositories, each in its worktree here, the first first.
fn lead_thread(
    connection: &Connection,
    device_id: &str,
    thread_id: &str,
) -> Result<TaskThread, ReadError> {
    let sql = format!(
        "SELECT {REPOSITORY} FROM threads t
        JOIN folders w ON w.task_id = t.task_id AND w.device_id = ?2 AND w.state = 'ready'
        JOIN repository_bindings b ON b.id = w.binding_id
        WHERE t.id = ?1 ORDER BY b.created_at, b.rowid"
    );
    let repositories = rows(connection, &sql, params![thread_id, device_id], repository)?;
    let task = task_of(connection, thread_id)?;
    let (Some(task), Some(first)) = (task, repositories.first()) else {
        let what = "task thread with a ready worktree";
        return Err(ReadError::not_found(what, thread_id));
    };
    let (review, trust) = match reviewing_of(connection, device_id, &task.task_id)? {
        Some((review, trust)) => (Some(review), trust),
        None => (None, None),
    };
    Ok(TaskThread {
        thread_id: thread_id.to_owned(),
        project_id: task.project_id,
        task_id: task.task_id,
        asked: task.asked,
        worktree: first.worktree.clone(),
        branch: first.branch.clone(),
        base_ref: first.base_ref.clone(),
        base_commit: first.base_commit.clone(),
        default_branch: first.default_branch.clone(),
        cwd: start_in(&repositories),
        repositories,
        review,
        trust,
        helper: None,
    })
}

/// A reviewer's thread: it reads a throwaway copy of each of the lead's worktrees, not the worktrees themselves, its change
/// starting where the copy meets the branch the work goes into now, as its pull request's diff does (DEV-311).
async fn reviewer_thread(git: &Git, lead: TaskThread) -> ReviewThread {
    let mut copies = Vec::new();
    for repository in &lead.repositories {
        let copy = review_copy_of(Path::new(&repository.worktree));
        let toward = repository.toward.as_deref();
        let target = target_ref_of(git, &copy, toward, &repository.default_branch).await;
        let started = repository.base_commit.as_deref();
        copies.push(TaskRepository {
            worktree: said(&copy),
            base_commit: review_base_of(git, &copy, Some(&target), started).await,
            ..repository.clone()
        });
    }
    ReviewThread {
        merged: None,
        thread_id: lead.thread_id,
        project_id: lead.project_id,
        task_id: lead.task_id,
        asked: lead.asked,
        cwd: start_in(&copies),
        repositories: copies,
        leads: Some(lead.repositories),
    }
}

fn said(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The coordinator's thread over its copies as they were made.
pub(super) fn coordinator_thread(
    thread_id: &str,
    project_id: &str,
    project_name: String,
    folder: &CoordinatorFolder,
) -> CoordinatorThread {
    let copies = folder.repositories.iter().map(|copy| RepositoryCopy {
        name: copy.name.clone(),
        path: said(&copy.path),
        root: said(&copy.root),
        within: copy.within.clone(),
        base: copy.base.clone(),
        hosted: copy.fetched.hosted,
    });
    CoordinatorThread {
        thread_id: thread_id.to_owned(),
        project_id: project_id.to_owned(),
        project_name,
        folder: said(&folder.folder),
        repositories: copies.collect(),
    }
}

/// A thread as a session starts on it, with what of the coordinator's folder its sandbox reads.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub thread: ThreadContext,
    /// The coordinator's copies.
    pub copies: Option<CoordinatorFolder>,
}

/// How a thread is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loading {
    /// For a start: a finished task's folder that was removed comes back first, and is set up again (ADR-056).
    Start,
    /// Beside a session there already: its folders as they are, and the coordinator's copies where they still hold.
    Beside,
}

impl Core {
    /// Reads a thread's context.
    pub(super) async fn load_thread(
        &self,
        thread_id: &str,
        loading: Loading,
    ) -> Result<Loaded, ActError> {
        let (device, id) = (self.instance.device_id.clone(), thread_id.to_owned());
        let read = move |connection: &Connection| kind_of(connection, &device, &id);
        let alone = |thread| Loaded {
            thread,
            copies: None,
        };
        let step = match self.reads.run(Lane::Interactive, read).await? {
            Kind::Whole(thread) => return Ok(alone(*thread)),
            Kind::Coordinator { project_id, name } => {
                let reuse = loading == Loading::Beside;
                let folder = self.copies.fresh(&project_id, reuse).await?;
                let thread = coordinator_thread(thread_id, &project_id, name, &folder);
                return Ok(Loaded {
                    thread: ThreadContext::Coordinator(thread),
                    copies: Some(folder),
                });
            }
            Kind::Task { step } => step,
        };
        if loading == Loading::Start {
            self.folders.bring_back(thread_id).await?;
        }
        let (device, id) = (self.instance.device_id.clone(), thread_id.to_owned());
        let read = move |connection: &Connection| lead_thread(connection, &device, &id);
        let lead = self.reads.run(Lane::Interactive, read).await?;
        Ok(alone(if step {
            ThreadContext::Reviewer(reviewer_thread(&self.git, lead).await)
        } else {
            ThreadContext::Task(Box::new(lead))
        }))
    }
}
