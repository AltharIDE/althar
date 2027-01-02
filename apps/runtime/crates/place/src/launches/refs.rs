//! Running a branch or a pull request (ADR-066): fetched by Althar into the person's repository, then run in a copy of its
//! own, detached at what it got.

use std::path::PathBuf;

use althar_kit::errors::LaunchRefusedWhy;
use althar_kit::js;
use althar_rt_store::{ActError, ReadError};

use super::launch::{Copied, Launch, Ref, RefKind, ShownLaunch};
use super::places::{Binding, Facts, Kept, refused_saying, refused_with, run_of_kept};
use super::running::{ToRun, remove_copy};
use super::starting::{no_way_to_run, project_not_here, repository_not_here};
use super::{Asked, BRANCH_COPIES, Launches, on_disk};
use crate::connections::fetches::{Fetched, Wanted};
use crate::worktrees::copies::CopyOf;
use althar_rules::system::Platform;

impl Launches {
    /// Runs a branch or a pull request in a copy of its own: the runnable asked for, else the first of its repository's that
    /// says how it runs there. One of it already running is the one there is.
    pub(super) async fn start_ref(
        &self,
        asked: &Asked,
        wanted: Ref,
    ) -> Result<ShownLaunch, ActError> {
        let project = self.project(&asked.project_id, None).await?;
        let places = project.named(asked.repository.as_deref(), false)?;
        if places.is_empty() {
            return Err(project_not_here());
        }
        let one = project.asked(asked.runnable_id.as_deref())?;
        let of = |kept: &Kept| places.iter().find(|one| one.binding.id == kept.binding_id);
        // Its repository: that of what it runs, where that was asked for; else, of those here (the one named, where one
        // was), the repository of the first kept in the person's order, as a run of the default branch picks; else the
        // first.
        let place = match one {
            Some(one) => of(one),
            None => project.kept.iter().find_map(of).or(places.first()),
        };
        let place = place.ok_or_else(|| match (one, &asked.repository) {
            // A pull request or branch is one repository's: what another repository runs can't run on it.
            (Some(one), Some(repository)) => {
                let named = one.name.clone().or_else(|| one.command.clone());
                let facts = Facts {
                    runnable: Some(named.unwrap_or_else(|| "null".to_owned())),
                    repository: Some(repository.clone()),
                    ..Facts::default()
                };
                refused_with(LaunchRefusedWhy::OtherRepository, facts)
            }
            _ => repository_not_here(),
        })?;
        let binding = &place.binding;
        let kept = match one {
            Some(one) => vec![one.clone()],
            None => {
                let its = project
                    .kept
                    .iter()
                    .filter(|one| one.binding_id == binding.id);
                its.cloned().collect()
            }
        };
        let kind = match wanted.kind {
            RefKind::Branch => "branch",
            RefKind::PullRequest => "pull",
        };
        let which = js::trim(&wanted.which);
        let key = format!("{}:{}:{kind}:{which}", asked.project_id, binding.id);
        let starting = self.started_ref(asked, &wanted, &project.slug, binding, kept);
        self.0.starting.with_lock(&key, starting).await
    }

    async fn started_ref(
        &self,
        asked: &Asked,
        wanted: &Ref,
        project: &str,
        binding: &Binding,
        kept: Vec<Kept>,
    ) -> Result<ShownLaunch, ActError> {
        let parts = &self.0.parts;
        let which = wanted.which.clone();
        let wanted = match wanted.kind {
            RefKind::Branch => Wanted::Branch(which),
            RefKind::PullRequest => Wanted::PullRequest(which),
        };
        let fetched = parts.fetches.fetch(&binding.repository, &wanted).await;
        let fetched =
            fetched.map_err(|refused| refused_saying(LaunchRefusedWhy::Unfetched, refused.0))?;
        let id = self.new_id()?;
        let folder = parts.worktree_root.join(project).join(BRANCH_COPIES);
        let copy = folder.join(&id);
        let made = on_disk(move || std::fs::create_dir_all(&folder)).await?;
        made.map_err(|error| ReadError::unreadable(copy.to_string_lossy(), error))?;
        let of = CopyOf {
            repository: &binding.repository,
            path: &copy,
            from: &binding.repository,
            remote: "origin",
        };
        let started = async {
            parts.copies.at(of, &fetched.commit).await?;
            // One at a time as what it was fetched as too: `12`, `#12` and its link are one pull request.
            let key = format!(
                "{}:{}:fetched:{}",
                asked.project_id, binding.id, fetched.label
            );
            let started = async {
                let ready = self.to_run_of(asked, &fetched, binding, kept, id, copy.clone());
                Ok::<_, ActError>(match ready.await? {
                    Ready::Going(shown) => (*shown, false),
                    Ready::ToRun(run) => (self.launch_in(*run).await?, true),
                })
            };
            self.0.starting.with_lock(&key, started).await
        };
        let started = started.await;
        // Its copy is the run's where it started, which removes it as it ends.
        if !matches!(started, Ok((_, true))) {
            remove_copy(copy.clone()).await;
        }
        started.map(|(shown, _)| shown)
    }

    async fn to_run_of(
        &self,
        asked: &Asked,
        fetched: &Fetched,
        binding: &Binding,
        kept: Vec<Kept>,
        id: String,
        copy: PathBuf,
    ) -> Result<Ready, ActError> {
        let (on, at) = (binding.clone(), copy.clone());
        let found = on_disk(move || {
            kept.into_iter()
                .find_map(|one| run_of_kept(&one, &on, &at, Platform::here()).map(|run| (one, run)))
        });
        let Some((kept, run)) = found.await? else {
            let on = Some(fetched.label.clone());
            return Err(no_way_to_run(vec![binding.name.clone()], on));
        };
        let its = |launch: &Launch| {
            let label = launch.copied.as_ref().map(|copied| &copied.label);
            label == Some(&fetched.label)
                && launch.binding_id == binding.id
                && launch.runnable_id == kept.id
        };
        if let Some(going) = self.gone_on_or_forgotten(its).await {
            return Ok(Ready::Going(Box::new(going)));
        }
        // Run again, it fetches afresh what was asked for: the branch, or the pull request, whatever its branch is by then.
        let again = match &fetched.pull_request {
            Some(pull_request) => Ref {
                kind: RefKind::PullRequest,
                which: pull_request.number.to_string(),
            },
            None => Ref {
                kind: RefKind::Branch,
                which: (fetched.branch.clone()).unwrap_or_else(|| fetched.label.clone()),
            },
        };
        let copied = Copied {
            label: fetched.label.clone(),
            commit: fetched.commit.clone(),
            again,
        };
        Ok(Ready::ToRun(Box::new(ToRun {
            id,
            project_id: asked.project_id.clone(),
            task_id: None,
            thread_id: asked.thread_id.clone(),
            folder: binding.within(&copy),
            kept,
            binding: binding.clone(),
            run,
            at: fetched.label.clone(),
            copy: Some((copied, copy)),
            worker: None,
        })))
    }
}

/// What a branch asked for comes to: one of it going already, or what to run.
enum Ready {
    Going(Box<ShownLaunch>),
    ToRun(Box<ToRun>),
}
