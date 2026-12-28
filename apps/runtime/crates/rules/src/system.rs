//! The computer a question is about: its system, the folders its paths are read from, and what the rules look up on its
//! disk, through [`Disk`], so a question can be asked of a disk that isn't there.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::effort::Effort;
use crate::paths::Paths;

/// The system an agent works on, whose paths and commands it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Platform {
    /// macOS.
    #[serde(rename = "darwin")]
    MacOs,
    /// Windows.
    #[serde(rename = "win32")]
    Windows,
    /// Linux.
    #[serde(rename = "linux")]
    Linux,
}

impl Platform {
    /// The system this runs on.
    pub fn here() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

/// What the rules look up on the disk, and nothing they change there. Every answer is a plain one: what can't be read is
/// not there.
pub trait Disk: Send + Sync {
    /// Whether its paths are Windows'.
    fn is_windows(&self) -> bool {
        cfg!(windows)
    }

    /// Where a path really is, with symlinks followed (`realpathSync`); none where it isn't there or can't be read.
    fn real_path(&self, path: &str) -> Option<String>;

    /// Where a path of the task's really is: `real_path`, unless a test has the task's own places lead elsewhere.
    fn task_path(&self, path: &str) -> Option<String> {
        self.real_path(path)
    }

    /// Whether something is at a path, its link followed (`existsSync`).
    fn exists(&self, path: &str) -> bool;

    /// Whether a path is a folder that's there (`statSync(…).isDirectory()`).
    fn is_folder(&self, path: &str) -> bool;

    /// The names in a folder; none where it isn't one (`readdirSync`).
    fn names(&self, path: &str) -> Vec<String>;

    /// The folders in a folder, by name, links left out; none where it isn't one (`readdirSync` with its entries' types).
    fn folders(&self, path: &str) -> Vec<String>;

    /// A file's text; none where it can't be read.
    fn read(&self, path: &str) -> Option<String>;

    /// A repository's stash entries' messages, `stash@{0}` first, from a folder in it: git's own record of them, unless a
    /// test gives its own.
    fn stashes(&self, folder: &str) -> Vec<String> {
        crate::git::stashes_in(self, folder)
    }
}

/// This computer's disk.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalDisk;

impl Disk for LocalDisk {
    fn real_path(&self, path: &str) -> Option<String> {
        // Node takes a path's `..` off as it is written, before any link is followed (`realpathSync`); the system would
        // follow the link first and go up from where that leads.
        let cwd = std::env::current_dir().ok()?;
        let cwd = cwd.to_string_lossy();
        let paths = if cfg!(windows) {
            Paths::windows(cwd, Vec::new())
        } else {
            Paths::posix(cwd)
        };
        let real = std::fs::canonicalize(paths.resolve(&[path])).ok()?;
        // A name that isn't UTF-8 reads as Node reads it, with U+FFFD: a link to it still leads out of where it stands.
        let real = real.to_string_lossy();
        // Windows gives a verbatim path, `\\?\C:\…`, which is `C:\…`; `\\?\UNC\server\share` is `\\server\share`.
        Some(match real.strip_prefix(r"\\?\") {
            Some(inner) if cfg!(windows) => match inner.strip_prefix(r"UNC\") {
                Some(share) => format!(r"\\{share}"),
                None => inner.to_owned(),
            },
            _ => real.into_owned(),
        })
    }

    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn is_folder(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }

    fn names(&self, path: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(path) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn folders(&self, path: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(path) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn read(&self, path: &str) -> Option<String> {
        std::fs::read(path)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// The computer the rules answer on.
#[derive(Clone)]
pub struct Machine {
    /// Its system.
    pub platform: Platform,
    /// The person's home folder.
    pub home: String,
    /// The folder the process works in, which a path that names none is read from.
    pub cwd: String,
    /// Windows's folder for each drive (`=C:` in the environment); none elsewhere.
    pub drives: Vec<(String, String)>,
    /// The system's temp folder (`os.tmpdir()`).
    pub temp: String,
    /// Its disk.
    pub disk: Arc<dyn Disk>,
}

impl fmt::Debug for Machine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Machine")
            .field("platform", &self.platform)
            .field("home", &self.home)
            .field("cwd", &self.cwd)
            .field("temp", &self.temp)
            .finish_non_exhaustive()
    }
}

impl Machine {
    /// This computer, as the process finds it now.
    pub fn local() -> Self {
        let platform = Platform::here();
        let windows = platform == Platform::Windows;
        let given = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let temp = if windows {
            given("TEMP").or_else(|| given("TMP")).or_else(|| {
                let system = given("SystemRoot").or_else(|| given("windir"));
                system.map(|root| format!("{root}\\temp"))
            })
        } else {
            given("TMPDIR")
                .or_else(|| given("TMP"))
                .or_else(|| given("TEMP"))
        };
        let temp = temp.unwrap_or_else(|| "/tmp".to_owned());
        let ends = if windows { '\\' } else { '/' };
        let temp = match temp.strip_suffix(ends) {
            Some(bare) if !bare.is_empty() && !(windows && bare.ends_with(':')) => bare.to_owned(),
            _ => temp,
        };
        let as_text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
        Self {
            platform,
            home: std::env::home_dir().map(as_text).unwrap_or_default(),
            cwd: std::env::current_dir().map(as_text).unwrap_or_default(),
            drives: std::env::vars_os()
                .filter_map(|(name, folder)| {
                    let drive = name.to_str()?.strip_prefix('=')?;
                    Some((drive.to_owned(), folder.to_str()?.to_owned()))
                })
                .collect(),
            temp,
            disk: Arc::new(LocalDisk),
        }
    }

    /// How a system reads a path, for a person at home in `home`.
    pub(crate) fn system(&self, platform: Option<Platform>, home: Option<&str>) -> System {
        let platform = platform.unwrap_or(self.platform);
        let windows = platform == Platform::Windows;
        System {
            paths: if windows {
                Paths::windows(self.cwd.clone(), self.drives.clone())
            } else {
                Paths::posix(self.cwd.clone())
            },
            home: home.unwrap_or(&self.home).to_owned(),
            windows,
            caseless: windows || platform == Platform::MacOs,
        }
    }
}

/// How the system an agent works on reads a path: its path functions, and the person's home folder.
#[derive(Clone, Debug)]
pub struct System {
    /// Its path functions.
    pub paths: Paths,
    /// The person's home folder.
    pub home: String,
    /// It is Windows.
    pub windows: bool,
    /// Its files' names are the same in any case, as on Windows and macOS: `~/.SSH` is `~/.ssh`.
    pub caseless: bool,
}

/// One question: the computer it is asked on, and how much work is left for it.
#[derive(Debug)]
pub(crate) struct Asked<'a> {
    pub machine: &'a Machine,
    pub effort: Effort,
}

/// What a look at the disk counts for, in `Effort`'s characters.
const LOOK: usize = 256;

impl<'a> Asked<'a> {
    pub fn of(machine: &'a Machine) -> Self {
        Self {
            machine,
            effort: Effort::default(),
        }
    }

    /// The disk, for one look at a path; none once the question has taken too much.
    pub fn disk(&self, path: &str) -> Option<&'a dyn Disk> {
        let look = LOOK.saturating_add(path.len());
        self.effort.spend(look).then(|| self.machine.disk.as_ref())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn follows_a_link_as_node_does() {
        let made = tempfile::tempdir().expect("a folder");
        let root = made.path().canonicalize().expect("it is there");
        let at = |path: &str| format!("{}/{path}", root.display());
        std::fs::create_dir_all(at("out/deep")).expect("made");
        std::fs::create_dir_all(at("task")).expect("made");
        symlink(at("out/deep"), at("task/link")).expect("linked");
        assert_eq!(LocalDisk.real_path(&at("task/link")), Some(at("out/deep")));
        // `..` comes off as written: up from where the link stands, not from where it leads.
        assert_eq!(
            LocalDisk.real_path(&at("task/link/../link")),
            Some(at("out/deep"))
        );
        assert_eq!(LocalDisk.real_path(&at("task/link/..")), Some(at("task")));
        assert_eq!(LocalDisk.real_path(&at("task/nowhere")), None);
        // A name that isn't UTF-8 still leads out of the task.
        let odd = root.join("out").join(OsStr::from_bytes(b"\xFF"));
        if std::fs::create_dir(&odd).is_ok() {
            symlink(&odd, at("task/odd")).expect("linked");
            assert_eq!(
                LocalDisk.real_path(&at("task/odd")),
                Some(at("out/\u{FFFD}"))
            );
        }
    }
}
