//! Which workspace each window follows, and how its connection stands (Electron's `main/workspaces/controller.ts`): a
//! window is put on this computer's workspace or a saved one, and only ever by what the app knows. A window never names
//! a workspace's identity or claims a paired device's authority: it names a saved workspace by its id, or a check this
//! same window made a moment ago, by the one-use id the check gave.
//!
//! - A check of a host (`inspect`) reads its `althar-host status`, refuses one of another major version, and is kept
//!   five minutes for the window that made it: saved (`save`), saved and opened (`connect`), or made the way a saved
//!   workspace is reached (`change`, only where it is the same workspace). A window's next check, its page loaded
//!   again, its form called off or its close, calls it off; and while the app closes, none is taken.
//! - A pairing code (`pair`) is exchanged for a workspace saved and opened in the window's place.
//! - A window's connection is begun (`begin`) as a numbered attempt: only the attempt current may say it connected or
//!   dropped, so what an older one says late changes nothing. It connected only as who the workspace should say: its
//!   workspace, as its socket, or over SSH as the person's device it signed in as, given as the workspace's owner.
//! - Forgetting a saved workspace keeps it here half a minute, so Undo puts it back where it was without a window naming
//!   it.
//!
//! Every refusal is in words the window shows.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use althar_contract::transport::ssh::is_identity;
use althar_contract::{API_VERSION, ClientIdentity, ClientRole};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use serde_json::Value;

use super::cancel::Cancel;
use super::model::{
    CheckedWorkspace, ConnectionState, HostStatus, Reach, RemoteWorkspace, SetupTarget,
    WindowWorkspace, WorkspaceKind, WorkspaceProjects, WorkspaceState, WorkspacesOverview,
};
use super::store::{SavedWorkspaces, are_relay_names, setup_target, workspace_name};

/// How long a check is kept for its window.
pub const CHECK_KEPT: i64 = 5 * 60_000;
/// How long a forgotten workspace may be put back.
pub const FORGOTTEN_FOR: i64 = 30_000;
/// The most checks and pairings under way at once, for every window.
const AT_ONCE: usize = 8;

/// A window, by the id the app gives it.
pub type Owner = u64;
/// Hears a window's state change.
pub type Changed = Rc<dyn Fn(Owner, &WorkspaceState)>;
/// The path in its distro of a WSL folder a window picked, by the id the app gave it, where it is in the distro named.
pub type WslFolder = Rc<dyn Fn(&Value, &str) -> Option<String>>;

/// What was done, as Althar's usage counts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsageEvent {
    Pairing(Outcome),
    SshCheck(Outcome),
    WslCheck(Outcome),
    Connection {
        transport: WorkspaceKind,
        outcome: ConnectionOutcome,
    },
}

impl UsageEvent {
    /// As usage data names it, with what it says: words of a fixed list alone (`WorkspaceUsageEvent`).
    pub fn said(&self) -> serde_json::Value {
        let ended = |outcome: &Outcome, done: &'static str| match outcome {
            Outcome::Done => done,
            Outcome::Failed => "failed",
            Outcome::Cancelled => "cancelled",
        };
        let (name, properties) = match self {
            UsageEvent::Pairing(outcome) => (
                "home_pairing",
                serde_json::json!({ "outcome": ended(outcome, "paired") }),
            ),
            UsageEvent::SshCheck(outcome) => (
                "home_ssh_check",
                serde_json::json!({ "outcome": ended(outcome, "verified") }),
            ),
            UsageEvent::WslCheck(outcome) => (
                "home_wsl_check",
                serde_json::json!({ "outcome": ended(outcome, "verified") }),
            ),
            UsageEvent::Connection { transport, outcome } => {
                let transport = match transport {
                    WorkspaceKind::Ssh => "ssh",
                    WorkspaceKind::Https => "https",
                    WorkspaceKind::Wsl => "wsl",
                };
                let outcome = match outcome {
                    ConnectionOutcome::Connected => "connected",
                    ConnectionOutcome::Failed => "failed",
                    ConnectionOutcome::Disconnected => "disconnected",
                };
                (
                    "home_connection",
                    serde_json::json!({ "transport": transport, "outcome": outcome }),
                )
            }
        };
        serde_json::json!({ "name": name, "properties": properties })
    }
}

/// How a check or a pairing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Paired, or verified.
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionOutcome {
    Connected,
    Failed,
    Disconnected,
}

/// Checks a host: what its `althar-host status` says.
pub type Inspect = Rc<dyn Fn(SetupTarget, Cancel) -> BoxedLocal<Result<HostStatus, String>>>;
/// Exchanges a pairing code, under a name: the workspace paired.
pub type Pair = Rc<dyn Fn(String, String, Cancel) -> BoxedLocal<Result<RemoteWorkspace, String>>>;

/// Where a window goes as the person asks: a workspace, on a project or on New project (`fresh`), in the place of the
/// window that asked (`from`) or `apart` in one of its own, with a WSL folder picked on this computer where one is.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub workspace: WindowWorkspace,
    pub project_id: Option<String>,
    pub fresh: bool,
    pub from: Owner,
    pub apart: bool,
    pub folder: Option<String>,
}

/// What Manage workspaces draws each workspace by, beside its settings (`glances.ts`).
pub trait Glances {
    /// A saved workspace was opened, now.
    fn opened(&self, id: &str);
    /// Every workspace's key it knows projects of.
    fn keys(&self) -> Vec<String>;
    /// A workspace's projects, live where a window that reported them is (`live`).
    fn projects_of(&self, key: &str, live: &dyn Fn(Owner) -> bool) -> Option<WorkspaceProjects>;
    /// When each saved workspace was last opened.
    fn opened_at(&self) -> BTreeMap<String, i64>;
    /// The projects a window read on its workspace, as it reported them.
    fn report(&self, owner: Owner, key: &str, projects: &Value) -> Result<(), String>;
    /// A window's report isn't live any more.
    fn drop_owner(&self, owner: Owner);
    /// What is kept is on the disk once this returns, as the app quits.
    fn flush(&self) {}
}

/// What the controller is made with.
pub struct Options {
    pub store: SavedWorkspaces,
    pub inspect: Inspect,
    pub pair: Option<Pair>,
    pub open: Rc<dyn Fn(Opening)>,
    /// A window's state changed.
    pub changed: Changed,
    /// What the chip's menu and Manage workspaces show changed.
    pub overview_changed: Rc<dyn Fn()>,
    pub usage: Rc<dyn Fn(UsageEvent)>,
    pub glances: Option<Rc<dyn Glances>>,
    /// The path in its distro of a WSL folder a window picked, by the id the app gave it, where it is in `distro`.
    pub wsl_folder: WslFolder,
    pub now: Rc<dyn Fn() -> i64>,
}

impl Options {
    /// With nothing heard, nothing counted and no glances: what a test changes.
    pub fn new(store: SavedWorkspaces, inspect: Inspect, open: Rc<dyn Fn(Opening)>) -> Options {
        Options {
            store,
            inspect,
            pair: None,
            open,
            changed: Rc::new(|_, _| {}),
            overview_changed: Rc::new(|| {}),
            usage: Rc::new(|_| {}),
            glances: None,
            wsl_folder: Rc::new(|_, _| None),
            now: Rc::new(|| 0),
        }
    }
}

struct Pending {
    owner: Owner,
    target: SetupTarget,
    status: HostStatus,
    expires: i64,
}

struct WindowState {
    state: WorkspaceState,
    generation: u64,
    /// Bumped as the window's page changes: what was asked on the page before opens nothing.
    page: u64,
}

struct Forgotten {
    workspace: RemoteWorkspace,
    index: usize,
    expires: i64,
}

/// A window's connection begun: the workspace, and the attempt's number.
#[derive(Clone, Debug)]
pub struct Begun {
    pub workspace: RemoteWorkspace,
    pub generation: u64,
}

/// Which workspace each window follows.
pub struct Controller {
    options: Options,
    accepting: Cell<bool>,
    windows: RefCell<HashMap<Owner, WindowState>>,
    checks: RefCell<HashMap<String, Pending>>,
    inspecting: RefCell<HashMap<Owner, Cancel>>,
    active: RefCell<Vec<Cancel>>,
    forgotten: RefCell<HashMap<String, Forgotten>>,
}

fn not_available() -> String {
    words().main.app.workspaces.check_expired.to_owned()
}

fn window_gone() -> String {
    words().main.app.workspaces.window_gone.to_owned()
}

fn is_saved_id(id: &str) -> bool {
    id.strip_prefix("remote_").is_some_and(|hex| {
        hex.len() == 32
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn project_id_of(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id))
            if !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') =>
        {
            Ok(Some(id.clone()))
        }
        Some(_) => Err(words().main.app.workspaces.choose_project.to_owned()),
    }
}

fn checked_status(status: HostStatus) -> Result<HostStatus, String> {
    if !is_identity(&status.workspace_id, "home")
        || !is_identity(&status.host_device_id, "dev")
        || status.version.chars().count() > 128
    {
        return Err(not_available());
    }
    Ok(status)
}

/// Removes a cancel from a list, by which it is.
fn without(list: &RefCell<Vec<Cancel>>, cancel: &Cancel) {
    list.borrow_mut().retain(|one| !one.same(cancel));
}

impl Controller {
    pub fn new(options: Options) -> Rc<Controller> {
        Rc::new(Controller {
            options,
            accepting: Cell::new(true),
            windows: RefCell::new(HashMap::new()),
            checks: RefCell::new(HashMap::new()),
            inspecting: RefCell::new(HashMap::new()),
            active: RefCell::new(Vec::new()),
            forgotten: RefCell::new(HashMap::new()),
        })
    }

    fn now(&self) -> i64 {
        (self.options.now)()
    }

    fn available(&self) -> Result<(), String> {
        if self.accepting.get() {
            Ok(())
        } else {
            Err(words().main.app.workspaces.closing.to_owned())
        }
    }

    fn has(&self, owner: Owner) -> bool {
        self.windows.borrow().contains_key(&owner)
    }

    fn page(&self, owner: Owner) -> Option<u64> {
        self.windows.borrow().get(&owner).map(|window| window.page)
    }

    /// How a window's workspace stands: this computer's, where the window isn't known.
    pub fn state(&self, owner: Owner) -> WorkspaceState {
        self.windows
            .borrow()
            .get(&owner)
            .map(|window| window.state.clone())
            .unwrap_or_else(WorkspaceState::local)
    }

    /// The windows on a saved workspace, by its id.
    pub fn owners_on(&self, id: &str) -> Vec<Owner> {
        let mut owners: Vec<Owner> = self
            .windows
            .borrow()
            .iter()
            .filter(|(_, window)| {
                window
                    .state
                    .current
                    .workspace()
                    .is_some_and(|one| one.id == id)
            })
            .map(|(owner, _)| *owner)
            .collect();
        owners.sort_unstable();
        owners
    }

    fn update(&self, owner: Owner, state: WorkspaceState, generation: u64) {
        {
            let mut windows = self.windows.borrow_mut();
            let page = windows.get(&owner).map_or(0, |window| window.page);
            windows.insert(
                owner,
                WindowState {
                    state: state.clone(),
                    generation,
                    page,
                },
            );
        }
        (self.options.changed)(owner, &state);
        (self.options.overview_changed)();
    }

    fn cancel_check(&self, owner: Owner) {
        if let Some(cancel) = self.inspecting.borrow_mut().remove(&owner) {
            cancel.cancel();
        }
        self.checks
            .borrow_mut()
            .retain(|_, check| check.owner != owner);
    }

    /// Every window on a saved workspace takes its new name or connection: the chip says it, and a reconnect uses it.
    fn resaved(&self, workspace: &RemoteWorkspace) {
        let on: Vec<(Owner, WorkspaceState, u64)> = self
            .windows
            .borrow()
            .iter()
            .filter(|(_, one)| {
                one.state
                    .current
                    .workspace()
                    .is_some_and(|it| it.id == workspace.id)
            })
            .map(|(owner, one)| (*owner, one.state.clone(), one.generation))
            .collect();
        for (owner, state, generation) in on {
            let state = WorkspaceState {
                current: WindowWorkspace::of(workspace.clone()),
                ..state
            };
            self.update(owner, state, generation);
        }
    }

    fn check_of(&self, owner: Owner, check_id: &Value) -> Result<Pending, String> {
        let now = self.now();
        let id = check_id.as_str().ok_or_else(not_available)?;
        let mut checks = self.checks.borrow_mut();
        let usable = checks
            .get(id)
            .is_some_and(|pending| pending.owner == owner && pending.expires > now);
        if !usable || !self.has(owner) {
            return Err(not_available());
        }
        checks.remove(id).ok_or_else(not_available)
    }

    fn saved_of(id: &Value) -> Result<String, String> {
        match id.as_str() {
            Some(id) if is_saved_id(id) => Ok(id.to_owned()),
            _ => Err(words().main.app.workspaces.choose_saved.to_owned()),
        }
    }

    fn opening(&self, workspace: &RemoteWorkspace) {
        if let Some(glances) = &self.options.glances {
            glances.opened(&workspace.id);
        }
    }

    /// A checked workspace as it's saved: reached as it was checked, over SSH or in its distro.
    fn checked_as(pending: &Pending, name: String) -> RemoteWorkspace {
        let reach = match &pending.target {
            SetupTarget::Wsl(wsl) => Reach::Wsl { wsl: wsl.clone() },
            SetupTarget::Ssh(ssh) => Reach::Ssh { ssh: ssh.clone() },
        };
        RemoteWorkspace {
            id: format!("remote_{}", uuid::Uuid::new_v4().simple()),
            name,
            workspace_id: pending.status.workspace_id.clone(),
            reach,
        }
    }

    fn restorable(&self) -> Vec<RemoteWorkspace> {
        let now = self.now();
        let mut forgotten = self.forgotten.borrow_mut();
        forgotten.retain(|_, one| one.expires > now);
        forgotten
            .values()
            .map(|one| one.workspace.clone())
            .collect()
    }

    /// The app closes: every check under way is called off, and nothing new is taken.
    pub fn stopping(&self) {
        self.accepting.set(false);
        for cancel in self.active.borrow().iter() {
            cancel.cancel();
        }
        self.inspecting.borrow_mut().clear();
        self.checks.borrow_mut().clear();
    }

    /// The app quits: what Manage workspaces draws by is on the disk.
    pub fn flush(&self) {
        if let Some(glances) = &self.options.glances {
            glances.flush();
        }
    }

    pub fn list(&self) -> Result<Vec<RemoteWorkspace>, String> {
        self.options.store.list()
    }

    /// A workspace by its id, as saved; one forgotten while a window is still open on it, as that window has it, so the
    /// window never passes for this computer's.
    pub fn saved_or_open(&self, id: &str, window: Option<Owner>) -> Option<RemoteWorkspace> {
        let saved = (self.list().ok()).and_then(|all| all.into_iter().find(|one| one.id == id));
        saved.or_else(|| {
            let on = self.state(window?).current.workspace().cloned();
            on.filter(|one| one.id == id)
        })
    }

    /// A paired workspace's relay names, as its connection said them: only names a relay would read.
    pub fn relayed(&self, id: &str, relays: &[String]) -> Result<(), String> {
        if !are_relay_names(relays) {
            return Ok(());
        }
        self.options.store.relayed(id, relays)
    }

    /// A workspace's projects, by its key: live where a window that told them is connected.
    pub fn projects_of(&self, key: &str) -> Option<WorkspaceProjects> {
        let live = |owner: Owner| {
            self.windows.borrow().get(&owner).is_some_and(|window| {
                matches!(
                    window.state.connection,
                    ConnectionState::Local | ConnectionState::Connected
                )
            })
        };
        self.options.glances.as_ref()?.projects_of(key, &live)
    }

    /// What the chip's menu and Manage workspaces show: the saved workspaces, how each window's stands (the best of the
    /// windows on it), each one's projects, and when each was last opened.
    pub fn overview(&self) -> Result<WorkspacesOverview, String> {
        let workspaces = self.options.store.list()?;
        let mut windows_by: BTreeMap<String, ConnectionState> = BTreeMap::new();
        for window in self.windows.borrow().values() {
            let key = window.state.current.key();
            let connection = window.state.connection;
            match windows_by.get(&key) {
                Some(was) if was.rank() >= connection.rank() => {}
                _ => {
                    windows_by.insert(key, connection);
                }
            }
        }
        let mut projects = BTreeMap::new();
        let mut opened = BTreeMap::new();
        if let Some(glances) = &self.options.glances {
            let mut keys: Vec<String> = vec!["local".to_owned()];
            keys.extend(workspaces.iter().map(|one| one.workspace_id.clone()));
            keys.extend(glances.keys());
            let mut seen = HashSet::new();
            for key in keys {
                if seen.insert(key.clone())
                    && let Some(known) = self.projects_of(&key)
                {
                    projects.insert(key, known);
                }
            }
            opened = glances.opened_at();
        }
        Ok(WorkspacesOverview {
            workspaces,
            windows: windows_by,
            projects,
            opened,
        })
    }

    /// Saved ids and identities still wanted in the glances' cache: the saved workspaces', and those that can be put back.
    pub fn wanted(&self) -> Result<(HashSet<String>, HashSet<String>), String> {
        let mut workspaces = self.options.store.list()?;
        workspaces.extend(self.restorable());
        Ok((
            workspaces.iter().map(|one| one.id.clone()).collect(),
            workspaces
                .iter()
                .map(|one| one.workspace_id.clone())
                .collect(),
        ))
    }

    /// A window, put on a workspace as it opens.
    pub fn register(&self, owner: Owner, workspace: WindowWorkspace) -> Result<(), String> {
        self.available()?;
        if self.has(owner) {
            return Err("This window already belongs to a workspace.".to_owned());
        }
        if let Some(saved) = workspace.workspace() {
            self.opening(saved);
        }
        let connection = match workspace {
            WindowWorkspace::Local => ConnectionState::Local,
            _ => ConnectionState::Connecting,
        };
        self.windows.borrow_mut().insert(
            owner,
            WindowState {
                state: WorkspaceState {
                    current: workspace,
                    connection,
                    identity: None,
                    problem: None,
                },
                generation: 0,
                page: 0,
            },
        );
        (self.options.overview_changed)();
        Ok(())
    }

    /// Starts a check or a pairing for a window: its cancel, the window's last called off.
    fn start(&self, owner: Owner, several: String) -> Result<Cancel, String> {
        if self.active.borrow().len() >= AT_ONCE {
            return Err(several);
        }
        self.cancel_check(owner);
        let cancel = Cancel::new();
        self.inspecting.borrow_mut().insert(owner, cancel.clone());
        self.active.borrow_mut().push(cancel.clone());
        Ok(cancel)
    }

    fn finish(&self, owner: Owner, cancel: &Cancel) {
        without(&self.active, cancel);
        let mut inspecting = self.inspecting.borrow_mut();
        if inspecting.get(&owner).is_some_and(|one| one.same(cancel)) {
            inspecting.remove(&owner);
        }
    }

    /// A pairing code exchanged, under a name: the workspace saved and opened in the window's place.
    pub async fn pair(&self, owner: Owner, code: &Value, name: &Value) -> Result<(), String> {
        self.available()?;
        let label = workspace_name(name)?;
        let use_code = || words().main.app.workspaces.use_pairing_code.to_owned();
        let pair = self.options.pair.clone().ok_or_else(use_code)?;
        let code = match code.as_str() {
            Some(code)
                if code.len() <= althar_contract::transport::pairing::PAIRING_CODE_MAX_LENGTH
                    && self.has(owner) =>
            {
                code.to_owned()
            }
            _ => return Err(use_code()),
        };
        let cancel = self.start(
            owner,
            words().main.app.workspaces.several_pairing.to_owned(),
        )?;
        let page = self.page(owner);
        let paired = async {
            let workspace = pair(code, label, cancel.clone()).await?;
            self.options.store.save(&workspace)?;
            (self.options.overview_changed)();
            if self.accepting.get() && !cancel.is_cancelled() && self.page(owner) == page {
                (self.options.open)(Opening {
                    workspace: WindowWorkspace::Https { workspace },
                    project_id: None,
                    fresh: false,
                    from: owner,
                    apart: false,
                    folder: None,
                });
            }
            Ok(())
        }
        .await;
        self.finish(owner, &cancel);
        let outcome = match (&paired, cancel.is_cancelled()) {
            (Ok(()), _) => Outcome::Done,
            (Err(_), true) => Outcome::Cancelled,
            (Err(_), false) => Outcome::Failed,
        };
        (self.options.usage)(UsageEvent::Pairing(outcome));
        paired
    }

    /// Checks a host, for a window: kept five minutes for it, by the id it gives.
    pub async fn inspect(&self, owner: Owner, value: &Value) -> Result<CheckedWorkspace, String> {
        self.available()?;
        if !self.has(owner) {
            return Err(window_gone());
        }
        let now = self.now();
        self.checks
            .borrow_mut()
            .retain(|_, check| check.expires > now);
        if self.active.borrow().len() >= AT_ONCE {
            return Err(words().main.app.workspaces.several_checking.to_owned());
        }
        let target = setup_target(value)?;
        let cancel = self.start(
            owner,
            words().main.app.workspaces.several_checking.to_owned(),
        )?;
        let wsl = target.is_wsl();
        let checked = async {
            let status = (self.options.inspect)(target.clone(), cancel.clone()).await?;
            let status = checked_status(status)?;
            if cancel.is_cancelled() || !self.has(owner) {
                return Err(not_available());
            }
            // A workspace of another major version says which of the two to update.
            if status.api_version != API_VERSION {
                return Err(
                    crate::code_words::version_words(status.api_version, API_VERSION).to_owned(),
                );
            }
            let check_id = uuid::Uuid::new_v4().to_string();
            let checked = CheckedWorkspace {
                check_id: check_id.clone(),
                workspace_id: status.workspace_id.clone(),
                host_device_id: status.host_device_id.clone(),
                api_version: status.api_version,
                version: status.version.clone(),
                target: target.name().to_owned(),
            };
            self.checks.borrow_mut().insert(
                check_id,
                Pending {
                    owner,
                    target,
                    status,
                    expires: self.now() + CHECK_KEPT,
                },
            );
            Ok(checked)
        }
        .await;
        self.finish(owner, &cancel);
        let outcome = match (&checked, cancel.is_cancelled()) {
            (Ok(_), _) => Outcome::Done,
            (Err(_), true) => Outcome::Cancelled,
            (Err(_), false) => Outcome::Failed,
        };
        (self.options.usage)(if wsl {
            UsageEvent::WslCheck(outcome)
        } else {
            UsageEvent::SshCheck(outcome)
        });
        checked
    }

    /// A checked workspace, saved and opened in the window's place: on New project, with a WSL folder picked there,
    /// where one is given.
    pub fn connect(
        &self,
        owner: Owner,
        check_id: &Value,
        name: &Value,
        folder: Option<&Value>,
    ) -> Result<(), String> {
        self.available()?;
        let label = workspace_name(name)?;
        let pending = self.check_of(owner, check_id)?;
        let page = self.page(owner);
        let workspace = self
            .options
            .store
            .save(&Self::checked_as(&pending, label))?;
        (self.options.overview_changed)();
        let folder = match (&pending.target, folder) {
            (SetupTarget::Wsl(wsl), Some(folder)) => (self.options.wsl_folder)(folder, &wsl.distro),
            _ => None,
        };
        // Saving may outlive its window, but never opens one in the place of a window gone or moved on.
        if self.accepting.get() && self.page(owner) == page {
            self.opening(&workspace);
            (self.options.open)(Opening {
                workspace: WindowWorkspace::of(workspace),
                project_id: None,
                fresh: folder.is_some(),
                from: owner,
                apart: false,
                folder,
            });
        }
        Ok(())
    }

    /// A checked workspace saved beside the others, as Manage workspaces offers for a host with another workspace on
    /// it: no window opens.
    pub fn save(&self, owner: Owner, check_id: &Value, name: &Value) -> Result<(), String> {
        self.available()?;
        let label = workspace_name(name)?;
        let pending = self.check_of(owner, check_id)?;
        self.options
            .store
            .save(&Self::checked_as(&pending, label))?;
        (self.options.overview_changed)();
        Ok(())
    }

    /// A workspace, from a window: `local` or a saved one's id, on a project, on New project only where `fresh` is
    /// `true`, and apart only where `apart` is.
    pub fn open(
        &self,
        owner: Owner,
        id: &Value,
        project: Option<&Value>,
        fresh: Option<&Value>,
        apart: Option<&Value>,
        folder: Option<&Value>,
    ) -> Result<(), String> {
        self.available()?;
        if !self.has(owner) {
            return Err(window_gone());
        }
        let project_id = project_id_of(project)?;
        let fresh = fresh == Some(&Value::Bool(true));
        let apart = apart == Some(&Value::Bool(true));
        let page = self.page(owner);
        if id.as_str() == Some("local") {
            (self.options.open)(Opening {
                workspace: WindowWorkspace::Local,
                project_id,
                fresh,
                from: owner,
                apart,
                folder: None,
            });
            return Ok(());
        }
        let workspace = self
            .options
            .store
            .list()?
            .into_iter()
            .find(|one| Some(one.id.as_str()) == id.as_str())
            .ok_or_else(|| words().main.app.workspaces.forgotten.to_owned())?;
        // A WSL folder picked on this computer opens on New project with it, in its distro's workspace only.
        let folder = match (workspace.wsl(), folder) {
            (Some(wsl), Some(folder)) => (self.options.wsl_folder)(folder, &wsl.distro),
            _ => None,
        };
        if self.accepting.get() && self.page(owner) == page {
            self.opening(&workspace);
            (self.options.open)(Opening {
                fresh: fresh || folder.is_some(),
                workspace: WindowWorkspace::of(workspace),
                project_id,
                from: owner,
                apart,
                folder,
            });
        }
        Ok(())
    }

    pub fn rename(&self, owner: Owner, id: &Value, name: &Value) -> Result<(), String> {
        self.available()?;
        if !self.has(owner) {
            return Err(window_gone());
        }
        let id = Self::saved_of(id)?;
        let label = workspace_name(name)?;
        let renamed = self.options.store.rename(&id, &label)?;
        self.resaved(&renamed);
        (self.options.overview_changed)();
        Ok(())
    }

    /// A saved workspace's connection, from this window's check of the new one: kept only where the host has the same
    /// workspace.
    pub fn change(&self, owner: Owner, id: &Value, check_id: &Value) -> Result<(), String> {
        self.available()?;
        let saved = Self::saved_of(id)?;
        let pending = self.check_of(owner, check_id)?;
        let workspace = self
            .options
            .store
            .list()?
            .into_iter()
            .find(|one| one.id == saved)
            .ok_or_else(|| words().main.app.workspaces.forgotten.to_owned())?;
        let (SetupTarget::Ssh(target), Some(_)) = (&pending.target, workspace.ssh()) else {
            return Err(words().main.app.workspace_store.new_code.to_owned());
        };
        if pending.status.workspace_id != workspace.workspace_id {
            return Err(words().main.app.workspaces.other_workspace(&target.target));
        }
        let changed = self.options.store.change_target(&saved, target)?;
        self.resaved(&changed);
        (self.options.overview_changed)();
        Ok(())
    }

    pub fn forget(&self, owner: Owner, id: &Value) -> Result<(), String> {
        self.available()?;
        let id = match id.as_str() {
            Some(id) if self.has(owner) && is_saved_id(id) => id.to_owned(),
            _ => return Err(words().main.app.workspaces.choose_forget.to_owned()),
        };
        let workspaces = self.options.store.list()?;
        let index = workspaces.iter().position(|one| one.id == id);
        self.options.store.forget(&id)?;
        if let Some(index) = index {
            self.forgotten.borrow_mut().insert(
                id,
                Forgotten {
                    workspace: workspaces[index].clone(),
                    index,
                    expires: self.now() + FORGOTTEN_FOR,
                },
            );
        }
        (self.options.overview_changed)();
        Ok(())
    }

    /// Undo: a workspace this app forgot a moment ago, back where it was, as the app held it.
    pub fn restore(&self, owner: Owner, id: &Value) -> Result<(), String> {
        self.available()?;
        if !self.has(owner) {
            return Err(window_gone());
        }
        self.restorable();
        let held = id
            .as_str()
            .and_then(|id| self.forgotten.borrow_mut().remove(id))
            .ok_or_else(|| words().main.app.workspaces.not_restorable.to_owned())?;
        self.options.store.restore(&held.workspace, held.index)?;
        (self.options.overview_changed)();
        Ok(())
    }

    /// The projects a window reads on its own workspace: by the workspace the app put the window on, never one the
    /// window names.
    pub fn report(&self, owner: Owner, projects: &Value) -> Result<(), String> {
        let key = match self.windows.borrow().get(&owner) {
            Some(window) => window.state.current.key(),
            None => return Ok(()),
        };
        match &self.options.glances {
            Some(glances) => glances.report(owner, &key, projects)?,
            None => return Ok(()),
        }
        (self.options.overview_changed)();
        Ok(())
    }

    /// A window's connection begins again: its next attempt.
    pub fn begin(&self, owner: Owner) -> Result<Begun, String> {
        self.available()?;
        let (current, generation) = {
            let windows = self.windows.borrow();
            let window = windows
                .get(&owner)
                .filter(|window| window.state.current.workspace().is_some())
                .ok_or_else(|| "This window uses its local runtime.".to_owned())?;
            (window.state.current.clone(), window.generation + 1)
        };
        let workspace = current.workspace().cloned().expect("a workspace elsewhere");
        self.update(
            owner,
            WorkspaceState {
                current,
                connection: ConnectionState::Connecting,
                identity: None,
                problem: None,
            },
            generation,
        );
        Ok(Begun {
            workspace,
            generation,
        })
    }

    /// The window's connection is made, as who its workspace says: the socket it reaches it by, or, over SSH, the
    /// person's device it signed in as, given as the workspace's owner (`owner_device`), and no other. False where the
    /// attempt isn't current; refused where the identity isn't one this window asked for.
    pub fn connected(
        &self,
        owner: Owner,
        generation: u64,
        identity: &ClientIdentity,
        owner_device: Option<&str>,
    ) -> Result<bool, String> {
        let (previous, workspace) = {
            let windows = self.windows.borrow();
            let Some(window) = windows.get(&owner) else {
                return Ok(false);
            };
            let Some(workspace) = window.state.current.workspace().cloned() else {
                return Ok(false);
            };
            if !self.accepting.get() || window.generation != generation {
                return Ok(false);
            }
            (window.state.clone(), workspace)
        };
        let authority = match identity.role {
            ClientRole::PairedDevice => {
                workspace.ssh().is_some() && owner_device == Some(identity.device_id.as_str())
            }
            ClientRole::Socket => true,
            _ => false,
        };
        let device_of_pairing = workspace
            .https()
            .is_none_or(|https| identity.device_id == https.device_id);
        if identity.workspace_id != workspace.workspace_id || !authority || !device_of_pairing {
            return Err(words().main.app.workspaces.unexpected_identity.to_owned());
        }
        let kind = workspace.kind();
        let was = previous.connection;
        self.update(
            owner,
            WorkspaceState {
                current: previous.current,
                connection: ConnectionState::Connected,
                identity: Some(identity.clone()),
                problem: None,
            },
            generation,
        );
        if was == ConnectionState::Connecting {
            (self.options.usage)(UsageEvent::Connection {
                transport: kind,
                outcome: ConnectionOutcome::Connected,
            });
        }
        Ok(true)
    }

    /// The window's connection dropped, or never was made: why, in the words it shows, or that it was lost.
    pub fn disconnected(&self, owner: Owner, generation: u64, problem: Option<String>) {
        let previous = {
            let windows = self.windows.borrow();
            match windows.get(&owner) {
                Some(window)
                    if window.generation == generation
                        && window.state.current.workspace().is_some() =>
                {
                    window.state.clone()
                }
                _ => return,
            }
        };
        let kind = previous.current.workspace().map(RemoteWorkspace::kind);
        let was = previous.connection;
        self.update(
            owner,
            WorkspaceState {
                current: previous.current,
                connection: ConnectionState::Disconnected,
                identity: None,
                problem: Some(
                    problem.unwrap_or_else(|| words().main.app.workspaces.disconnected.to_owned()),
                ),
            },
            generation,
        );
        if self.accepting.get()
            && let Some(transport) = kind
            && matches!(
                was,
                ConnectionState::Connecting | ConnectionState::Connected
            )
        {
            (self.options.usage)(UsageEvent::Connection {
                transport,
                outcome: if was == ConnectionState::Connecting {
                    ConnectionOutcome::Failed
                } else {
                    ConnectionOutcome::Disconnected
                },
            });
        }
    }

    /// Whether an attempt is still the window's current one.
    pub fn is_current(&self, owner: Owner, generation: u64) -> bool {
        self.accepting.get()
            && self
                .windows
                .borrow()
                .get(&owner)
                .is_some_and(|window| window.generation == generation)
    }

    fn next_page(&self, owner: Owner) {
        if let Some(window) = self.windows.borrow_mut().get_mut(&owner) {
            window.page += 1;
        }
    }

    /// The window's check is called off: the form changed, or closed. What it reads of its workspace stays live.
    pub fn cancel(&self, owner: Owner) {
        self.cancel_check(owner);
        self.next_page(owner);
    }

    /// The window loads its page again: its check is called off, and what it reported isn't live until it reads again.
    pub fn navigating(&self, owner: Owner) {
        self.cancel_check(owner);
        if let Some(glances) = &self.options.glances {
            glances.drop_owner(owner);
        }
        self.next_page(owner);
    }

    pub fn closed(&self, owner: Owner) {
        self.cancel_check(owner);
        if let Some(glances) = &self.options.glances {
            glances.drop_owner(owner);
        }
        if self.windows.borrow_mut().remove(&owner).is_some() {
            (self.options.overview_changed)();
        }
    }
}
