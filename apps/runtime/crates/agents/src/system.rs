//! The computer an agent runs on, as what depends on it is asked: its system, its processor, the environment Althar runs
//! in and the person's home folder. Nothing here is read again behind a caller's back, so a test asks of another one.

use althar_web::Proxies;
use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// A system Althar runs on, by Node's name for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum System {
    /// macOS.
    #[serde(rename = "darwin")]
    MacOs,
    /// Linux.
    #[serde(rename = "linux")]
    Linux,
    /// Windows.
    #[serde(rename = "win32")]
    Windows,
}

impl System {
    /// The one this runs on.
    pub const fn here() -> Self {
        if cfg!(windows) {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::MacOs
        } else {
            System::Linux
        }
    }

    /// `process.platform`.
    pub const fn name(self) -> &'static str {
        match self {
            System::MacOs => "darwin",
            System::Linux => "linux",
            System::Windows => "win32",
        }
    }
}

/// Where an agent's entry is asked: a system, and on Linux whether Althar runs in a Flatpak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    /// macOS.
    MacOs,
    /// Linux.
    Linux,
    /// Linux, in a Flatpak's sandbox.
    Flatpak,
    /// Windows.
    Windows,
}

impl Place {
    /// Every one.
    pub const ALL: [Place; 4] = [Place::MacOs, Place::Linux, Place::Flatpak, Place::Windows];

    /// Its name in the data.
    pub const fn name(self) -> &'static str {
        match self {
            Place::MacOs => "darwin",
            Place::Linux => "linux",
            Place::Flatpak => "flatpak",
            Place::Windows => "win32",
        }
    }

    /// The system it is.
    pub const fn system(self) -> System {
        match self {
            Place::MacOs => System::MacOs,
            Place::Linux | Place::Flatpak => System::Linux,
            Place::Windows => System::Windows,
        }
    }
}

/// Environment variables by name. Their values may be secrets, a token an agent signs in with among them, so one that is
/// printed says its names alone.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Variables(BTreeMap<String, String>);

impl fmt::Debug for Variables {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl Variables {
    /// None.
    pub const fn none() -> Self {
        Self(BTreeMap::new())
    }

    /// This process's, as `process.env` has them: what isn't UTF-8 in one reads as the replacement character.
    pub fn of_this_process() -> Self {
        std::env::vars_os()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect()
    }

    /// The name a variable is kept under: in any case on Windows, where the system keeps them so.
    fn kept(&self, name: &str) -> Option<&String> {
        if self.0.contains_key(name) || !cfg!(windows) {
            return self.0.get_key_value(name).map(|(key, _)| key);
        }
        self.0.keys().find(|key| key.eq_ignore_ascii_case(name))
    }

    /// A variable's value.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.kept(name)
            .and_then(|key| self.0.get(key))
            .map(String::as_str)
    }

    /// The proxies it names.
    pub fn proxies(&self) -> Proxies {
        Proxies::of(|name| self.get(name).map(str::to_owned))
    }

    /// A variable's value, where it isn't empty: `env.NAME || …`.
    pub fn said(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|value| !value.is_empty())
    }

    /// Sets a variable.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let name = self.kept(&name).cloned().unwrap_or(name);
        self.0.insert(name, value.into());
    }

    /// Takes a variable away.
    pub fn remove(&mut self, name: &str) {
        if let Some(name) = self.kept(name).cloned() {
            self.0.remove(&name);
        }
    }

    /// These, with `over`'s set over them: `{ ...these, ...over }`.
    #[must_use]
    pub fn with(mut self, over: &Self) -> Self {
        for (name, value) in over.iter() {
            self.set(name, value);
        }
        self
    }

    /// Each with its value, by name.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<N: Into<String>, V: Into<String>> FromIterator<(N, V)> for Variables {
    fn from_iter<I: IntoIterator<Item = (N, V)>>(variables: I) -> Self {
        let mut made = Self::none();
        for (name, value) in variables {
            made.set(name, value);
        }
        made
    }
}

/// The computer, as what depends on it is asked.
#[derive(Clone, Debug)]
pub struct Computer {
    /// Its system.
    pub system: System,
    /// Its processor, by Node's name (`x64`, `arm64`).
    pub arch: String,
    /// Whether this Linux runs on musl, as Alpine does, rather than glibc.
    pub musl: bool,
    /// The environment Althar runs in.
    pub env: Variables,
    /// The person's home folder.
    pub home: String,
}

impl Computer {
    /// This one, now.
    pub fn here() -> Self {
        let env = Variables::of_this_process();
        let named = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let home = env.get(named).map(str::to_owned).unwrap_or_else(|| {
            let home = std::env::home_dir().unwrap_or_default();
            home.to_string_lossy().into_owned()
        });
        Self {
            system: System::here(),
            arch: arch_here().to_owned(),
            musl: is_musl(),
            env,
            home,
        }
    }

    /// The app's id where Althar runs in a Flatpak (`FLATPAK_ID`), set to nothing or not.
    pub fn flatpak(&self) -> Option<&str> {
        self.env.get("FLATPAK_ID")
    }

    /// Where an agent's entry is asked here.
    pub fn place(&self) -> Place {
        match self.system {
            System::MacOs => Place::MacOs,
            System::Windows => Place::Windows,
            System::Linux if self.flatpak().is_some() => Place::Flatpak,
            System::Linux => Place::Linux,
        }
    }
}

/// `process.arch`.
fn arch_here() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    }
}

/// Whether this Linux runs on musl. Node's own report names the C library Node runs on; the runtime may be built for
/// another than the system's, so the system's is asked for by the loader every program for it starts with.
fn is_musl() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let loader = |folder: &str, start: &str| {
        std::fs::read_dir(folder).is_ok_and(|names| {
            names
                .flatten()
                .any(|name| name.file_name().to_string_lossy().starts_with(start))
        })
    };
    loader("/lib", "ld-musl-") && !["/lib", "/lib64"].iter().any(|at| loader(at, "ld-linux-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_its_names_and_never_a_value() {
        let made = Variables::from_iter([("TOKEN", "made-up-for-a-test"), ("HOME", "/h")]);
        assert_eq!(format!("{made:?}"), r#"{"HOME", "TOKEN"}"#);
    }

    #[test]
    fn sets_one_over_another() {
        let under = Variables::from_iter([("A", "1"), ("B", "")]);
        let made = under.with(&Variables::from_iter([("A", "2")]));
        assert_eq!((made.get("A"), made.get("B")), (Some("2"), Some("")));
        assert_eq!((made.said("B"), made.get("C")), (None, None));
    }
}
