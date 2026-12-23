//! A project's repositories, as its settings change them (the renderer's `features/repositories/useRepositories.ts`, with
//! `useForkOffer`): as this computer has them, where each one's work goes, and each change kept at once. A pull request
//! target shows at once and is put right if the runtime says no. A folder picked or dropped is read first, so the page
//! shows what is being added while it is; adding and leaving out read the repositories, and the projects, again, so the
//! tabs and the home have them before the feed is heard. A repository cloned shows the same way, waiting where it goes
//! while it is cloned, and joins them once it is.

use std::path::PathBuf;
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    AddParentRemotePayload, AddRepositoriesPayload, ChangeTarget, CloneRepositoryPayload,
    CloneRepositoryPayloadFrom, CloneRepositoryPayloadFromConnectionId,
    CloneRepositoryPayloadFromUrl, Lane, LeaveOutRepositoryPayload, PrepareFolderPayload,
    ProjectList, ProjectRepository, ReadFolderPayload, SetRepositoryPayload, calls,
};
use althar_kit_setup::repository_clone::under;
use althar_words::words;

use crate::data::in_turn::InTurn;
use crate::host::{ClonePlace, Hosted, PickFor};
use crate::model::{Scope, State};
use crate::shared::repositories::host_repositories::CloneChoice;
use crate::shared::repositories::projects_here::CloneFrom;
use crate::shared::words::{device, short_folder};

/// A folder being added, as the page shows it while it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingFolder {
    pub id: String,
    pub name: String,
    /// Where it is, as the person knows the place: ~/code/kestrel-infra.
    pub place: String,
}

/// Where a repository chosen comes from: cloned into a place, or a checkout of it on this computer, by its grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloneTo {
    Place(ClonePlace),
    Checkout { grant: String, place: String },
}

#[derive(Default)]
struct Inner {
    failed: Option<String>,
    reading: Vec<ReadingFolder>,
    /// Folders still to add, one after another: the page is adding while any are.
    waiting: usize,
    /// Why the last answer to a fork's offer failed.
    offer_failed: Option<String>,
}

#[derive(Clone)]
pub struct RepositoriesModel {
    project_id: String,
    workspace: Rc<Workspace>,
    host: Hosted,
    scope: Scope,
    listed: Rc<Watch<Vec<ProjectRepository>>>,
    projects: Rc<Watch<ProjectList>>,
    inner: State<Inner>,
    queue: InTurn,
}

/// The person's answer to a fork's offer to push its tasks' branches to the repository it forks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Upstream,
    NotNow,
}

impl RepositoriesModel {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Hosted,
        project_id: &str,
        scope: &Scope,
    ) -> RepositoriesModel {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        RepositoriesModel {
            project_id: project_id.to_owned(),
            listed: Rc::new(reads.watch(&keys::repositories(project_id), true, told())),
            projects: Rc::new(reads.watch(&keys::projects(), true, told())),
            inner: State::new(Inner::default(), scope),
            queue: InTurn::new(scope),
            scope: scope.clone(),
            host,
            workspace,
        }
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    pub fn set_shown(&self, shown: bool) {
        self.listed.set_shown(shown);
        self.projects.set_shown(shown);
    }

    /// None until they are read.
    pub fn repositories(&self) -> Option<Rc<Vec<ProjectRepository>>> {
        self.listed.data()
    }

    /// Where its tasks' worktrees are, as the person knows the place; none before it has had a task.
    pub fn worktrees(&self) -> Option<String> {
        let list = self.projects.data()?;
        let project = list.projects.iter().find(|one| one.id == self.project_id)?;
        project.worktrees.as_deref().map(short_folder)
    }

    /// The repositories in a folder being added, until they are.
    pub fn reading(&self) -> Vec<ReadingFolder> {
        self.inner.get().reading.clone()
    }

    pub fn adding(&self) -> bool {
        self.inner.get().waiting > 0
    }

    pub fn error(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.failed.clone())
            .or_else(|| self.listed.failed().map(|failure| failure.words()))
    }

    fn fail(&self, why: Option<String>) {
        self.inner.update(|inner| inner.failed = why);
    }

    /// Shows the repositories as `change` has each.
    fn shows(&self, change: impl Fn(&mut Vec<ProjectRepository>)) {
        self.workspace.reads().set::<Vec<ProjectRepository>>(
            &keys::repositories(&self.project_id).key,
            |was| {
                let mut all = was?.clone();
                change(&mut all);
                Some(all)
            },
        );
    }

    /// Reads what a change touched again: the repositories, and the projects, which name them.
    async fn again(&self) {
        let reads = self.workspace.reads();
        let (repositories, projects) = (keys::repositories(&self.project_id), keys::projects());
        let _ = futures_lite::future::zip(
            reads.fetch(&repositories, Lane::Immediate),
            reads.fetch(&projects, Lane::Immediate),
        )
        .await;
    }

    /// Runs what changes them, says why where it failed, and reads them again either way.
    fn doing(&self, work: impl Future<Output = Result<(), Failed>> + 'static) {
        self.fail(None);
        let this = self.clone();
        self.scope.detach(async move {
            if let Err(failure) = work.await {
                this.fail(Some(failure.words()));
            }
            this.again().await;
        });
    }

    fn set_repository(
        &self,
        repository_id: &str,
        target: Option<ChangeTarget>,
        not_now: bool,
    ) -> impl Future<Output = Result<(), Failed>> + 'static {
        self.workspace
            .calls()
            .call::<calls::SetRepository>(SetRepositoryPayload {
                command_id: command_id(),
                project_id: self.project_id.clone(),
                repository_id: repository_id.to_owned(),
                change_target: target,
                not_now: not_now.then_some(true),
                ..Default::default()
            })
    }

    /// Where a fork's pull requests open.
    pub fn set_target(&self, repository_id: &str, target: ChangeTarget) {
        let sent = self.set_repository(repository_id, Some(target), false);
        self.shows(|all| {
            if let Some(fork) = all
                .iter_mut()
                .find(|one| one.id == repository_id)
                .and_then(|one| one.fork.as_mut())
            {
                fork.target = target;
            }
        });
        self.doing(sent);
    }

    /// Gone at once; they are read again either way, so one the runtime kept comes back, saying why.
    pub fn leave_out(&self, repository_id: &str) {
        let sent =
            self.workspace
                .calls()
                .call::<calls::LeaveOutRepository>(LeaveOutRepositoryPayload {
                    command_id: command_id(),
                    project_id: self.project_id.clone(),
                    repository_id: repository_id.to_owned(),
                    ..Default::default()
                });
        self.shows(|all| all.retain(|one| one.id != repository_id));
        self.doing(sent);
    }

    /// Adds the repository a fork was forked from as a remote of its clone.
    pub fn add_parent_remote(&self, repository_id: &str) {
        self.doing(
            self.workspace
                .calls()
                .call::<calls::AddParentRemote>(AddParentRemotePayload {
                    command_id: command_id(),
                    project_id: self.project_id.clone(),
                    repository_id: repository_id.to_owned(),
                    ..Default::default()
                }),
        );
    }

    /// The first repository with the offer open, once, to push a fork's tasks' branches to the repository it forks, as
    /// its host says the person can (ADR-085).
    pub fn offering(&self) -> Option<ProjectRepository> {
        self.repositories()?
            .iter()
            .find(|one| one.fork.as_ref().is_some_and(|fork| fork.offer))
            .cloned()
    }

    pub fn offer_failed(&self) -> Option<String> {
        self.inner.get().offer_failed.clone()
    }

    /// Answers the offer: gone once the runtime has the answer, either way, as it isn't offered again. Accepting changes
    /// the project's setting and no remote.
    pub fn answer(&self, repository_id: &str, answer: Answer) {
        self.inner.update(|inner| inner.offer_failed = None);
        let target = (answer == Answer::Upstream).then_some(ChangeTarget::UpstreamBranch);
        let sent = self.set_repository(repository_id, target, answer == Answer::NotNow);
        let (this, id) = (self.clone(), repository_id.to_owned());
        self.scope.detach(async move {
            match sent.await {
                Ok(()) => this.shows(|all| {
                    if let Some(fork) = all
                        .iter_mut()
                        .find(|one| one.id == id)
                        .and_then(|one| one.fork.as_mut())
                    {
                        fork.offer = false;
                        if let Some(target) = target {
                            fork.target = target;
                        }
                    }
                }),
                Err(failure) => this
                    .inner
                    .update(|inner| inner.offer_failed = Some(failure.words())),
            }
            this.again().await;
        });
    }

    /// Adds what `work` brings, one at a time, in the order they came, so none clears what another shows.
    fn queued<W>(&self, work: impl FnOnce(RepositoriesModel) -> W + 'static)
    where
        W: Future<Output = Result<(), Failed>> + 'static,
    {
        self.inner.update(|inner| inner.waiting += 1);
        let this = self.clone();
        self.queue.then(move || async move {
            this.fail(None);
            if let Err(failure) = work(this.clone()).await {
                this.fail(Some(failure.words()));
            }
            this.again().await;
            this.inner.update(|inner| {
                inner.reading.clear();
                inner.waiting -= 1;
            });
        });
    }

    fn add_repositories(
        &self,
        grant: String,
    ) -> impl Future<Output = Result<(), Failed>> + 'static {
        self.workspace
            .calls()
            .call::<calls::AddRepositories>(AddRepositoriesPayload {
                command_id: command_id(),
                project_id: self.project_id.clone(),
                grant,
                ..Default::default()
            })
    }

    /// Adds the repositories at a folder the person granted: read first, so the page shows each one coming that the
    /// project doesn't have yet, until they are read again with them.
    fn add_granted(&self, grant: String) {
        self.queued(move |this| async move {
            let folder = this
                .workspace
                .calls()
                .call::<calls::ReadFolder>(ReadFolderPayload {
                    grant: grant.clone(),
                    ..Default::default()
                })
                .await?;
            let have = this.repositories().unwrap_or_default();
            // Each comes whole, by its own name, as the runtime adds it: a folder inside one adds the repository it is in.
            let coming = folder
                .repositories
                .into_iter()
                .filter(|one| !have.iter().any(|had| had.path.as_ref() == Some(&one.path)))
                .map(|one| ReadingFolder {
                    place: short_folder(&one.path),
                    id: one.path,
                    name: one.name,
                })
                .collect();
            this.inner.update(|inner| inner.reading = coming);
            this.add_repositories(grant).await
        });
    }

    /// Asks for a folder, and adds the repositories at it. The system's picker is what the press shows, at once.
    pub fn add(&self) {
        let (this, picked) = (self.clone(), self.host.pick_folder(PickFor::Project));
        self.scope.detach(async move {
            if let Some(grant) = picked.await {
                this.add_granted(grant);
            }
        });
    }

    /// Adds the repositories at each folder dropped on the page; what isn't one says so.
    pub fn add_dropped(&self, paths: &[PathBuf]) {
        for path in paths {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (this, granted) = (self.clone(), self.host.grant_dropped(path.clone()));
            self.scope.detach(async move {
                match granted.await {
                    Some(grant) => this.add_granted(grant),
                    None => this.fail(Some(
                        words()
                            .app
                            .connections
                            .use_repositories
                            .not_folder(&name, device().this),
                    )),
                }
            });
        }
    }

    /// Adds it as the panel said: from the checkout on this computer it was found to be, or cloned into the place shown,
    /// waiting on the map where it goes from the frame it is pressed until it joins them.
    pub fn clone_in(&self, choice: &CloneChoice, to: CloneTo) {
        let name = choice.remote.rsplit('/').next().unwrap_or(&choice.remote);
        let shown = ReadingFolder {
            id: format!("clone:{}", choice.id),
            name: name.to_owned(),
            place: match &to {
                CloneTo::Checkout { place, .. } => place.clone(),
                CloneTo::Place(into) => under(&into.place, name),
            },
        };
        // Shown in the frame it is pressed: the queue shows it again as its turn comes.
        self.inner.update(|inner| inner.reading.push(shown.clone()));
        let from = match choice.from.clone() {
            CloneFrom::Connection {
                connection_id,
                path,
            } => CloneRepositoryPayloadFrom::ConnectionId(CloneRepositoryPayloadFromConnectionId {
                connection_id,
                path,
                ..Default::default()
            }),
            CloneFrom::Url(url) => CloneRepositoryPayloadFrom::Url(CloneRepositoryPayloadFromUrl {
                url,
                ..Default::default()
            }),
        };
        self.queued(move |this| async move {
            this.inner.update(|inner| inner.reading = vec![shown]);
            let into = match to {
                CloneTo::Checkout { grant, .. } => return this.add_repositories(grant).await,
                CloneTo::Place(into) => into,
            };
            let calls = this.workspace.calls();
            let cloned = calls
                .call::<calls::CloneRepository>(CloneRepositoryPayload {
                    command_id: command_id(),
                    folder: None,
                    from,
                    grant: into.grant,
                    extra: Default::default(),
                })
                .await?;
            // An empty repository clones too, with no commit to branch from: it gets its first, as a folder with no
            // commit does.
            calls
                .call::<calls::PrepareFolder>(PrepareFolderPayload {
                    command_id: command_id(),
                    grant: cloned.grant.clone(),
                    path: Some(cloned.path),
                    ..Default::default()
                })
                .await?;
            this.add_repositories(cloned.grant).await
        });
    }
}
