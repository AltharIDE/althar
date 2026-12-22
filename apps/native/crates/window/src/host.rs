//! The window's port to the shell: what only the app's own process does for a screen (the renderer's `Host`,
//! `window.althar`, `data/Services.tsx`): the platform, the folder picker, the app's preferences, sounds, the window's own
//! buttons. In Electron each crossed to main by a channel; here the shell (althar-shell) is in the same process, and the
//! app gives the window one `Host` that reaches it.
//!
//! Each member has a default that says the shell can't do it here (none, false, a refusal), so a test's host is
//! `FakeHost` with what its test needs set, and a member a porter adds compiles before the app implements it. The app's
//! host (`crates/app`) overrides each it has: a member left on its default is one the native app doesn't do yet.
//!
//! A porter adds the members their modules use, as the renderer's `Host` has them, one method each, with its doc.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use futures_lite::future::{BoxedLocal, FutureExt};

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

/// What a folder is chosen for: an account's is often hidden, as ~/.codex-work is, and those show too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickFor {
    Project,
    Account,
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

/// What the window asks of the shell.
pub trait Host {
    /// The system the app runs on (`host.platform`).
    fn platform(&self) -> Platform {
        Platform::current()
    }

    /// The app's version, as the person reads it (`host.appVersion`).
    fn app_version(&self) -> Option<String> {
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

    /// The grant of a folder dropped on the window (`host.grantDropped`); none for what isn't a folder.
    fn grant_dropped(&self, _path: PathBuf) -> BoxedLocal<Option<String>> {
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

    /// Opens a page in the person's browser (`window.open(url, '_blank')`).
    fn open_page(&self, _url: &str) {}

    /// The clipboard's words, where they are one token's (`host.clipboardToken`): one word, and no longer than a token is.
    /// Read only as the window comes back while a step waits for one.
    fn clipboard_token(&self) -> Option<String> {
        None
    }

    /// Whether crash reports are sent (`host.preferences().crashReports`).
    fn crash_reports(&self) -> bool {
        false
    }

    /// Turns crash reports on or off (`host.setPreference('crashReports', on)`); false where it wasn't kept.
    fn set_crash_reports(&self, _on: bool) -> bool {
        false
    }

    /// The person's shell asks nothing be sent (`host.doNotTrack`).
    fn do_not_track(&self) -> bool {
        false
    }

    /// Whether the person's Althar account is on, a feature not released yet (`useFeature('accounts')`).
    fn accounts(&self) -> bool {
        false
    }
}

/// A host for a test: what it says, and the rest on their defaults.
#[derive(Clone, Debug, Default)]
pub struct FakeHost {
    pub platform: Platform,
    pub app_version: Option<String>,
    /// The grant of the folder the person picks next.
    pub picks: Option<String>,
    /// What is found where people keep code; none where the look fails.
    pub found: Option<FoundRepositories>,
    /// The token on the clipboard.
    pub clipboard: Rc<RefCell<Option<String>>>,
    /// The pages opened in the person's browser.
    pub opened: Rc<RefCell<Vec<String>>>,
}

impl Host for FakeHost {
    fn platform(&self) -> Platform {
        self.platform
    }

    fn app_version(&self) -> Option<String> {
        self.app_version.clone()
    }

    fn pick_folder(&self, _purpose: PickFor) -> BoxedLocal<Option<String>> {
        let picks = self.picks.clone();
        async { picks }.boxed_local()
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

    fn clipboard_token(&self) -> Option<String> {
        self.clipboard.borrow().clone()
    }

    fn find_repositories(&self) -> BoxedLocal<Option<FoundRepositories>> {
        let found = self.found.clone();
        async { found }.boxed_local()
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
