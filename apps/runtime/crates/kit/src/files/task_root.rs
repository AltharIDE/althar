//! Where new tasks' folders go (`taskRoot`, packages/runtime/src/kit/files/locations.ts; DEV-145).

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::real_path;

/// The file Althar leaves in a folder it made for task folders: a chosen folder without it, such as a drive's empty mount
/// point, isn't Althar's.
pub const TASK_FOLDERS_MARK: &str = ".althar-task-folders";

/// How long a chosen folder found unusable is taken to stay so, so a drive that stays gone isn't looked for on every read.
const GONE_FOR: Duration = Duration::from_secs(2);

/// Whether a chosen folder can take new tasks' folders now (`usableRoot`): the very folder Althar made and approved, not a
/// link, and none of the folders above it a link either, with Althar's mark in it as a file of its own, and written in. A
/// drive not connected can't, nor the folder its mount point leaves behind, which has no mark.
pub fn usable_root(folder: &Path) -> bool {
    let is_folder = std::fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir());
    let is_marked = || {
        let mark = std::fs::symlink_metadata(folder.join(TASK_FOLDERS_MARK));
        mark.is_ok_and(|found| found.is_file())
    };
    is_folder
        && real_path(folder).is_ok_and(|real| folded(&real) == folded(folder))
        && is_marked()
        && is_written_in(folder)
}

/// A path as the system tells it from another: a Mac's and Windows' take no notice of case.
fn folded(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(any(target_os = "macos", windows)) {
        path.to_lowercase()
    } else {
        path.into_owned()
    }
}

#[cfg(unix)]
fn is_written_in(folder: &Path) -> bool {
    rustix::fs::access(folder, rustix::fs::Access::WRITE_OK).is_ok()
}

#[cfg(not(unix))]
fn is_written_in(folder: &Path) -> bool {
    std::fs::metadata(folder).is_ok_and(|found| !found.permissions().readonly())
}

struct Chosen {
    wanted: Option<PathBuf>,
    /// When it was last found unusable.
    gone_at: Option<Instant>,
}

/// Where new tasks' folders go, asked each time one is made ([`TaskRoot::now`]), never kept: the folder the person chose where
/// it can be used at that moment, else the fallback. So a drive taken out or put back counts whether or not anyone has
/// Settings open, and another place chosen counts from the next task on, with no restart. Its copies are one place.
#[derive(Clone)]
pub struct TaskRoot(Arc<Place>);

struct Place {
    fallback: PathBuf,
    chosen: Mutex<Chosen>,
    usable: fn(&Path) -> bool,
}

impl TaskRoot {
    pub fn new(fallback: PathBuf, chosen: Option<PathBuf>) -> Self {
        Self::checked(fallback, chosen, usable_root)
    }

    fn checked(fallback: PathBuf, chosen: Option<PathBuf>, usable: fn(&Path) -> bool) -> Self {
        Self(Arc::new(Place {
            fallback,
            chosen: Mutex::new(Chosen {
                wanted: chosen,
                gone_at: None,
            }),
            usable,
        }))
    }

    fn chosen(&self) -> MutexGuard<'_, Chosen> {
        self.0.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The person chose another place, or the default again.
    pub fn choose(&self, next: Option<PathBuf>) {
        *self.chosen() = Chosen {
            wanted: next,
            gone_at: None,
        };
    }

    /// Where they go now. A check that found the chosen folder usable is never kept, so a drive taken out just after one is
    /// found gone by the next task.
    pub fn now(&self) -> PathBuf {
        self.at(Instant::now())
    }

    fn at(&self, now: Instant) -> PathBuf {
        let mut chosen = self.chosen();
        let Some(wanted) = chosen.wanted.clone() else {
            return self.0.fallback.clone();
        };
        let gone = chosen.gone_at;
        if gone.is_some_and(|at| now.saturating_duration_since(at) < GONE_FOR) {
            return self.0.fallback.clone();
        }
        if (self.0.usable)(&wanted) {
            chosen.gone_at = None;
            return wanted;
        }
        chosen.gone_at = Some(now);
        self.0.fallback.clone()
    }

    /// What is under it now.
    pub fn join(&self, within: impl AsRef<Path>) -> PathBuf {
        self.now().join(within)
    }
}

/// A place nobody chose another for.
impl<P: Into<PathBuf>> From<P> for TaskRoot {
    fn from(fallback: P) -> Self {
        Self::new(fallback.into(), None)
    }
}

impl fmt::Debug for TaskRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TaskRoot").field(&self.now()).finish()
    }
}

/// One is another where they send a folder to the same place.
impl PartialEq for TaskRoot {
    fn eq(&self, other: &Self) -> bool {
        self.now() == other.now()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn checks_the_chosen_folder_for_each_task_and_one_gone_every_so_often() {
        static PLUGGED: AtomicBool = AtomicBool::new(true);
        static CHECKS: AtomicUsize = AtomicUsize::new(0);
        let usable = |_: &Path| {
            CHECKS.fetch_add(1, Ordering::SeqCst);
            PLUGGED.load(Ordering::SeqCst)
        };
        let (own, drive) = (PathBuf::from("/default"), PathBuf::from("/drive/Althar"));
        let root = TaskRoot::checked(own.clone(), Some(drive.clone()), usable);
        let start = Instant::now();
        assert_eq!(root.at(start), drive);
        PLUGGED.store(false, Ordering::SeqCst);
        // The very next task, at once.
        assert_eq!(root.at(start), own);
        let before = CHECKS.load(Ordering::SeqCst);
        assert_eq!(root.at(start), own);
        assert_eq!(CHECKS.load(Ordering::SeqCst), before);
        PLUGGED.store(true, Ordering::SeqCst);
        assert_eq!(root.at(start + GONE_FOR), drive);
        // Chosen by one of its copies, it counts for them all.
        root.clone().choose(None);
        assert_eq!(root.at(start), own);
        root.choose(Some(drive.clone()));
        assert_eq!(root.at(start), drive);
    }

    #[test]
    fn only_a_folder_althar_made_takes_them() {
        let held = tempfile::tempdir().unwrap();
        // As Settings keeps a choice: where the disk has it, links followed.
        let place = real_path(held.path()).unwrap();
        let mount_point = place.join("Althar");
        std::fs::create_dir(&mount_point).unwrap();
        assert!(!usable_root(&mount_point));
        std::fs::write(mount_point.join(TASK_FOLDERS_MARK), "").unwrap();
        assert!(usable_root(&mount_point));
        assert!(!usable_root(&place.join("gone")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&mount_point, place.join("link")).unwrap();
            assert!(!usable_root(&place.join("link")));
            symlink(&place, place.join("above")).unwrap();
            assert!(!usable_root(&place.join("above/Althar")));
            let marked = place.join("marked");
            std::fs::create_dir(&marked).unwrap();
            symlink(
                mount_point.join(TASK_FOLDERS_MARK),
                marked.join(TASK_FOLDERS_MARK),
            )
            .unwrap();
            assert!(!usable_root(&marked));
        }
    }
}
