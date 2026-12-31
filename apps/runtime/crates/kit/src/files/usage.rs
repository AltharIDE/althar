//! What a folder takes on disk, for About › Storage (`measure`, packages/runtime/src/kit/files/diskUsage.ts): one walk that
//! keeps to a time, and whose answer, once that is up, is what it has counted so far, said to be approximate. It never
//! follows a link (one counts as itself, so a worktree's can't send it out of the folder or round in a circle), but for the
//! place itself, which may be one, as a folder moved to another disk; it counts a file with several names once, and leaves
//! out the folders it is told are another row's. What it can't read is skipped, and counted.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use super::owned::{found, gone};

/// What a folder takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub bytes: u64,
    /// The time was up before the walk was: `bytes` is what it had counted.
    pub approximate: bool,
    /// What it couldn't read, and so left out.
    pub unreadable: u64,
}

/// How big a place is, where it is there and can be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Done(Measured),
    Missing,
    /// Not even its own listing can be read: there is no size to give, not a small one.
    Failed,
}

/// What a walk has counted, which whoever waits on it reads once they wait no more.
#[derive(Default)]
struct Counted {
    bytes: AtomicU64,
    unreadable: AtomicU64,
    /// Nobody wants the rest.
    over: AtomicBool,
}

impl Counted {
    fn add(&self, bytes: u64) {
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    fn unread(&self) {
        self.unreadable.fetch_add(1, Ordering::Relaxed);
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    fn so_far(&self, approximate: bool) -> Size {
        Size::Done(Measured {
            bytes: self.bytes.load(Ordering::Relaxed),
            approximate,
            unreadable: self.unreadable.load(Ordering::Relaxed),
        })
    }
}

/// Stops a walk as nobody waits on it any more.
struct Waits(Arc<Counted>);

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.over.store(true, Ordering::Relaxed);
    }
}

/// Paths compare without case where the system does (Windows).
fn fold(path: &Path) -> PathBuf {
    if cfg!(windows) {
        path.to_string_lossy().to_lowercase().into()
    } else {
        path.to_owned()
    }
}

/// Whether `path` is beneath `folder`, and isn't it: both as they really are.
pub fn is_beneath(folder: &Path, path: &Path) -> bool {
    let (folder, path) = (fold(folder), fold(path));
    path != folder && path.starts_with(folder)
}

/// Measures `root` but for the folders `excluded` names, for no longer than `within`: whoever gives up on it stops it.
pub async fn measure(root: PathBuf, excluded: Vec<PathBuf>, within: Duration) -> Size {
    let counted = Arc::new(Counted::default());
    let _waits = Waits(counted.clone());
    let walk = counted.clone();
    let walked = tokio::task::spawn_blocking(move || walked(&root, &excluded, &walk));
    // One slow folder can't hold the answer past the limit: the walk ends by itself, once that is read.
    match tokio::time::timeout(within, walked).await {
        Ok(size) => size.unwrap_or(Size::Failed),
        Err(_) => counted.so_far(true),
    }
}

fn walked(root: &Path, excluded: &[PathBuf], counted: &Counted) -> Size {
    let excluded: HashSet<PathBuf> = excluded.iter().map(|path| fold(path)).collect();
    // Files with more than one name, by which each is: counted once.
    let mut linked = HashSet::new();
    let mut count = |path: &Path, stats: &std::fs::Metadata| match found(path, stats) {
        Ok(found) => {
            if found.linked.is_none_or(|(which, _)| linked.insert(which)) {
                counted.add(found.bytes);
            }
        }
        Err(error) if gone(&error) => {}
        Err(_) => counted.unread(),
    };
    let top = match std::fs::metadata(root) {
        Ok(top) => top,
        Err(error) if gone(&error) => return Size::Missing,
        Err(_) => return Size::Failed,
    };
    count(root, &top);
    let mut waiting = Vec::new();
    if top.is_dir() {
        waiting.push(root.to_owned());
    }
    while let Some(folder) = waiting.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            // Gone since its parent was read: not a part left out.
            Err(error) if gone(&error) => continue,
            Err(_) if folder == root => return Size::Failed,
            Err(_) => {
                counted.unread();
                continue;
            }
        };
        for entry in entries {
            if counted.is_over() {
                return counted.so_far(true);
            }
            let Ok(entry) = entry else {
                counted.unread();
                continue;
            };
            let path = entry.path();
            if excluded.contains(&fold(&path)) {
                continue;
            }
            match std::fs::symlink_metadata(&path) {
                Ok(stats) => {
                    count(&path, &stats);
                    if stats.is_dir() {
                        waiting.push(path);
                    }
                }
                Err(error) if gone(&error) => {}
                Err(_) => counted.unread(),
            }
        }
    }
    counted.so_far(false)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const MB: usize = 1024 * 1024;
    const LONG: Duration = Duration::from_secs(60);

    fn bytes(size: Size) -> u64 {
        match size {
            Size::Done(measured) => {
                assert!(!measured.approximate);
                assert_eq!(measured.unreadable, 0);
                measured.bytes
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn counts_a_file_once_and_leaves_out_what_is_another_rows() {
        let root = tempfile::tempdir().unwrap();
        let at = |name: &str| root.path().join(name);
        fs::create_dir_all(at("logs/deep")).unwrap();
        fs::create_dir(at("kept")).unwrap();
        fs::write(at("kept/one"), vec![1; MB]).unwrap();
        fs::hard_link(at("kept/one"), at("again")).unwrap();
        fs::write(at("logs/deep/big"), vec![1; 2 * MB]).unwrap();
        let small = 128 * 1024;
        let whole = bytes(measure(root.path().to_owned(), vec![], LONG).await);
        assert!((3 * MB..3 * MB + small).contains(&(whole as usize)));
        let without = measure(root.path().to_owned(), vec![at("logs")], LONG).await;
        assert!((MB..MB + small).contains(&(bytes(without) as usize)));
        assert_eq!(measure(at("nowhere"), vec![], LONG).await, Size::Missing);
        assert_eq!(
            measure(at("again/in"), vec![], LONG).await,
            Size::Missing,
            "beneath a file"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn follows_a_link_that_is_the_place_and_none_beneath_it() {
        let root = tempfile::tempdir().unwrap();
        let at = |name: &str| root.path().join(name);
        fs::create_dir(at("moved")).unwrap();
        fs::write(at("moved/one"), vec![1; MB]).unwrap();
        std::os::unix::fs::symlink(at("moved"), at("place")).unwrap();
        fs::write(at("big"), vec![1; 4 * MB]).unwrap();
        std::os::unix::fs::symlink(root.path(), at("moved/up")).unwrap();
        let size = bytes(measure(at("place"), vec![], LONG).await) as usize;
        assert!((MB..2 * MB).contains(&size), "{size}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn says_how_much_it_could_not_read_and_fails_where_it_is_the_place() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let locked = root.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        // Whoever may read everything, as root may, is told all of it.
        let refused = fs::read_dir(&locked).is_err();
        let Size::Done(size) = measure(root.path().to_owned(), vec![], LONG).await else {
            panic!("the folder around it can be read");
        };
        assert_eq!(size.unreadable, u64::from(refused));
        let itself = measure(locked.clone(), vec![], LONG).await;
        assert_eq!(itself == Size::Failed, refused);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_walk_nobody_waits_on_stops() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("one"), vec![1; MB]).unwrap();
        let counted = Counted::default();
        counted.over.store(true, Ordering::Relaxed);
        let Size::Done(size) = walked(root.path(), &[], &counted) else {
            panic!("it is there");
        };
        assert!(size.approximate && size.bytes < MB as u64);
    }

    #[test]
    fn a_place_is_beneath_another_by_its_folders() {
        let of = |folder: &str, path: &str| is_beneath(Path::new(folder), Path::new(path));
        assert!(of("/a", "/a/logs"));
        assert!(!of("/a", "/a"));
        assert!(!of("/a", "/ab"));
        assert!(!of("/a/logs", "/a"));
        assert_eq!(of("/A", "/a/logs"), cfg!(windows));
    }
}
