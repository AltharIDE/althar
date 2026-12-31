//! What Althar's places take on disk, for About › Storage (packages/runtime/src/read/usage/storageSizes.ts), measured here
//! so the headless host and the command line can show it too (ADR-048).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::files::{Size, TaskRoot, is_beneath, measure, real_path};
use althar_rt_place::worktrees::on_disk;
use althar_wire::generated::{PlaceId, StorageSize, StorageSizeDone};
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, WeakShared};

/// The first look at a place may take this long; what it has counted by then is said to be approximate.
const MEASURE_WITHIN: Duration = Duration::from_secs(30);
/// What a Measure again may take: the person asked for a real number, so it is given longer.
const REFRESH_WITHIN: Duration = Duration::from_secs(180);

/// Where each place is.
#[derive(Clone, Debug)]
pub struct Places {
    pub profile: PathBuf,
    pub logs: PathBuf,
    pub worktrees: TaskRoot,
}

impl Places {
    /// Where one is, and where the others are.
    fn of(&self, place: &PlaceId) -> (PathBuf, [PathBuf; 2]) {
        let Self {
            profile,
            logs,
            worktrees,
        } = self.clone();
        let worktrees = worktrees.now();
        match place {
            PlaceId::Logs => (logs, [profile, worktrees]),
            PlaceId::Worktrees => (worktrees, [profile, logs]),
            _ => (profile, [logs, worktrees]),
        }
    }
}

enum Kept {
    Measured(Size),
    /// Under way, by its number, for as long as anyone waits on it.
    Walking(u64, WeakShared<BoxFuture<'static, Size>>),
}

#[derive(Default)]
struct Sizes {
    walks: u64,
    kept: HashMap<&'static str, Kept>,
}

/// Sizes kept for the session, by place; a refresh measures again, and longer. Asking while a measure is under way joins it,
/// and it stops once everyone who asked has given up (About closed). A place that wasn't there, or couldn't be measured, or
/// whose walk was stopped, isn't kept: the first task's folder appears after About was opened, and the next look should find
/// it. Where the logs or the tasks' folders sit inside the profile (a Flatpak keeps its worktrees there), the profile's size
/// leaves them out: they have their own rows.
pub struct StorageSizes {
    places: Places,
    sizes: Mutex<Sizes>,
}

/// Where a path really is, so a place reached through a link still matches the one it holds.
fn real(path: &Path) -> PathBuf {
    real_path(path).unwrap_or_else(|_| path.to_owned())
}

async fn walk(here: PathBuf, others: [PathBuf; 2], within: Duration) -> Size {
    let places = on_disk(move || {
        let here = real(&here);
        let others = others.iter().map(|other| real(other));
        let excluded = others.filter(|other| is_beneath(&here, other)).collect();
        (here, excluded)
    });
    match places.await {
        Some((here, excluded)) => measure(here, excluded, within).await,
        None => Size::Failed,
    }
}

impl StorageSizes {
    pub fn new(places: Places) -> Self {
        Self {
            places,
            sizes: Mutex::default(),
        }
    }

    fn sizes(&self) -> MutexGuard<'_, Sizes> {
        self.sizes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drops what was kept of a place, as after its folders were removed: the next look measures it anew.
    pub fn forget(&self, place: &PlaceId) {
        self.sizes().kept.remove(place.as_str());
    }

    /// A place's size: kept, or measured, with whoever else waits on it. Given up on, it goes on for them.
    pub async fn size(&self, place: &PlaceId, refresh: bool) -> Size {
        let name = place.as_str();
        let (number, walking) = {
            let mut sizes = self.sizes();
            let joined = match sizes.kept.get(name).filter(|_| !refresh) {
                Some(Kept::Measured(size)) => return *size,
                Some(Kept::Walking(number, walk)) => walk.upgrade().map(|walk| (*number, walk)),
                None => None,
            };
            // A refresh takes the place of the walk under way: the ones still waiting on it keep it until they are done.
            joined.unwrap_or_else(|| {
                let (here, others) = self.places.of(place);
                let within = if refresh {
                    REFRESH_WITHIN
                } else {
                    MEASURE_WITHIN
                };
                let walking = walk(here, others, within).boxed().shared();
                sizes.walks += 1;
                let number = sizes.walks;
                if let Some(weak) = walking.downgrade() {
                    sizes.kept.insert(name, Kept::Walking(number, weak));
                }
                (number, walking)
            })
        };
        let size = walking.await;
        let mut sizes = self.sizes();
        // The place's own still, not measured again or forgotten since.
        if matches!(sizes.kept.get(name), Some(Kept::Walking(kept, _)) if *kept == number) {
            match size {
                Size::Done(_) => sizes.kept.insert(name, Kept::Measured(size)),
                _ => sizes.kept.remove(name),
            };
        }
        size
    }
}

/// A size as the contract has it.
pub fn wire_of(size: Size) -> StorageSize {
    match size {
        Size::Missing => StorageSize::Missing(Default::default()),
        Size::Failed => StorageSize::Failed(Default::default()),
        Size::Done(measured) => StorageSize::Done(StorageSizeDone {
            approximate: measured.approximate,
            bytes: (measured.bytes as f64).into(),
            unreadable: i64::try_from(measured.unreadable).unwrap_or(i64::MAX),
            ..Default::default()
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use futures_util::future::join;

    use super::*;

    const MB: usize = 1024 * 1024;

    fn places(root: &Path) -> StorageSizes {
        StorageSizes::new(Places {
            profile: root.join("profile"),
            logs: root.join("profile/logs"),
            worktrees: root.join("trees").into(),
        })
    }

    fn bytes(size: Size) -> usize {
        match size {
            Size::Done(measured) => measured.bytes as usize,
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn keeps_a_size_until_it_is_measured_again_or_forgotten() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("profile/logs")).unwrap();
        fs::write(root.path().join("profile/one"), vec![1; MB]).unwrap();
        fs::write(root.path().join("profile/logs/log"), vec![1; 4 * MB]).unwrap();
        let sizes = places(root.path());
        // The logs have a row of their own.
        let first = sizes.size(&PlaceId::Profile, false).await;
        assert!((MB..2 * MB).contains(&bytes(first)));
        assert!(bytes(sizes.size(&PlaceId::Logs, false).await) >= 4 * MB);
        fs::write(root.path().join("profile/two"), vec![1; 2 * MB]).unwrap();
        assert_eq!(sizes.size(&PlaceId::Profile, false).await, first);
        let again = sizes.size(&PlaceId::Profile, true).await;
        assert!(bytes(again) >= 3 * MB);
        assert_eq!(sizes.size(&PlaceId::Profile, false).await, again);
        fs::remove_file(root.path().join("profile/two")).unwrap();
        sizes.forget(&PlaceId::Profile);
        assert_eq!(sizes.size(&PlaceId::Profile, false).await, first);
    }

    #[tokio::test]
    async fn looks_again_at_a_place_that_was_not_there() {
        let root = tempfile::tempdir().unwrap();
        let sizes = places(root.path());
        assert_eq!(sizes.size(&PlaceId::Worktrees, false).await, Size::Missing);
        fs::create_dir(root.path().join("trees")).unwrap();
        bytes(sizes.size(&PlaceId::Worktrees, false).await);
    }

    #[test]
    fn is_measured_once_for_all_who_ask_and_no_more_once_they_gave_up() {
        // One thread for the disk, which the test can hold, so that nothing is measured before it is given up on.
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        let runtime = runtime.max_blocking_threads(1).enable_all().build();
        runtime.unwrap().block_on(measured_once());
    }

    async fn measured_once() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("trees")).unwrap();
        let sizes = places(root.path());
        let ask = || sizes.size(&PlaceId::Worktrees, false);
        let (one, other) = join(ask(), ask()).await;
        assert_eq!((one, sizes.sizes().walks), (other, 1));
        sizes.forget(&PlaceId::Worktrees);
        // Begun, and given up on.
        let (release, held) = std::sync::mpsc::channel::<()>();
        let holding = tokio::task::spawn_blocking(move || held.recv());
        assert!(ask().now_or_never().is_none());
        drop(release);
        holding.await.unwrap().unwrap_err();
        assert_eq!(sizes.sizes().walks, 2);
        assert_eq!(ask().await, one);
        assert_eq!(sizes.sizes().walks, 3);
    }
}
