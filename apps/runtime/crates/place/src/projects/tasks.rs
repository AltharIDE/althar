//! A task made in a project (`createTask`, packages/runtime/src/workspace/projects/projects.ts; docs/architecture/01): its
//! rows first, in the command's one transaction, then, once they are kept, a worktree for each repository it changes, each
//! said ready or failed as git finishes with it. A crash between leaves its folders as being prepared, which the same command
//! asked again goes on with.
//!
//! It only ever adds: a branch or a folder already there gives the task's the next free name, and nothing is taken away.

use std::path::{Path, PathBuf};

use althar_domain::{AggregateType, ChangeTarget, TaskState, kinds};
use althar_git::Git;
use althar_kit::errors::{ChangeRefusedWhy, ErrorCode, TaskRefusal};
use althar_kit::files::TaskRoot;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::states::tasks::new_task;
use althar_record::{Cause, Envelope, Fact, Ledger, WriteError, Writing, fields, set};
use althar_rt_store::cards::post_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::names::{free_slug, slugify};
use crate::policy::conventions::{branch_for, conventions_on_base, rule_of};
use crate::policy::names::NameKind;
use crate::setups::Setups;
use crate::starts_from::start_of;
use crate::worktrees::making::{
    Binding, Made, Planned, has_branch, prepare_worktree, toward_here, toward_in,
};
use crate::worktrees::room::Room;

/// What tasks are made with.
pub struct Parts {
    pub git: Git,
    pub ledger: Ledger,
    pub instance: Instance,
    /// Where Althar keeps its worktrees.
    pub worktree_root: TaskRoot,
    pub room: Room,
    pub setups: Setups,
}

/// What makes the tasks of a workspace's projects.
pub struct Tasks {
    pub(super) parts: Parts,
    reads: Reads,
}

/// Where a task made here goes on the board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    /// Where any task is.
    #[default]
    Board,
    /// An aside, never on the board, even for a moment.
    Scratch,
    /// An artifact's own chat rather than an aside (ADR-104): about the canvas by its id, or one it draws first with none.
    Artifact(Option<String>),
}

/// A task to be made.
#[derive(Clone, Debug)]
pub struct NewTask {
    /// The command it is made by, asked again the task it made.
    pub envelope: Envelope,
    pub project_id: String,
    pub title: String,
    pub description: Option<String>,
    /// Not started yet: its card comes with its plan, or with it, where `card` says so.
    pub draft: bool,
    pub card: bool,
    /// Its issue's key, for its branch.
    pub issue_key: Option<String>,
    /// The repositories it changes, each by its name or its slug; none for the project's one, or every one an aside reads.
    pub repositories: Vec<String>,
    /// What the person asked for, in their words, and the messages they asked it in.
    pub request: Option<String>,
    pub request_inputs: Vec<String>,
    /// A quick task's: no branch until its lead changes the repository.
    pub plain: bool,
    /// It works in the person's own checkouts, taken as its plan starts (ADR-091).
    pub local: bool,
    /// The branch it works toward (ADR-093), `Some(None)` for the default one: not said, each repository's own in the
    /// project ("Work toward").
    pub toward: Option<Option<String>>,
    /// The id the window made for it: refused where it is taken.
    pub task_id: Option<String>,
    pub shelf: Shelf,
    /// The most repositories the worker it is to run on takes of it; none where it runs here.
    pub worker_most: Option<i64>,
}

impl NewTask {
    /// A task of `project_id` called `title`, with nothing else said of it.
    pub fn called(envelope: Envelope, project_id: &str, title: &str) -> Self {
        Self {
            envelope,
            project_id: project_id.to_owned(),
            title: title.to_owned(),
            description: None,
            draft: false,
            card: false,
            issue_key: None,
            repositories: Vec::new(),
            request: None,
            request_inputs: Vec::new(),
            plain: false,
            local: false,
            toward: None,
            task_id: None,
            shelf: Shelf::Board,
            worker_most: None,
        }
    }
}

/// A task as it was made, its first repository's folder with it. Its fields are in the TypeScript's order, as its receipt
/// keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedTask {
    pub task_id: String,
    pub slug: String,
    pub thread_id: String,
    pub folder_id: String,
    pub worktree: String,
    pub branch: String,
}

/// A repository of the project, as a task starts in it.
#[derive(Clone, Debug)]
struct Bound {
    id: String,
    slug: String,
    name: String,
    base: Option<String>,
    repository: String,
    change_target: Option<ChangeTarget>,
    /// The branch the project's work goes into here; none for the default one.
    work_toward: Option<String>,
    /// The branch the task works toward here; none for the default one.
    toward: Option<String>,
}

impl Bound {
    fn is(&self, name: &str) -> bool {
        self.slug == name || self.name.to_lowercase() == name
    }

    fn repository(&self) -> &Path {
        Path::new(&self.repository)
    }
}

struct Project {
    slug: String,
    computer: bool,
    repositories: Vec<Bound>,
    /// The person's rule for branch names, where they have one Althar can follow.
    rule: Option<String>,
}

fn project(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
) -> Result<Project, ReadError> {
    let mut of: Option<(String, bool)> = None;
    let repositories = rows(
        connection,
        "SELECT p.slug, p.kind = 'computer', b.id, b.slug, b.display_name, b.default_base_ref, l.path, b.change_target,
            b.work_toward
        FROM projects p
        JOIN repository_bindings b ON b.project_id = p.id AND b.detached_at IS NULL
        JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
        WHERE p.id = ?2 AND p.archived_at IS NULL
        ORDER BY b.created_at, b.rowid",
        (device_id, project_id),
        |row| {
            of = Some((row.get(0)?, row.get(1)?));
            let target: Option<String> = row.get(7)?;
            Ok(Bound {
                id: row.get(2)?,
                slug: row.get(3)?,
                name: row.get(4)?,
                base: row.get(5)?,
                repository: row.get(6)?,
                change_target: target.as_deref().and_then(ChangeTarget::from_word),
                work_toward: row.get(8)?,
                toward: None,
            })
        },
    )?;
    let (slug, computer) = of.ok_or_else(|| ReadError::not_found("project", project_id))?;
    let pattern: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(rules, '$.branchPattern') FROM policies WHERE project_id = ?1 ORDER BY revision DESC LIMIT 1",
        [project_id],
        |row| row.get(0),
    )?;
    let rule = rule_of(NameKind::Branch, pattern.flatten().as_deref()).map(str::to_owned);
    Ok(Project {
        slug,
        computer,
        repositories,
        rule,
    })
}

/// The repositories a task changes, of the project's, as `named` says: refused where it names one there isn't, or none
/// where there are several. An aside that names none reads them all.
fn chosen(all: Vec<Bound>, named: &[String], aside: bool) -> Result<Vec<Bound>, ActError> {
    let named: Vec<String> = named
        .iter()
        .map(|name| js::trim(name).to_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    let choices: Vec<String> = all.iter().map(|one| one.name.clone()).collect();
    let unknown: Vec<String> = named
        .iter()
        .filter(|name| !all.iter().any(|one| one.is(name)))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(ErrorCode::RepositoriesNeeded { unknown, choices }.into());
    }
    if all.len() == 1 || (aside && named.is_empty()) {
        return Ok(all);
    }
    let chosen: Vec<Bound> = all
        .into_iter()
        .filter(|one| named.iter().any(|name| one.is(name)))
        .collect();
    if chosen.is_empty() {
        let unknown = Vec::new();
        return Err(ErrorCode::RepositoriesNeeded { unknown, choices }.into());
    }
    Ok(chosen)
}

/// Refused as the worker it is to run on takes fewer repositories of a task than it changes.
fn worker_repositories(count: i64, most: i64) -> ActError {
    ErrorCode::ChangeRefused {
        why: ChangeRefusedWhy::WorkerRepositories,
        count: Some(count),
        most: Some(most),
        name: None,
        repository: None,
        repositories: None,
        branch: None,
    }
    .into()
}

/// A folder of a task made, as its row stands.
struct Folder {
    id: String,
    binding_id: String,
    ready: bool,
    path: String,
    branch: String,
    checkout: bool,
    toward: Option<String>,
    /// Whether its task is over.
    over: bool,
}

impl Tasks {
    pub fn new(parts: Parts) -> Self {
        Self {
            reads: Reads::new(parts.ledger.store().clone()),
            parts,
        }
    }

    pub(super) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection, &str) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let device_id = self.parts.instance.device_id.clone();
        let read = move |connection: &Connection| read(connection, &device_id);
        self.reads.run(Lane::Interactive, read).await
    }

    /// Makes a task, its thread, and a worktree for each repository it changes. One whose worktree can't be made is there all
    /// the same, that folder said failed, and what git said is the answer. Its changes name the call they answer (`cause`),
    /// where it is one: what an agent asked of a tool is none.
    pub async fn create(
        &self,
        cause: Option<&Cause>,
        task: NewTask,
    ) -> Result<CreatedTask, ActError> {
        self.create_also(cause, task, |_, _| Ok(())).await
    }

    /// The same, with what else must hold of it as it is made, and what is said of it, in the transaction that makes it:
    /// refused, nothing is made. A lead's counts what it started already here, so tasks asked for side by side can't pass its
    /// most.
    pub async fn create_also<E>(
        &self,
        cause: Option<&Cause>,
        task: NewTask,
        also: impl FnOnce(&Writing<'_>, &CreatedTask) -> Result<(), E> + Send + 'static,
    ) -> Result<CreatedTask, E>
    where
        E: From<ActError> + From<WriteError> + Send + 'static,
    {
        let project_id = task.project_id.clone();
        let project = self
            .read(move |connection, device_id| project(connection, device_id, &project_id))
            .await
            .map_err(ActError::from)?;
        // This computer's place has chats and no board: a task there would have nowhere to go.
        let aside = task.shelf != Shelf::Board;
        if project.computer && !aside {
            let why = TaskRefusal::NoBoard;
            return Err(ActError::from(ErrorCode::TaskRefused { why }).into());
        }
        let mut chosen = chosen(project.repositories, &task.repositories, aside)?;
        let count = chosen.len() as i64;
        if let Some(most) = task.worker_most.filter(|most| count == 0 || count > *most) {
            return Err(worker_repositories(count, most).into());
        }
        self.set_toward(&mut chosen, &task.toward).await?;
        let rule = project.rule;
        let made = {
            let (task, chosen, rule) = (task.clone(), chosen.clone(), rule.clone());
            let making = Making {
                device_id: self.parts.instance.device_id.clone(),
                // One place for all of the task's repositories.
                root: self.parts.worktree_root.join(&project.slug),
                branch_rule: rule,
                task,
                chosen,
            };
            let write = move |writing: &Writing<'_>| {
                let (envelope, project_id) = (&making.task.envelope, &making.task.project_id);
                writing.once(envelope, Some(project_id), || {
                    let made = making.make(writing)?;
                    also(writing, &made)?;
                    Ok::<_, E>(made)
                })
            };
            self.parts.ledger.write(cause.cloned(), write).await?
        };
        let first = self
            .prepare_folders(&task, &made, &chosen, rule.is_some())
            .await?;
        // Found by the branches it has now: a repository's docs may have named them otherwise.
        let task_id = made.task_id.clone();
        self.parts
            .ledger
            .write(None, move |writing| index_task(writing, &task_id))
            .await?;
        // Set up now, without waiting, so a draft's worktree is ready by the time its plan starts. One to run on a worker is set up
        // there: set up here too, its lead would be told of this one.
        if task.worker_most.is_none() {
            self.parts.setups.begin(&made.task_id);
        }
        Ok(match first {
            None => made,
            Some((worktree, branch)) => CreatedTask {
                worktree,
                branch,
                ..made
            },
        })
    }

    /// The branch each works toward (ADR-093): the project's, where none is said. One asked for is on the remote it starts
    /// from, else the task isn't made.
    async fn set_toward(
        &self,
        chosen: &mut [Bound],
        asked: &Option<Option<String>>,
    ) -> Result<(), ActError> {
        let git = &self.parts.git;
        for one in chosen.iter_mut() {
            let binding = Binding {
                repository: one.repository(),
                base: one.base.as_deref(),
                change_target: one.change_target,
            };
            let toward = asked.as_ref().unwrap_or(&one.work_toward).as_deref();
            one.toward = toward_in(git, &binding, toward).await;
        }
        if !matches!(asked, Some(Some(_))) {
            return Ok(());
        }
        for one in chosen.iter() {
            let Some(toward) = one.toward.as_deref() else {
                continue;
            };
            let at = one.repository();
            let base = one.base.as_deref();
            let start = start_of(git, at, base, one.change_target, Some(toward)).await;
            if !has_branch(git, at, toward, &start.remote, true).await {
                let (repository, branch) = (one.name.clone(), toward.to_owned());
                return Err(ErrorCode::BranchNotFound { repository, branch }.into());
            }
        }
        Ok(())
    }

    /// The worktrees, after the task is committed: each one marked ready, or failed, once git has finished with it. A task asked
    /// for again once it is over gets none: its own may have been cleaned up since. Where the first is, and its branch.
    async fn prepare_folders(
        &self,
        task: &NewTask,
        made: &CreatedTask,
        chosen: &[Bound],
        ruled: bool,
    ) -> Result<Option<(String, String)>, ActError> {
        let task_id = made.task_id.clone();
        let planned = self
            .read(move |connection, device_id| folders_of(connection, device_id, &task_id))
            .await?;
        let mut ready: Option<(String, String)> = None;
        for folder in planned {
            let place = match chosen.iter().find(|one| one.id == folder.binding_id) {
                Some(binding) if !(folder.ready || folder.over) => {
                    self.prepare_folder(task, made, folder, binding, ruled)
                        .await?
                }
                _ => (folder.path, folder.branch),
            };
            ready.get_or_insert(place);
        }
        Ok(ready)
    }

    async fn prepare_folder(
        &self,
        task: &NewTask,
        made: &CreatedTask,
        folder: Folder,
        binding: &Bound,
        ruled: bool,
    ) -> Result<(String, String), ActError> {
        let git = &self.parts.git;
        let at = binding.repository();
        let toward = folder.toward.as_deref();
        let start = start_of(
            git,
            at,
            binding.base.as_deref(),
            binding.change_target,
            toward,
        )
        .await;
        // Merging here and looking for conflicts here go by the branch it works toward, as by the default branch.
        if let Some(toward) = toward {
            toward_here(git, at, toward, &start.remote).await;
        }
        // Named as the repository's docs say, where the person has no rule: read now, from where the task starts.
        let docs = match ruled {
            true => None,
            false => {
                conventions_on_base(git, at, &start.base, &start.remote)
                    .await
                    .branch
            }
        };
        let branch = docs.map_or_else(
            || folder.branch.clone(),
            |docs| branch_for(Some(&docs.pattern), task.issue_key.as_deref(), &made.slug),
        );
        // Local, nothing is made now: its checkout is taken as its plan starts, on the branch named now.
        if folder.checkout {
            if branch != folder.branch {
                let (id, branch) = (folder.id, branch.clone());
                let name = move |writing: &Writing<'_>| {
                    writing.change(&id, &set!("folders"; "branch" => branch))?;
                    Ok::<_, ActError>(())
                };
                self.parts.ledger.write(None, name).await?;
            }
            return Ok((folder.path, branch));
        }
        let planned = Planned {
            repository: at,
            base: &start.base,
            from: &start.remote,
            worktree: Path::new(&folder.path),
            branch: &branch,
            plain: task.plain,
            // An aside's, made as + is pressed, doesn't wait on the network: it is a copy to read, from the remote as last
            // fetched.
            fetch: task.shelf == Shelf::Board,
        };
        let prepared = prepare_worktree(git, &self.parts.room, planned).await;
        let kept = prepared.as_ref().ok().cloned();
        let place = kept.as_ref().map(|made| {
            let worktree = made.worktree.to_string_lossy().into_owned();
            (worktree, made.branch.clone())
        });
        let ended = Ended {
            folder_id: folder.id,
            path: folder.path,
            project_id: task.project_id.clone(),
            system_id: self.parts.instance.system_id.clone(),
        };
        let say = move |writing: &Writing<'_>| ended.say(writing, kept.as_ref());
        self.parts.ledger.write(None, say).await?;
        prepared?;
        // It was made, so it has a place.
        Ok(place.unwrap_or_default())
    }
}

fn folders_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Folder>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.binding_id, w.state = 'ready', w.path, w.branch, w.kind = 'checkout', w.toward,
            t.state IN ('done', 'abandoned')
        FROM folders w JOIN repository_bindings b ON b.id = w.binding_id JOIN tasks t ON t.id = w.task_id
        WHERE w.task_id = ?1 AND w.device_id = ?2 ORDER BY b.created_at, b.rowid",
        (task_id, device_id),
        |row| {
            Ok(Folder {
                id: row.get(0)?,
                binding_id: row.get(1)?,
                ready: row.get(2)?,
                path: row.get(3)?,
                branch: row.get(4)?,
                checkout: row.get::<_, Option<bool>>(5)?.unwrap_or(false),
                toward: row.get(6)?,
                over: row.get(7)?,
            })
        },
    )
}

/// A folder git has finished with.
struct Ended {
    folder_id: String,
    path: String,
    project_id: String,
    system_id: String,
}

impl Ended {
    /// Says it is ready, where it was made, or that it failed.
    fn say(&self, writing: &Writing<'_>, made: Option<&Made>) -> Result<(), ActError> {
        let (columns, kind, payload) = match made {
            None => {
                let columns = set!("folders"; "state" => "failed".to_owned());
                let payload = fields! { "path" => self.path.as_str() };
                (columns, "folder.failed", payload)
            }
            Some(made) => {
                let worktree = made.worktree.to_string_lossy().into_owned();
                let columns = set!("folders";
                    "state" => "ready".to_owned(),
                    "base_ref" => made.start.base_ref.clone(),
                    "base_commit" => made.start.base_commit.clone(),
                    "path" => worktree.clone(),
                    "branch" => made.branch.clone(),
                );
                let payload = fields! {
                    "worktree" => worktree,
                    "branch" => made.branch.as_str(),
                    "baseRef" => made.start.base_ref.as_str(),
                    "baseCommit" => made.start.base_commit.as_str(),
                    "fetched" => made.start.fetched,
                    "plain" if made.plain.then_some(true),
                };
                (columns, "folder.ready", payload)
            }
        };
        let revision = writing.change(&self.folder_id, &columns)?;
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: &self.folder_id,
            revision,
            kind,
            payload,
            actor_id: &self.system_id,
            command_id: None,
        })?;
        Ok(())
    }
}

/// What a task's rows are made of.
struct Making {
    task: NewTask,
    chosen: Vec<Bound>,
    device_id: String,
    root: PathBuf,
    branch_rule: Option<String>,
}

impl Making {
    fn make(&self, writing: &Writing<'_>) -> Result<CreatedTask, ActError> {
        let task = &self.task;
        let project_id = task.project_id.as_str();
        // In the command's transaction, so a removal either came first or cancels what this makes.
        writing.read(|connection| super::there(connection, project_id).map_err(ActError::from))?;
        let created_at = writing.timestamp()?;
        // One the window made is new, as a project's is; taken, its row's key refuses it.
        let task_id = match &task.task_id {
            Some(id) => id.clone(),
            None => writing.id::<kinds::Task>()?,
        };
        let taken: Vec<String> = writing.read(|connection| {
            rows(
                connection,
                "SELECT slug FROM tasks WHERE project_id = ?1",
                [project_id],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        let slug = free_slug(&slugify(&task.title, "task"), &taken);
        self.task_row(writing, &task_id, &slug, &created_at)?;
        for (index, input_id) in task.request_inputs.iter().enumerate() {
            writing.insert(&set!("task_request_inputs";
                "project_id" => project_id.to_owned(),
                "task_id" => task_id.clone(),
                "position" => index as i64 + 1,
                "user_input_id" => input_id.clone(),
            ))?;
        }
        let thread_id = writing.id::<kinds::Thread>()?;
        writing.insert(&set!("threads";
            "id" => thread_id.clone(),
            "project_id" => project_id.to_owned(),
            "kind" => "task".to_owned(),
            "task_id" => task_id.clone(),
            "created_at" => created_at.clone(),
        ))?;
        // Planned by the rule, else Althar's own until the repository's docs are read.
        let rule = self.branch_rule.as_deref();
        let branch = branch_for(rule, task.issue_key.as_deref(), &slug);
        let mut made: Option<(String, String)> = None;
        for one in &self.chosen {
            let folder = self.folder(writing, one, &task_id, &slug, &branch, &created_at)?;
            made.get_or_insert(folder);
        }
        self.said(writing, &task_id)?;
        let (folder_id, worktree) = made.unwrap_or_default();
        Ok(CreatedTask {
            task_id,
            slug,
            thread_id,
            folder_id,
            worktree,
            branch,
        })
    }

    fn task_row(
        &self,
        writing: &Writing<'_>,
        task_id: &str,
        slug: &str,
        created_at: &str,
    ) -> Result<(), ActError> {
        let task = &self.task;
        let request = task.request.as_deref().map(js::trim);
        let artifact = match &task.shelf {
            Shelf::Artifact(canvas_id) => Some(canvas_id.clone()),
            _ => None,
        };
        let columns = set!("tasks";
            "id" => task_id.to_owned(),
            "project_id" => task.project_id.clone(),
            "title" => task.title.clone(),
            "description" => task.description.clone().unwrap_or_default(),
            // What the person asked for, in their words: its thread opens with it.
            "request" if request.filter(|words| !words.is_empty()).map(str::to_owned),
            "slug" => slug.to_owned(),
            "shelf" if (task.shelf != Shelf::Board).then(|| "scratch".to_owned()),
            "artifact_chat" if artifact.as_ref().map(|_| 1_i64),
            "artifact_canvas_id" if artifact,
            "created_by_actor_id" => task.envelope.actor_id.clone(),
            "created_at" => created_at.to_owned(),
        );
        let state = match task.draft {
            true => TaskState::Draft,
            false => TaskState::Open,
        };
        new_task(writing, state, columns, "Projects.createTask")?;
        Ok(())
    }

    /// A folder for one repository it changes, side by side with its others in the task's folder (ADR-006); Local, its
    /// checkout, waiting to be taken (ADR-091). Its id and where it is.
    fn folder(
        &self,
        writing: &Writing<'_>,
        one: &Bound,
        task_id: &str,
        slug: &str,
        branch: &str,
        created_at: &str,
    ) -> Result<(String, String), ActError> {
        let task = &self.task;
        writing.insert(&set!("task_repository_requirements";
            "id" => writing.id::<kinds::TaskRequirement>()?,
            "project_id" => task.project_id.clone(),
            "task_id" => task_id.to_owned(),
            "binding_id" => one.id.clone(),
            "access" => "write".to_owned(),
            "base_ref" => one.base.clone(),
        ))?;
        let folder_id = writing.id::<kinds::Folder>()?;
        let worktree = match task.local {
            true => one.repository.clone(),
            false => {
                let at = self.root.join(slug).join(&one.slug);
                at.to_string_lossy().into_owned()
            }
        };
        let base = one.toward.clone().or_else(|| one.base.clone());
        writing.insert(&set!("folders";
            "id" => folder_id.clone(),
            "project_id" => task.project_id.clone(),
            "task_id" => task_id.to_owned(),
            "binding_id" => one.id.clone(),
            "device_id" => self.device_id.clone(),
            "access" => "write".to_owned(),
            "path" => worktree.clone(),
            "base_ref" => base.unwrap_or_else(|| "main".to_owned()),
            "toward" => one.toward.clone(),
            "branch" => branch.to_owned(),
            "state" => "preparing".to_owned(),
            "created_at" => created_at.to_owned(),
            // A plain task's has its branch only once its lead changes the repository; any other's as it is made.
            "branched_at" if (!task.plain).then(|| created_at.to_owned()),
            "kind" if task.local.then(|| "checkout".to_owned()),
        ))?;
        Ok((folder_id, worktree))
    }

    /// The facts of it, its row for search, and its card.
    fn said(&self, writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
        let task = &self.task;
        let fact = |kind, payload: Json, command_id| {
            writing.record(&Fact {
                project_id: Some(&task.project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: task_id,
                revision: 1,
                kind,
                payload,
                actor_id: &task.envelope.actor_id,
                command_id,
            })
        };
        let slugs: Vec<Json> = self
            .chosen
            .iter()
            .map(|one| Json::from(one.slug.as_str()))
            .collect();
        let payload = fields! { "title" => task.title.as_str(), "repositories" => slugs };
        fact("task.created", payload, Some(&task.envelope.command_id))?;
        // Where it was put, as `shelve` records it: what moves it off Scratch later counts from here.
        if task.shelf != Shelf::Board {
            fact("task.shelved", fields! { "shelf" => "scratch" }, None)?;
        }
        index_task(writing, task_id)?;
        // A task started by hand shows in the coordinator's thread as its card; a draft's card comes with its plan, or with
        // it, where it is the coordinator's.
        if !task.draft || task.card {
            post_card(writing, &task.project_id, task_id)?;
        }
        Ok(())
    }
}
