//! Another change started in a task (`startChange`, packages/runtime/src/workspace/projects/projects.ts): a branch and a
//! worktree of its own beside the task's others, working toward what the task does, a branch named for it, or another of its
//! changes, which it stacks on.

use std::path::Path;

use althar_domain::{AggregateType, ChangeTarget, kinds};
use althar_kit::errors::{ChangeRefusedWhy, ErrorCode};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use rusqlite::Connection;

use super::names::slugify;
use super::tasks::Tasks;
use crate::policy::conventions::{branch_for, rule_of};
use crate::policy::names::NameKind;
use crate::starts_from::start_of;
use crate::worktrees::making::{Made, Planned, has_branch, prepare_worktree};

/// A change to be started, as it is asked for: another of the task's is named by its name or its branch.
#[derive(Clone, Debug, Default)]
pub struct NewChange {
    pub task_id: String,
    pub name: String,
    pub branch: Option<String>,
    /// The one it stacks on: it branches from that one's branch, and its pull request goes into it.
    pub on: Option<String>,
    pub toward: Option<String>,
    pub repository: Option<String>,
    /// The one it waits for to merge, without its code: both go into the same branch.
    pub waits_for: Option<String>,
    pub actor_id: String,
}

/// A change started: its name, branch, worktree, and what it works toward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedChange {
    pub folder_id: String,
    pub name: String,
    pub branch: String,
    pub path: String,
    pub toward: String,
    /// The one it stacks on, by its name, where it does.
    pub on: Option<String>,
    /// It works toward something other than what the task's first change does: stacked, or toward a branch of its own.
    pub elsewhere: bool,
}

/// One of the task's own worktrees here, the change it works on there.
struct Own {
    id: String,
    project_id: String,
    binding_id: String,
    slug: String,
    repository_name: String,
    path: String,
    branch: String,
    name: Option<String>,
    toward: Option<String>,
    base: Option<String>,
    change_target: Option<ChangeTarget>,
    repository: String,
}

fn own_of(
    connection: &Connection,
    (device_id, task_id): (&str, &str),
) -> Result<Vec<Own>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.project_id, w.binding_id, b.slug, b.display_name AS repository_name,
              w.path, w.branch, w.name, w.toward, b.default_base_ref AS base, b.change_target, l.path AS repository
            FROM folders w JOIN tasks k ON k.id = w.task_id JOIN projects p ON p.id = k.project_id
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
            WHERE w.task_id = ?2 AND w.device_id = ?1 AND w.access = 'write' AND w.reviewing IS NULL
            ORDER BY w.created_at, w.rowid",
        [device_id, task_id],
        |row| {
            let target: Option<String> = row.get(10)?;
            Ok(Own {
                id: row.get(0)?,
                project_id: row.get(1)?,
                binding_id: row.get(2)?,
                slug: row.get(3)?,
                repository_name: row.get(4)?,
                path: row.get(5)?,
                branch: row.get(6)?,
                name: row.get(7)?,
                toward: row.get(8)?,
                base: row.get(9)?,
                change_target: target.as_deref().and_then(ChangeTarget::from_word),
                repository: row.get(11)?,
            })
        },
    )
}

/// What was said, where anything was.
fn said(words: &Option<String>) -> Option<&str> {
    words.as_deref().map(trim).filter(|words| !words.is_empty())
}

/// What a refusal names.
#[derive(Default)]
struct About {
    name: Option<String>,
    repository: Option<String>,
    repositories: Option<Vec<String>>,
    branch: Option<String>,
}

fn refused(why: ChangeRefusedWhy, about: About) -> ErrorCode {
    ErrorCode::ChangeRefused {
        why,
        name: about.name,
        repository: about.repository,
        repositories: about.repositories,
        branch: about.branch,
        count: None,
        most: None,
    }
}

/// How a change of the task's is called: its first by its branch alone.
fn called(all: &[Own], one: &Own) -> Option<String> {
    let is_first = all.first().is_some_and(|first| first.id == one.id);
    let branch = (!is_first).then(|| one.branch.clone());
    one.name.clone().or(branch)
}

/// Another change of the task's in a repository, by its name or its branch.
fn named<'a>(all: &'a [Own], binding_id: &str, asked: &str) -> Option<&'a Own> {
    let wanted = asked.to_lowercase();
    all.iter().find(|one| {
        let name = called(all, one).unwrap_or_default().to_lowercase();
        one.binding_id == binding_id && (one.branch == asked || name == wanted)
    })
}

/// A change as it was made, for its row.
struct Started {
    task_id: String,
    device_id: String,
    actor_id: String,
    project_id: String,
    binding_id: String,
    name: String,
    toward: Option<String>,
    /// The one it stacks on, with its branch.
    on: Option<(String, String)>,
    waits_for: Option<String>,
    made: Made,
}

impl Started {
    fn keep(&self, writing: &Writing<'_>) -> Result<String, ActError> {
        let (id, at) = (writing.id::<kinds::Folder>()?, writing.timestamp()?);
        let base_ref = match &self.on {
            Some((_, branch)) => branch.clone(),
            None => self.made.start.base_ref.clone(),
        };
        // A worktree as the task's first is (kind null): set up, cleaned and moved as any.
        writing.insert(&set!("folders";
            "id" => id.clone(),
            "project_id" => self.project_id.clone(),
            "task_id" => self.task_id.clone(),
            "binding_id" => self.binding_id.clone(),
            "device_id" => self.device_id.clone(),
            "access" => "write".to_owned(),
            "path" => self.made.worktree.to_string_lossy().into_owned(),
            "base_ref" => base_ref,
            "base_commit" => self.made.start.base_commit.clone(),
            "branch" => self.made.branch.clone(),
            "state" => "ready".to_owned(),
            "created_at" => at.clone(),
            "branched_at" => at,
            "name" => self.name.clone(),
            "toward" if self.toward.clone(),
            "waits_for" if self.waits_for.clone(),
        ))?;
        let or_null = |one: Option<&str>| one.map_or(Json::Null, Json::from);
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: &id,
            revision: 1,
            kind: "folder.change_started",
            payload: fields! {
                "name" => self.name.as_str(),
                "branch" => self.made.branch.as_str(),
                "toward" => or_null(self.toward.as_deref()),
                "on" => or_null(self.on.as_ref().map(|(id, _)| id.as_str())),
                "waitsFor" => or_null(self.waits_for.as_deref()),
            },
            actor_id: &self.actor_id,
            command_id: None,
        })?;
        Ok(id)
    }
}

impl Tasks {
    /// Starts another change in a task, its worktree set up as the first's was.
    pub async fn start_change(&self, asked: NewChange) -> Result<StartedChange, ActError> {
        let name = trim(&asked.name).to_owned();
        if name.is_empty() {
            return Err(refused(ChangeRefusedWhy::Unnamed, About::default()).into());
        }
        let task_id = asked.task_id.clone();
        let own = self.read(move |connection, device_id| own_of(connection, (device_id, &task_id)));
        let own = own.await?;
        // A review reads a copy, and a plain task has its worktree once its lead writes: neither has one to start a change
        // beside.
        let Some(first_one) = own.first() else {
            return Err(refused(ChangeRefusedWhy::NoWorktree, About::default()).into());
        };
        let found = match said(&asked.repository).map(str::to_lowercase) {
            None => Some(first_one),
            Some(asked) => own
                .iter()
                .find(|one| one.slug == asked || one.repository_name.to_lowercase() == asked),
        };
        let Some(at) = found else {
            let mut repositories: Vec<String> = Vec::new();
            for one in &own {
                if !repositories.contains(&one.repository_name) {
                    repositories.push(one.repository_name.clone());
                }
            }
            let about = About {
                repository: Some(asked.repository.unwrap_or_default()),
                repositories: Some(repositories),
                ..About::default()
            };
            return Err(refused(ChangeRefusedWhy::NoRepository, about).into());
        };
        let taken = |one: &Own| {
            let its = one.name.as_deref().map(str::to_lowercase);
            its.is_some_and(|its| its == name.to_lowercase())
        };
        if own.iter().any(taken) {
            let about = About {
                name: Some(name),
                ..About::default()
            };
            return Err(refused(ChangeRefusedWhy::NameTaken, about).into());
        }
        let beside = |asked: &Option<String>, why: ChangeRefusedWhy| {
            let Some(wanted) = said(asked) else {
                return Ok(None);
            };
            let found = named(&own, &at.binding_id, wanted);
            found.map(Some).ok_or_else(|| {
                let about = About {
                    name: asked.clone(),
                    repository: Some(at.repository_name.clone()),
                    ..About::default()
                };
                ActError::from(refused(why, about))
            })
        };
        let below = beside(&asked.on, ChangeRefusedWhy::NothingBelow)?;
        let waited = beside(&asked.waits_for, ChangeRefusedWhy::NothingWaited)?;
        if below.is_some() && waited.is_some() {
            return Err(refused(ChangeRefusedWhy::StacksAndWaits, About::default()).into());
        }
        let toward = match below {
            Some(below) => Some(below.branch.clone()),
            None => said(&asked.toward)
                .map(str::to_owned)
                .or_else(|| waited.and_then(|waited| waited.toward.clone()))
                .or_else(|| at.toward.clone()),
        };
        let (git, repository) = (&self.parts.git, Path::new(&at.repository));
        let (remote, base) = match below {
            Some(below) => ("origin".to_owned(), below.branch.clone()),
            None => {
                let from = (at.base.as_deref(), at.change_target);
                let start = start_of(git, repository, from.0, from.1, toward.as_deref()).await;
                (start.remote, start.base)
            }
        };
        if let (None, Some(toward)) = (below, &toward)
            && at.toward.as_ref() != Some(toward)
            && !has_branch(git, repository, toward, &remote, true).await
        {
            return Err(ErrorCode::BranchNotFound {
                repository: at.repository_name.clone(),
                branch: toward.clone(),
            }
            .into());
        }
        // Named by the project's rule for branches, as the task's first was, for the change's own words.
        let slug = slugify(&name, "change");
        let branch = match said(&asked.branch) {
            Some(branch) => branch.to_owned(),
            None => {
                let project_id = at.project_id.clone();
                let rule = self.read(move |connection, _| {
                    let pattern = "SELECT json_extract(rules, '$.branchPattern') AS pattern FROM policies WHERE project_id = ?1
            ORDER BY revision DESC LIMIT 1";
                    let pattern = first(connection, pattern, [&project_id], |row| {
                        row.get::<_, Option<String>>(0)
                    });
                    Ok(pattern?.flatten())
                });
                let pattern = rule.await?;
                branch_for(rule_of(NameKind::Branch, pattern.as_deref()), None, &slug)
            }
        };
        if own.iter().any(|one| one.branch == branch) {
            let about = About {
                branch: Some(branch),
                ..About::default()
            };
            return Err(refused(ChangeRefusedWhy::BranchTaken, about).into());
        }
        // Beside the task's others, in its folder, named for the change.
        let folder = Path::new(&first_one.path).parent().unwrap_or(Path::new(""));
        let planned = Planned {
            repository,
            base: &base,
            from: &remote,
            worktree: &folder.join(format!("{}-{slug}", at.slug)),
            branch: &branch,
            plain: false,
            fetch: true,
        };
        let made = prepare_worktree(git, &self.parts.room, planned).await?;
        let started = Started {
            task_id: asked.task_id.clone(),
            device_id: self.parts.instance.device_id.clone(),
            actor_id: asked.actor_id,
            project_id: at.project_id.clone(),
            binding_id: at.binding_id.clone(),
            name: name.clone(),
            toward: toward.clone(),
            on: below.map(|below| (below.id.clone(), below.branch.clone())),
            waits_for: waited.map(|waited| waited.id.clone()),
            made: made.clone(),
        };
        let keep = move |writing: &Writing<'_>| started.keep(writing);
        let folder_id = self.parts.ledger.write(None, keep).await?;
        // Set up as the task's first worktree was, with the setup its repository keeps.
        self.parts.setups.begin(&asked.task_id);
        Ok(StartedChange {
            folder_id,
            name,
            branch: made.branch,
            path: made.worktree.to_string_lossy().into_owned(),
            elsewhere: below.is_some() || toward != first_one.toward,
            toward: toward.unwrap_or(base),
            on: below.map(|below| called(&own, below).unwrap_or_else(|| below.branch.clone())),
        })
    }
}
