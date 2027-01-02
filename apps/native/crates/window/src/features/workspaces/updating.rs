//! An older workspace's update, for its window to offer (`useWorkspaceUpdating` in `features/workspaces/useWorkspaces.ts`):
//! run by the window itself where it reaches the workspace over SSH by the launcher Althar installs, or through WSL (its
//! press, where it's got to as the connection says, and the window reconnecting onto the new release once it answers);
//! where it can't, the command to run there and Check again.
//!
//! Only where a published release would help: the newest is looked for first, and where it's no newer than the last
//! without what the workspace lacks, none is out yet, with Check again looking anew. A workspace run from its own launcher
//! may be a source checkout's, which pulling brings it, so it isn't asked; where the newest can't be found out, the update
//! is offered, and says itself how it went.
//!
//! Where the newest release moves the workspace's data to a new format, it's asked about first: the window looks at what
//! the update changes as it's offered, so the press asks at once, and where it hadn't yet, the app answers that it needs
//! asking. Accepted, it goes for that release only.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::elsewhere::model::{
    HostReleaseNews, Reach, RemoteWorkspace, UpdateChange, WorkspaceUpdateCheck, WorkspaceUpdated,
    newer,
};
use althar_contract::transport::ssh::quote;
use althar_kit_screens::update_workspace::{
    WorkspaceInstalled, WorkspaceRelease, WorkspaceUpdateOffer, WorkspaceUpdateRun,
    WorkspaceUpdateStep,
};
use futures_lite::future::BoxedLocal;

use crate::model::{Scope, State};

/// The newest host release whose window can't make projects there.
pub const LAST_WITHOUT_MAKING_PROJECTS: &str = "0.1.0";
/// The newest host release whose window can't set it up: sign its agents in or connect its code hosts from here. A
/// workspace on it, or older, is offered its update for that once a release past it is out, as for each below.
pub const LAST_WITHOUT_SETTING_UP: &str = "0.2.0";
/// The newest whose window can't change the workspace's own settings.
pub const LAST_WITHOUT_HOME_SETTINGS: &str = "0.2.1";
/// The newest whose window can't change a project's settings.
pub const LAST_WITHOUT_PROJECT_SETTINGS: &str = "0.3.3";
/// The newest without the person's instructions.
pub const LAST_WITHOUT_INSTRUCTIONS: &str = "0.3.4";

/// The launcher a workspace's SSH connection runs where none is saved for it: where Althar installs one.
const USUAL_LAUNCHER: &str =
    r#""${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher""#;

/// What the app does for a window's workspace elsewhere that is older than the window.
pub trait UpdateHost {
    /// The workspace, as saved; none before the app says.
    fn workspace(&self) -> Option<RemoteWorkspace>;
    fn connected(&self) -> bool;
    /// The tasks at work there, which its restart stops, as last counted.
    fn busy(&self) -> u32;
    /// The newest host release published, as last found, or afresh.
    fn release(&self, fresh: bool) -> BoxedLocal<Result<HostReleaseNews, String>>;
    /// What updating it would change.
    fn check(&self) -> BoxedLocal<Result<WorkspaceUpdateCheck, String>>;
    /// Updates it: once the new release runs, or why it didn't. One that moves its data goes only where `accept` names it.
    fn update(&self, accept: Option<String>) -> BoxedLocal<Result<WorkspaceUpdated, String>>;
    fn reconnect(&self);
}

/// How the workspace updates, run there, and how sure the window is of it.
pub fn update_of(workspace: Option<&RemoteWorkspace>) -> (String, WorkspaceInstalled) {
    let ssh = workspace.and_then(RemoteWorkspace::ssh);
    let launcher = ssh.and_then(|ssh| ssh.launcher.as_deref());
    let runs = launcher.map_or_else(|| USUAL_LAUNCHER.to_owned(), quote);
    let profile = ssh
        .and_then(|ssh| ssh.profile.as_deref())
        .map_or_else(String::new, |profile| {
            format!(" --profile {}", quote(profile))
        });
    let installed = match workspace.map(|one| &one.reach) {
        Some(Reach::Wsl { .. }) => WorkspaceInstalled::Known,
        Some(Reach::Ssh { .. }) if launcher.is_none() => WorkspaceInstalled::Known,
        Some(Reach::Ssh { .. }) => WorkspaceInstalled::Custom,
        Some(Reach::Https { .. }) | None => WorkspaceInstalled::Unknown,
    };
    (
        format!("sh {runs} update --apply --wait{profile}"),
        installed,
    )
}

#[derive(Clone, Default)]
enum Running {
    #[default]
    Idle,
    UnderWay,
    /// Updated: the window reconnects.
    Done,
    Confirm(WorkspaceUpdateCheck),
    Failed(String),
}

#[derive(Clone, Default)]
enum News {
    #[default]
    Unasked,
    Asking,
    Found(HostReleaseNews),
    /// It couldn't be found out: the update is offered all the same.
    Unknown,
}

#[derive(Clone, Default)]
struct Inner {
    running: Running,
    news: News,
    /// What the update moves, where it moves the workspace's data.
    moving: Option<WorkspaceUpdateCheck>,
}

pub struct WorkspaceUpdating {
    host: Rc<dyn UpdateHost>,
    inner: State<Inner>,
    checked: Cell<bool>,
}

impl WorkspaceUpdating {
    pub fn new(host: Rc<dyn UpdateHost>, scope: &Scope) -> WorkspaceUpdating {
        WorkspaceUpdating {
            host,
            inner: State::new(Inner::default(), scope),
            checked: Cell::new(false),
        }
    }

    /// Asks what its offer needs, once: the newest release, and what the update would change. The panel shows.
    pub fn look(&self) {
        let workspace = self.host.workspace();
        let Some(workspace) = workspace.filter(|_| !self.checked.replace(true)) else {
            return;
        };
        let installed = update_of(Some(&workspace)).1;
        if installed != WorkspaceInstalled::Custom {
            self.look_released();
        }
        if installed == WorkspaceInstalled::Known {
            let (inner, checking) = (self.inner.clone(), self.host.check());
            self.inner.scope().detach(async move {
                if let Ok(check) = checking.await
                    && check.change == UpdateChange::Data
                {
                    inner.update(|inner| inner.moving = Some(check));
                }
            });
        }
    }

    /// Asks for the newest release, once, whatever the workspace runs: whether it is behind at all.
    pub fn look_released(&self) {
        if self.inner.read(|inner| matches!(inner.news, News::Unasked)) {
            self.ask_release(false);
        }
    }

    /// The newest release published, where it's known.
    pub fn newest(&self) -> Option<String> {
        self.inner.read(|inner| match &inner.news {
            News::Found(news) => news.newest.clone(),
            _ => None,
        })
    }

    /// What the person calls the workspace.
    pub fn name(&self) -> Option<String> {
        self.host.workspace().map(|workspace| workspace.name)
    }

    fn ask_release(&self, fresh: bool) {
        self.inner.update(|inner| inner.news = News::Asking);
        let (inner, asking) = (self.inner.clone(), self.host.release(fresh));
        self.inner.scope().detach(async move {
            let found = asking.await;
            inner.update(|inner| {
                inner.news = found.map_or(News::Unknown, News::Found);
            });
        });
    }

    /// Its update, as it stands; `since` is the last release without what the workspace lacks.
    pub fn offer(&self, since: &str) -> WorkspaceUpdateOffer {
        let (command, installed) = update_of(self.host.workspace().as_ref());
        let offer = WorkspaceUpdateOffer {
            command: command.into(),
            installed,
            ..WorkspaceUpdateOffer::default()
        };
        let Inner {
            running,
            news,
            moving,
        } = self.inner.cloned();
        if matches!(running, Running::Idle) && installed != WorkspaceInstalled::Custom {
            let release = match &news {
                News::Asking => Some(WorkspaceRelease::Checking),
                News::Found(news)
                    if !(news.newest.as_deref()).is_some_and(|newest| newer(newest, since)) =>
                {
                    Some(WorkspaceRelease::Unreleased)
                }
                _ => None,
            };
            if release.is_some() {
                return WorkspaceUpdateOffer { release, ..offer };
            }
        }
        if installed != WorkspaceInstalled::Known {
            return offer;
        }
        let (busy, connected) = (self.host.busy(), self.host.connected());
        let run = match running {
            Running::Idle => WorkspaceUpdateRun::Idle {
                busy,
                moves: moving.is_some(),
            },
            Running::Confirm(check) => WorkspaceUpdateRun::Confirm {
                from: check.from.into(),
                to: check.to.into(),
                busy,
            },
            Running::UnderWay if connected => {
                WorkspaceUpdateRun::Running(WorkspaceUpdateStep::Getting)
            }
            Running::UnderWay => WorkspaceUpdateRun::Running(WorkspaceUpdateStep::Restarting),
            Running::Done => WorkspaceUpdateRun::Running(WorkspaceUpdateStep::Reconnecting),
            // The connection dropped on the way: the workspace may be serving its old release again, for a Reconnect.
            Running::Failed(problem) => WorkspaceUpdateRun::Failed {
                problem: problem.into(),
                offline: !connected,
            },
        };
        WorkspaceUpdateOffer {
            run: Some(run),
            ..offer
        }
    }

    /// Updates it: shown under way at once, and known to move its data, asked first.
    pub fn update(&self) {
        let Inner {
            running, moving, ..
        } = self.inner.cloned();
        let accepted = match running {
            Running::UnderWay | Running::Done => return,
            Running::Confirm(check) => Some(check.to),
            _ => None,
        };
        if let (None, Some(moving)) = (&accepted, moving) {
            return self.set(Running::Confirm(moving));
        }
        self.set(Running::UnderWay);
        let (inner, host) = (self.inner.clone(), self.host.clone());
        let updating = self.host.update(accepted);
        self.inner.scope().detach(async move {
            let (now, done) = match updating.await {
                Ok(WorkspaceUpdated::Confirm { check }) => (Running::Confirm(check), false),
                Ok(WorkspaceUpdated::Applied { .. }) => (Running::Done, true),
                Err(problem) => (Running::Failed(problem), false),
            };
            inner.update(|inner| inner.running = now);
            if done {
                host.reconnect();
            }
        });
    }

    pub fn cancel(&self) {
        self.set(Running::Idle);
    }

    /// Looks for a release anew where none was out; else reconnects, onto what was updated there by hand.
    pub fn check_again(&self, since: &str) {
        match self.offer(since).release {
            Some(WorkspaceRelease::Unreleased) => self.ask_release(true),
            _ => self.host.reconnect(),
        }
    }

    fn set(&self, running: Running) {
        self.inner.update(|inner| inner.running = running);
    }
}
