//! Starting a run in a task's worktree, or in Althar's own copy of a repository's default branch.

use std::path::PathBuf;

use althar_domain::kinds;
use althar_kit::errors::LaunchRefusedWhy;
use althar_record::Writing;
use althar_rt_store::device::this_device;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rules::system::Platform;
use rusqlite::Connection;

use super::launch::{Launch, ShownLaunch, locked};
use super::places::{
    Binding, Facts, Kept, Project, names_of, refused, refused_saying, refused_with, run_of_kept,
};
use super::run_process::installed_as_locked;
use super::running::ToRun;
use super::{Asked, Launches, RUN_COPIES, on_disk, place_key, places};
use crate::scratch::{BuildsAs, become_task, builds_as};
use crate::starts_from::start_of;
use crate::workers::opening::worker_of;
use crate::worktrees::copies::CopyOf;

/// The runnable chosen, its repository, and the root it is in now.
struct Chosen {
    kept: Kept,
    binding: Binding,
    root: PathBuf,
}

/// The one asked for, else the first of those here that says how it runs, as the place's copy is now. It waits on the disk.
fn chosen(kept: Vec<Kept>, places: Vec<places::Place>, on: Platform) -> Option<Chosen> {
    kept.into_iter().find_map(|kept| {
        let place = places
            .iter()
            .find(|one| one.binding.id == kept.binding_id)?;
        run_of_kept(&kept, &place.binding, &place.root, on)?;
        Some(Chosen {
            kept,
            binding: place.binding.clone(),
            root: place.root.clone(),
        })
    })
}

/// Nothing of the project to run on this computer.
pub(super) fn project_not_here() -> ActError {
    let words = format!("The project has no repository on {} to run.", this_device());
    refused_saying(LaunchRefusedWhy::ProjectNotHere, words)
}

/// What is asked to run is of a repository with no copy on this computer.
pub(super) fn repository_not_here() -> ActError {
    let words = format!(
        "Its repository has no copy on {} to run it in.",
        this_device()
    );
    refused_saying(LaunchRefusedWhy::RepositoryNotHere, words)
}

/// Nothing says how any of these repositories runs, `on` the branch or pull request asked for, where one was.
pub(super) fn no_way_to_run(repositories: Vec<String>, on: Option<String>) -> ActError {
    let facts = Facts {
        repositories: Some(repositories),
        on,
        ..Facts::default()
    };
    refused_with(LaunchRefusedWhy::NoWayToRun, facts)
}

impl Launches {
    /// The project as a run reads it now.
    pub(super) async fn project(
        &self,
        project_id: &str,
        task_id: Option<&str>,
    ) -> Result<Project, ReadError> {
        let device = self.0.parts.instance.device_id.clone();
        let (project_id, task_id) = (project_id.to_owned(), task_id.map(str::to_owned));
        let read = move |connection: &Connection| {
            places::project(connection, &device, &project_id, task_id.as_deref())
        };
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    /// A new run's id.
    pub(super) fn new_id(&self) -> Result<String, ActError> {
        Ok(self.0.parts.ledger.making().id::<kinds::Process>()?)
    }

    /// Runs the project on its own, or in a task's worktrees, whose folder comes back first where it was removed and stays
    /// until what starts runs, or doesn't (ADR-056).
    pub(super) async fn start_here(&self, asked: &Asked) -> Result<ShownLaunch, ActError> {
        let key = place_key(&asked.project_id, asked.task_id.as_deref());
        let starting = async {
            let Some(task_id) = &asked.task_id else {
                return self.started(asked).await;
            };
            let parts = &self.0.parts;
            let marked = async { Ok(self.0.runs.starting_from(task_id)) };
            let person = &parts.instance.person_id;
            let (_, _from) = parts
                .folders
                .bring_back_then(task_id, person, marked)
                .await?;
            self.started(asked).await
        };
        self.0.starting.with_lock(&key, starting).await
    }

    /// The worker a task works on; none for one that works here, or no task.
    pub(super) async fn worker_of(
        &self,
        task_id: Option<String>,
    ) -> Result<Option<String>, ReadError> {
        let Some(task_id) = task_id else {
            return Ok(None);
        };
        let read = move |connection: &Connection| worker_of(connection, &task_id);
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    async fn stands_as(&self, task_id: Option<&str>) -> Result<BuildsAs, ReadError> {
        let Some(task_id) = task_id.map(str::to_owned) else {
            return Ok(BuildsAs::Task);
        };
        let read = move |connection: &Connection| builds_as(connection, &task_id);
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    async fn started(&self, asked: &Asked) -> Result<ShownLaunch, ActError> {
        let parts = &self.0.parts;
        let task_id = asked.task_id.as_deref();
        // An aside's copy is never set up, so nothing of the project runs from it: running it makes it a task.
        let stands = self.stands_as(task_id).await?;
        if stands == BuildsAs::Never {
            return Err(refused(LaunchRefusedWhy::Aside));
        }
        // A task's folder is set up before anything runs from it, however it came back: here, or as it opened, or before.
        let worker = self.worker_of(asked.task_id.clone()).await?;
        let on = match &worker {
            Some(_) => Platform::Linux,
            None => Platform::here(),
        };
        if let Some(task_id) = task_id.filter(|_| worker.is_none()) {
            parts.setups.ready(task_id).await;
        }
        let project = self.project(&asked.project_id, task_id).await?;
        let places = project.named(asked.repository.as_deref(), task_id.is_some())?;
        if places.is_empty() {
            return Err(match task_id {
                None => project_not_here(),
                Some(_) => refused(LaunchRefusedWhy::TaskNotHere),
            });
        }
        let one = project.asked(asked.runnable_id.as_deref())?;
        if let Some(one) = one
            && !(places.iter()).any(|place| place.binding.id == one.binding_id)
        {
            return Err(match task_id {
                None => repository_not_here(),
                Some(_) => refused(LaunchRefusedWhy::TaskRepositoryNotHere),
            });
        }
        let kept = one.map_or_else(|| project.kept.clone(), |one| vec![one.clone()]);
        let names = names_of(&places);
        let Some(chosen) = on_disk(move || chosen(kept, places, on)).await? else {
            return Err(no_way_to_run(names, None));
        };
        let its = |launch: &Launch| {
            launch.task_id.as_deref() == task_id
                && launch.copied.is_none()
                && launch.runnable_id == chosen.kept.id
        };
        if let Some(going) = self.gone_on_or_forgotten(its).await {
            return Ok(going);
        }

        let Chosen {
            kept,
            binding,
            root,
        } = chosen;
        let (root, copied) = match task_id {
            Some(_) => (root, None),
            None => {
                let (copy, branch) = self.run_copy(&project.slug, &binding).await?;
                (copy, Some(branch))
            }
        };
        let at = root.clone();
        let (kept, binding, run) = on_disk(move || {
            let run = run_of_kept(&kept, &binding, &at, on);
            (kept, binding, run)
        })
        .await?;
        let run = run.ok_or_else(|| no_way_to_run(vec![binding.name.clone()], None))?;
        // An aside of start_task's that really runs is a task from here, its copy set up first.
        if let (BuildsAs::Becomes, Some(task_id)) = (stands, &asked.task_id) {
            let (instance, id) = (parts.instance.clone(), task_id.clone());
            let becomes = move |writing: &Writing<'_>| become_task(writing, &instance, &id);
            parts.ledger.write(None, becomes).await?;
            if worker.is_none() {
                parts.setups.ready(task_id).await;
            }
        }
        let title = self.title_of(asked.task_id.clone()).await?;
        // Where it runs, in words: what the task is, or the branch its copy is of, which may be the one before Work toward
        // moved.
        let at = title
            .or(copied)
            .unwrap_or_else(|| binding.base().to_owned());
        self.launch_in(ToRun {
            id: self.new_id()?,
            project_id: asked.project_id.clone(),
            task_id: asked.task_id.clone(),
            thread_id: asked.thread_id.clone(),
            folder: binding.within(&root),
            kept,
            binding,
            run,
            at,
            copy: None,
            worker: worker.map(|worker_id| (worker_id, root)),
        })
        .await
    }

    pub(super) async fn title_of(
        &self,
        task_id: Option<String>,
    ) -> Result<Option<String>, ReadError> {
        let Some(task_id) = task_id else {
            return Ok(None);
        };
        let title = "SELECT title FROM tasks WHERE id = ?1";
        let read =
            move |connection: &Connection| first(connection, title, [task_id], |row| row.get(0));
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    /// A run already going in the same place, which is the one there is: two would want the same port. One being stopped isn't,
    /// but holds its port and its folder until it is over, so the next waits for that. Where there is none, those that ended
    /// there by themselves go as the next one starts, which says how it runs now: said at once, as the next may not start.
    pub(super) async fn gone_on_or_forgotten(
        &self,
        its: impl Fn(&Launch) -> bool,
    ) -> Option<ShownLaunch> {
        let runs = &self.0.runs;
        let going = || {
            let there = runs.those(|launch| its(launch) && launch.is_going());
            there
                .into_iter()
                .find(|launch| !launch.is_over_as_stopped())
        };
        while let Some(launch) = going() {
            if !launch.now().stopped {
                return Some(launch.shown());
            }
            launch.closed.wait().await;
        }
        for ended in runs.those(|launch| its(launch) && !launch.is_going()) {
            runs.forget(&ended);
            runs.tell(&ended.project_id);
        }
        None
    }

    /// A copy of the repository's default branch to run, Althar's own: made fresh as a run starts, unless something of the
    /// repository runs from it now, which a fresh copy would change under it. With it, the branch it is of.
    async fn run_copy(
        &self,
        project: &str,
        binding: &Binding,
    ) -> Result<(PathBuf, String), ActError> {
        let parts = &self.0.parts;
        let folder = parts.worktree_root.join(project).join(RUN_COPIES);
        let path = folder.join(&binding.slug);
        let running = self.0.runs.those(|launch| {
            launch.task_id.is_none()
                && launch.copied.is_none()
                && launch.binding_id == binding.id
                && launch.is_going()
        });
        let at = path.clone();
        let there = on_disk(move || {
            std::fs::create_dir_all(&folder)?;
            Ok::<_, std::io::Error>(at.exists())
        });
        let there = there.await?;
        let there = there.map_err(|error| ReadError::unreadable(path.to_string_lossy(), error))?;
        if running.is_empty() || !there {
            let (base, toward) = (
                binding.default_base.as_deref(),
                binding.work_toward.as_deref(),
            );
            let repository = &binding.repository;
            let start = start_of(&parts.git, repository, base, binding.change_target, toward).await;
            let copy = CopyOf {
                repository,
                path: &path,
                from: repository,
                remote: &start.remote,
            };
            parts.copies.fresh(copy, &start.base, None).await?;
            installed_as_locked(&parts.git, &path).await?;
            // The branch the copy is of, as resolved: a fork's upstream's default, where its work goes there, needn't be
            // named as its own.
            locked(&self.0.copied_of).insert(binding.id.clone(), start.base);
        }
        let of = locked(&self.0.copied_of).get(&binding.id).cloned();
        Ok((path, of.unwrap_or_else(|| binding.base().to_owned())))
    }
}
