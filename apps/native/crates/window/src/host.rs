//! The window's port to the shell: what only the app's own process does for a screen (the renderer's `Host`,
//! `window.althar`, `data/Services.tsx`): the platform, the folder picker, the app's preferences, sounds, the window's own
//! buttons. In Electron each crossed to main by a channel; here the shell (althar-shell) is in the same process, and the
//! app gives the window one `Host` that reaches it.
//!
//! Each member has a default that says the shell can't do it here (none, false, a refusal), so a test's host is
//! `FakeHost` with what its test needs set, and nothing else. The app's host (`crates/app`) overrides each it has: a member left on its
//! default is one the app doesn't do.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use althar_client::Calls;
use althar_client::elsewhere::model::{OwnSkill, ServerHere, WorkspaceProject, WslFolder};
use althar_contract::SyncedAgent;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

use crate::features::workspaces::connect::ConnectHost;
use crate::shared::account::cloud_account::Picture;
use crate::shared::computers::worker_host::WorkersHost;
use crate::shared::items::files::Attached;
use crate::shared::items::images::{PictureType, ReadImage, picture_url};
use crate::shared::window::accent::Rgb;
use crate::shared::window::preferences::Preferences;

/// A repository found where people keep code: known by the shell's id and where it is, never by its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRepository {
    pub id: String,
    pub name: String,
    /// Where it is, as the person knows the place: ~/Projects/kestrel.
    pub place: String,
    pub branch: Option<String>,
    /// When it was last worked on, in milliseconds since the epoch; 0 for never.
    pub worked: i64,
}

/// The repositories where people keep code on this computer, newest work first, and the places looked in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundRepositories {
    pub looked_in: Vec<String>,
    pub repositories: Vec<FoundRepository>,
}

/// Where a clone goes: a grant for the folder, and where it is, as the person knows the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClonePlace {
    pub grant: String,
    pub place: String,
}

/// What a folder is chosen for: an account's is often hidden, as ~/.codex-work is, and those show too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickFor {
    Project,
    Account,
}

/// Who decided where new tasks' folders go: the environment, the person, the platform; or a Flatpak, where only its own
/// folder can be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlacedBy {
    Environment,
    Setting,
    #[default]
    Default,
    Sandboxed,
}

/// Why the folder chosen for them can't be used now: new ones go to the default meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceTrouble {
    Missing,
    Unwritable,
}

/// Where new tasks' folders go (`TaskFolders`), each path as the person knows the place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskFolderPlace {
    /// The folder chosen, else where they go.
    pub shown: String,
    /// The folder above it, then its own name.
    pub crumbs: (String, String),
    /// Where new ones go now, which is the default where the chosen one can't be used.
    pub in_use: String,
    /// Where the platform keeps them, and its crumbs.
    pub default_folder: String,
    pub default_crumbs: (String, String),
    pub from: PlacedBy,
    pub trouble: Option<PlaceTrouble>,
    /// The free space of its disk, in bytes; none where it couldn't be read.
    pub free: Option<u64>,
    /// Earlier places that still hold tasks' folders, each with how many.
    pub earlier: Vec<(String, usize)>,
}

/// What Settings asks of where new tasks' folders go (the renderer's `TaskFoldersHost`). What fails says why, in words.
pub trait TaskFoldersHost {
    fn read(&self) -> BoxedLocal<Result<TaskFolderPlace, String>>;
    /// Another folder, from the system's picker; none where the person cancels, and a refusal says why.
    fn choose(&self) -> BoxedLocal<Result<Option<TaskFolderPlace>, String>>;
    fn use_default(&self) -> BoxedLocal<Result<TaskFolderPlace, String>>;
    /// Opens it in the system's file manager.
    fn show(&self) -> BoxedLocal<Result<(), String>>;
}

/// What adding this computer's MCP servers to a workspace came to: what went wrong with any, in words, or nothing, where
/// the person said no.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServersAdded {
    pub cancelled: bool,
    pub failed: Vec<String>,
}

/// This computer's own MCP servers and skills, for a window on another computer's workspace (the renderer's
/// `thisComputerServers` and its like).
pub trait ToolsHere {
    /// Its servers, each by its name and the variables it reads, never what its settings write out.
    fn servers(&self) -> BoxedLocal<Vec<ServerHere>>;
    /// Adds those named to the workspace's agents given, once the person says so in a dialog of the system's.
    fn add_servers(&self, names: Vec<String>, agents: Vec<SyncedAgent>)
    -> BoxedLocal<ServersAdded>;
    /// The skills the person added here from GitHub, each at the commit they approved.
    fn skills(&self) -> BoxedLocal<Vec<OwnSkill>>;
}

/// The system the app runs on, as the window words things by it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Platform {
    #[default]
    Mac,
    Windows,
    Linux,
}

impl Platform {
    /// As Node names it (`process.platform`), which the renderer compares against.
    pub fn node_name(self) -> &'static str {
        match self {
            Platform::Mac => "darwin",
            Platform::Windows => "win32",
            Platform::Linux => "linux",
        }
    }

    /// The platform this build runs on.
    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

/// Whether the system shows Althar's notifications, as far as it has said (`NotificationsState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationsShown {
    Allowed,
    Refused,
    Unknown,
}

/// A place Althar keeps its data in (`StoragePlace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StoragePlace {
    Profile,
    Logs,
    Worktrees,
}

impl StoragePlace {
    pub const ALL: [StoragePlace; 3] = [
        StoragePlace::Profile,
        StoragePlace::Logs,
        StoragePlace::Worktrees,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            StoragePlace::Profile => "profile",
            StoragePlace::Logs => "logs",
            StoragePlace::Worktrees => "worktrees",
        }
    }
}

/// Where what is added to a message is: a path on this computer, or, pasted with no file behind it, its bytes.
#[derive(Clone, Debug)]
pub enum AddedFrom {
    Path(PathBuf),
    Bytes(Arc<[u8]>),
}

/// Why a picture can't go as an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageRefused {
    TooLarge,
    Unreadable,
    Unsupported,
}

/// How far a first run's welcome came (`WelcomeMilestone`): never what the person wrote or chose by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WelcomeMilestone {
    /// A step shown, by its name.
    Step(&'static str),
    /// The first project tried, by the way its code comes in, and whether it was made.
    Project { way: &'static str, created: bool },
    /// Its last step opened the project.
    Completed,
}

/// How saving a picture went: kept, called off, or not kept, with why in a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureKept {
    Kept,
    Cancelled,
    Failed(String),
}

/// Copies a task's files from the worker it runs on.
pub trait WorkerCopies {
    /// Asks the person for a folder and copies them there, read through `calls`, the window's own workspace's: done once
    /// they are there, or it failed, which the app says itself.
    fn save(&self, calls: Calls, project_id: &str, task_id: &str) -> BoxedLocal<()>;
}

/// What the window asks of the shell.
pub trait Host {
    /// Its window is drawn next, or pressed: what the app has one of for every window (what reads its pictures) is this
    /// window's.
    #[cfg(feature = "views")]
    fn draws(&self, _cx: &mut gpui_kit::App) {}

    /// Its window has opened: the light and the mark have gone from over it, or none played. Said again as it is drawn.
    fn opened(&self) {}

    /// Says how far a first run's welcome came, for the usage data the person leaves on (`host.welcomeUsage`).
    fn welcome_usage(&self, _milestone: WelcomeMilestone) {}

    /// The system the app runs on (`host.platform`).
    fn platform(&self) -> Platform {
        Platform::current()
    }

    /// The app's version, as the person reads it (`host.appVersion`).
    fn app_version(&self) -> Option<String> {
        None
    }

    /// What opens the licences of what Althar is made with, where this build carries them: a package does.
    fn licences(&self) -> Option<Rc<dyn Fn()>> {
        None
    }

    /// The person's language, as the system says it (`host.language()`).
    fn language(&self) -> Option<String> {
        None
    }

    /// Asks for a folder with the system's picker, and gives its grant (`host.pickFolder`); none where the person
    /// cancels.
    fn pick_folder(&self, _purpose: PickFor) -> BoxedLocal<Option<String>> {
        async { None }.boxed_local()
    }

    /// Asks for folders for a new project, several at once (`host.pickFolders`): a grant for each, in the order chosen;
    /// none where the person cancels.
    fn pick_folders(&self) -> BoxedLocal<Vec<String>> {
        async { Vec::new() }.boxed_local()
    }

    /// Asks where a new repository named `name` goes (`host.pickPlace`): a grant for the folder it is made in; none where
    /// the person cancels.
    fn pick_place(&self, _name: &str) -> BoxedLocal<Option<String>> {
        async { None }.boxed_local()
    }

    /// Where a clone goes unless the person chooses (`host.clonePlace`); none where there is nowhere usual.
    fn clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        async { None }.boxed_local()
    }

    /// Asks for another place for a clone (`host.pickClonePlace`); none where the person cancels.
    fn pick_clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        async { None }.boxed_local()
    }

    /// Opens where the person lets Althar into a folder a Mac keeps closed (`host.openFolderAccess`).
    fn open_folder_access(&self) {}

    /// The grant of a folder dropped on the window (`host.grantDropped`); none for what isn't a folder.
    fn grant_dropped(&self, _path: PathBuf) -> BoxedLocal<Option<String>> {
        async { None }.boxed_local()
    }

    /// This computer's projects, as its own window told the app, for a window on another computer's workspace to clone there
    /// those on a code host: none in this computer's own, and none while that is closed.
    fn projects_here(&self) -> Vec<WorkspaceProject> {
        Vec::new()
    }

    /// The folder a grant is of, where it is in a WSL distro (`host.wslFolder`): on Windows alone.
    fn wsl_folder(&self, _grant: &str) -> Option<WslFolder> {
        None
    }

    /// What sets a WSL distro up and opens it, for a folder in one; none for a window on another computer's workspace.
    fn distros(&self) -> Option<Rc<dyn ConnectHost>> {
        None
    }

    /// Reads a picture added to a message, drawn smaller where it is large (the renderer's `readImage`), off the thread
    /// that answers the person.
    fn read_image(
        &self,
        _name: &str,
        _from: AddedFrom,
    ) -> BoxedLocal<Result<ReadImage, ImageRefused>> {
        async { Err(ImageRefused::Unreadable) }.boxed_local()
    }

    /// Asks for a picture of the person with the system's picker (Your account's `<input type=file>`), and reads it; none
    /// where the person cancels.
    fn pick_portrait(&self) -> BoxedLocal<Option<Picture>> {
        async { None }.boxed_local()
    }

    /// Reads a picture of the person dropped on theirs; none where it can't be read.
    fn read_portrait(&self, _path: PathBuf) -> BoxedLocal<Option<Picture>> {
        async { None }.boxed_local()
    }

    /// Measures and grants a file or folder added to a message (`host.attach`): what the window is told of it, never its
    /// path; none where it couldn't be asked.
    fn attach(&self, _path: PathBuf) -> BoxedLocal<Option<Attached>> {
        async { None }.boxed_local()
    }

    /// The repositories where people keep code on this computer (`host.findRepositories`); none where the look failed.
    fn find_repositories(&self) -> BoxedLocal<Option<FoundRepositories>> {
        async { None }.boxed_local()
    }

    /// The grant of a repository found, by its id (`host.grantFound`); none where it is no longer the one found.
    fn grant_found(&self, _id: &str) -> BoxedLocal<Option<String>> {
        async { None }.boxed_local()
    }

    /// Saves a picture's original on this computer, where the person chooses (`host.savePicture`): by Althar's address for
    /// it, under a name made from its own.
    fn save_picture(&self, _address: &str, _name: &str) -> BoxedLocal<PictureKept> {
        async { PictureKept::Cancelled }.boxed_local()
    }

    /// Opens a page in the person's browser (`window.open(url, '_blank')`).
    fn open_page(&self, _url: &str) {}

    /// Opens a page a thread's own link names there: any http or https page, where [`Host::open_page`] takes plain http
    /// on this computer alone (`threadLinkAddress`). A window on a workspace elsewhere opens no more than it does.
    fn open_thread_link(&self, url: &str) {
        self.open_page(url);
    }

    /// The clipboard's words, where they are one token's (`host.clipboardToken`): one word, and no longer than a token is.
    /// Read only as the window comes back while a step waits for one.
    fn clipboard_token(&self) -> Option<String> {
        None
    }

    /// The app's own preferences, as kept (`host.preferences`).
    fn preferences(&self) -> Preferences {
        Preferences::default()
    }

    /// Keeps one, by its key, and acts on it (`host.setPreference`): all of them as kept; none where it wasn't.
    fn set_preference(&self, _key: &str, _value: Value) -> BoxedLocal<Option<Preferences>> {
        async { None }.boxed_local()
    }

    /// Clears what every page beside a conversation kept (`host.pages.clearAll`), and whether it did; nothing where the
    /// window has no pages.
    fn clear_pages(&self) -> Option<BoxedLocal<bool>> {
        None
    }

    /// The system's accent colour (`desktopChrome.accent`); none where it says none.
    fn system_accent(&self) -> Option<Rgb> {
        None
    }

    /// The languages Althar's words can be in, by tag (`host.languages`).
    fn languages(&self) -> Vec<String> {
        Vec::new()
    }

    /// This Mac's alert sounds, by name (`host.sounds`); none off a Mac.
    fn sounds(&self) -> Vec<String> {
        Vec::new()
    }

    /// Plays one once, as a notification would (`host.playSound`).
    fn play_sound(&self, _sound: &str) {}

    /// Whether the system refused to keep this computer awake when Althar last asked (`host.awake.refused`).
    fn awake_refused(&self) -> bool {
        false
    }

    /// Whether the system shows Althar's notifications (`host.notifications.state`); none where it has no such setting.
    fn notifications(&self) -> Option<NotificationsShown> {
        None
    }

    /// Opens the system's settings for them (`host.notifications.openSettings`).
    fn open_notification_settings(&self) {}

    /// Sends a notification now, as Althar's would (`host.notifications.test`); false where it couldn't.
    fn test_notification(&self) -> bool {
        false
    }

    /// Where Althar keeps its data on this computer (`host.storage.places`).
    fn storage_places(&self) -> Vec<(StoragePlace, String)> {
        Vec::new()
    }

    /// Shows one in the system's file manager (`host.storage.show`), or why it couldn't.
    fn show_storage(&self, _place: StoragePlace) -> BoxedLocal<Result<(), String>> {
        async { Ok(()) }.boxed_local()
    }

    /// The person's shell asks nothing be sent (`host.doNotTrack`).
    fn do_not_track(&self) -> bool {
        false
    }

    /// Althar's own update, as a window shows it (`host.update.glance`); none where the app doesn't update itself.
    fn update(&self) -> Option<UpdateGlance> {
        None
    }

    /// Whether the computer is online, as the runtime is told it (`shared/window/useOnline.ts`).
    fn online(&self) -> bool {
        true
    }

    /// Tells `told`, while it is held, as what [`Host::update`] or [`Host::online`] says changes (`host.update.onChange`).
    fn hear_update(&self, _told: Weak<dyn Fn()>) {}

    /// Whether the person's Althar account is on, a feature not released yet (`useFeature('accounts')`).
    fn accounts(&self) -> bool {
        self.feature(Feature::Accounts)
    }

    /// Whether a feature not released yet is on: off in a packaged app, always.
    fn feature(&self, _feature: Feature) -> bool {
        false
    }

    /// Whether its flags can be changed: in a build from source only.
    fn changes_features(&self) -> bool {
        false
    }

    /// Changes one, kept for the next launch and acted on at once: whether it was kept.
    fn set_feature(&self, _feature: Feature, _on: bool) -> BoxedLocal<bool> {
        async { false }.boxed_local()
    }

    /// Opens a report, with where in the window it was asked from; none where the app sends none.
    fn open_report(&self, _context: Value) -> BoxedLocal<Option<OpenedReport>> {
        async { None }.boxed_local()
    }

    /// What goes with a report open, once gathered.
    fn report_preview(&self, _report_id: &str) -> BoxedLocal<Option<Value>> {
        async { None }.boxed_local()
    }

    fn send_report(&self, _report_id: &str, _choices: ReportChoices) -> BoxedLocal<SentReport> {
        async { SentReport::Failed(None) }.boxed_local()
    }

    fn close_report(&self, _report_id: &str) {}

    /// Looks for an update now, and says what it found; done once it was looked for
    /// (`host.update.check`).
    fn check_update(&self) -> BoxedLocal<()> {
        async {}.boxed_local()
    }

    /// Restarts into the update in place, while no work runs (`host.update.restart`); done where it didn't.
    fn restart_into_update(&self) -> BoxedLocal<()> {
        async {}.boxed_local()
    }

    /// Whether a screen has a notch and the system a tray, and where the person chose Althar's edge to be; none where
    /// the window's computer can't say.
    fn edge(&self) -> Option<(EdgeRoom, EdgePlace)> {
        None
    }

    /// Keeps where the edge is and puts it there; whether it was kept.
    fn set_edge(&self, _place: EdgePlace) -> BoxedLocal<bool> {
        async { false }.boxed_local()
    }

    /// The app's icon, as it was chosen; none where there is no Dock to show it in.
    fn app_icon(&self) -> Option<String> {
        None
    }

    /// The address an editor's own icon is drawn from, by the editor's id, where this computer has one to draw.
    fn editor_picture(&self, _editor: &str) -> Option<String> {
        None
    }

    /// The icons offered now.
    fn app_icons(&self) -> Vec<AppIconChoice> {
        Vec::new()
    }

    /// Keeps the app's icon and shows it on the Dock; whether it was kept.
    fn set_app_icon(&self, _icon: &str) -> BoxedLocal<bool> {
        async { false }.boxed_local()
    }

    /// Opens a run on a worker (`althar-preview:`) in a window of its own, where this window has no page beside its
    /// conversations; whether it does.
    #[cfg(feature = "views")]
    fn open_preview(&self, _address: &str, _cx: &mut gpui_kit::App) -> bool {
        false
    }

    /// Whether its window shows a page beside its conversations: one on a workspace elsewhere has none.
    fn shows_pages(&self) -> bool {
        true
    }

    /// Copies a task's files from its worker to a folder here; none where the app can't.
    fn worker_copies(&self) -> Option<Rc<dyn WorkerCopies>> {
        None
    }

    /// Where new tasks' folders go on this computer; none where this window can't choose it.
    fn task_folders(&self) -> Option<Rc<dyn TaskFoldersHost>> {
        None
    }

    /// Adds the workspace's workers over SSH, and asks those already added; none where the app can't reach the
    /// person's SSH.
    fn workers(&self) -> Option<Rc<dyn WorkersHost>> {
        None
    }
}

/// Work already on main that isn't released yet, behind its flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// The person's Althar account, in Althar Cloud.
    Accounts,
}

impl Feature {
    pub const ALL: [Feature; 1] = [Feature::Accounts];

    /// As the app keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Feature::Accounts => "accounts",
        }
    }
}

/// A report the app opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenedReport {
    pub report_id: String,
    /// The email the person gave last time.
    pub email: Option<String>,
    /// It is saved, for the person's mail app, rather than sent.
    pub by_mail: bool,
    /// The window as it was, as a `data:` address, where the app can read what it drew: on a Mac so far.
    pub screenshot: Option<String>,
}

/// What the person wrote and chose.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct ReportChoices {
    pub text: String,
    pub email: Option<String>,
    pub screenshot: bool,
    pub logs: bool,
}

/// How sending went: sent, saved for the mail app by the file's name, or not, and why where the app says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentReport {
    Sent,
    Saved(String),
    Failed(Option<String>),
}

/// Whether a screen has a notch for Althar's edge to go round, and the system a tray for its mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgeRoom {
    pub notch: bool,
    pub tray: bool,
}

/// Where Althar's edge is put where a notch leaves a choice: round it, or in the menu bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgePlace {
    #[default]
    Island,
    Menu,
}

/// An icon the person can give the app: its name as it is kept, and its picture, a PNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppIconChoice {
    pub id: &'static str,
    pub picture: &'static [u8],
}

/// What a window shows of Althar's own update: only one that is ready.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateGlance {
    /// The version ready to install.
    pub ready: Option<String>,
    /// Work runs, so Althar won't restart into it now; it installs as Althar quits.
    pub working: bool,
    /// A restart the person asked for is under way.
    pub restarting: bool,
    /// Why the restart they asked for didn't happen.
    pub failed: Option<String>,
}

/// A host for a test: what it says, and the rest on their defaults.
#[derive(Clone, Default)]
pub struct FakeHost {
    pub worker_copies: Option<Rc<dyn WorkerCopies>>,
    pub platform: Platform,
    pub app_version: Option<String>,
    /// The grant of the folder the person picks next.
    pub picks: Option<String>,
    /// The grants of the folders picked next for a new project, one press after another: none is a cancel.
    pub picks_several: Rc<RefCell<Vec<Vec<String>>>>,
    /// The grant of the folder a new repository is put in.
    pub place: Option<String>,
    /// Where a clone goes unless the person chooses, and where they choose.
    pub clone_place: Option<ClonePlace>,
    pub other_place: Option<ClonePlace>,
    /// What is found where people keep code; none where the look fails.
    pub found: Option<FoundRepositories>,
    /// The token on the clipboard.
    pub clipboard: Rc<RefCell<Option<String>>>,
    /// The pages opened in the person's browser.
    pub opened: Rc<RefCell<Vec<String>>>,
    /// The preferences as kept, and each change asked for.
    pub preferences: Rc<RefCell<Preferences>>,
    pub set: Rc<RefCell<Vec<(String, Value)>>>,
    /// No change is kept, as with a disk that is full.
    pub keeps_nothing: Rc<Cell<bool>>,
    /// The flags can be changed, and whether accounts are on.
    pub dev: bool,
    pub features: Rc<Cell<bool>>,
    /// What a report opens as, what goes with it, how each send goes, and what was sent or closed.
    pub report: Option<OpenedReport>,
    pub report_preview: Option<Value>,
    pub sends: Rc<RefCell<Vec<SentReport>>>,
    pub sent: Rc<RefCell<Vec<ReportChoices>>>,
    pub closed: Rc<RefCell<Vec<String>>>,
    /// Where the update stands, and the checks and restarts asked for.
    pub update: Rc<RefCell<Option<UpdateGlance>>>,
    pub update_asked: Rc<RefCell<Vec<&'static str>>>,
    /// Where its edge can be and is, and the changes to it: whether each is kept, as the test says.
    pub edge: Rc<Cell<Option<(EdgeRoom, EdgePlace)>>>,
    pub edge_kept: Rc<RefCell<Vec<async_channel::Receiver<bool>>>>,
    /// Where new tasks' folders go.
    pub task_folders: Option<Rc<dyn TaskFoldersHost>>,
    /// The workers it adds and asks.
    pub workers: Option<Rc<dyn WorkersHost>>,
    /// The folders of WSL distros, by their grants, and what sets a distro up.
    pub wsl_folders: Vec<(String, WslFolder)>,
    pub distros: Option<Rc<dyn ConnectHost>>,
    /// This computer's projects, for a window on another workspace.
    pub projects_here: Vec<WorkspaceProject>,
    /// The app's icon, and whether another is kept.
    pub app_icon: Option<String>,
    pub icon_kept: bool,
    /// Why the system's file manager can't show where the data is; none where it shows it.
    pub storage_unshown: Option<String>,
}

impl Host for FakeHost {
    fn app_icon(&self) -> Option<String> {
        self.app_icon.clone()
    }

    fn set_app_icon(&self, _icon: &str) -> BoxedLocal<bool> {
        let kept = self.icon_kept;
        async move { kept }.boxed_local()
    }

    fn show_storage(&self, _place: StoragePlace) -> BoxedLocal<Result<(), String>> {
        let shown = self.storage_unshown.clone().map_or(Ok(()), Err);
        async move { shown }.boxed_local()
    }

    fn projects_here(&self) -> Vec<WorkspaceProject> {
        self.projects_here.clone()
    }

    fn wsl_folder(&self, grant: &str) -> Option<WslFolder> {
        let of = self.wsl_folders.iter().find(|(one, _)| one == grant);
        of.map(|(_, folder)| folder.clone())
    }

    fn distros(&self) -> Option<Rc<dyn ConnectHost>> {
        self.distros.clone()
    }

    fn edge(&self) -> Option<(EdgeRoom, EdgePlace)> {
        self.edge.get()
    }

    fn set_edge(&self, _place: EdgePlace) -> BoxedLocal<bool> {
        let kept = self.edge_kept.borrow_mut().remove(0);
        async move { kept.recv().await.unwrap_or(false) }.boxed_local()
    }

    fn worker_copies(&self) -> Option<Rc<dyn WorkerCopies>> {
        self.worker_copies.clone()
    }

    fn task_folders(&self) -> Option<Rc<dyn TaskFoldersHost>> {
        self.task_folders.clone()
    }

    fn workers(&self) -> Option<Rc<dyn WorkersHost>> {
        self.workers.clone()
    }

    fn platform(&self) -> Platform {
        self.platform
    }

    fn app_version(&self) -> Option<String> {
        self.app_version.clone()
    }

    fn feature(&self, _feature: Feature) -> bool {
        self.features.get()
    }

    fn changes_features(&self) -> bool {
        self.dev
    }

    fn set_feature(&self, _feature: Feature, on: bool) -> BoxedLocal<bool> {
        let kept = !self.keeps_nothing.get();
        if kept {
            self.features.set(on);
        }
        async move { kept }.boxed_local()
    }

    fn open_report(&self, _context: Value) -> BoxedLocal<Option<OpenedReport>> {
        let opened = self.report.clone();
        async { opened }.boxed_local()
    }

    fn report_preview(&self, _report_id: &str) -> BoxedLocal<Option<Value>> {
        let preview = self.report_preview.clone();
        async { preview }.boxed_local()
    }

    fn send_report(&self, _report_id: &str, choices: ReportChoices) -> BoxedLocal<SentReport> {
        self.sent.borrow_mut().push(choices);
        let sent = self.sends.borrow_mut().pop();
        async move { sent.unwrap_or(SentReport::Failed(None)) }.boxed_local()
    }

    fn close_report(&self, report_id: &str) {
        self.closed.borrow_mut().push(report_id.to_owned());
    }

    fn update(&self) -> Option<UpdateGlance> {
        self.update.borrow().clone()
    }

    fn check_update(&self) -> BoxedLocal<()> {
        self.update_asked.borrow_mut().push("check");
        async {}.boxed_local()
    }

    fn restart_into_update(&self) -> BoxedLocal<()> {
        self.update_asked.borrow_mut().push("restart");
        async {}.boxed_local()
    }

    fn pick_folder(&self, _purpose: PickFor) -> BoxedLocal<Option<String>> {
        let picks = self.picks.clone();
        async { picks }.boxed_local()
    }

    fn pick_folders(&self) -> BoxedLocal<Vec<String>> {
        let mut presses = self.picks_several.borrow_mut();
        let picks = if presses.is_empty() {
            Vec::new()
        } else {
            presses.remove(0)
        };
        async { picks }.boxed_local()
    }

    fn pick_place(&self, _name: &str) -> BoxedLocal<Option<String>> {
        let place = self.place.clone();
        async { place }.boxed_local()
    }

    fn clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        let place = self.clone_place.clone();
        async { place }.boxed_local()
    }

    fn pick_clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        let place = self.other_place.clone();
        async { place }.boxed_local()
    }

    /// A folder is a path with no dot in its name, granted as `dropped:<its name>`.
    fn grant_dropped(&self, path: PathBuf) -> BoxedLocal<Option<String>> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.contains('.'));
        async { name.map(|name| format!("dropped:{name}")) }.boxed_local()
    }

    fn open_page(&self, url: &str) {
        self.opened.borrow_mut().push(url.to_owned());
    }

    fn preferences(&self) -> Preferences {
        self.preferences.borrow().clone()
    }

    fn set_preference(&self, key: &str, value: Value) -> BoxedLocal<Option<Preferences>> {
        self.set.borrow_mut().push((key.to_owned(), value.clone()));
        if self.keeps_nothing.get() {
            return async { None }.boxed_local();
        }
        let now = self.preferences.borrow().with(key, &value);
        *self.preferences.borrow_mut() = now.clone();
        async { Some(now) }.boxed_local()
    }

    fn clipboard_token(&self) -> Option<String> {
        self.clipboard.borrow().clone()
    }

    fn find_repositories(&self) -> BoxedLocal<Option<FoundRepositories>> {
        let found = self.found.clone();
        async { found }.boxed_local()
    }

    /// A picture's bytes as they are, by its name: one named "large…" is too large, "broken…" unreadable.
    fn read_image(
        &self,
        name: &str,
        _from: AddedFrom,
    ) -> BoxedLocal<Result<ReadImage, ImageRefused>> {
        let read = if name.starts_with("large") {
            Err(ImageRefused::TooLarge)
        } else if name.starts_with("broken") {
            Err(ImageRefused::Unreadable)
        } else {
            let digest = format!("digest of {name}");
            Ok(ReadImage {
                name: name.to_owned(),
                media_type: PictureType::Png,
                data: "AAAA".to_owned(),
                src: picture_url(&digest, true),
                digest,
                bytes: 3,
                width: None,
                height: None,
            })
        };
        async { read }.boxed_local()
    }

    /// Granted as `attached:<its name>`: a folder is a path with no dot in its name.
    fn attach(&self, path: PathBuf) -> BoxedLocal<Option<Attached>> {
        let attached = path.file_name().map(|name| {
            let name = name.to_string_lossy().into_owned();
            let folder = !name.contains('.');
            Attached::Ok {
                grant: format!("attached:{name}"),
                name,
                folder,
                bytes: 12.0,
                entries: folder.then_some(2.0),
            }
        });
        async { attached }.boxed_local()
    }

    /// Those it found, granted as `found:<id>`.
    fn grant_found(&self, id: &str) -> BoxedLocal<Option<String>> {
        let grant = self
            .found
            .iter()
            .flat_map(|found| &found.repositories)
            .any(|one| one.id == id)
            .then(|| format!("found:{id}"));
        async { grant }.boxed_local()
    }
}

/// The window's host, shared by its models.
pub type Hosted = Rc<dyn Host>;
