//! A task attached to an open pull request it didn't open, by its link or its number (ADR-052; `attach`, packages/runtime/src/
//! workflow/changes/changePublishing.ts): one opened by hand, or from a fork into the repository it came from. From then on
//! the task follows it as one Althar opened, and its work goes onto that pull request's branch.
//!
//! What it changes, it changes last: the pull request is found and read, and the task's own commits picked onto its head off
//! to the side, before the folder goes there in one step of git's. The record is one write after it. Cut short between the
//! two, the folder is on the head already, and the same press finds it there and keeps the rest.

mod finding;
mod keeping;
mod own;
mod starting;

use std::path::PathBuf;

use althar_domain::{ChangeTarget, TaskState};
use althar_git::forks::Fork;
use althar_kit::errors::{AttachRefusedWhy, ErrorCode};
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_place::connections::Resolved;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use self::keeping::Keeping;
use self::starting::Stands;
use super::checks::Part;
use super::lead::Telling;
use super::look::Look;
use super::records::links_of;
use super::turns::Listening;
use crate::failed::Failed;

/// What came of attaching a task to a pull request, as its answer says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
    /// As the host says it: PR #185.
    pub name: String,
    /// Its branch on its host, which the task's work goes to.
    pub source: String,
    /// Whether the task's branch was started again from its head.
    pub started: bool,
    /// The task's own commits: on top of it now, or as it would keep them.
    pub own: u64,
    /// Nothing changed: the task's branch isn't based on its head, and starts there only as the person says so.
    pub asks: bool,
}

/// Who asked for a task to be attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asker {
    Person,
    Coordinator,
}

/// Whose word a task is attached on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attaches {
    /// The person's; or, for them, the coordinator's.
    Asked {
        by: Asker,
        /// Its branch starts from there, its own commits on top, though it isn't based on its head.
        start: bool,
    },
    /// Althar's own: one open from the task's branch.
    Found,
    /// Althar's own: the one open from its branch into the repository its fork came from, where its pull request on the fork
    /// closed.
    Upstream,
}

/// What a refusal says beside why.
#[derive(Default)]
struct Because {
    name: Option<String>,
    state: Option<String>,
    branch: Option<String>,
    path: Option<String>,
    pushes: Option<String>,
    task: Option<String>,
    files: Option<Vec<String>>,
    repositories: Option<Vec<String>>,
    said: Option<String>,
}

fn refused(why: AttachRefusedWhy, because: Because) -> Failed {
    ErrorCode::AttachRefused {
        why,
        name: because.name,
        state: because.state,
        branch: because.branch,
        path: because.path,
        pushes: because.pushes,
        task: because.task,
        files: because.files,
        repositories: because.repositories,
        said: because.said,
    }
    .into()
}

/// One about the pull request it names, and nothing else.
fn named(name: &str) -> Because {
    Because {
        name: Some(name.to_owned()),
        ..Because::default()
    }
}

/// The task that attaches.
#[derive(Clone)]
struct Task {
    id: String,
    project_id: String,
    thread_id: String,
}

/// A folder the task writes in, with its repository.
#[derive(Clone)]
struct Row {
    folder_id: String,
    path: PathBuf,
    branch: String,
    base_commit: Option<String>,
    /// Whether its branch is made: a plain task's is, once its lead changes something.
    branched: bool,
    binding_id: String,
    name: String,
    remotes: Vec<String>,
    target: Option<ChangeTarget>,
}

/// A repository of the task, where its pull requests are: its own on its host, and the one a fork came from.
#[derive(Clone)]
struct Place {
    row: Row,
    fork: Option<Fork>,
    found: Resolved,
}

fn asked(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Option<(Task, String, Vec<Row>)>, ReadError> {
    let task = first(
        connection,
        "SELECT k.project_id, k.state, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.id = ?1",
        [task_id],
        |row| {
            let task = Task {
                id: task_id.to_owned(),
                project_id: row.get(0)?,
                thread_id: row.get(2)?,
            };
            Ok((task, row.get(1)?))
        },
    )?;
    let Some((task, state)) = task else {
        return Ok(None);
    };
    let folders = rows(
        connection,
        "SELECT w.id AS folder_id, w.path, w.branch, w.base_commit, w.branched_at IS NOT NULL AS branched, b.id AS binding_id,
              b.display_name AS name, b.remote_fingerprints AS remotes, b.change_target
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state = 'ready'
              AND w.reviewing IS NULL
            ORDER BY b.created_at, b.rowid, w.created_at, w.rowid",
        [task_id, device_id],
        |row| {
            let remotes: String = row.get(7)?;
            let target: Option<String> = row.get(8)?;
            Ok(Row {
                folder_id: row.get(0)?,
                path: row.get::<_, String>(1)?.into(),
                branch: row.get(2)?,
                base_commit: row.get(3)?,
                branched: row.get(4)?,
                binding_id: row.get(5)?,
                name: row.get(6)?,
                remotes: serde_json::from_str(&remotes).unwrap_or_default(),
                target: target.and_then(|target| target.parse().ok()),
            })
        },
    )?;
    Ok(Some((task, state, folders)))
}

impl Listening {
    /// Attaches one of the task's repositories to the open pull request `asked` names. Where the task's branch isn't based on
    /// its head, nothing changes but on the person's word to start there: the branch starts from there, its own commits on top.
    /// Where they conflict, where the worktree has what isn't committed, or its lead is at work in it, it stays as it was. Any it
    /// followed before in that repository isn't listened to any more.
    pub(super) async fn attach(
        &self,
        task_id: &str,
        named_as: &str,
        on: Attaches,
    ) -> Result<Attached, Failed> {
        let (id, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| asked(connection, &device, &id));
        let Some((task, state, folders)) = read.await? else {
            return Err(ActError::not_found("task", task_id).into());
        };
        let open = [TaskState::Open, TaskState::Draft].map(TaskState::as_str);
        if !open.contains(&state.as_str()) {
            let because = Because {
                state: Some(state),
                ..Because::default()
            };
            return Err(refused(AttachRefusedWhy::TaskClosed, because));
        }
        self.is_here(task_id).await?;
        // A folder a stop left on the branch of its next pull request is that branch's from here on.
        self.take_up_in(task_id).await?;
        let places = self.places_of(&folders).await?;
        let (place, path, number) = self.chosen(&places, named_as).await?;
        let pull = self
            .pull_of(&task, (place, &folders), (path, number))
            .await?;
        let (name, source) = (pull.name(), pull.now.source.clone());
        let stood = self
            .starts_there(
                &task,
                &pull,
                matches!(on, Attaches::Asked { start: true, .. }),
            )
            .await?;
        let started = match stood {
            Stands::Asks { own } => {
                return Ok(Attached {
                    name,
                    source,
                    started: false,
                    own,
                    asks: true,
                });
            }
            Stands::On(started) => started,
        };
        let own = started.kept;
        let again = started.again;
        let several = places.len() > 1;
        let keeping = Keeping {
            actor_id: match on {
                Attaches::Asked { by, .. } => match by {
                    Asker::Person => self.instance.person_id.clone(),
                    Asker::Coordinator => self.instance.coordinator_id.clone(),
                },
                Attaches::Found | Attaches::Upstream => self.instance.system_id.clone(),
            },
            upstream: on == Attaches::Upstream,
            instance: self.instance.clone(),
            product: pull.host.product(),
            snapshot: pull.snapshot(),
            connection_id: pull.connection_id.clone(),
            now: pull.now.clone(),
            prefix: pull.host.words().prefix.to_string(),
            place: several.then(|| pull.row.name.clone()),
            row: pull.row.clone(),
            tip: pull.tip.clone(),
            task: task.clone(),
            started,
        };
        let keep = move |writing: &Writing<'_>| keeping.keep(writing);
        let link_id = self.ledger.write(None, keep).await?;
        // News for its lead, read with its next turn: it needs nothing done now. It is attached whether or not that is told.
        let telling = self.tell_attached(&task, (&link_id, &pull), again).await;
        if let Err(error) = telling {
            tracing::warn!(%error, "Could not tell a lead which pull request its task follows now");
        }
        self.pace.news(task_id, self.now() as f64);
        Ok(Attached {
            name,
            source,
            started: again,
            own,
            asks: false,
        })
    }

    async fn tell_attached(
        &self,
        task: &Task,
        (link_id, pull): (&str, &finding::Pull),
        started: bool,
    ) -> Result<(), Failed> {
        let id = task.id.clone();
        let links = self.read(move |connection| links_of(connection, &id));
        let Some(link) = links.await?.into_iter().find(|link| link.id == link_id) else {
            return Ok(());
        };
        let name = pull.name();
        let look = Look {
            of: self,
            link: &link,
            host: pull.host.as_ref(),
            repository: &pull.repository,
            name: &name,
        };
        let branch = &pull.row.branch;
        let begins = match started {
            true => format!(
                "Your branch {branch} starts from its head now, with your own commits on top. "
            ),
            false => String::new(),
        };
        let text = format!(
            "This task follows {name} on {} now, \"{}\": {}. {begins}read_pull_request reads it, reply_on_pull_request answers on it, and push_to_pull_request pushes your commits to its branch, or asks the person to, {}.",
            pull.repository.path.join("/"),
            pull.now.title,
            pull.now.url,
            pull.now.source,
        );
        let part = Part {
            text,
            of_checks: false,
        };
        let how = Telling {
            wake: false,
            note: true,
        };
        look.tell_lead(&[part], how).await?;
        Ok(())
    }
}
