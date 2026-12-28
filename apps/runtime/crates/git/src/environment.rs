//! The environment Althar's own git runs with (packages/runtime/src/kit/git/git.ts, `environmentIn`): never prompting,
//! in English, and in a copy made to read someone else's code with no config but the copy's own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::paths;

/// Environment variables by name, as they go to git.
pub type Variables = BTreeMap<String, String>;

/// What marks a copy made to read someone else's code, in its git folder (`Git::add_read_copy`).
pub(crate) const READ_COPY: &str = "althar-read-copy";

/// Where the Flatpak keeps the bridge that runs Althar's own ssh on the device (flatpak/host-ssh.sh).
pub const HOST_SSH: &str = "/app/bin/althar-host-ssh";

/// What git or ssh could ask through: an askpass program, which with no one at the screen waits for good.
const ASKERS: [&str; 2] = ["GIT_ASKPASS", "SSH_ASKPASS"];

/// Whether a folder is a copy Althar made to read someone else's code, or in one: its git folder says so, or that of a
/// folder above it. It is looked for all the way up, a few looks at the disk for each command, never only to the nearest
/// `.git`: git itself goes on past one that is no repository, up to the copy's.
pub fn is_read_copy(cwd: &Path) -> bool {
    paths::resolve(cwd, "")
        .ancestors()
        .any(|at| at.join(".git").join(READ_COPY).exists())
}

/// The runtime's own environment, which its commands start from: the process's, or a test's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Environment {
    variables: Variables,
}

impl Environment {
    /// This process's, as `process.env` has it: what isn't UTF-8 in it reads as the replacement character.
    pub fn of_this_process() -> Self {
        Self::of(std::env::vars_os().map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        }))
    }

    /// One of these variables alone.
    pub fn of(variables: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            variables: variables.into_iter().collect(),
        }
    }

    /// Its variables.
    pub fn variables(&self) -> &Variables {
        &self.variables
    }

    /// A variable's value, its name in any case on Windows, where the system keeps them so.
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.variables.get(name).or_else(|| {
            cfg!(windows)
                .then(|| {
                    self.variables
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(name))
                        .map(|(_, value)| value)
                })
                .flatten()
        });
        found.map(String::as_str)
    }

    /// The person's home folder, as `os.homedir()` finds it: by its variable, else as the system says.
    pub fn home(&self) -> PathBuf {
        let named = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        self.get(named)
            .map(PathBuf::from)
            .or_else(std::env::home_dir)
            .unwrap_or_default()
    }

    /// Where files kept only for a while go, as `os.tmpdir()` finds it.
    pub fn temporary(&self) -> PathBuf {
        let first = |names: &[&str]| {
            names
                .iter()
                .find_map(|name| self.get(name).filter(|value| !value.is_empty()))
        };
        if cfg!(windows) {
            let named = first(&["TEMP", "TMP"]).map(str::to_owned).or_else(|| {
                first(&["SystemRoot", "windir"]).map(|system| format!("{system}\\temp"))
            });
            return named.map_or_else(std::env::temp_dir, PathBuf::from);
        }
        PathBuf::from(first(&["TMPDIR", "TMP", "TEMP"]).unwrap_or("/tmp"))
    }

    /// The environment git runs with in `cwd`: never prompting, in English, with `over` over it. Nothing asks: not git
    /// on a terminal, not an askpass program of git's or ssh's, nor Git Credential Manager's dialog. In a copy made to
    /// read someone else's code, with no config but the copy's own: not the person's, not the system's, nor any the
    /// environment carries (`GIT_CONFIG_*`).
    pub(crate) fn of_git_in(&self, cwd: &Path, over: &Variables) -> Variables {
        let read_copy = is_read_copy(cwd);
        let mut all: Variables = self
            .variables
            .iter()
            .filter(|(name, _)| {
                !ASKERS.contains(&name.as_str()) && !(read_copy && name.starts_with("GIT_CONFIG"))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let mut set = |name: &str, value: &str| {
            all.insert(name.to_owned(), value.to_owned());
        };
        if read_copy {
            set("GIT_CONFIG_NOSYSTEM", "1");
            set("GIT_CONFIG_GLOBAL", "/dev/null");
        }
        for (name, value) in ssh_environment(self) {
            set(name, value);
        }
        set("GIT_TERMINAL_PROMPT", "0");
        set("SSH_ASKPASS_REQUIRE", "never");
        set("GCM_INTERACTIVE", "never");
        set("LC_ALL", "C");
        for (name, value) in over {
            set(name, value);
        }
        if cfg!(windows) { one_of_each(all) } else { all }
    }
}

/// The ssh Althar's own git runs, by its environment: inside a Flatpak, the device's, through the bridge, so the person's
/// SSH agent and known hosts sign it in and nothing of either enters the sandbox (ADR-073). Everywhere else nothing is
/// set, and git runs the ssh the person's would, their `core.sshCommand` included.
pub fn ssh_environment(environment: &Environment) -> Vec<(&'static str, &'static str)> {
    if environment.get("FLATPAK_ID").is_none() {
        return Vec::new();
    }
    vec![("GIT_SSH_COMMAND", HOST_SSH), ("GIT_SSH_VARIANT", "ssh")]
}

/// One variable of each name whatever its case, as Node starts a command on Windows: the first in order (`PATH` before
/// `Path`).
fn one_of_each(all: Variables) -> Variables {
    let mut seen = std::collections::BTreeSet::new();
    all.into_iter()
        .filter(|(name, _)| seen.insert(name.to_uppercase()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(variables: &[(&str, &str)]) -> Variables {
        variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn keeps_the_first_of_a_name_in_two_cases_as_node_does_on_windows() {
        assert_eq!(
            one_of_each(of(&[("Path", "theirs"), ("PATH", "ours"), ("Home", "x")])),
            of(&[("PATH", "ours"), ("Home", "x")])
        );
    }

    #[test]
    #[cfg(unix)]
    fn finds_the_home_and_the_temporary_folder_as_node_does() {
        let named = Environment::of(of(&[("HOME", "/home/me"), ("TMPDIR", ""), ("TMP", "/t/")]));
        assert_eq!(named.home(), Path::new("/home/me"));
        assert_eq!(named.temporary(), Path::new("/t/"));
        assert_eq!(Environment::of([]).temporary(), Path::new("/tmp"));
    }
}
