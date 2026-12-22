//! A workspace of the store's tests: projects, their tasks' cards and threads' items, changed by the test, each change
//! on its project's log; a feed that sends what each change moved of what a watch asks, as the contract says, once the
//! test delivers it; and collections read as `GetCollections` reads them, from the same rule of where an object belongs
//! (`collections_of`). It is the contract's workspace in small, made to be read whole: `fresh` is what a read of all of
//! a collection gives now, which a test holds the store to. A thread or a project it has none of is not found, never
//! empty, as the runtime's.
//!
//! Its objects are in the workspace's shape (testing/objects.rs). A test may hold its reads back and let them go in
//! another order than they were asked (`pause_reads`, `resume_reads`), end its watches or refuse them whole, and restart
//! a log.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use futures_lite::Stream;
use futures_lite::future::{self, BoxedLocal, FutureExt};
use indexmap::IndexMap;

use super::objects::{BoardTask, board_task, listed_project, message, object, task_card};
use crate::store::Projections;
use crate::sync::{Watch, Workspace};
use crate::wire::{
    COLLECTION_PAGE, Changed, CollectionAsk, CollectionKey, CollectionPlace, CollectionRead,
    CollectionsRead, Failure, FeedObject, FeedPosition, FeedPositions, GoneObject, HeardEvent,
    ObjectsWanted, Refusal, Restart, compare_places, place_in,
};

fn hex(n: u64) -> String {
    format!("{n:032x}")
}

/// How many changes a thread catches up through before it is read anew, as the runtime's `CatchingUp`.
const CATCHING_UP: usize = 50;

/// Why a call to the fake failed: the workspace's refusal by a code, or something else that broke.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    Refused(Refusal),
    Broke(String),
}

impl Failure for Fault {
    fn refusal(&self) -> Option<Refusal> {
        match self {
            Fault::Refused(refusal) => Some(refusal.clone()),
            Fault::Broke(_) => None,
        }
    }
}

/// What a change says of itself, beyond what it moves.
#[derive(Clone, Debug, Default)]
pub struct ChangeOptions {
    /// The command that caused it, which the feed names to its client.
    pub command: Option<String>,
    /// The workspace can't tell what it moved: it sends no objects with it.
    pub unknown: bool,
}

impl ChangeOptions {
    pub fn command(command: impl Into<String>) -> ChangeOptions {
        ChangeOptions {
            command: Some(command.into()),
            unknown: false,
        }
    }

    pub fn unknown() -> ChangeOptions {
        ChangeOptions {
            command: None,
            unknown: true,
        }
    }
}

struct Task {
    project_id: String,
    thread_id: String,
    title: String,
    created_at: String,
    settled_at: Option<String>,
    scratch: bool,
    gone: bool,
    /// Each title it had, from the change that gave it.
    titles: Vec<(u64, String)>,
}

struct Item {
    thread_id: String,
    sequence: i64,
    text: String,
    withdrawn: bool,
    gone: bool,
}

struct Thread {
    project_id: String,
    version: i64,
    next: i64,
}

struct Project {
    name: String,
    coordinator_thread_id: String,
}

struct Change {
    cursor: u64,
    log: String,
    sequence: i64,
    checkpoint: String,
    aggregate_type: String,
    aggregate_id: String,
    project_id: Option<String>,
    thread_id: Option<String>,
    command: Option<String>,
    /// The objects it moved, by key.
    moves: Vec<String>,
    /// Whether the workspace can tell what it moved: where it can't, it sends none.
    unknown: bool,
}

/// How a watch ended, where it did.
enum End {
    Ended,
    Failed(Fault),
}

struct Watcher {
    wanted: ObjectsWanted,
    sent: HashMap<String, i64>,
    queue: Vec<HeardEvent>,
    end: Option<End>,
    waker: Option<Waker>,
}

impl Watcher {
    fn offer(&mut self, events: Vec<HeardEvent>) {
        if self.end.is_some() {
            return;
        }
        self.queue.extend(events);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }

    fn close(&mut self, end: End) {
        if self.end.is_some() {
            return;
        }
        self.end = Some(end);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

/// A read held back, until the test lets it go.
pub struct Gate {
    open: Rc<RefCell<(bool, Option<Waker>)>>,
}

impl Gate {
    fn open(&self) {
        let mut open = self.open.borrow_mut();
        open.0 = true;
        if let Some(waker) = open.1.take() {
            waker.wake();
        }
    }
}

struct State {
    workspace_id: String,
    cursor: u64,
    made: u64,
    logs: IndexMap<String, i64>,
    checkpoints: HashMap<String, String>,
    changes: Vec<Rc<Change>>,
    pending: Vec<Rc<Change>>,
    projects: IndexMap<String, Project>,
    tasks: IndexMap<String, Task>,
    threads: IndexMap<String, Thread>,
    items: IndexMap<String, Item>,
    at_of: HashMap<String, u64>,
    watchers: IndexMap<u64, Rc<RefCell<Watcher>>>,
    next_watcher: u64,
    asked: Vec<Vec<CollectionAsk>>,
    /// Whether reads are held back, and each held back, in the order asked.
    paused: bool,
    gates: Vec<Gate>,
    projections: Option<Projections>,
    /// Where each command's change was, by its id.
    applied: HashMap<String, u64>,
}

/// The fake workspace; clones are the same workspace.
#[derive(Clone)]
pub struct FakeWorkspace {
    state: Rc<RefCell<State>>,
}

impl Default for FakeWorkspace {
    fn default() -> Self {
        FakeWorkspace::new()
    }
}

impl State {
    fn id(&mut self, prefix: &str) -> String {
        self.made += 1;
        format!("{prefix}_{}", hex(self.made))
    }

    fn time(&self) -> String {
        // 2026-01-01T00:00:00.000Z and a second for each thing made.
        let seconds = self.made;
        let (days, rest) = (seconds / 86_400, seconds % 86_400);
        let (hours, minutes, seconds) = (rest / 3_600, rest % 3_600 / 60, rest % 60);
        assert!(days < 31, "the fake's times stay in January");
        format!(
            "2026-01-{:02}T{hours:02}:{minutes:02}:{seconds:02}.000Z",
            days + 1
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn change(
        &mut self,
        aggregate_type: &str,
        aggregate_id: &str,
        project_id: Option<&str>,
        thread_id: Option<&str>,
        moves: Vec<String>,
        options: ChangeOptions,
    ) -> Rc<Change> {
        self.cursor += 1;
        let log = project_id.map_or_else(|| self.workspace_id.clone(), str::to_owned);
        let sequence = self.logs.get(&log).copied().unwrap_or(0) + 1;
        self.logs.insert(log.clone(), sequence);
        let checkpoint = hex(self.cursor);
        self.checkpoints
            .insert(format!("{log}:{sequence}"), checkpoint.clone());
        for key in &moves {
            self.at_of.insert(key.clone(), self.cursor);
        }
        if let Some(command) = &options.command {
            self.applied.insert(command.clone(), self.cursor);
        }
        let one = Rc::new(Change {
            cursor: self.cursor,
            log,
            sequence,
            checkpoint,
            aggregate_type: aggregate_type.to_owned(),
            aggregate_id: aggregate_id.to_owned(),
            project_id: project_id.map(str::to_owned),
            thread_id: thread_id.map(str::to_owned),
            command: options.command,
            moves,
            unknown: options.unknown,
        });
        self.changes.push(one.clone());
        self.pending.push(one.clone());
        one
    }

    fn settled_total(&self, project_id: &str) -> i64 {
        self.tasks
            .values()
            .filter(|task| task.project_id == project_id && !task.gone && task.settled_at.is_some())
            .count() as i64
    }

    fn object_of(&self, key: &str) -> FeedObject {
        let (kind, of) = key.split_once(':').unwrap_or((key, ""));
        let at = self.at_of.get(key).copied().unwrap_or(0) as i64;
        let gone = || {
            FeedObject::Gone(GoneObject {
                of: kind.to_owned(),
                id: of.to_owned(),
                at,
            })
        };
        match kind {
            "card" => match self.tasks.get(of) {
                Some(task) if !task.gone => {
                    let mut said = board_task(BoardTask {
                        id: of,
                        thread_id: &task.thread_id,
                        title: &task.title,
                        created_at: &task.created_at,
                        settled_at: task.settled_at.as_deref(),
                    });
                    if task.scratch {
                        said["scratch"] = true.into();
                    }
                    object(task_card(&task.project_id, at, said, Vec::new()))
                }
                _ => gone(),
            },
            "item" => match self.items.get(of) {
                Some(item) if !item.gone => object(message(
                    of,
                    &item.thread_id,
                    item.sequence,
                    at,
                    &item.text,
                    item.withdrawn,
                )),
                _ => gone(),
            },
            _ => match self.projects.get(of) {
                Some(project) => object(listed_project(
                    of,
                    at,
                    &project.name,
                    Some(&project.coordinator_thread_id),
                    self.settled_total(of),
                )),
                None => gone(),
            },
        }
    }

    /// Every member of a collection now, in its order.
    fn fresh(&self, key: &CollectionKey) -> Vec<FeedObject> {
        let keys: Vec<String> = match key {
            CollectionKey::Items { thread_id } => self
                .items
                .iter()
                .filter(|(_, item)| item.thread_id == *thread_id)
                .map(|(id, _)| format!("item:{id}"))
                .collect(),
            CollectionKey::Projects => self
                .projects
                .keys()
                .map(|id| format!("project:{id}"))
                .collect(),
            CollectionKey::Open { project_id } | CollectionKey::Settled { project_id } => self
                .tasks
                .iter()
                .filter(|(_, task)| task.project_id == *project_id)
                .map(|(id, _)| format!("card:{id}"))
                .collect(),
        };
        let mut placed: Vec<(FeedObject, CollectionPlace)> = keys
            .iter()
            .map(|key| self.object_of(key))
            .filter_map(|one| {
                let place = match &one {
                    FeedObject::Kept(kept) => place_in(key, kept),
                    FeedObject::Gone(_) => None,
                }?;
                Some((one, place))
            })
            .collect();
        placed.sort_by(|a, b| compare_places(&a.1, &b.1));
        placed.into_iter().map(|(one, _)| one).collect()
    }

    fn positions_now(&self) -> FeedPositions {
        FeedPositions {
            workspace_id: self.workspace_id.clone(),
            logs: self
                .logs
                .iter()
                .map(|(log, sequence)| FeedPosition {
                    log: log.clone(),
                    sequence: *sequence,
                    checkpoint: self.checkpoints.get(&format!("{log}:{sequence}")).cloned(),
                })
                .collect(),
        }
    }

    /// What a watch is sent of a batch of changes: what each moved of what it asks, with the last of them that moved
    /// it.
    fn events_for(&self, batch: &[Rc<Change>], watcher: &mut Watcher) -> Vec<HeardEvent> {
        let kinds: HashSet<&str> = watcher.wanted.kinds.iter().map(String::as_str).collect();
        let followed: HashSet<&str> = watcher
            .wanted
            .threads
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let mut going: Vec<&Rc<Change>> = Vec::new();
        for one in batch {
            if one.sequence <= watcher.sent.get(&one.log).copied().unwrap_or(0) {
                continue;
            }
            watcher.sent.insert(one.log.clone(), one.sequence);
            going.push(one);
        }
        let mut sent: HashMap<u64, Vec<FeedObject>> = HashMap::new();
        let mut last_for: IndexMap<String, u64> = IndexMap::new();
        for one in &going {
            if one.unknown {
                continue;
            }
            let wanted: Vec<&String> = one
                .moves
                .iter()
                .filter(|key| {
                    let kind = key.split_once(':').map_or(key.as_str(), |(kind, _)| kind);
                    kinds.contains(kind)
                        && (kind != "item"
                            || followed.contains(
                                self.items
                                    .get(&key["item:".len()..])
                                    .map_or("", |item| item.thread_id.as_str()),
                            ))
                })
                .collect();
            if !wanted.is_empty() {
                sent.insert(one.cursor, Vec::new());
            }
            for key in wanted {
                last_for.shift_remove(key);
                last_for.insert(key.clone(), one.cursor);
            }
        }
        for (key, at) in &last_for {
            if let Some(objects) = sent.get_mut(at) {
                objects.push(self.object_of(key));
            }
        }
        going
            .into_iter()
            .map(|one| {
                HeardEvent::Changed(Changed {
                    cursor: one.cursor as i64,
                    log: one.log.clone(),
                    sequence: one.sequence,
                    checkpoint: one.checkpoint.clone(),
                    aggregate_type: one.aggregate_type.clone(),
                    aggregate_id: one.aggregate_id.clone(),
                    project_id: one.project_id.clone(),
                    thread_id: one.thread_id.clone(),
                    objects: sent.remove(&one.cursor),
                    command: one.command.clone(),
                    renamed_to: None,
                    renamed_by_agent: None,
                })
            })
            .collect()
    }

    fn page(
        &self,
        key: &CollectionKey,
        before: Option<&CollectionPlace>,
        limit: Option<i64>,
    ) -> (Vec<FeedObject>, Option<CollectionPlace>) {
        let all = self.fresh(key);
        let whole = matches!(key, CollectionKey::Open { .. } | CollectionKey::Projects);
        let list: Vec<FeedObject> = match before {
            Some(before) if !whole => all
                .into_iter()
                .filter(|one| {
                    let place = match one {
                        FeedObject::Kept(kept) => place_in(key, kept).unwrap_or_default(),
                        FeedObject::Gone(_) => Vec::new(),
                    };
                    compare_places(&place, before).is_lt()
                })
                .collect(),
            _ => all,
        };
        let size = if whole {
            list.len()
        } else {
            limit.map_or(COLLECTION_PAGE.unsaid, |limit| limit as usize)
        };
        let members: Vec<FeedObject> = list[list.len().saturating_sub(size)..].to_vec();
        let from = match members.first() {
            Some(FeedObject::Kept(first)) if list.len() > members.len() => place_in(key, first),
            _ => None,
        };
        (members, from)
    }

    fn read_one(&self, ask: &CollectionAsk) -> CollectionRead {
        let key = &ask.key;
        let found = match key {
            CollectionKey::Items { thread_id } => self.threads.contains_key(thread_id),
            CollectionKey::Projects => true,
            CollectionKey::Open { project_id } | CollectionKey::Settled { project_id } => {
                self.projects.contains_key(project_id)
            }
        };
        if !found {
            return CollectionRead::NotFound;
        }
        let thread = match key {
            CollectionKey::Items { thread_id } => self.threads.get(thread_id),
            _ => None,
        };
        let version = thread.map(|thread| thread.version);
        let log = match key {
            CollectionKey::Items { .. } => thread.map(|thread| thread.project_id.clone()),
            CollectionKey::Projects => None,
            CollectionKey::Open { project_id } | CollectionKey::Settled { project_id } => {
                Some(project_id.clone())
            }
        };
        let range = |restarted: Option<&str>| {
            let (members, from) = self.page(key, ask.before.as_ref(), ask.limit);
            CollectionRead::Range {
                members,
                from,
                version,
                log: log.clone(),
                restarted: restarted.map(str::to_owned),
            }
        };
        let Some(since) = &ask.since else {
            return range(None);
        };
        let (CollectionKey::Items { thread_id }, Some(thread)) = (key, thread) else {
            return range(Some("whole"));
        };
        if since.version != Some(thread.version) {
            return range(Some("version"));
        }
        if since.cursor > self.cursor as i64 {
            return range(Some("ahead"));
        }
        let through: Vec<&Rc<Change>> = self
            .changes
            .iter()
            .filter(|one| {
                one.cursor as i64 > since.cursor
                    && one.thread_id.as_deref() == Some(thread_id.as_str())
            })
            .collect();
        if through.len() > CATCHING_UP {
            return range(Some("far"));
        }
        let mut moved: IndexMap<String, ()> = IndexMap::new();
        for one in through {
            for moving in &one.moves {
                let in_thread = moving
                    .strip_prefix("item:")
                    .and_then(|id| self.items.get(id))
                    .is_some_and(|item| item.thread_id == *thread_id);
                if in_thread {
                    moved.insert(moving.clone(), ());
                }
            }
        }
        CollectionRead::Changes {
            members: moved.keys().map(|key| self.object_of(key)).collect(),
            version,
            log,
        }
    }

    fn thread(&mut self, project_id: &str) -> String {
        let id = self.id("thread");
        self.threads.insert(
            id.clone(),
            Thread {
                project_id: project_id.to_owned(),
                version: 1,
                next: 1,
            },
        );
        id
    }

    fn task(&mut self, task_id: &str) -> &mut Task {
        self.tasks
            .get_mut(task_id)
            .unwrap_or_else(|| panic!("No task {task_id}"))
    }

    fn card_change(&mut self, task_id: &str, options: ChangeOptions) -> u64 {
        let task = &self.tasks[task_id];
        let (project_id, thread_id) = (task.project_id.clone(), task.thread_id.clone());
        let moves = vec![format!("card:{task_id}"), format!("project:{project_id}")];
        self.change(
            "card",
            task_id,
            Some(&project_id),
            Some(&thread_id),
            moves,
            options,
        )
        .cursor
    }

    fn item_change(&mut self, aggregate_type: &str, item_id: &str, options: ChangeOptions) {
        let thread_id = self.items[item_id].thread_id.clone();
        let project_id = self
            .threads
            .get(&thread_id)
            .map(|thread| thread.project_id.clone());
        self.change(
            aggregate_type,
            item_id,
            project_id.as_deref(),
            Some(&thread_id),
            vec![format!("item:{item_id}")],
            options,
        );
    }
}

impl FakeWorkspace {
    pub fn new() -> FakeWorkspace {
        FakeWorkspace {
            state: Rc::new(RefCell::new(State {
                workspace_id: format!("home_{}", hex(1)),
                cursor: 0,
                made: 0,
                logs: IndexMap::new(),
                checkpoints: HashMap::new(),
                changes: Vec::new(),
                pending: Vec::new(),
                projects: IndexMap::new(),
                tasks: IndexMap::new(),
                threads: IndexMap::new(),
                items: IndexMap::new(),
                at_of: HashMap::new(),
                watchers: IndexMap::new(),
                next_watcher: 0,
                asked: Vec::new(),
                paused: false,
                gates: Vec::new(),
                projections: None,
                applied: HashMap::new(),
            })),
        }
    }

    pub fn workspace_id(&self) -> String {
        self.state.borrow().workspace_id.clone()
    }

    pub fn cursor(&self) -> i64 {
        self.state.borrow().cursor as i64
    }

    /// Every member of a collection now, in its order: what a read of all of it gives.
    pub fn fresh(&self, key: &CollectionKey) -> Vec<FeedObject> {
        self.state.borrow().fresh(key)
    }

    /// What each call of `GetCollections` asked, in order.
    pub fn asked(&self) -> Vec<Vec<CollectionAsk>> {
        self.state.borrow().asked.clone()
    }

    /// How many watches are open.
    pub fn watching(&self) -> usize {
        self.state.borrow().watchers.len()
    }

    /// Every watch has taken all it was sent.
    pub fn drained(&self) -> bool {
        self.state
            .borrow()
            .watchers
            .values()
            .all(|watcher| watcher.borrow().queue.is_empty())
    }

    /// The threads each watch follows.
    pub fn followed(&self) -> Vec<Vec<String>> {
        self.state
            .borrow()
            .watchers
            .values()
            .map(|watcher| watcher.borrow().wanted.threads.clone().unwrap_or_default())
            .collect()
    }

    pub fn tasks(&self) -> Vec<String> {
        self.state
            .borrow()
            .tasks
            .iter()
            .filter(|(_, task)| !task.gone)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn threads(&self) -> Vec<String> {
        self.state.borrow().threads.keys().cloned().collect()
    }

    pub fn items_of(&self, thread_id: &str) -> Vec<String> {
        self.state
            .borrow()
            .items
            .iter()
            .filter(|(_, item)| item.thread_id == thread_id && !item.gone)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn projects(&self) -> Vec<String> {
        self.state.borrow().projects.keys().cloned().collect()
    }

    pub fn thread_of(&self, task_id: &str) -> String {
        self.state.borrow_mut().task(task_id).thread_id.clone()
    }

    pub fn coordinator_of(&self, project_id: &str) -> Option<String> {
        self.state
            .borrow()
            .projects
            .get(project_id)
            .map(|project| project.coordinator_thread_id.clone())
    }

    /// Sends every change made since the last, as one batch, to every watch; how many.
    pub fn deliver(&self) -> usize {
        let mut state = self.state.borrow_mut();
        let batch = std::mem::take(&mut state.pending);
        let watchers: Vec<Rc<RefCell<Watcher>>> = state.watchers.values().cloned().collect();
        for watcher in watchers {
            let events = state.events_for(&batch, &mut watcher.borrow_mut());
            watcher.borrow_mut().offer(events);
        }
        batch.len()
    }

    /// Reads answer only once let go: as made when asked, landing behind what the feed sends meanwhile.
    pub fn pause_reads(&self) {
        self.state.borrow_mut().paused = true;
    }

    /// The reads held back answer, in the order asked.
    pub fn resume_reads(&self) {
        self.resume_reads_in(|held| held);
    }

    /// The reads held back answer in the order given (`order`, of those in the order asked).
    pub fn resume_reads_in(&self, order: impl FnOnce(Vec<Gate>) -> Vec<Gate>) {
        let held = {
            let mut state = self.state.borrow_mut();
            state.paused = false;
            std::mem::take(&mut state.gates)
        };
        for gate in order(held) {
            gate.open();
        }
    }

    /// How many reads are held back.
    pub fn reads_held(&self) -> usize {
        self.state.borrow().gates.len()
    }

    /// Every watch ends, as a connection that closed: a client watches again from where it stands.
    pub fn end_watches(&self) {
        for watcher in self.state.borrow().watchers.values() {
            watcher.borrow_mut().close(End::Ended);
        }
    }

    /// Every watch is refused whole, where it stands another database's: a client starts over.
    pub fn refuse_watches(&self) {
        let refused = Fault::Refused(Refusal::because("SnapshotRequired", "elsewhere"));
        for watcher in self.state.borrow().watchers.values() {
            watcher.borrow_mut().close(End::Failed(refused.clone()));
        }
    }

    /// Every watch is told a log can't be gone on with, and goes on from where it is now: `moved`, or `elsewhere`, every
    /// log.
    pub fn restart_log(&self, log: &str, why: &str) {
        let state = self.state.borrow();
        let position = state
            .positions_now()
            .logs
            .into_iter()
            .find(|one| one.log == log);
        let sequence = state.logs.get(log).copied().unwrap_or(0);
        for watcher in state.watchers.values() {
            let mut watcher = watcher.borrow_mut();
            watcher.sent.insert(log.to_owned(), sequence);
            watcher.offer(vec![HeardEvent::SnapshotRequired(Restart {
                log: log.to_owned(),
                why: why.to_owned(),
                position: position.clone(),
            })]);
        }
    }

    pub fn set_projections(&self, said: Projections) {
        self.state.borrow_mut().projections = Some(said);
    }

    pub fn add_project(&self, name: &str, options: ChangeOptions) -> String {
        let mut state = self.state.borrow_mut();
        state.made += 1;
        let project_id = format!("proj_{}", hex(state.made));
        state.logs.insert(project_id.clone(), 0);
        let coordinator_thread_id = state.thread(&project_id);
        state.projects.insert(
            project_id.clone(),
            Project {
                name: name.to_owned(),
                coordinator_thread_id,
            },
        );
        state.change(
            "project",
            &project_id,
            Some(&project_id),
            None,
            vec![format!("project:{project_id}")],
            options,
        );
        project_id
    }

    pub fn rename_project(&self, project_id: &str, name: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        if let Some(project) = state.projects.get_mut(project_id) {
            project.name = name.to_owned();
        }
        state.change(
            "project",
            project_id,
            Some(project_id),
            None,
            vec![format!("project:{project_id}")],
            options,
        );
    }

    pub fn add_task(&self, project_id: &str, title: &str, options: ChangeOptions) -> String {
        let mut state = self.state.borrow_mut();
        let id = state.id("task");
        let thread_id = state.thread(project_id);
        let created_at = state.time();
        state.tasks.insert(
            id.clone(),
            Task {
                project_id: project_id.to_owned(),
                thread_id,
                title: title.to_owned(),
                created_at,
                settled_at: None,
                scratch: false,
                gone: false,
                titles: Vec::new(),
            },
        );
        let cursor = state.card_change(&id, options);
        state.task(&id).titles.push((cursor, title.to_owned()));
        id
    }

    pub fn rename(&self, task_id: &str, title: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        state.task(task_id).title = title.to_owned();
        let cursor = state.card_change(task_id, options);
        state.task(task_id).titles.push((cursor, title.to_owned()));
    }

    /// Where a command's change was; none for one the workspace never had.
    pub fn applied_at(&self, command_id: &str) -> Option<u64> {
        self.state.borrow().applied.get(command_id).copied()
    }

    /// The titles a task had from a change on: as it stood there, and each it had since.
    pub fn titles_since(&self, task_id: &str, at: u64) -> Vec<String> {
        let mut state = self.state.borrow_mut();
        let titles = &state.task(task_id).titles;
        let first = titles
            .iter()
            .rposition(|(cursor, _)| *cursor <= at)
            .unwrap_or(0);
        titles[first..]
            .iter()
            .map(|(_, title)| title.clone())
            .collect()
    }

    /// Puts a task on Scratch, as a chat, or takes it off, as work.
    pub fn set_scratch(&self, task_id: &str, scratch: bool, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        state.task(task_id).scratch = scratch;
        state.card_change(task_id, options);
    }

    pub fn settle(&self, task_id: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        let time = state.time();
        state.task(task_id).settled_at = Some(time);
        state.made += 1;
        state.card_change(task_id, options);
    }

    pub fn reopen(&self, task_id: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        state.task(task_id).settled_at = None;
        state.card_change(task_id, options);
    }

    pub fn remove(&self, task_id: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        state.task(task_id).gone = true;
        state.card_change(task_id, options);
    }

    pub fn say(&self, thread_id: &str, text: &str, options: ChangeOptions) -> String {
        let mut state = self.state.borrow_mut();
        assert!(
            state.threads.contains_key(thread_id),
            "No thread {thread_id}"
        );
        let id = state.id("item");
        let thread = state.threads.get_mut(thread_id).expect("a thread");
        let sequence = thread.next;
        thread.next += 1;
        let project_id = thread.project_id.clone();
        state.items.insert(
            id.clone(),
            Item {
                thread_id: thread_id.to_owned(),
                sequence,
                text: text.to_owned(),
                withdrawn: false,
                gone: false,
            },
        );
        state.change(
            "user_input",
            &id,
            Some(&project_id),
            Some(thread_id),
            vec![format!("item:{id}")],
            options,
        );
        id
    }

    pub fn edit(&self, item_id: &str, text: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        let Some(item) = state.items.get_mut(item_id) else {
            return;
        };
        item.text = text.to_owned();
        state.item_change("user_input", item_id, options);
    }

    pub fn withdraw(&self, item_id: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        let Some(item) = state.items.get_mut(item_id) else {
            return;
        };
        item.withdrawn = true;
        state.item_change("user_input", item_id, options);
    }

    pub fn hide(&self, item_id: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        let Some(item) = state.items.get_mut(item_id) else {
            return;
        };
        item.gone = true;
        state.item_change("thread_item", item_id, options);
    }

    /// The conversation rewritten, as an undo: its newest item goes and its version moves, which no object says.
    pub fn rewrite(&self, thread_id: &str, options: ChangeOptions) {
        let mut state = self.state.borrow_mut();
        let Some(thread) = state.threads.get_mut(thread_id) else {
            return;
        };
        thread.version += 1;
        let project_id = thread.project_id.clone();
        let last = state
            .items
            .iter_mut()
            .rfind(|(_, item)| item.thread_id == thread_id && !item.gone)
            .map(|(id, item)| {
                item.gone = true;
                id.clone()
            });
        let moves = last
            .map(|id| vec![format!("item:{id}")])
            .unwrap_or_default();
        state.change(
            "thread",
            thread_id,
            Some(&project_id),
            Some(thread_id),
            moves,
            options,
        );
    }

    /// A change to a thread that moves none of its items, as its agent starting a turn.
    pub fn touch(&self, thread_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(thread) = state.threads.get(thread_id) else {
            return;
        };
        let project_id = thread.project_id.clone();
        let session = state.id("session");
        state.change(
            "provider_session",
            &session,
            Some(&project_id),
            Some(thread_id),
            Vec::new(),
            ChangeOptions::default(),
        );
    }
}

/// The feed as one watch hears it; dropped, it is a watch no more.
struct FakeWatch {
    id: u64,
    watcher: Rc<RefCell<Watcher>>,
    state: Weak<RefCell<State>>,
}

impl Stream for FakeWatch {
    type Item = Result<Vec<HeardEvent>, Fault>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut watcher = self.watcher.borrow_mut();
        if !watcher.queue.is_empty() {
            return Poll::Ready(Some(Ok(std::mem::take(&mut watcher.queue))));
        }
        match watcher.end.take() {
            Some(End::Failed(fault)) => {
                watcher.end = Some(End::Ended);
                Poll::Ready(Some(Err(fault)))
            }
            Some(End::Ended) => {
                watcher.end = Some(End::Ended);
                Poll::Ready(None)
            }
            None => {
                watcher.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl Drop for FakeWatch {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade()
            && let Ok(mut state) = state.try_borrow_mut()
        {
            state.watchers.shift_remove(&self.id);
        }
    }
}

impl Workspace for FakeWorkspace {
    type Error = Fault;

    fn get_collections(
        &self,
        asks: Vec<CollectionAsk>,
    ) -> BoxedLocal<Result<CollectionsRead, Fault>> {
        let mut state = self.state.borrow_mut();
        let answer = CollectionsRead {
            cursor: state.cursor as i64,
            positions: state.positions_now(),
            collections: asks.iter().map(|ask| state.read_one(ask)).collect(),
        };
        state.asked.push(asks);
        if !state.paused {
            return future::ready(Ok(answer)).boxed_local();
        }
        let open = Rc::new(RefCell::new((false, None::<Waker>)));
        state.gates.push(Gate { open: open.clone() });
        async move {
            std::future::poll_fn(|cx| {
                let mut open = open.borrow_mut();
                if open.0 {
                    Poll::Ready(())
                } else {
                    open.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            Ok(answer)
        }
        .boxed_local()
    }

    fn watch_from(&self, positions: FeedPositions, wanted: ObjectsWanted) -> Watch<Fault> {
        let mut state = self.state.borrow_mut();
        let mut watcher = Watcher {
            wanted,
            sent: HashMap::new(),
            queue: Vec::new(),
            end: None,
            waker: None,
        };
        let mut first = Vec::new();
        for (log, sequence) in &state.logs {
            if let Some(at) = positions.logs.iter().find(|one| one.log == *log) {
                watcher.sent.insert(log.clone(), at.sequence);
            } else if *sequence > 0 {
                let position = state
                    .positions_now()
                    .logs
                    .into_iter()
                    .find(|one| one.log == *log);
                first.push(HeardEvent::SnapshotRequired(Restart {
                    log: log.clone(),
                    why: "unheld".into(),
                    position,
                }));
                watcher.sent.insert(log.clone(), *sequence);
            }
        }
        let changes = state.changes.clone();
        first.extend(state.events_for(&changes, &mut watcher));
        watcher.queue = first;
        state.next_watcher += 1;
        let id = state.next_watcher;
        let watcher = Rc::new(RefCell::new(watcher));
        state.watchers.insert(id, watcher.clone());
        Box::pin(FakeWatch {
            id,
            watcher,
            state: Rc::downgrade(&self.state),
        })
    }

    fn projections(&self) -> BoxedLocal<Result<Option<Projections>, Fault>> {
        future::ready(Ok(self.state.borrow().projections.clone())).boxed_local()
    }
}
