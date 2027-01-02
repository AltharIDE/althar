//! A share of the computer's cores for each worker's commands, on Linux where the session lets Althar have one
//! (provider-adapters/src/processes/resourceGroups.ts): cgroup v2's weights, never quotas, so a worker alone has all the
//! cores and two share them equally, whatever each of them starts.
//!
//! A parent of Althar's own gives its background work less weight than the person's other applications, and in it each
//! worker has a group, shared by its commands and killed whole with the last of them: what left its process group is
//! stopped with it too. Delegation is optional: a desktop without it keeps its background work's niceness alone.
//!
//! Every call reads and writes files, and a release waits for the kernel to reap what it killed: they block their
//! thread, never one that answers the person.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The files groups are made of: the system's, or a test's own.
pub trait GroupFiles: Send + Sync {
    /// A file's text.
    fn read(&self, path: &Path) -> io::Result<String>;
    /// Writes a control file.
    fn write(&self, path: &Path, value: &str) -> io::Result<()>;
    /// Whether a file may be written.
    fn writable(&self, path: &Path) -> io::Result<()>;
    /// Makes a group.
    fn make(&self, path: &Path) -> io::Result<()>;
    /// Removes an empty group, its control files with it: never file by file.
    fn remove(&self, path: &Path) -> io::Result<()>;
}

/// The system's files.
struct Files;

impl GroupFiles for Files {
    fn read(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn write(&self, path: &Path, value: &str) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|mut file| io::Write::write_all(&mut file, value.as_bytes()))
    }

    fn writable(&self, path: &Path) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map(|_| ())
    }

    fn make(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir(path)
    }
}

/// How often a group's removal is tried, and how long between: `cgroup.kill` answers before the kernel has reaped all.
const TRIES: u32 = 8;
const BETWEEN: Duration = Duration::from_millis(25);

/// Where the groups are made.
#[derive(Clone, Debug)]
pub struct GroupPlaces {
    /// Where the system keeps its groups.
    pub mount: PathBuf,
    /// Where it says which group this process is in.
    pub membership: PathBuf,
    /// The group Althar's own is made in; none looks beside this process's.
    pub parent: Option<PathBuf>,
}

impl Default for GroupPlaces {
    fn default() -> Self {
        Self {
            mount: "/sys/fs/cgroup".into(),
            membership: "/proc/self/cgroup".into(),
            parent: None,
        }
    }
}

#[derive(Default)]
struct State {
    /// Althar's own group, while a worker has one in it or is taking one.
    parent: Option<PathBuf>,
    /// How many commands hold it or are being given it.
    users: usize,
    /// How many commands each worker's group is held by.
    workers: BTreeMap<String, usize>,
    /// The workers whose group is being removed.
    retiring: BTreeSet<String>,
    /// This session gives Althar no groups: not asked again.
    unavailable: bool,
}

/// The workers' groups.
#[derive(Clone)]
pub struct ResourceGroups {
    inner: Arc<Inner>,
}

struct Inner {
    files: Box<dyn GroupFiles>,
    places: GroupPlaces,
    state: Mutex<State>,
    /// Told as a worker's group has gone.
    gone: Condvar,
}

impl Default for ResourceGroups {
    fn default() -> Self {
        Self::new(Files, GroupPlaces::default())
    }
}

impl ResourceGroups {
    /// Groups made through `files`, in these places.
    pub fn new(files: impl GroupFiles + 'static, places: GroupPlaces) -> Self {
        Self {
            inner: Arc::new(Inner {
                files: Box::new(files),
                places,
                state: Mutex::default(),
                gone: Condvar::new(),
            }),
        }
    }

    /// The group of `owner`'s commands, made where it has none; none where this session gives Althar no groups. It is
    /// let go of as what holds it is dropped or released.
    pub fn acquire(&self, owner: &str) -> Option<ResourceGroup> {
        let named = !owner.is_empty()
            && owner
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        if !named {
            return None;
        }
        let inner = &self.inner;
        let mut state = inner.lock();
        // One being removed takes what is in it with it: a new command waits for its own.
        while state.retiring.contains(owner) {
            state = inner
                .gone
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if state.unavailable {
            return None;
        }
        let parent = match &state.parent {
            Some(parent) => parent.clone(),
            None => {
                let Some(parent) = inner.prepare() else {
                    state.unavailable = true;
                    return None;
                };
                state.parent = Some(parent.clone());
                parent
            }
        };
        let path = parent.join(owner);
        if !state.workers.contains_key(owner) && !inner.weighed(&path, "100") {
            let empty = inner.emptied(&mut state);
            drop(state);
            if let Some(parent) = empty {
                inner.remove(&parent);
            }
            return None;
        }
        state.users += 1;
        *state.workers.entry(owner.to_owned()).or_default() += 1;
        Some(ResourceGroup {
            inner: inner.clone(),
            owner: owner.to_owned(),
            path,
        })
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Althar's own group, made beside this process's or where it was told; none where it can't be.
    fn prepare(&self) -> Option<PathBuf> {
        let parent = match &self.places.parent {
            Some(parent) => parent.clone(),
            None => {
                let membership = self.files.read(&self.places.membership).ok()?;
                let own = membership
                    .lines()
                    .find_map(|line| line.strip_prefix("0::"))?;
                let names = Path::new(own.trim_start_matches('/'));
                if names
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
                {
                    return None;
                }
                let own = self.places.mount.join(names);
                // A delegated parent can enable the controller without moving Althar or any other process there.
                match own.parent() {
                    Some(parent) if names.components().next().is_some() => parent.to_owned(),
                    _ => own,
                }
            }
        };
        let enabling = parent.join("cgroup.subtree_control");
        self.files.writable(&enabling).ok()?;
        let controllers = self.files.read(&parent.join("cgroup.controllers")).ok()?;
        if !controllers.split_whitespace().any(|one| one == "cpu") {
            return None;
        }
        self.files.write(&enabling, "+cpu").ok()?;
        // Its own among those of this process, and of one before it given the same pid.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let path = parent.join(format!("althar-{}-{now:x}", std::process::id()));
        if !self.weighed(&path, "10") {
            return None;
        }
        if self
            .files
            .write(&path.join("cgroup.subtree_control"), "+cpu")
            .is_err()
        {
            self.remove(&path);
            return None;
        }
        Some(path)
    }

    /// Makes a group of this weight; whether it could. One that couldn't be weighed is removed again.
    fn weighed(&self, path: &Path, weight: &str) -> bool {
        let made = self
            .files
            .make(path)
            .and_then(|()| self.files.write(&path.join("cpu.weight"), weight));
        if made.is_err() {
            self.remove(path);
        }
        made.is_ok()
    }

    /// Removes a group, once the kernel has reaped what was in it.
    fn remove(&self, path: &Path) {
        for attempt in 1..=TRIES {
            match self.files.remove(path) {
                Ok(()) => return,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return,
                Err(_) if attempt < TRIES => std::thread::sleep(BETWEEN),
                Err(_) => {}
            }
        }
    }

    /// Althar's own group to remove, where nothing holds it now.
    fn emptied(&self, state: &mut State) -> Option<PathBuf> {
        if state.users == 0 {
            state.parent.take()
        } else {
            None
        }
    }

    /// Lets go of a worker's group once: with its last command it is killed and removed, and Althar's own with the last
    /// worker's.
    fn release(&self, owner: &str, path: &Path) {
        let mut state = self.lock();
        let left = state.workers.get(owner).copied().unwrap_or(1) - 1;
        if left == 0 {
            state.workers.remove(owner);
            state.retiring.insert(owner.to_owned());
            drop(state);
            let _ = self.files.write(&path.join("cgroup.kill"), "1");
            self.remove(path);
            state = self.lock();
            state.retiring.remove(owner);
            self.gone.notify_all();
        } else {
            state.workers.insert(owner.to_owned(), left);
        }
        state.users -= 1;
        let empty = self.emptied(&mut state);
        drop(state);
        if let Some(parent) = empty {
            self.remove(&parent);
        }
    }
}

/// A command's hold on its worker's group. Letting go of it blocks the thread until the group has gone, where it was the
/// last to hold it.
pub struct ResourceGroup {
    inner: Arc<Inner>,
    owner: String,
    path: PathBuf,
}

impl ResourceGroup {
    /// The group's folder.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ResourceGroup {
    fn drop(&mut self) {
        self.inner.release(&self.owner, &self.path);
    }
}
