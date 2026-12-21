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

use std::rc::Rc;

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
}

/// A host for a test: the platform it says, and the rest on their defaults.
#[derive(Clone, Debug, Default)]
pub struct FakeHost {
    pub platform: Platform,
    pub app_version: Option<String>,
}

impl Host for FakeHost {
    fn platform(&self) -> Platform {
        self.platform
    }

    fn app_version(&self) -> Option<String> {
        self.app_version.clone()
    }
}

/// The window's host, shared by its models.
pub type Hosted = Rc<dyn Host>;
