//! What Manage workspaces draws each workspace by, beside its settings (Electron's `main/workspaces/glances.ts`): the
//! projects a window on it last read, and when each saved workspace was last opened. A window reports its own
//! workspace's projects as it reads them; while it is connected they are live (with what runs there and what waits on
//! the person), and once it closes they stay as names and inks only, kept in home-glances.json for the next launch. It
//! is a display cache: an unreadable file is ignored and written over, never a reason to refuse a workspace. No
//! targets, identities' secrets or credentials belong in it.
//!
//! Electron wrote the file a second after the last change, on a timer. Here each change that needs writing is written
//! at once, whole, to a file of its own first that then takes the place of the old one, on the thread that made it:
//! there is no timer and no thread, and what waits to be written is never more than the call that is making it. A write
//! that fails is kept in memory for this run, and the next change tries again.
//!
//! What a window reports is checked before it is kept ([`reported_projects`]): bounded, each project's fields checked,
//! and anything else refused whole.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use althar_contract::transport::ssh::js_length;
use serde_json::{Map, Value, json};

use super::controller::{Glances, Owner};
use super::model::{WorkspaceProject, WorkspaceProjectRemote, WorkspaceProjects};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_REPORTED: usize = 200;
const MAX_KEPT: usize = 60;
const MAX_COUNT: i64 = 100_000;
const FILE: &str = "home-glances.json";
/// The contract's `ProjectInk`.
const INKS: [&str; 12] = [
    "clay", "ochre", "sand", "olive", "moss", "teal", "slate", "indigo", "plum", "rose", "brick",
    "umber",
];

fn unreadable() -> String {
    "A window reported projects main can’t read.".to_owned()
}

fn controls(value: &str) -> bool {
    value
        .chars()
        .any(|char| (char as u32) < 32 || char as u32 == 127)
}

fn space(char: char) -> bool {
    char.is_whitespace() || char == '\u{feff}'
}

fn id_ok(value: &str) -> bool {
    js_length(value) <= 128
        && !value.is_empty()
        && value
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-')
}

fn name_ok(value: &str) -> bool {
    (1..=120).contains(&js_length(value)) && !value.trim().is_empty() && !controls(value)
}

fn count(value: Option<&Value>) -> Option<u32> {
    let number = value?.as_f64()?;
    (number.fract() == 0.0 && (0.0..=MAX_COUNT as f64).contains(&number)).then_some(number as u32)
}

/// An https address with no sign-in in it: a host, then a path, with no space or `@` anywhere.
fn url_ok(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    js_length(value) <= 400
        && !host.is_empty()
        && !path.is_empty()
        && !rest.chars().any(|char| space(char) || char == '@')
}

/// A host's address as a remote names it.
fn host_ok(value: &str) -> bool {
    let plain = |char: char| char.is_ascii_lowercase() || char.is_ascii_digit();
    let edge = |char: Option<char>| char.is_some_and(plain);
    js_length(value) <= 253
        && edge(value.chars().next())
        && edge(value.chars().next_back())
        && value
            .chars()
            .all(|char| plain(char) || char == '.' || char == '-')
}

/// A repository's path on its host: two or more segments, none empty, `.` or `..`.
fn path_ok(value: &str) -> bool {
    let segments: Vec<&str> = value.split('/').collect();
    js_length(value) <= 300
        && segments.len() >= 2
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && *segment != "."
                && *segment != ".."
                && segment
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || "_.~-".contains(char))
        })
}

fn remote(value: &Value) -> Option<WorkspaceProjectRemote> {
    let object = value.as_object()?;
    let text = |key: &str| object.get(key)?.as_str();
    let url = text("url").filter(|url| url_ok(url))?;
    let product = match object.get("product")? {
        Value::Null => None,
        Value::String(product) if js_length(product) <= 40 => Some(product.clone()),
        _ => return None,
    };
    Some(WorkspaceProjectRemote {
        url: url.to_owned(),
        product,
        host: text("host").filter(|host| host_ok(host))?.to_owned(),
        path: text("path").filter(|path| path_ok(path))?.to_owned(),
    })
}

fn project(value: &Value) -> Option<WorkspaceProject> {
    let object = value.as_object()?;
    let text = |key: &str| object.get(key)?.as_str();
    let remotes = match object.get("remotes") {
        None => None,
        Some(Value::Array(list)) if list.len() <= 8 => {
            Some(list.iter().map(remote).collect::<Option<Vec<_>>>()?)
        }
        Some(_) => return None,
    };
    Some(WorkspaceProject {
        id: text("id").filter(|id| id_ok(id))?.to_owned(),
        name: text("name").filter(|name| name_ok(name))?.to_owned(),
        ink: text("ink").filter(|ink| INKS.contains(ink))?.to_owned(),
        working: count(object.get("working"))?,
        yours: count(object.get("yours"))?,
        remotes,
    })
}

/// A window's report, as the app takes it: bounded, each project's fields checked; anything else is refused whole.
/// A project told twice is kept once, as first told.
pub fn reported_projects(value: &Value) -> Result<Vec<WorkspaceProject>, String> {
    let list = match value {
        Value::Array(list) if list.len() <= MAX_REPORTED => list,
        _ => return Err(unreadable()),
    };
    let mut ids = HashSet::new();
    let mut projects = Vec::new();
    for one in list {
        let one = project(one).ok_or_else(unreadable)?;
        if ids.insert(one.id.clone()) {
            projects.push(one);
        }
    }
    Ok(projects)
}

/// What is kept of a project: its names and ink, never what is under way there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    id: String,
    name: String,
    ink: String,
}

impl Kept {
    fn of(project: &WorkspaceProject) -> Kept {
        Kept {
            id: project.id.clone(),
            name: project.name.clone(),
            ink: project.ink.clone(),
        }
    }

    fn read(value: &Value) -> Option<Kept> {
        let object = value.as_object()?;
        let text = |key: &str| object.get(key)?.as_str();
        Some(Kept {
            id: text("id").filter(|id| id_ok(id))?.to_owned(),
            name: text("name").filter(|name| name_ok(name))?.to_owned(),
            ink: text("ink").filter(|ink| INKS.contains(ink))?.to_owned(),
        })
    }

    fn json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "ink": self.ink })
    }
}

#[derive(Default)]
struct State {
    opened: BTreeMap<String, i64>,
    projects: BTreeMap<String, Vec<Kept>>,
    /// What each window last reported and for which workspace, in the order they came.
    reports: Vec<(Owner, String, Vec<WorkspaceProject>)>,
    /// What the file holds, as it was last written or read.
    written: String,
}

impl State {
    fn contents(&self) -> Value {
        json!({
            "opened": self.opened,
            "projects": self.projects.iter()
                .map(|(key, list)| (key.clone(), Value::Array(list.iter().map(Kept::json).collect())))
                .collect::<Map<String, Value>>(),
        })
    }
}

type Wanted = Rc<dyn Fn() -> Result<(HashSet<String>, HashSet<String>), String>>;

/// The glances of the workspaces, kept in the profile's home-glances.json.
pub struct WorkspaceGlances {
    profile: PathBuf,
    now: Rc<dyn Fn() -> i64>,
    wanted: Wanted,
    changed: RefCell<Rc<dyn Fn()>>,
    state: RefCell<State>,
    /// What is written, on a thread of its own: never the window's.
    writing: RefCell<Writing>,
}

/// The cache's writes, one after another off the window's thread: what waits is only the newest.
#[derive(Default)]
struct Writing {
    next: Arc<Mutex<Option<String>>>,
    /// A write failed: what is written next is, whatever it says.
    failed: Arc<AtomicBool>,
    last: Option<JoinHandle<()>>,
}

impl Writing {
    fn put(&mut self, profile: PathBuf, contents: String) {
        let waits = {
            let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
            next.replace(contents).is_some()
        };
        // One that hasn't begun writes this in its place.
        if waits {
            return;
        }
        let (before, next, failed) = (self.last.take(), self.next.clone(), self.failed.clone());
        let writes = move || {
            if let Some(before) = before {
                let _ = before.join();
            }
            let taken = (next.lock().unwrap_or_else(PoisonError::into_inner)).take();
            if let Some(contents) = taken {
                failed.store(put(&profile, &contents).is_err(), Ordering::SeqCst);
            }
        };
        self.last = Some(std::thread::spawn(writes));
    }

    fn done(&mut self) {
        if let Some(last) = self.last.take() {
            let _ = last.join();
        }
    }
}

impl Drop for WorkspaceGlances {
    fn drop(&mut self) {
        self.flush();
    }
}

impl WorkspaceGlances {
    /// Made on the profile, with what it kept read back. `wanted` says the saved ids and workspace identities still
    /// wanted (by the store and the workspaces that can be put back): the rest is pruned as it's written.
    pub fn new(profile: impl Into<PathBuf>, now: Rc<dyn Fn() -> i64>, wanted: Wanted) -> Self {
        let glances = WorkspaceGlances {
            profile: profile.into(),
            now,
            wanted,
            changed: RefCell::new(Rc::new(|| {})),
            state: RefCell::new(State::default()),
            writing: RefCell::default(),
        };
        glances.load();
        glances
    }

    /// Told whenever what it knows changes.
    pub fn on_changed(&self, changed: Rc<dyn Fn()>) {
        *self.changed.borrow_mut() = changed;
    }

    fn changed(&self) {
        let changed = self.changed.borrow().clone();
        changed();
    }

    fn path(&self) -> PathBuf {
        self.profile.join(FILE)
    }

    /// A cache that doesn't read is as good as none: it is written over.
    fn load(&self) {
        if let Some((opened, projects)) = self.read() {
            let mut state = self.state.borrow_mut();
            state.opened = opened;
            state.projects = projects;
            state.written = state.contents().to_string();
        }
    }

    #[allow(clippy::type_complexity)]
    fn read(&self) -> Option<(BTreeMap<String, i64>, BTreeMap<String, Vec<Kept>>)> {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            libc::O_NOFOLLOW | libc::O_NONBLOCK,
        );
        let mut file = options.open(self.path()).ok()?;
        let stat = file.metadata().ok()?;
        if !stat.is_file() || stat.len() > MAX_BYTES as u64 {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid has no preconditions and can't fail.
            if stat.nlink() != 1
                || stat.uid() != unsafe { libc::getuid() }
                || stat.mode() & 0o077 != 0
            {
                return None;
            }
        }
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let parsed: Value = serde_json::from_str(std::str::from_utf8(&bytes).ok()?).ok()?;
        let object = parsed.as_object()?;
        if object.get("version")?.as_u64() != Some(1) {
            return None;
        }
        let mut opened = BTreeMap::new();
        for (id, at) in object.get("opened")?.as_object()? {
            let at = at.as_f64()?;
            if at > 0.0 {
                opened.insert(id.clone(), at as i64);
            }
        }
        let mut projects = BTreeMap::new();
        for (key, list) in object.get("projects")?.as_object()? {
            let mut kept = Vec::new();
            for one in list.as_array()? {
                let one = Kept::read(one)?;
                kept.push(one);
            }
            kept.truncate(MAX_KEPT);
            projects.insert(key.clone(), kept);
        }
        Some((opened, projects))
    }

    /// Prunes what is no longer wanted, then has what changed written.
    fn write(&self) {
        let still = (self.wanted)().ok();
        let mut state = self.state.borrow_mut();
        if let Some((ids, keys)) = still {
            state.opened.retain(|id, _| ids.contains(id));
            state
                .projects
                .retain(|key, _| key == "local" || keys.contains(key));
        }
        let contents = state.contents();
        let text = contents.to_string();
        let writing = self.writing.borrow_mut();
        if text == state.written && !writing.failed.load(Ordering::SeqCst) {
            return;
        }
        let mut file = Map::new();
        file.insert("version".to_owned(), json!(1));
        if let Value::Object(rest) = &contents {
            file.extend(rest.clone());
        }
        state.written = text;
        { writing }.put(self.profile.clone(), Value::Object(file).to_string());
    }

    fn keep(&self, key: &str, list: &[WorkspaceProject]) {
        let next: Vec<Kept> = list.iter().take(MAX_KEPT).map(Kept::of).collect();
        {
            let mut state = self.state.borrow_mut();
            if state.projects.get(key) == Some(&next) {
                return;
            }
            state.projects.insert(key.to_owned(), next);
        }
        self.write();
    }
}

/// The cache put in its file's place whole.
fn put(profile: &Path, contents: &str) -> std::io::Result<()> {
    let mut directory = fs::DirBuilder::new();
    directory.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut directory, 0o700);
    directory.create(profile)?;
    let temporary = profile.join(format!("workspace-glances-{}.tmp", uuid::Uuid::new_v4()));
    let done = write_new(&temporary, contents.as_bytes())
        .and_then(|()| fs::rename(&temporary, profile.join(FILE)));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done
}

/// A file made new, only its owner's, its bytes on the disk before it is closed.
fn write_new(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

impl Glances for WorkspaceGlances {
    fn flush(&self) {
        self.writing.borrow_mut().done();
    }

    fn opened(&self, id: &str) {
        let at = (self.now)();
        self.state.borrow_mut().opened.insert(id.to_owned(), at);
        self.write();
        self.changed();
    }

    fn keys(&self) -> Vec<String> {
        let state = self.state.borrow();
        let mut keys: Vec<String> = state.projects.keys().cloned().collect();
        for (_, key, _) in &state.reports {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        keys
    }

    fn projects_of(&self, key: &str, live: &dyn Fn(Owner) -> bool) -> Option<WorkspaceProjects> {
        let state = self.state.borrow();
        if let Some((_, _, list)) = state
            .reports
            .iter()
            .find(|(owner, one, _)| one == key && live(*owner))
        {
            return Some(WorkspaceProjects {
                live: true,
                list: list.clone(),
            });
        }
        state.projects.get(key).map(|known| WorkspaceProjects {
            live: false,
            list: known
                .iter()
                .map(|one| WorkspaceProject {
                    id: one.id.clone(),
                    name: one.name.clone(),
                    ink: one.ink.clone(),
                    working: 0,
                    yours: 0,
                    remotes: None,
                })
                .collect(),
        })
    }

    fn opened_at(&self) -> BTreeMap<String, i64> {
        self.state.borrow().opened.clone()
    }

    fn report(&self, owner: Owner, key: &str, projects: &Value) -> Result<(), String> {
        let list = reported_projects(projects)?;
        let differs = {
            let mut state = self.state.borrow_mut();
            let at = state.reports.iter().position(|(one, _, _)| *one == owner);
            let same =
                at.is_some_and(|at| state.reports[at].1 == key && state.reports[at].2 == list);
            match at {
                Some(at) => state.reports[at] = (owner, key.to_owned(), list.clone()),
                None => state.reports.push((owner, key.to_owned(), list.clone())),
            }
            !same
        };
        self.keep(key, &list);
        if differs {
            self.changed();
        }
        Ok(())
    }

    fn drop_owner(&self, owner: Owner) {
        let dropped = {
            let mut state = self.state.borrow_mut();
            let before = state.reports.len();
            state.reports.retain(|(one, _, _)| *one != owner);
            state.reports.len() != before
        };
        if dropped {
            self.changed();
        }
    }
}
