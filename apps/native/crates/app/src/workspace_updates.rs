//! A workspace updated from its window (Electron's `althar:workspaces-update`, `-update-check` and `-release`): over the
//! SSH it's reached by, or through WSL, by the shell's `workspaces::update`, one for the app; and the newest host release,
//! asked of GitHub a few minutes apart at most, from here rather than over the workspace's own network.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::{
    ConnectionState, HostReleaseNews, RemoteWorkspace, WorkspaceUpdateCheck, WorkspaceUpdated,
};
use althar_contract::transport::ssh::process_environment;
use althar_contract::transport::wsl::wsl_program;
use althar_shell::services::Services;
use althar_shell::workspaces::release::{find_newest_release, newest_host_version};
use althar_shell::workspaces::run::{Cancel, run_program};
use althar_shell::workspaces::update::WorkspaceUpdates;
use althar_window::features::workspaces::updating::UpdateHost;
use althar_words::words;
use futures_lite::future::BoxedLocal;

use crate::elsewhere::Elsewhere;
use crate::keys::OwnerAsks;
use crate::setups::{claims, ssh_program};
use crate::workers::{Source, apart};

/// How long the newest release found holds.
const KEPT: Duration = Duration::from_secs(10 * 60);

pub struct AppUpdates {
    updates: &'static WorkspaceUpdates<'static>,
    source: Arc<Source>,
    news: Arc<Mutex<Option<(Instant, HostReleaseNews)>>>,
    services: Arc<Services>,
    cancel: Cancel,
}

impl AppUpdates {
    /// One for the app, for as long as it runs: what runs an update, and claims the workspace after, is never let go.
    pub fn new(
        tools: Option<PathBuf>,
        owners: OwnerAsks,
        name: String,
        services: Arc<Services>,
    ) -> Rc<AppUpdates> {
        let ssh = ssh_program(tools.as_deref());
        let (source, cancel) = (Arc::new(Source::here()), Cancel::new());
        let releases = source.clone();
        let latest = Box::leak(Box::new(move |arch: &str, cancel: &Cancel, _: Duration| {
            releases
                .with(|source| find_newest_release(arch, source, cancel))
                .map_err(|problem| problem.message())
        }));
        let claim = claims(ssh.clone(), owners, name, services.clone());
        let claim = Box::leak(Box::new(
            move |workspace: &RemoteWorkspace, cancel: &Cancel| {
                if let Some(target) = workspace.ssh() {
                    claim(target, &workspace.workspace_id, cancel);
                }
            },
        ));
        let said = services.clone();
        let log = Box::leak(Box::new(move |line: &str| said.log().warn(line, &[])));
        let mut updates = WorkspaceUpdates::new(&run_program, ssh, latest, cancel.clone())
            .log(log)
            .claim(claim);
        if cfg!(windows) {
            updates = updates.wsl(wsl_program(None, &process_environment()));
        }
        Rc::new(AppUpdates {
            updates: Box::leak(Box::new(updates)),
            source,
            news: Arc::default(),
            services,
            cancel,
        })
    }

    /// The app quits: an update under way is let go.
    pub fn stop(&self) {
        self.cancel.cancel("The app quits.");
    }

    fn release(&self, fresh: bool) -> BoxedLocal<Result<HostReleaseNews, String>> {
        let (source, news) = (self.source.clone(), self.news.clone());
        let (services, cancel) = (self.services.clone(), self.cancel.clone());
        apart(move || {
            let mut news = news.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, found)) = news.as_ref()
                && !fresh
                && at.elapsed() < KEPT
            {
                return Ok(found.clone());
            }
            // A failed look isn't kept: the next asks again.
            *news = None;
            let found = source
                .with(|source| newest_host_version(source, &cancel))
                .map_err(|problem| {
                    let why = problem.message();
                    let line = format!("The newest host release couldn’t be found: {why}");
                    services.log().warn(&line, &[]);
                    (words().main.app.workspace_connections.release_unknown).to_owned()
                })?;
            let found = HostReleaseNews { newest: found };
            *news = Some((Instant::now(), found.clone()));
            Ok(found)
        })
    }
}

/// A saved workspace's update, for its window.
pub struct UpdatesOf {
    pub id: String,
    pub elsewhere: Rc<Elsewhere>,
}

impl UpdatesOf {
    /// `work` on the workspace as saved, on a thread of its own.
    fn on<T: Send + 'static>(
        &self,
        work: impl FnOnce(&WorkspaceUpdates<'static>, &RemoteWorkspace) -> Result<T, String>
        + Send
        + 'static,
    ) -> BoxedLocal<Result<T, String>> {
        let (updates, workspace) = (self.elsewhere.updates.updates, self.workspace());
        apart(move || match workspace {
            Some(workspace) => work(updates, &workspace),
            None => Err(String::new()),
        })
    }
}

impl UpdateHost for UpdatesOf {
    fn workspace(&self) -> Option<RemoteWorkspace> {
        let saved = self.elsewhere.controller().list().ok()?;
        saved.into_iter().find(|one| one.id == self.id)
    }

    fn connected(&self) -> bool {
        let owner = self.elsewhere.owner_of(&self.id);
        owner.is_some_and(|owner| {
            self.elsewhere.controller().state(owner).connection == ConnectionState::Connected
        })
    }

    fn busy(&self) -> u32 {
        let (Some(workspace), Ok(overview)) =
            (self.workspace(), self.elsewhere.controller().overview())
        else {
            return 0;
        };
        (overview.projects.get(&workspace.workspace_id)).map_or(0, |projects| {
            projects.list.iter().map(|one| one.working).sum()
        })
    }

    fn release(&self, fresh: bool) -> BoxedLocal<Result<HostReleaseNews, String>> {
        self.elsewhere.updates.release(fresh)
    }

    fn check(&self) -> BoxedLocal<Result<WorkspaceUpdateCheck, String>> {
        self.on(|updates, workspace| updates.check(workspace))
    }

    fn update(&self, accept: Option<String>) -> BoxedLocal<Result<WorkspaceUpdated, String>> {
        self.on(move |updates, workspace| updates.update(workspace, accept.as_deref()))
    }

    fn reconnect(&self) {
        self.elsewhere.reconnect(&self.id);
    }
}
