//! Manage workspaces, by their projects (the renderer's `features/workspaces/ManageWorkspaces.tsx`, its `useSaved`, and
//! `useWorkspaces.ts`'s `livenessOf` and `openedAgo`): this computer first, then each saved workspace with how its
//! window stands and the projects a window on it last read. A Forget shows at once, and the app catches up behind;
//! Undo puts a forgotten workspace back where it was, at once too. Opening a workspace, or one of its projects, puts it
//! in this window's place.
//!
//! The model is GPUI-free: it reads the app's workspaces through a [`WorkspacesHost`] (the renderer's
//! `window.althar.workspaces`), which a test fakes.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use althar_client::elsewhere::model::{
    ConnectionState, Reach, RemoteWorkspace, WorkspaceProjects, WorkspaceState, WorkspacesOverview,
};
use althar_words::words;
use futures_lite::future::BoxedLocal;

use crate::shared::words::device;

/// What Manage workspaces reaches of the app's workspaces.
pub trait WorkspacesHost {
    /// What the chip's menu and Manage workspaces show, as it stands now.
    fn overview(&self) -> Option<WorkspacesOverview>;
    /// This window's workspace, and how it stands.
    fn here(&self) -> Option<WorkspaceState>;
    /// Opens a workspace (`local` or a saved one's id) in this window's place, on a project where one is given.
    fn open(&self, id: &str, project_id: Option<&str>);
    /// Opens a workspace in a window of its own, beside this one.
    fn open_apart(&self, id: &str) {
        self.open(id, None);
    }
    /// Opens a saved workspace in this window's place, on New project.
    fn open_new(&self, id: &str);
    /// Renames a saved workspace.
    fn rename(&self, id: &str, name: &str) -> Result<(), String>;
    fn forget(&self, id: &str) -> BoxedLocal<Result<(), String>>;
    fn restore(&self, id: &str) -> BoxedLocal<Result<(), String>>;
    /// Sets a security key up for permission answers on this window's workspace, paired over HTTPS and connected: done
    /// once its page is open in the browser.
    fn enroll_approval_key(&self) -> Option<BoxedLocal<Result<(), String>>> {
        None
    }
}

/// How a workspace's window stands: connected, on its way, dropped, or none open. This computer is always here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    Live,
    Connecting,
    Down,
    Rest,
}

/// How a saved workspace's windows stand, by the overview.
pub fn liveness_of(overview: Option<&WorkspacesOverview>, workspace: &RemoteWorkspace) -> Liveness {
    match overview.and_then(|overview| overview.windows.get(&workspace.workspace_id)) {
        Some(ConnectionState::Connected) => Liveness::Live,
        Some(ConnectionState::Connecting) => Liveness::Connecting,
        Some(ConnectionState::Disconnected) => Liveness::Down,
        _ => Liveness::Rest,
    }
}

/// "40 minutes ago", "Yesterday", "6 days ago": when a workspace was last opened.
pub fn opened_ago(at: Option<i64>, now: i64) -> String {
    let text = words().app.connections.use_workspaces;
    let Some(at) = at else {
        return text.not_opened.to_owned();
    };
    let minutes = ((now - at) as f64 / 60_000.0).round().max(0.0);
    if minutes < 2.0 {
        return text.just_now.to_owned();
    }
    if minutes < 60.0 {
        return text.minutes_ago(minutes);
    }
    if minutes < 60.0 * 24.0 {
        return text.hours_ago((minutes / 60.0).round());
    }
    if minutes < 60.0 * 48.0 {
        return text.yesterday.to_owned();
    }
    text.days_ago((minutes / 60.0 / 24.0).round())
}

/// Where a workspace is, as its row says beneath its name: the SSH target, the workspace's address, or WSL on this PC.
pub fn where_of(workspace: &RemoteWorkspace) -> String {
    match &workspace.reach {
        Reach::Ssh { ssh } => ssh.target.clone(),
        Reach::Https { https } => https.origin.clone(),
        Reach::Wsl { .. } => words().app.connections.wsl.r#where(device().this),
    }
}

/// One saved workspace as its row draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub workspace: RemoteWorkspace,
    pub live: Liveness,
    /// This window's own workspace.
    pub own: bool,
    pub status: String,
    pub place: String,
    /// The projects a window on it last read, where one did.
    pub projects: Option<WorkspaceProjects>,
}

/// A workspace forgotten a moment ago, which Undo puts back.
#[derive(Clone, Debug, PartialEq)]
pub struct Forgotten {
    pub workspace: RemoteWorkspace,
}

#[derive(Default)]
struct State {
    /// Names given a moment ago, shown at once while the app keeps them.
    names: std::collections::HashMap<String, String>,
    /// The workspace whose name is being changed, and what's typed so far.
    editing: Option<(String, String)>,
    hidden: HashSet<String>,
    last: Option<Forgotten>,
    problem: Option<String>,
}

/// Manage workspaces' model.
pub struct Manage {
    host: Rc<dyn WorkspacesHost>,
    state: RefCell<State>,
    now: Rc<dyn Fn() -> i64>,
}

impl Manage {
    pub fn new(host: Rc<dyn WorkspacesHost>, now: Rc<dyn Fn() -> i64>) -> Rc<Manage> {
        Rc::new(Manage {
            host,
            state: RefCell::new(State::default()),
            now,
        })
    }

    /// This window's own workspace's key: `local`, or its workspace's id.
    fn own_key(&self) -> String {
        self.host
            .here()
            .map_or_else(|| "local".to_owned(), |here| here.current.key())
    }

    /// Whether this computer's workspace is this window's.
    pub fn here_is_local(&self) -> bool {
        self.own_key() == "local"
    }

    /// This computer's projects, where a window read them.
    pub fn local_projects(&self) -> Option<WorkspaceProjects> {
        self.host
            .overview()
            .and_then(|overview| overview.projects.get("local").cloned())
    }

    /// The saved workspaces, as the person sees them: one forgotten a moment ago is gone at once.
    pub fn rows(&self) -> Vec<Row> {
        let overview = self.host.overview();
        let own = self.own_key();
        let text = words().app.connections.manage_workspaces;
        let hidden = self.state.borrow().hidden.clone();
        let now = (self.now)();
        overview
            .as_ref()
            .map(|overview| overview.workspaces.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|workspace| !hidden.contains(&workspace.id))
            .map(|mut workspace| {
                if let Some(name) = self.state.borrow().names.get(&workspace.id) {
                    workspace.name = name.clone();
                }
                let live = liveness_of(overview.as_ref(), &workspace);
                let is_own = own == workspace.workspace_id;
                let status = match live {
                    Liveness::Down => text.disconnected.to_owned(),
                    Liveness::Connecting => text.connecting.to_owned(),
                    Liveness::Live if is_own => text.this_window.to_owned(),
                    Liveness::Live => text.is_open.to_owned(),
                    Liveness::Rest => opened_ago(
                        overview
                            .as_ref()
                            .and_then(|overview| overview.opened.get(&workspace.id).copied()),
                        now,
                    ),
                };
                Row {
                    place: where_of(&workspace),
                    projects: overview.as_ref().and_then(|overview| {
                        overview.projects.get(&workspace.workspace_id).cloned()
                    }),
                    workspace,
                    live,
                    own: is_own,
                    status,
                }
            })
            .collect()
    }

    /// The workspace whose name is being changed.
    pub fn editing(&self) -> Option<String> {
        self.state
            .borrow()
            .editing
            .as_ref()
            .map(|(id, _)| id.clone())
    }

    /// Starts changing a workspace's name, from what it is; none stops, keeping it as it was.
    pub fn edit(&self, workspace: Option<&RemoteWorkspace>) {
        self.state.borrow_mut().editing =
            workspace.map(|workspace| (workspace.id.clone(), workspace.name.clone()));
    }

    /// What's typed in the name being changed.
    pub fn type_name(&self, typed: &str) {
        if let Some((_, name)) = self.state.borrow_mut().editing.as_mut() {
            *name = typed.to_owned();
        }
    }

    /// Keeps the name typed: shown at once, put back where the app refuses it. An empty one keeps the name it had.
    pub fn keep_name(&self) {
        let Some((id, name)) = self.state.borrow_mut().editing.take() else {
            return;
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.state
            .borrow_mut()
            .names
            .insert(id.clone(), name.clone());
        if let Err(why) = self.host.rename(&id, &name) {
            let mut state = self.state.borrow_mut();
            state.names.remove(&id);
            state.problem = Some(why);
        }
    }

    /// The workspace forgotten last, while Undo is offered.
    pub fn last(&self) -> Option<Forgotten> {
        self.state.borrow().last.clone()
    }

    /// What went wrong last, in words.
    pub fn problem(&self) -> Option<String> {
        self.state.borrow().problem.clone()
    }

    /// Sets a security key up for permission answers, where this window's workspace takes one.
    pub fn enroll_key(&self) -> Option<BoxedLocal<Result<(), String>>> {
        self.host.enroll_approval_key()
    }

    /// Opens a workspace in this window's place.
    pub fn open(&self, id: &str, project_id: Option<&str>) {
        self.host.open(id, project_id);
    }

    /// Opens a workspace in a window of its own, beside this one.
    pub fn open_apart(&self, id: &str) {
        self.host.open_apart(id);
    }

    /// A saved workspace's window, on New project.
    pub fn open_new(&self, id: &str) {
        self.host.open_new(id);
    }

    /// Forgets a saved workspace: gone at once, with Undo; put back where the app couldn't forget it. `then` runs once
    /// the app has, to show what changed.
    pub fn forget(self: &Rc<Self>, workspace: &RemoteWorkspace) -> BoxedLocal<()> {
        {
            let mut state = self.state.borrow_mut();
            state.hidden.insert(workspace.id.clone());
            state.last = Some(Forgotten {
                workspace: workspace.clone(),
            });
            state.problem = None;
        }
        let this = self.clone();
        let id = workspace.id.clone();
        let forgetting = self.host.forget(&id);
        Box::pin(async move {
            if let Err(why) = forgetting.await {
                let mut state = this.state.borrow_mut();
                state.hidden.remove(&id);
                state.last = None;
                state.problem = Some(why);
            }
        })
    }

    /// Undo has stood long enough: the app holds what was forgotten only a while longer. Whether it was this one's.
    pub fn settled(&self, id: &str) -> bool {
        let mut state = self.state.borrow_mut();
        let mine = (state.last.as_ref()).is_some_and(|last| last.workspace.id == id);
        if mine {
            state.last = None;
        }
        mine
    }

    /// Undo: the workspace forgotten last, back at once.
    pub fn undo(self: &Rc<Self>) -> BoxedLocal<()> {
        let Some(last) = self.state.borrow_mut().last.take() else {
            return Box::pin(async {});
        };
        let id = last.workspace.id.clone();
        self.state.borrow_mut().hidden.remove(&id);
        let this = self.clone();
        let restoring = self.host.restore(&id);
        Box::pin(async move {
            if let Err(why) = restoring.await {
                let mut state = this.state.borrow_mut();
                state.hidden.insert(id);
                state.problem = Some(why);
            }
        })
    }
}
