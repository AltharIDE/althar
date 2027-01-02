//! The workers' groups on Linux (resourceGroups.test.ts), on a cgroup filesystem of a test's own, whose control files
//! are virtual, so an empty group is removed without unlinking them.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::machine::groups::cgroups::{GroupFiles, GroupPlaces, ResourceGroups};

#[derive(Default)]
struct Held {
    dirs: Vec<PathBuf>,
    values: BTreeMap<PathBuf, String>,
    writes: Vec<(PathBuf, String)>,
    reads: usize,
    /// What a write or a removal of a path ending so does: refused so many times.
    refused: BTreeMap<&'static str, usize>,
    /// How long a write to a path ending so takes.
    slow: Option<&'static str>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Held>>);

impl Fake {
    fn new(member: &str, controllers: &str) -> Self {
        let values = [
            ("/membership", member),
            ("/delegated/cgroup.controllers", controllers),
        ];
        Self(Arc::new(Mutex::new(Held {
            dirs: vec!["/delegated".into()],
            values: values
                .into_iter()
                .map(|(path, text)| (path.into(), text.to_owned()))
                .collect(),
            ..Held::default()
        })))
    }

    fn plain() -> Self {
        Self::new("0::/delegated/runtime", "cpu memory pids")
    }

    fn refusing(self, ending: &'static str, times: usize) -> Self {
        self.0.lock().unwrap().refused.insert(ending, times);
        self
    }

    fn refuses(held: &mut Held, path: &Path) -> io::Result<()> {
        let refused = held
            .refused
            .iter_mut()
            .find(|(ending, left)| path.ends_with(ending) && **left > 0);
        match refused {
            Some((_, left)) => {
                *left -= 1;
                Err(io::Error::other("refused"))
            }
            None => Ok(()),
        }
    }

    fn dirs(&self) -> Vec<PathBuf> {
        self.0.lock().unwrap().dirs.clone()
    }

    fn weights(&self) -> Vec<String> {
        let held = self.0.lock().unwrap();
        let weights = held
            .writes
            .iter()
            .filter(|(path, _)| path.ends_with("cpu.weight"));
        weights.map(|(_, weight)| weight.clone()).collect()
    }

    fn killed(&self, group: &Path) -> bool {
        let kill = group.join("cgroup.kill");
        let held = self.0.lock().unwrap();
        held.writes
            .iter()
            .any(|(path, value)| *path == kill && value == "1")
    }

    fn groups(&self) -> ResourceGroups {
        let places = GroupPlaces {
            parent: Some("/delegated".into()),
            ..GroupPlaces::default()
        };
        ResourceGroups::new(self.clone(), places)
    }

    fn found(&self, mount: &str) -> ResourceGroups {
        let places = GroupPlaces {
            mount: mount.into(),
            membership: "/membership".into(),
            parent: None,
        };
        ResourceGroups::new(self.clone(), places)
    }
}

impl GroupFiles for Fake {
    fn read(&self, path: &Path) -> io::Result<String> {
        let mut held = self.0.lock().unwrap();
        held.reads += 1;
        Ok(held.values.get(path).cloned().unwrap_or_default())
    }

    fn write(&self, path: &Path, value: &str) -> io::Result<()> {
        if self
            .0
            .lock()
            .unwrap()
            .slow
            .is_some_and(|slow| path.ends_with(slow))
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut held = self.0.lock().unwrap();
        Self::refuses(&mut held, path)?;
        let folder = path.parent().unwrap().to_owned();
        assert!(held.dirs.contains(&folder), "{}", path.display());
        held.writes.push((path.to_owned(), value.to_owned()));
        Ok(())
    }

    fn writable(&self, path: &Path) -> io::Result<()> {
        Self::refuses(&mut self.0.lock().unwrap(), path)
    }

    fn make(&self, path: &Path) -> io::Result<()> {
        let mut held = self.0.lock().unwrap();
        let folder = path.parent().unwrap().to_owned();
        if !held.dirs.contains(&folder) || held.dirs.contains(&path.to_owned()) {
            return Err(io::Error::other("cannot create group"));
        }
        held.dirs.push(path.to_owned());
        Ok(())
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        let mut held = self.0.lock().unwrap();
        Self::refuses(&mut held, path)?;
        if held.dirs.iter().any(|one| one.parent() == Some(path)) {
            return Err(io::Error::other("busy"));
        }
        held.dirs.retain(|one| one != path);
        Ok(())
    }
}

#[test]
fn shares_one_group_between_a_workers_commands_and_lets_go_of_it_with_the_last() {
    let fake = Fake::plain();
    let groups = fake.groups();
    let first = groups.acquire("worker-a").expect("a group");
    let again = groups.acquire("worker-a").expect("a group");
    let other = groups.acquire("worker-b").expect("a group");
    let path = first.path().to_owned();
    assert_eq!(path, again.path());
    assert_ne!(path, other.path());
    assert_eq!(fake.weights(), ["10", "100", "100"]);
    drop(first);
    assert!(!fake.killed(&path));
    drop(again);
    assert!(fake.killed(&path));
    assert!(fake.dirs().contains(&other.path().to_owned()));
    drop(other);
    assert_eq!(fake.dirs(), [PathBuf::from("/delegated")]);
    let next = groups.acquire("worker-a").expect("a group");
    // A group that has gone can't kill a new worker.
    assert_ne!(next.path(), path);
}

#[test]
fn waits_for_a_workers_group_to_go_before_it_is_made_again() {
    let fake = Fake::plain();
    fake.0.lock().unwrap().slow = Some("worker/cgroup.kill");
    let groups = fake.groups();
    let first = groups.acquire("worker").expect("a group");
    let closing = std::thread::spawn(move || drop(first));
    std::thread::sleep(Duration::from_millis(10));
    let other = groups.acquire("another-worker").expect("a group");
    let next = groups.acquire("worker").expect("a group");
    let dirs = fake.dirs();
    // The old one's end left both alone.
    assert!(dirs.contains(&other.path().to_owned()));
    assert!(dirs.contains(&next.path().to_owned()));
    closing.join().unwrap();
    assert!(fake.dirs().contains(&next.path().to_owned()));
    drop(next);
    drop(other);
    assert_eq!(fake.dirs(), [PathBuf::from("/delegated")]);
}

#[test]
fn finds_the_delegated_parent_without_moving_what_runs_there() {
    let fake = Fake::plain();
    let worker = fake.found("/").acquire("worker").expect("a group");
    assert!(worker.path().starts_with("/delegated"));
    let held = fake.0.lock().unwrap();
    assert!(
        !held
            .writes
            .iter()
            .any(|(path, _)| path.ends_with("cgroup.procs"))
    );
}

#[test]
fn does_without_where_the_session_gives_none() {
    let denied = Fake::plain().refusing("cgroup.subtree_control", 9);
    let weightless = Fake::plain().refusing("cpu.weight", 9);
    let no_cpu = Fake::new("0::/delegated/runtime", "memory pids");
    for fake in [denied, weightless, no_cpu] {
        assert!(fake.groups().acquire("worker").is_none());
        assert_eq!(fake.dirs(), [PathBuf::from("/delegated")]);
    }
    let escaping = Fake::new("0::/../../escape", "cpu");
    assert!(escaping.found("/sys/fs/cgroup").acquire("worker").is_none());
    let fake = Fake::plain();
    assert!(fake.groups().acquire("../escape").is_none());
    assert!(fake.0.lock().unwrap().writes.is_empty());
}

#[test]
fn keeps_a_healthy_parent_when_a_workers_group_fails_and_tries_a_removal_again() {
    let fake = Fake::plain()
        .refusing("retry/cpu.weight", 1)
        .refusing("retry/cgroup.kill", 1)
        .refusing("retry", 1);
    let groups = fake.groups();
    let other = groups.acquire("other").expect("a group");
    assert!(groups.acquire("retry").is_none());
    assert_eq!(fake.dirs().len(), 3);
    let worker = groups.acquire("retry").expect("a group");
    assert_eq!(worker.path().parent(), other.path().parent());
    drop(worker);
    assert_eq!(fake.dirs().len(), 3);
    drop(other);
    assert_eq!(fake.dirs(), [PathBuf::from("/delegated")]);
}

#[test]
fn asks_once_whether_the_session_gives_groups() {
    let fake = Fake::new("2:cpu:/session", "cpu");
    let groups = fake.found("/sys/fs/cgroup");
    assert!(groups.acquire("first").is_none());
    assert!(groups.acquire("second").is_none());
    let held = fake.0.lock().unwrap();
    assert_eq!(held.reads, 1);
    assert!(held.writes.is_empty());
}
