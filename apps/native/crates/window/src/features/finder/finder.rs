//! The finder's view model (the renderer's `features/finder/FinderView.tsx` and `OneBox.tsx`, and what `useRanked.ts`
//! keeps): the search palette, the one box of ⌘K. One field finds every kind and does every action: the best match on
//! top, then the rest grouped by kind, every row acting (Enter does the obvious thing, → lists the rest). A first
//! character narrows it to one kind (> # / " !), as typed scopes, and Tab asks the coordinator. With nothing typed: this
//! task's actions, what needs you, what was opened lately, the actions with their keys, and the kinds to narrow to.
//!
//! What it keeps is what the person typed, the scope, whether they ask, the row's actions they are in, and which row the
//! keys are on; what it reads is the catalog's pages for the words (`keys::search_documents`, and an older workspace's
//! whole catalog, `search_documents_legacy`), the projects, the current thread, the thread whose actions are drilled and
//! its files. From them it makes the entries ([`entries_for`], [`with_task_actions`]), ranks them for the words, and lists
//! what it ranked.
//!
//! **Ranking** is a task spawned on the model's scope, one query at a time, the latest winning ([`ranked`]), and done off
//! the thread that answers the person, as the renderer's worker does it ([`worker`](super::worker)). The last results stay while the next are ranked, but not the empty
//! box's, and `pending` says the shown results are not yet for what is asked, so Enter, or →, waits for them.
//!
//! **What Enter opens** is plain data ([`Opens`]): where the window goes, or what it does of its own (copy, open a file in
//! an editor, a new project). The model makes the runtime's own calls itself (Allow, Merge, Stop, Resume), and a failure of
//! one is its [`notice`](FinderModel::notice), kept after the box closes, with its retry. The window takes what was opened
//! with [`take_opens`](FinderModel::take_opens), each time it hears the model changed.
//!
//! The model is kept by the window for as long as it lives; [`reopen`](FinderModel::reopen) starts a fresh query, and
//! while it is closed it reads and ranks nothing. A change to the workspace that moves what it finds is told with
//! [`moved`](FinderModel::moved) (the project, task, thread item, user input, project note, external link, run and card
//! aggregates, and a snapshot being required), and the catalog is read again a second after the first, not on every one.
//!
//! The renderer's motion (`morph.ts`) is the view's, and left out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::reads::{Again, Heard, Watch};
use althar_client::{HERE, Workspace, command_id};
use althar_contract::{
    AnswerPayload, AnswerPayloadDecision, FinderQuery, FinderQueryKind, GetSearchFilesSuccess,
    Lane, MergePayload, ProjectList, ResumeTaskPayload, SearchDocument, SearchDocuments,
    StopTaskPayload, ThreadSnapshot, calls,
};
use althar_words::words;
use serde_json::{Map, Value, json};

use super::catalog::{Catalog, answered, catalog_of_older, first_query};
use super::entries::{Borrowed, Room, entries_for, with_task_actions};
use super::matching::{Part, fold, words_of};
use super::model::{
    Act, Ask, Command, Context, ContextProject, Entry, Go, IconName, Kind, Scope as EntryScope,
    Stand, Use, actions_here, asks_something, kind_named, needs_you, question_words, recent,
    title_parts,
};
use super::ranked::{Answer, Given, Requested, key_of, pending, query_of, shown};
use super::worker::{Job, Ranker};
use crate::model::{Scope, Task};
use crate::navigation::{At, Place, ProjectSearch};
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::state::Saved;

/// Where the person's uses of what the box opened are kept.
const USES: &str = "althar.search.uses";

/// How many uses are kept, the latest.
const KEPT_USES: usize = 200;

/// How long after a change that moves what is found the catalog is read again, in milliseconds.
const MOVED_AFTER: u64 = 1000;

/// What a first character narrows to, as typed scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Narrow {
    Numbers,
    Files,
    Said,
    Notes,
    Actions,
}

impl Narrow {
    const ALL: [Narrow; 5] = [
        Narrow::Numbers,
        Narrow::Files,
        Narrow::Said,
        Narrow::Notes,
        Narrow::Actions,
    ];

    /// The id its rows are keyed by.
    pub fn id(self) -> &'static str {
        match self {
            Narrow::Numbers => "numbers",
            Narrow::Files => "files",
            Narrow::Said => "said",
            Narrow::Notes => "notes",
            Narrow::Actions => "actions",
        }
    }

    pub fn prefix(self) -> char {
        match self {
            Narrow::Numbers => '#',
            Narrow::Files => '/',
            Narrow::Said => '"',
            Narrow::Notes => '!',
            Narrow::Actions => '>',
        }
    }

    pub fn name(self) -> &'static str {
        let scopes = &words().app.projects.one_box.scopes;
        match self {
            Narrow::Numbers => scopes.numbers.name,
            Narrow::Files => scopes.files.name,
            Narrow::Said => scopes.said.name,
            Narrow::Notes => scopes.notes.name,
            Narrow::Actions => scopes.actions.name,
        }
    }

    /// The field's words while narrowed to it.
    pub fn search(self) -> &'static str {
        let scopes = &words().app.projects.one_box.scopes;
        match self {
            Narrow::Numbers => scopes.numbers.search,
            Narrow::Files => scopes.files.search,
            Narrow::Said => scopes.said.search,
            Narrow::Notes => scopes.notes.search,
            Narrow::Actions => scopes.actions.search,
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Narrow::Numbers => IconName::Pr,
            Narrow::Files => IconName::File,
            Narrow::Said => IconName::Comment,
            Narrow::Notes => IconName::Quote,
            Narrow::Actions => IconName::Play,
        }
    }

    fn kinds(self) -> Vec<Kind> {
        match self {
            Narrow::Numbers => vec![Kind::Pull, Kind::Issue],
            Narrow::Files => vec![Kind::File],
            Narrow::Said => vec![Kind::Said],
            Narrow::Notes => vec![Kind::Note],
            Narrow::Actions => vec![Kind::Action, Kind::Place],
        }
    }

    fn inside(self) -> f64 {
        match self {
            Narrow::Numbers => 0.3,
            Narrow::Files | Narrow::Actions => 0.0,
            Narrow::Said | Narrow::Notes => 1.0,
        }
    }

    fn fuzzy(self) -> bool {
        !matches!(self, Narrow::Said | Narrow::Notes)
    }

    fn of_prefix(first: char) -> Option<Narrow> {
        Narrow::ALL.into_iter().find(|one| one.prefix() == first)
    }
}

/// The kinds of a question's passages.
const QUESTION_KINDS: [Kind; 5] = [Kind::Said, Kind::Note, Kind::Issue, Kind::Pull, Kind::Task];

/// The kinds a workspace is asked for: those that are documents.
fn document_kind(kind: Kind) -> Option<FinderQueryKind> {
    match kind {
        Kind::Task => Some(FinderQueryKind::Task),
        Kind::Pull => Some(FinderQueryKind::Pull),
        Kind::Issue => Some(FinderQueryKind::Issue),
        Kind::Said => Some(FinderQueryKind::Said),
        Kind::Note => Some(FinderQueryKind::Note),
        Kind::Conversation => Some(FinderQueryKind::Conversation),
        _ => None,
    }
}

/// The order of the kinds, for groups whose best matches tie.
const ORDER: [Kind; 9] = [
    Kind::Task,
    Kind::Pull,
    Kind::Issue,
    Kind::Said,
    Kind::Note,
    Kind::Place,
    Kind::Action,
    Kind::Conversation,
    Kind::File,
];

/// How many of each kind show.
fn few(kind: Kind) -> usize {
    match kind {
        Kind::Task => 4,
        Kind::Said | Kind::File => 3,
        _ => 3,
    }
}

/// Where a chosen thing goes in the window, once the box closes with it (`perform`).
#[derive(Clone, Debug, PartialEq)]
pub enum Opens {
    Home,
    /// A task, by its thread; `reveal` is the item of it to show (`revealSearch`).
    Task {
        thread_id: String,
        reveal: Option<String>,
    },
    /// A project, in a room and a section where its address names them (the window checks them: `Room`, the
    /// project's sections); `reveal` is the thread and its item to show.
    Project {
        project_id: String,
        room: Option<String>,
        section: Option<String>,
        reveal: Option<(String, String)>,
    },
    /// A settings section, as the address names it; the window falls back on Agents where it isn't one.
    Settings {
        section: String,
    },
    /// An address to open in the browser: only where it is http or https.
    External {
        url: String,
    },
    Copy {
        text: String,
    },
    /// A file of a thread's folder, in the person's editor; where it can't be opened the window says so
    /// ([`FinderModel::fail`]).
    File {
        thread_id: String,
        path: String,
    },
    /// New project: in a window of another computer's workspace, the workspaces to choose from.
    NewProject {
        remote: bool,
    },
    Usage,
    Dictate,
    /// Choosing where something goes: a task, by its thread.
    PlaceTask {
        thread_id: String,
    },
    /// Choosing where something goes: a project's coordinator.
    PlaceCoordinator {
        project_id: String,
    },
}

impl Opens {
    /// The page it opens, on this computer's workspace, where it is one.
    pub fn place(&self) -> Option<Place> {
        match self {
            Opens::Home => Some(Place::home()),
            Opens::Task { thread_id, .. } | Opens::PlaceTask { thread_id } => {
                Some(Place::thread(thread_id))
            }
            Opens::Project {
                project_id,
                room,
                section,
                ..
            } => Some(Place::on(
                HERE,
                At::Project {
                    project_id: project_id.clone(),
                    search: ProjectSearch {
                        room: room.clone(),
                        section: section.clone(),
                        automation: None,
                    },
                },
            )),
            Opens::PlaceCoordinator { project_id } => Some(Place::project(project_id)),
            _ => None,
        }
    }

    /// The item to show there, in its thread.
    pub fn reveals(&self) -> Option<(&str, &str)> {
        match self {
            Opens::Task { thread_id, reveal } => Some((thread_id, reveal.as_deref()?)),
            Opens::Project { reveal, .. } => reveal
                .as_ref()
                .map(|(thread, item)| (thread.as_str(), item.as_str())),
            _ => None,
        }
    }
}

/// Where the person is as the box opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FinderFrom {
    /// The project whose tab has the window.
    pub project_id: Option<String>,
    /// The task on screen, by its thread.
    pub thread: Option<String>,
}

/// Where the person is, and what this window can do, as the box is first opened.
#[derive(Clone)]
pub struct FinderOpen {
    pub from: FinderFrom,
    /// Choosing where something goes (a project, or a task, an aside among them) rather than where the person does.
    pub placing: bool,
    /// The window is on another computer's workspace.
    pub remote: bool,
    /// Dictate is there where this window can dictate.
    pub dictation: bool,
    /// What the entries take from the settings and the system: the settings' sections and the keys.
    pub borrowed: Borrowed,
    /// The clock the entries say how long ago by, in milliseconds since the epoch.
    pub now: Rc<dyn Fn() -> f64>,
    /// Where it ranks.
    pub ranker: Ranker,
    pub drafts: Drafts,
}

/// What the box says of how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    /// It can be tried again.
    pub retry: bool,
}

/// The kind of mark on a word of a row's title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Plain(String),
    /// What matched, darker.
    Hit(String),
    /// What the person typed, quoted in a sentence.
    Quoted(String),
}

/// How a fact after a title is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactStyle {
    Plain,
    Who,
    Project,
    Mono,
    Num,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub text: String,
    pub style: FactStyle,
}

/// What stands at a row's end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// A key, drawn as the kit's `Kbd`.
    Key(String),
    /// → : it has more to do.
    More,
}

/// One selectable row.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    /// What it is called to a screen reader: its title, facts, project and where it stands.
    pub label: String,
    pub icon: IconName,
    pub title: Vec<Piece>,
    pub facts: Vec<Fact>,
    pub stand: Option<Stand>,
    pub end: Vec<End>,
    /// What matched inside it, a few words either side.
    pub passage: Option<Vec<Part>>,
    pub danger: bool,
    /// The best match.
    pub top: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub key: String,
    pub label: Option<String>,
    pub rows: Vec<Row>,
}

/// What a chip in the field says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub icon: IconName,
    pub text: String,
    /// The question's chip, not a scope's or a row's.
    pub asking: bool,
    pub from: ChipFrom,
}

/// Where a chip's words were before it: what it is seen coming from, and goes back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChipFrom {
    /// Nowhere: a character typed.
    Typed,
    /// The hint of Tab.
    Hint,
    /// A row, by its key.
    Row(String),
}

/// What was opened as the box closed: its page names it as the row did, so its words are carried there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Went {
    /// The row chosen; none for one of the actions of the row in the chip.
    pub row: Option<String>,
    /// What the page calls it.
    pub title: String,
}

/// What the box shows: plain data, made again for each change.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub label: &'static str,
    pub results_label: &'static str,
    /// What the field holds: the words, or, over a row's actions, the filter of them.
    pub field: String,
    pub placeholder: String,
    pub chip: Option<Chip>,
    /// The hint of Tab, with the key.
    pub hint: Option<(String, String)>,
    pub status: Option<Status>,
    /// The ranking could not start.
    pub ranking_failed: bool,
    /// Said while a question has no words yet.
    pub quiet: Option<&'static str>,
    pub sections: Vec<Section>,
    /// The row the keys are on, among all the rows in order.
    pub selected: Option<usize>,
    pub acting: bool,
    pub closed: bool,
    /// Closed onto a page that names what was chosen.
    pub went: Option<Went>,
    pub notice: Option<String>,
}

/// What a result is found as, kept from the ranking.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub entry: Entry,
    pub score: f64,
    pub ranges: Vec<(usize, usize)>,
    pub passage: Option<Vec<Part>>,
    pub exact: bool,
}

/// What was chosen, to run again where it fails.
#[derive(Clone)]
pub struct Chosen {
    go: Go,
    entry: Option<String>,
}

/// What a failed action says, and what to run again.
struct Notice {
    message: String,
    retry: Chosen,
}

/// What a row does when it is chosen.
#[derive(Clone)]
enum Run {
    /// An entry's own: opens, or does.
    Entry(Entry),
    /// Asks the coordinator, or starts a task with the words.
    Ask {
        project: String,
        text: String,
        start: bool,
    },
    Only(Narrow),
    /// One of the chosen row's actions.
    Act {
        go: Go,
        entry: Entry,
    },
}

#[derive(Clone)]
struct Item {
    key: String,
    run: Run,
}

struct Acting {
    entry: Entry,
}

/// Where the keys are on the list: by the row's key, kept for as long as the list's reset says it is the same list.
struct Selection {
    reset: String,
    key: Option<String>,
}

struct Core {
    closed: bool,
    went: Option<Went>,
    typed: String,
    narrowed: Option<(Narrow, Option<String>)>,
    asking: bool,
    acting: Option<Acting>,
    filter: String,
    selection: Selection,
    /// The row to go back to once the results it is in are there.
    prefer: Option<String>,
    enter_when_ready: bool,
    drill_when_ready: bool,
    search: FinderQuery,
    catalog: Option<Watch<SearchDocuments>>,
    /// The documents last read, which stand while those for the next words are: the new words are found among them at
    /// once, and the list isn't empty between one letter and the next.
    held: Option<Rc<SearchDocuments>>,
    legacy: Option<Watch<Vec<SearchDocument>>>,
    older: bool,
    drilled: Option<String>,
    drilled_watch: Option<Watch<ThreadSnapshot>>,
    files_thread: Option<String>,
    files: Option<Watch<GetSearchFilesSuccess>>,
    /// What the entries were last made of, by the reads' own pointers.
    made_of: Vec<usize>,
    context: Context,
    given: Given,
    requested: Requested,
    answer: Option<Answer<Hit>>,
    rank: Option<Task>,
    ranking_failed: bool,
    /// The thread of the task chosen, for the window to read ahead.
    chosen_task: Option<String>,
    notice: Option<Notice>,
    last: Option<Chosen>,
    opens: Vec<Opens>,
    poll: Option<Task>,
    moved: Option<Task>,
}

struct Inner {
    workspace: Rc<Workspace>,
    scope: Scope,
    saved: Saved,
    open: FinderOpen,
    /// Where the person was as it was last opened, and what follows from it.
    from: RefCell<From>,
    projects: Watch<ProjectList>,
    core: RefCell<Core>,
    /// Hears the workspace's changes while the box is there.
    hears: Cell<u64>,
}

/// What it finds by: a change to one of these moves what is found, as a log read again may.
const FOUND_BY: [&str; 8] = [
    "project",
    "task",
    "thread_item",
    "user_input",
    "project_note",
    "external_link",
    "run",
    "card",
];

impl Drop for Inner {
    fn drop(&mut self) {
        self.workspace.feed().unlisten(self.hears.get());
    }
}

/// Where the person was as the box was last opened.
struct From {
    project_id: Option<String>,
    thread: Option<String>,
    /// What was chosen before, read as it opened.
    usage: HashMap<String, Use>,
    /// The task on screen, read whole.
    current: Option<Watch<ThreadSnapshot>>,
}

impl From {
    fn new(at: FinderFrom, workspace: &Workspace, saved: &Saved, scope: &Scope) -> From {
        From {
            current: at.thread.as_ref().map(|thread| {
                workspace
                    .reads()
                    .watch(&keys::thread(thread), true, told(scope))
            }),
            usage: read_uses(saved),
            project_id: at.project_id,
            thread: at.thread,
        }
    }
}

/// The finder.
pub struct FinderModel {
    inner: Rc<Inner>,
}

/// What the person's uses were, as the window kept them: only what reads (a number above none, a time).
fn read_uses(saved: &Saved) -> HashMap<String, Use> {
    let Some(Value::Object(kept)) = saved.get_json::<Value>(USES) else {
        return HashMap::new();
    };
    kept.into_iter()
        .filter_map(|(id, one)| {
            let n = one
                .get("n")?
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0)?;
            let at = one.get("at")?.as_f64().filter(|at| at.is_finite())?;
            Some((id, Use { at, n }))
        })
        .collect()
}

/// A string cut to so many UTF-16 units.
fn cut(text: &str, units: usize) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&all[..all.len().min(units)])
}

fn told(scope: &Scope) -> impl Fn() + 'static {
    let scope = scope.clone();
    move || scope.changed()
}

/// A task's `place` as the document it stands for, where the catalog doesn't hold it yet.
fn projected(
    documents: &[SearchDocument],
    current: Option<&ThreadSnapshot>,
) -> Vec<SearchDocument> {
    let mut all = documents.to_vec();
    let Some(current) = current else {
        return all;
    };
    let task = &current.task;
    let id = format!("task:{}", task.id);
    if all.iter().any(|one| one.id == id) {
        return all;
    }
    let body = task
        .request
        .clone()
        .unwrap_or_else(|| task.description.clone());
    let state = task
        .phase
        .map_or_else(|| task.state.clone(), |phase| phase.as_str().to_owned());
    let mut one = SearchDocument {
        id,
        kind: FinderQueryKind::Task,
        project_id: current.project.id.clone(),
        thread_id: Some(current.thread_id.clone()),
        task_id: Some(task.id.clone()),
        item_id: None,
        title: task.title.clone(),
        body,
        r#ref: task.slug.clone(),
        url: None,
        changed_at: "1970-01-01T00:00:00.000Z".to_owned(),
        state,
        extra: Map::new(),
    };
    one.extra.clear();
    all.push(one);
    all
}

/// Whether an action goes in a window on another computer's workspace: as that workspace says it takes the call.
fn remote_action(go: &Go, takes: &dyn Fn(&str) -> bool) -> bool {
    match go {
        Go::Allow { .. } => takes("Answer"),
        Go::Merge { .. } => takes("Merge"),
        // Opened in an editor here, where the workspace says the file is.
        Go::File { .. } => takes("PlaceOfCode"),
        _ => true,
    }
}

pub(super) fn hit_of(found: super::model::Found<'_>) -> Hit {
    Hit {
        entry: found.entry.clone(),
        score: found.score,
        ranges: found.ranges,
        passage: found.passage,
        exact: found.exact,
    }
}

impl Hit {
    fn title_parts(&self) -> Vec<Part> {
        title_parts(&super::model::Found {
            entry: &self.entry,
            score: self.score,
            ranges: self.ranges.clone(),
            passage: self.passage.clone(),
            exact: self.exact,
        })
    }
}

/// The key that chooses a row, as it is drawn.
fn enter_key() -> String {
    if cfg!(target_os = "macos") {
        "↵".to_owned()
    } else {
        words().app.projects.finder_parts.enter_key.to_owned()
    }
}

impl FinderModel {
    /// The box, open, over the window of `workspace`, where `open` says the person is. The catalog is read as it opens,
    /// for what is typed: nothing, at first.
    pub fn new(
        workspace: Rc<Workspace>,
        saved: &Saved,
        open: FinderOpen,
        scope: &Scope,
    ) -> FinderModel {
        let reads = workspace.reads();
        let from = From::new(open.from.clone(), &workspace, saved, scope);
        let core = Core {
            closed: false,
            went: None,
            typed: String::new(),
            narrowed: None,
            asking: false,
            acting: None,
            filter: String::new(),
            selection: Selection {
                reset: String::new(),
                key: None,
            },
            prefer: None,
            enter_when_ready: false,
            drill_when_ready: false,
            search: FinderQuery {
                text: String::new(),
                ..Default::default()
            },
            catalog: None,
            held: None,
            legacy: None,
            older: false,
            drilled: from.thread.clone(),
            drilled_watch: None,
            files_thread: None,
            files: None,
            made_of: Vec::new(),
            context: Context::default(),
            given: Given::default(),
            requested: Requested::default(),
            answer: None,
            rank: None,
            ranking_failed: false,
            chosen_task: None,
            notice: None,
            last: None,
            opens: Vec::new(),
            poll: None,
            moved: None,
        };
        let inner = Rc::new(Inner {
            projects: reads.watch(&keys::projects(), true, told(scope)),
            workspace: workspace.clone(),
            scope: scope.clone(),
            saved: saved.clone(),
            open,
            from: RefCell::new(from),
            core: RefCell::new(core),
            hears: Cell::new(0),
        });
        {
            let mut core = inner.core.borrow_mut();
            inner.watch_catalog(&mut core, true);
        }
        let heard = Rc::downgrade(&inner);
        inner.hears.set(workspace.feed().listen(move |event| {
            let moves = match event {
                Heard::SnapshotRequired { .. } => true,
                Heard::Changed { touching, .. } => {
                    FOUND_BY.contains(&touching.aggregate_type.as_str())
                }
                _ => false,
            };
            if moves && let Some(inner) = heard.upgrade() {
                FinderModel { inner }.moved();
            }
        }));
        let model = FinderModel { inner };
        model.refresh();
        model
    }

    /// Follows what was read and what was typed, as either moves: the catalog for the words, the entries they make,
    /// and their ranking. Cheap where nothing moved; every accessor does it first.
    pub fn refresh(&self) {
        self.inner.refresh();
    }

    /// Whether the box is closed.
    pub fn closed(&self) -> bool {
        self.inner.core.borrow().closed
    }

    /// The thread of the task the keys or the pointer are on, while it is open: the window reads it ahead once it stays.
    pub fn chosen_task(&self) -> Option<String> {
        let core = self.inner.core.borrow();
        (core.chosen_task.clone()).filter(|_| !core.closed)
    }

    /// Opens it again where the person is now, from nothing typed; a failed action's notice stays.
    pub fn reopen(&self, at: FinderFrom) {
        {
            let inner = &self.inner;
            let from = From::new(at, &inner.workspace, &inner.saved, &inner.scope);
            let drilled = from.thread.clone();
            inner.from.replace(from);
            let mut core = self.inner.core.borrow_mut();
            core.closed = false;
            core.went = None;
            core.typed.clear();
            core.narrowed = None;
            core.asking = false;
            core.acting = None;
            core.filter.clear();
            core.enter_when_ready = false;
            core.drill_when_ready = false;
            core.drilled = drilled;
            // What the entries are made of is another place's now, whatever was read.
            core.made_of.clear();
            core.held = None;
            core.selection = Selection {
                reset: String::new(),
                key: None,
            };
            core.search = FinderQuery {
                text: String::new(),
                ..Default::default()
            };
            self.inner.watch_catalog(&mut core, true);
        }
        self.inner.refresh();
        self.inner.scope.changed();
    }

    /// Closes it, without anything chosen.
    pub fn close(&self) {
        self.inner.close();
    }

    /// What was opened since it was last asked: where the window goes, or what it does.
    pub fn take_opens(&self) -> Vec<Opens> {
        std::mem::take(&mut self.inner.core.borrow_mut().opens)
    }

    /// Why a chosen action failed, where it did, with a way to try again and dismiss it.
    pub fn notice(&self) -> Option<String> {
        self.inner
            .core
            .borrow()
            .notice
            .as_ref()
            .map(|notice| notice.message.clone())
    }

    /// What was chosen last, for [`fail`](FinderModel::fail) to say it is what failed.
    pub fn chosen(&self) -> Option<Chosen> {
        self.inner.core.borrow().last.clone()
    }

    /// Says what was chosen failed, as the window found when it did it (a file that wouldn't open).
    pub fn fail(&self, chosen: Option<Chosen>, message: &str) {
        self.inner.fail_now(chosen, message.to_owned());
    }

    /// Tries a failed action again: the notice goes, and the action is run as it was chosen.
    pub fn retry_notice(&self) {
        let notice = self.inner.core.borrow_mut().notice.take();
        if let Some(notice) = notice {
            let entry = notice.retry.entry.clone();
            self.inner.run(notice.retry.go, entry);
        }
        self.inner.scope.changed();
    }

    /// Lets a failed action's notice go.
    pub fn dismiss_notice(&self) {
        self.inner.core.borrow_mut().notice = None;
        self.inner.scope.changed();
    }

    /// The words, as they are changed in the field: over a row's actions, their filter. A first character that narrows
    /// is taken as the chip.
    pub fn type_text(&self, value: &str) {
        {
            let mut core = self.inner.core.borrow_mut();
            core.enter_when_ready = false;
            if core.acting.is_some() {
                core.filter = value.to_owned();
            } else if !take(&mut core, value) {
                // Typed fast, the field still holds the character its chip took until it is drawn again: it says the
                // same words, narrowed already.
                let taken = core.narrowed.as_ref().map(|(narrow, _)| narrow.prefix());
                let words = taken.and_then(|prefix| value.strip_prefix(prefix));
                core.typed = words.map_or(value, str::trim_start).to_owned();
            }
        }
        self.inner.refresh();
        self.inner.scope.changed();
    }

    /// The arrows, and PageUp and PageDown: the keys move along the rows by this many.
    pub fn move_by(&self, delta: i32) {
        self.inner.refresh();
        self.inner
            .move_selection(|at, _| at as i64 + i64::from(delta));
    }

    /// Home: the first row.
    pub fn first(&self) {
        self.inner.refresh();
        self.inner.move_selection(|_, _| 0);
    }

    /// End: the last row.
    pub fn last(&self) {
        self.inner.refresh();
        self.inner.move_selection(|_, len| len as i64 - 1);
    }

    /// The pointer moved over a row (one at rest under a list that redraws doesn't count: the view tells only a pointer
    /// that moved).
    pub fn hover(&self, index: usize) {
        self.inner.refresh();
        let items = self.inner.items();
        if let Some(item) = items.get(index) {
            let mut core = self.inner.core.borrow_mut();
            let reset = core.selection.reset.clone();
            core.selection = Selection {
                reset,
                key: Some(item.key.clone()),
            };
            drop(core);
            self.inner.scope.changed();
        }
    }

    /// Enter: the row the keys are on. While its words are still being ranked it waits for them.
    pub fn enter(&self) {
        self.inner.refresh();
        let waits = {
            let mut core = self.inner.core.borrow_mut();
            let waits = core.acting.is_none()
                && self.inner.is_pending(&core)
                && (!core.typed.trim().is_empty() || core.narrowed.is_some());
            if waits {
                core.enter_when_ready = true;
            }
            waits
        };
        if !waits {
            self.inner.run_selected();
        }
        self.inner.scope.changed();
    }

    /// A row pressed, by its key: what is found may have moved it since it was drawn, and one gone since does nothing.
    pub fn pick(&self, key: &str) {
        self.inner.refresh();
        let items = self.inner.items();
        if let Some(item) = items.iter().find(|item| item.key == key) {
            self.inner.run_item(item);
        }
        self.inner.scope.changed();
    }

    /// Escape: back out of a row's actions, then the question, then the scope, then the box.
    pub fn escape(&self) {
        self.inner.refresh();
        self.inner.step_back(true);
    }

    /// Backspace: with nothing in the field, the same step back (the box itself stays).
    pub fn backspace(&self, empty: bool) {
        if empty {
            self.inner.refresh();
            self.inner.step_back(false);
        }
    }

    /// ← with nothing in the field: back out of a row's actions.
    pub fn left(&self, empty: bool) {
        if empty && self.inner.core.borrow().acting.is_some() {
            self.inner.step_back(false);
        }
    }

    /// Tab asks the coordinator with the words, and Tab again goes back to searching.
    pub fn tab(&self) {
        self.inner.refresh();
        {
            let mut core = self.inner.core.borrow_mut();
            if core.acting.is_some() || self.inner.open.placing {
                return;
            }
            if core.asking {
                core.asking = false;
            } else {
                core.asking = true;
                core.narrowed = None;
            }
        }
        self.inner.refresh();
        self.inner.scope.changed();
    }

    /// → at the end of the words (`at_end`), or ⌘K: what the chosen row can do. While ranking it waits for the ranking.
    pub fn right(&self, at_end: bool) {
        self.inner.refresh();
        if !at_end {
            return;
        }
        let waits = {
            let mut core = self.inner.core.borrow_mut();
            let waits = core.acting.is_none()
                && self.inner.is_pending(&core)
                && (!core.typed.trim().is_empty() || core.narrowed.is_some());
            if waits {
                core.drill_when_ready = true;
            }
            waits
        };
        if !waits {
            self.inner.drill_selected();
        }
    }

    /// ⌘K again: what the chosen row can do.
    pub fn actions(&self) {
        self.inner.refresh();
        self.inner.drill_selected();
    }

    /// Reads again what could not be read.
    pub fn read_again(&self) {
        let reads = self.inner.workspace.reads();
        let core = self.inner.core.borrow();
        if let Some(catalog) = &core.catalog {
            reads.refetch(catalog.key(), Lane::Immediate);
        }
        if let Some(legacy) = &core.legacy {
            reads.refetch(legacy.key(), Lane::Immediate);
        }
        if let Some(files) = &core.files {
            reads.refetch(files.key(), Lane::Immediate);
        }
    }

    /// Ranks again, after the ranking could not start.
    pub fn rank_again(&self) {
        {
            let mut core = self.inner.core.borrow_mut();
            core.ranking_failed = false;
            core.requested.key.clear();
        }
        self.inner.refresh();
    }

    /// A change that moves what is found was heard: the catalog is read again a second after the first of them.
    pub fn moved(&self) {
        let mut core = self.inner.core.borrow_mut();
        if core.moved.is_some() || core.closed {
            return;
        }
        let weak = Rc::downgrade(&self.inner);
        let sleep = self.inner.scope.sleep(MOVED_AFTER);
        core.moved = Some(self.inner.scope.spawn(async move {
            sleep.await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let reads = inner.workspace.reads();
            let mut core = inner.core.borrow_mut();
            core.moved = None;
            for key in [
                core.catalog.as_ref().map(|one| one.key().clone()),
                core.legacy.as_ref().map(|one| one.key().clone()),
            ]
            .into_iter()
            .flatten()
            {
                reads.invalidate(&key, Again::Shown, Lane::Immediate);
            }
        }));
    }

    /// What the box shows now.
    pub fn shown(&self) -> Shown {
        self.inner.refresh();
        self.inner.shown()
    }
}

/// A first character that narrows, typed or put there from outside: the chip, and the words after it.
fn take(core: &mut Core, value: &str) -> bool {
    if core.narrowed.is_some() || core.asking || core.acting.is_some() {
        return false;
    }
    let Some(first) = value.chars().next() else {
        return false;
    };
    let Some(narrow) = Narrow::of_prefix(first) else {
        return false;
    };
    core.narrowed = Some((narrow, None));
    core.asking = false;
    core.typed = value[first.len_utf8()..].trim_start().to_owned();
    true
}

impl Inner {
    fn query(core: &Core) -> String {
        core.typed.trim().to_owned()
    }

    fn crossing_project(&self) -> Option<String> {
        self.from.borrow().project_id.clone()
    }

    /// The words asked of the workspace, from what is typed and where it is narrowed.
    fn wanted_search(&self, core: &Core) -> FinderQuery {
        let query = Self::query(core);
        if core.asking {
            let text = question_words(&query).join(" ");
            let kinds = if text.is_empty() {
                Vec::new()
            } else {
                QUESTION_KINDS
                    .iter()
                    .filter_map(|kind| document_kind(*kind))
                    .collect()
            };
            return FinderQuery {
                text,
                kinds: Some(kinds),
                match_any: Some(true),
                ..Default::default()
            };
        }
        let kinds = if self.open.placing {
            Some(vec![FinderQueryKind::Task])
        } else {
            core.narrowed.as_ref().map(|(narrow, _)| {
                narrow
                    .kinds()
                    .into_iter()
                    .filter_map(document_kind)
                    .collect()
            })
        };
        FinderQuery {
            text: query,
            kinds,
            ..Default::default()
        }
    }

    fn reads_documents(search: &FinderQuery) -> bool {
        search.kinds.as_ref().is_none_or(|kinds| !kinds.is_empty())
    }

    /// The catalog's read for what is asked, where it is to be read: the workspace's own answer, or an older
    /// workspace's pages.
    fn watch_catalog(&self, core: &mut Core, shown: bool) {
        let reads = self.workspace.reads();
        core.catalog = None;
        core.legacy = None;
        if core.closed || !Self::reads_documents(&core.search) {
            return;
        }
        if core.older {
            core.legacy =
                Some(reads.watch(&keys::search_documents_legacy(), shown, told(&self.scope)));
        } else {
            core.catalog = Some(reads.watch(
                &keys::search_documents(&first_query(&core.search)),
                shown,
                told(&self.scope),
            ));
        }
    }

    /// Whether the catalog is still indexing, as it last said.
    fn indexing(core: &Core) -> bool {
        // An older workspace, read by its pages, says nothing of it.
        (core.catalog.as_ref().and_then(Watch::data))
            .is_some_and(|first| first.indexed == Some(true) && first.indexing == Some(true))
    }

    /// What the catalog holds for the words; none before it is read.
    fn catalog_of(&self, core: &Core) -> Option<Catalog> {
        if let Some(read) = &core.held {
            return answered(read);
        }
        core.legacy
            .as_ref()
            .and_then(Watch::data)
            .map(|all| catalog_of_older(all.as_ref().clone(), &core.search))
    }

    fn takes(&self, tag: &str) -> bool {
        let calls = self.workspace.calls();
        match tag {
            "Answer" => calls.can_answer(),
            tag => calls.can_call(tag),
        }
    }

    fn refresh(self: &Rc<Self>) {
        let mut core = self.core.borrow_mut();
        if core.closed {
            return;
        }
        let reads = self.workspace.reads();
        // What is asked of the workspace.
        let wanted = self.wanted_search(&core);
        if wanted != core.search {
            core.search = wanted;
            self.watch_catalog(&mut core, true);
        }
        // An older workspace answers none of its own: its pages are read, and told apart by what is asked.
        if !core.older
            && (core.catalog.as_ref().and_then(Watch::data))
                .is_some_and(|first| first.indexed != Some(true))
        {
            core.older = true;
            self.watch_catalog(&mut core, true);
        }
        // The thread whose actions are drilled, and the files of the thread the box is in.
        let drilled = core.drilled.clone();
        if drilled.is_some()
            && core.drilled_watch.as_ref().map(|one| one.key().clone())
                != drilled.as_deref().map(|thread| keys::thread(thread).key)
        {
            core.drilled_watch = drilled
                .as_deref()
                .map(|thread| reads.watch(&keys::thread(thread), true, told(&self.scope)));
        }
        let projects = self.projects.data();
        let from = self.from.borrow();
        let file_thread = from.thread.clone().or_else(|| {
            let project = from.project_id.as_deref()?;
            projects
                .as_ref()?
                .projects
                .iter()
                .find(|one| one.id == project)?
                .coordinator_thread_id
                .clone()
        });
        if file_thread != core.files_thread {
            core.files_thread = file_thread.clone();
            core.files = file_thread
                .as_deref()
                .map(|thread| reads.watch(&keys::search_files(thread), true, told(&self.scope)));
        }
        // What was read for the words before stands until what is for these is, or can't be.
        let read = core.catalog.as_ref().and_then(Watch::data);
        let reading = Self::reads_documents(&core.search)
            && (core.catalog.as_ref()).is_some_and(|one| one.failed().is_none());
        if read.is_some() || !reading {
            core.held = read;
        }
        // What the entries are made of, once it is another read.
        let seen = vec![
            projects.as_ref().map_or(0, |one| Rc::as_ptr(one) as usize),
            from.current
                .as_ref()
                .and_then(Watch::data)
                .map_or(0, |one| Rc::as_ptr(&one) as usize),
            core.drilled_watch
                .as_ref()
                .and_then(Watch::data)
                .map_or(0, |one| Rc::as_ptr(&one) as usize),
            core.files
                .as_ref()
                .and_then(Watch::data)
                .map_or(0, |one| Rc::as_ptr(&one) as usize),
            (core.held.as_ref()).map_or(0, |one| Rc::as_ptr(one) as usize),
            core.legacy
                .as_ref()
                .and_then(Watch::data)
                .map_or(0, |one| Rc::as_ptr(&one) as usize),
            usize::from(core.older),
            core.search.kinds.as_ref().map_or(0, Vec::len),
            usize::from(core.search.project_id.is_some()),
        ];
        if seen != core.made_of {
            core.made_of = seen;
            let current = from.current.as_ref().and_then(Watch::data);
            let drilled = core.drilled_watch.as_ref().and_then(Watch::data);
            let list: &[althar_contract::ProjectSummary] = projects
                .as_ref()
                .map_or(&[], |list| list.projects.as_slice());
            core.context = Context {
                project: from.project_id.clone(),
                task: current.as_ref().map(|one| one.task.id.clone()),
                projects: list
                    .iter()
                    .map(|one| ContextProject {
                        id: one.id.clone(),
                        name: one.name.clone(),
                    })
                    .collect(),
                usage: from.usage.clone(),
            };
            let catalog = self.catalog_of(&core);
            let documents = catalog
                .as_ref()
                .map_or(&[][..], |one| one.documents.as_slice());
            let projected = projected(documents, current.as_deref());
            let files: Vec<String> = core
                .files
                .as_ref()
                .and_then(Watch::data)
                .map(|one| one.files.clone())
                .unwrap_or_default();
            let entries = entries_for(
                &projected,
                list,
                &core.context,
                &files,
                core.files_thread.as_deref(),
                &self.open.borrowed,
                (self.open.now)(),
            );
            let entries = self.hydrated(with_task_actions(entries, drilled.as_deref()));
            core.given.read_again(entries);
        }
        // What is ranked, for the words and where they are narrowed.
        let ask = Self::ask_of(&core);
        let key = key_of(&Self::query(&core), &ask, &core.context);
        if core.requested.key != key || core.requested.version != core.given.version {
            let query = Self::query(&core);
            core.requested = core.requested.next(&key, &query, core.given.version);
            let id = core.requested.id;
            let ranked = self.open.ranker.rank(Job {
                entries: core.given.entries.clone(),
                query,
                context: core.context.clone(),
                ask,
                now: (self.open.now)(),
            });
            let weak = Rc::downgrade(self);
            core.rank = Some(self.scope.spawn(async move {
                let results = ranked.await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                {
                    let mut core = inner.core.borrow_mut();
                    let core = &mut *core;
                    if !core.requested.answers(id) {
                        return;
                    }
                    core.answer = Some(Answer::to(&core.requested, results));
                }
                inner.scope.changed();
            }));
        }
        // The workspace says whether it is still indexing: read again each second while it is.
        if !Self::indexing(&core) {
            core.poll = None;
        } else if core.poll.is_none() {
            let weak = Rc::downgrade(self);
            let scope = self.scope.clone();
            core.poll = Some(self.scope.spawn(async move {
                loop {
                    scope.sleep(super::catalog::INDEXING_POLL_MS).await;
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let core = inner.core.borrow();
                    let key = core
                        .catalog
                        .as_ref()
                        .map(|one| one.key().clone())
                        .or_else(|| core.legacy.as_ref().map(|one| one.key().clone()));
                    if let Some(key) = key {
                        inner.workspace.reads().refetch(&key, Lane::Immediate);
                    }
                }
            }));
        }
        // The list, and where the keys are on it.
        let listing = self.listing(&core);
        let pending = self.is_pending(&core);
        let reset = self.reset_of(&core);
        let found = core.selection_of(&listing.items, &reset);
        if let Some(at) = found
            && (core.selection.reset != reset || core.selection.key.is_none())
        {
            core.selection = Selection {
                reset: reset.clone(),
                key: Some(listing.items[at].key.clone()),
            };
        }
        if !pending {
            core.prefer = None;
        }
        // The task chosen is read ahead as it stays chosen: Enter opens it on what the window holds.
        core.chosen_task = core.acting.is_none().then_some(()).and_then(|()| {
            let at = found?;
            let key = &listing.items[at].key;
            match core
                .given
                .entries
                .iter()
                .find(|one| &one.id == key)
                .map(|one| &one.go)
            {
                Some(Go::Task { slug, .. }) if !slug.is_empty() => Some(slug.clone()),
                _ => None,
            }
        });
        // Enter or → pressed while it ranked: now it has.
        let (enter, drill) = (
            !pending && core.enter_when_ready,
            !pending && core.drill_when_ready,
        );
        if enter {
            core.enter_when_ready = false;
        }
        if drill {
            core.drill_when_ready = false;
        }
        drop(core);
        if enter {
            self.run_selected();
        }
        if drill {
            self.drill_selected();
        }
    }

    /// The entries as this window offers them: Dictate where it can dictate, what a workspace of another computer
    /// takes, and, choosing a place, only the tasks and the projects and their one way in.
    fn hydrated(&self, entries: Vec<Entry>) -> Vec<Entry> {
        let takes = |tag: &str| self.takes(tag);
        let available = entries
            .into_iter()
            .filter(|one| one.id != "command:dictate" || self.open.dictation);
        let all: Vec<Entry> = if self.open.remote {
            available
                .filter(|one| remote_action(&one.go, &takes))
                .map(|mut one| {
                    if let Some(acts) = one.acts.take() {
                        one.acts = Some(
                            acts.into_iter()
                                .filter(|act| remote_action(&act.go, &takes))
                                .collect(),
                        );
                    }
                    one
                })
                .collect()
        } else {
            available.collect()
        };
        if !self.open.placing {
            return all;
        }
        all.into_iter()
            .filter(|one| one.kind == Kind::Task || one.id.starts_with("project:"))
            .map(|mut one| {
                one.acts = one.acts.take().map(|acts| {
                    acts.into_iter()
                        .filter(|act| act.id == "open")
                        .map(|act| Act {
                            title: words().app.projects.finder_view.place_here.to_owned(),
                            ..act
                        })
                        .collect()
                });
                one
            })
            .collect()
    }

    fn ask_of(core: &Core) -> Ask {
        if core.asking {
            return Ask {
                kinds: Some(QUESTION_KINDS.to_vec()),
                inside: Some(1.0),
                fuzzy: Some(false),
                any: Some(true),
                ..Default::default()
            };
        }
        match core.narrowed {
            None => Ask::default(),
            Some((narrow, _)) => Ask {
                kinds: Some(narrow.kinds()),
                inside: Some(narrow.inside()),
                fuzzy: Some(narrow.fuzzy()),
                ..Default::default()
            },
        }
    }

    /// Whether what shows isn't yet an answer to what is asked, or the catalog is still being read.
    fn is_pending(&self, core: &Core) -> bool {
        pending(
            core.answer.as_ref(),
            &core.requested.key,
            core.given.version,
        ) || self.searching(core)
    }

    fn searching(&self, core: &Core) -> bool {
        if !Self::reads_documents(&core.search) {
            return false;
        }
        let watch_pending = |data: bool, failed: bool| !data && !failed;
        match (&core.catalog, &core.legacy) {
            (Some(one), _) => watch_pending(one.data().is_some(), one.failed().is_some()),
            (None, Some(one)) => watch_pending(one.data().is_some(), one.failed().is_some()),
            (None, None) => false,
        }
    }

    /// The results shown: the last stay while the next are ranked, but not the empty box's.
    fn ranked<'a>(&self, core: &'a Core) -> &'a [Hit] {
        let ranking = pending(
            core.answer.as_ref(),
            &core.requested.key,
            core.given.version,
        );
        if ranking && query_of(core.answer.as_ref()).is_empty() {
            return &[];
        }
        (core.answer.as_ref()).map_or(&[], |answer| answer.results.as_slice())
    }

    /// The selection starts over at the top as each new list of results shows, or when the top hit changes or ranking
    /// settles again as the index fills in, not as words are typed over the list still shown.
    fn reset_of(&self, core: &Core) -> String {
        let query = Self::query(core);
        let ranking = pending(
            core.answer.as_ref(),
            &core.requested.key,
            core.given.version,
        );
        let head = if query.is_empty() {
            String::new()
        } else {
            format!(
                "{}|{}|{}",
                shown(core.answer.as_ref()),
                core.answer
                    .as_ref()
                    .and_then(|answer| answer.results.first())
                    .map_or("undefined", |hit| hit.entry.id.as_str()),
                ranking
            )
        };
        format!(
            "{head}|{}|{}|{}|{}",
            core.narrowed
                .as_ref()
                .map_or("undefined", |(narrow, _)| narrow.id()),
            core.asking,
            core.acting
                .as_ref()
                .map_or("undefined", |acting| acting.entry.id.as_str()),
            core.filter
        )
    }

    fn items(&self) -> Vec<Item> {
        let core = self.core.borrow();
        self.listing(&core).items
    }

    /// Moves the keys along the rows, to where `to` says, given where they are and how many rows there are.
    fn move_selection(&self, to: impl FnOnce(usize, usize) -> i64) {
        let mut core = self.core.borrow_mut();
        let listing = self.listing(&core);
        let reset = self.reset_of(&core);
        let at = core.selection_of(&listing.items, &reset).unwrap_or(0);
        let last = listing.items.len() as i64 - 1;
        let next = to(at, listing.items.len()).clamp(0, last.max(0)) as usize;
        core.selection = Selection {
            reset,
            key: listing.items.get(next).map(|item| item.key.clone()),
        };
        drop(core);
        self.scope.changed();
    }

    fn run_selected(self: &Rc<Self>) {
        let (item, _) = {
            let core = self.core.borrow();
            let listing = self.listing(&core);
            let reset = self.reset_of(&core);
            let at = core.selection_of(&listing.items, &reset);
            (at.map(|at| listing.items[at].clone()), ())
        };
        if let Some(item) = item {
            self.run_item(&item);
        }
    }

    fn drill_selected(self: &Rc<Self>) {
        let mut core = self.core.borrow_mut();
        if core.acting.is_some() {
            return;
        }
        let listing = self.listing(&core);
        let reset = self.reset_of(&core);
        let Some(at) = core.selection_of(&listing.items, &reset) else {
            return;
        };
        let key = listing.items[at].key.clone();
        let Some(entry) = core.given.entries.iter().find(|one| one.id == key).cloned() else {
            return;
        };
        // Its actions are read as the thread's.
        if let Go::Task { slug, .. } = &entry.go {
            core.drilled = Some(slug.clone());
        }
        core.acting = Some(Acting { entry });
        core.filter.clear();
        drop(core);
        self.refresh();
        self.scope.changed();
    }

    /// One step back out of where the person is: a row's actions, the question, the scope, and then, from Escape, the
    /// box.
    fn step_back(self: &Rc<Self>, close: bool) {
        {
            let mut core = self.core.borrow_mut();
            if let Some(acting) = core.acting.take() {
                core.prefer = Some(acting.entry.id);
                core.filter.clear();
            } else if core.asking {
                core.asking = false;
            } else if let Some((_, from)) = core.narrowed.take() {
                core.prefer = from;
            } else {
                drop(core);
                if close {
                    self.close();
                }
                return;
            }
        }
        self.refresh();
        self.scope.changed();
    }

    fn close(&self) {
        let mut core = self.core.borrow_mut();
        core.closed = true;
        core.catalog = None;
        core.legacy = None;
        core.rank = None;
        core.poll = None;
        drop(core);
        self.scope.changed();
    }

    /// What the page `go` opens calls `entry` (`titleFor`): a task's own title, whatever of it was found.
    fn went(&self, row: Option<&str>, entry: &Entry, go: &Go) {
        let mut core = self.core.borrow_mut();
        let title = match go {
            _ if matches!(entry.kind, Kind::Said | Kind::Note) => None,
            Go::Task { slug, .. } => (core.given.entries.iter())
                .find(|one| {
                    one.kind == Kind::Task
                        && matches!(&one.go, Go::Task { slug: its, .. } if its == slug)
                })
                .map(|one| one.title.clone()),
            Go::Project { .. } | Go::Settings { .. } => Some(entry.title.clone()),
            _ => None,
        };
        core.went = title.map(|title| Went {
            row: row.map(str::to_owned),
            title,
        });
    }

    /// A row chosen: the box closes with it, and what it does is done.
    fn run_item(self: &Rc<Self>, item: &Item) {
        match &item.run {
            Run::Entry(entry) => {
                self.went(Some(&item.key), entry, &entry.go);
                self.close();
                self.run(entry.go.clone(), Some(entry.id.clone()));
            }
            Run::Ask {
                project,
                text,
                start,
            } => {
                self.close();
                let text = if *start {
                    words().app.projects.one_box.start_message(text)
                } else {
                    text.clone()
                };
                self.run(
                    Go::Ask {
                        project: project.clone(),
                        text,
                    },
                    None,
                );
            }
            Run::Only(narrow) => {
                {
                    let mut core = self.core.borrow_mut();
                    core.narrowed = Some((*narrow, Some(item.key.clone())));
                    core.asking = false;
                    core.typed.clear();
                }
                self.refresh();
                self.scope.changed();
            }
            Run::Act { go, entry } => {
                self.went(None, entry, go);
                self.close();
                self.run(go.clone(), Some(entry.id.clone()));
            }
        }
    }

    /// What is chosen does (`run`): where choosing a place, it is placed; else the person's use is kept, and it is
    /// performed.
    fn run(self: &Rc<Self>, go: Go, entry: Option<String>) {
        if self.open.placing {
            let mut core = self.core.borrow_mut();
            match go {
                Go::Task { slug, .. } if !slug.is_empty() => {
                    core.opens.push(Opens::PlaceTask { thread_id: slug });
                }
                Go::Project { project, .. } => core.opens.push(Opens::PlaceCoordinator {
                    project_id: project,
                }),
                _ => {}
            }
            drop(core);
            self.scope.changed();
            return;
        }
        if let Some(id) = &entry {
            self.keep_use(id);
        }
        self.core.borrow_mut().last = Some(Chosen {
            go: go.clone(),
            entry,
        });
        self.perform(go);
        self.scope.changed();
    }

    /// Keeps that an entry was chosen, with when and how often, the latest few.
    fn keep_use(&self, id: &str) {
        let mut used: Vec<(String, f64, f64)> = read_uses(&self.saved)
            .into_iter()
            .map(|(id, one)| (id, one.at, one.n))
            .collect();
        let n = used
            .iter()
            .find(|(one, ..)| one == id)
            .map_or(0.0, |(_, _, n)| *n);
        used.retain(|(one, ..)| one != id);
        used.push((id.to_owned(), (self.open.now)(), n + 1.0));
        used.sort_by(|a, b| b.1.total_cmp(&a.1));
        used.truncate(KEPT_USES);
        let kept: Map<String, Value> = used
            .into_iter()
            .map(|(id, at, n)| (id, json!({ "at": at, "n": n })))
            .collect();
        self.saved.set_json(USES, &Value::Object(kept));
    }

    fn perform(self: &Rc<Self>, go: Go) {
        let opens = |this: &Rc<Self>, opens: Opens| this.core.borrow_mut().opens.push(opens);
        match go {
            Go::Home => opens(self, Opens::Home),
            Go::Task { slug, at } => opens(
                self,
                Opens::Task {
                    thread_id: slug,
                    reveal: at,
                },
            ),
            Go::Project {
                project,
                room,
                section,
                at,
                thread_id,
            } => opens(
                self,
                Opens::Project {
                    project_id: project,
                    room: room.filter(|room| {
                        [
                            Room::Board,
                            Room::Talk,
                            Room::Artifacts,
                            Room::Automations,
                            Room::Settings,
                        ]
                        .iter()
                        .any(|one| one.as_str() == room)
                    }),
                    section,
                    reveal: at.zip(thread_id).map(|(at, thread)| (thread, at)),
                },
            ),
            Go::Settings { section } => opens(self, Opens::Settings { section }),
            Go::Ask { project, text } => {
                if project.is_empty() {
                    let chosen = self.core.borrow().last.clone();
                    self.fail_now(
                        chosen,
                        words().app.projects.finder_view.no_project.to_owned(),
                    );
                    return;
                }
                self.open
                    .drafts
                    .set_text(&draft_key::coordinator(&project), |was| {
                        if was.is_empty() {
                            text.clone()
                        } else {
                            format!("{was}\n\n{text}")
                        }
                    });
                opens(
                    self,
                    Opens::Project {
                        project_id: project,
                        room: Some(Room::Talk.as_str().to_owned()),
                        section: None,
                        reveal: None,
                    },
                );
            }
            Go::External { url } => {
                if url.starts_with("http://") || url.starts_with("https://") {
                    opens(self, Opens::External { url });
                }
            }
            Go::Copy { text } => opens(self, Opens::Copy { text }),
            Go::File { thread_id, path } => opens(self, Opens::File { thread_id, path }),
            Go::Allow { attention_id } => {
                let call = self.workspace.calls().call::<calls::Answer>(AnswerPayload {
                    always: None,
                    attention_id,
                    command_id: command_id(),
                    decision: AnswerPayloadDecision::Allow,
                    reason: None,
                    extra: Default::default(),
                });
                self.detach_action(call);
            }
            Go::Merge { task_id, head, url } => {
                let call = self.workspace.calls().call::<calls::Merge>(MergePayload {
                    bypass_queue: None,
                    command_id: command_id(),
                    head,
                    how: None,
                    task_id,
                    url: Some(url),
                    extra: Default::default(),
                });
                self.detach_action(call);
            }
            Go::Command { command, task_id } => match (command, task_id) {
                (Command::NewProject, _) => opens(
                    self,
                    Opens::NewProject {
                        remote: self.open.remote,
                    },
                ),
                (Command::Usage, _) => opens(self, Opens::Usage),
                (Command::Dictate, _) => opens(self, Opens::Dictate),
                (Command::Stop, Some(task_id)) => {
                    let call = self
                        .workspace
                        .calls()
                        .call::<calls::StopTask>(StopTaskPayload {
                            command_id: command_id(),
                            task_id,
                            extra: Default::default(),
                        });
                    self.detach_action(call);
                }
                (Command::Resume, Some(task_id)) => {
                    let call =
                        self.workspace
                            .calls()
                            .call::<calls::ResumeTask>(ResumeTaskPayload {
                                agent_id: None,
                                command_id: command_id(),
                                effort: None,
                                model: None,
                                task_id,
                                extra: Default::default(),
                            });
                    self.detach_action(call);
                }
                _ => {}
            },
        }
    }

    /// An action of the runtime's, made as the box closes: a failure is the notice, which outlives the box.
    fn detach_action(
        self: &Rc<Self>,
        call: futures_lite::future::BoxedLocal<Result<(), althar_client::Failed>>,
    ) {
        // Another may be chosen before this one has its answer.
        let chosen = self.core.borrow().last.clone();
        let weak = Rc::downgrade(self);
        self.scope.detach(async move {
            let Err(failed) = call.await else {
                return;
            };
            if let Some(inner) = weak.upgrade() {
                inner.fail_now(chosen, failed.words());
            }
        });
    }

    /// What was chosen failed, with this to say.
    fn fail_now(&self, chosen: Option<Chosen>, message: String) {
        let mut core = self.core.borrow_mut();
        if let Some(retry) = chosen {
            core.notice = Some(Notice { message, retry });
        }
        drop(core);
        self.scope.changed();
    }
}

impl Core {
    /// Where the keys are among the items: the row selected by name where the list is the one it was chosen in, else
    /// the one to go back to, else the first.
    fn selection_of(&self, items: &[Item], reset: &str) -> Option<usize> {
        if items.is_empty() {
            return None;
        }
        let wanted = if self.selection.reset == reset {
            self.selection.key.as_ref()
        } else {
            self.prefer.as_ref()
        };
        let found = wanted.and_then(|key| items.iter().position(|one| &one.key == key));
        Some(found.unwrap_or(0))
    }
}

/// A section: its key, its label, and its rows with what choosing each does.
type Group = (String, Option<String>, Vec<(Item, Row)>);

/// What it lists, row by row, with what choosing each does.
struct Listing {
    sections: Vec<Group>,
    items: Vec<Item>,
}

impl Inner {
    fn shows_project(&self, project: Option<&str>) -> bool {
        // Where search crosses projects, or it is from another than the one search is in.
        match (project, self.crossing_project()) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(project), Some(here)) => project != here,
        }
    }

    /// An entry's usual row: icon, title, project where it crosses projects, facts, where it stands, its shortcut.
    fn entry_row(&self, entry: &Entry, found: Option<&Hit>, top: bool) -> (Item, Row) {
        let said = matches!(entry.kind, Kind::Said | Kind::Note);
        let shows = self.shows_project(entry.project.as_deref());
        let title = match (said, found) {
            (true, Some(found)) if found.passage.is_some() => {
                marked(found.passage.as_deref().unwrap_or_default())
            }
            (true, _) => vec![Piece::Plain(entry.title.clone())],
            (false, Some(found)) => marked(&found.title_parts()),
            (false, None) => vec![Piece::Plain(entry.title.clone())],
        };
        let mut facts = Vec::new();
        if said && let Some(who) = entry.who {
            let said = &words().app.projects.finder_parts.who;
            facts.push(Fact {
                text: match who {
                    super::model::Who::You => said.you,
                    super::model::Who::Lead => said.lead,
                    super::model::Who::Coordinator => said.coordinator,
                }
                .to_owned(),
                style: FactStyle::Who,
            });
        }
        if shows {
            facts.push(Fact {
                text: entry.project_name.clone().unwrap_or_default(),
                style: FactStyle::Project,
            });
        }
        // Under This task, the task's name on each of its actions says nothing.
        if !(entry.scope == Some(EntryScope::Task) && found.is_none()) {
            for fact in entry.facts.iter().flatten() {
                let style = if entry.kind == Kind::File && fact.contains('/') {
                    FactStyle::Mono
                } else if fact.starts_with('#') || fact.starts_with("DEV-") {
                    FactStyle::Num
                } else {
                    FactStyle::Plain
                };
                facts.push(Fact {
                    text: fact.clone(),
                    style,
                });
            }
        }
        let label: Vec<String> = [
            Some(entry.title.clone()),
            entry.facts.as_ref().map(|facts| facts.join(" · ")),
            shows.then(|| entry.project_name.clone().unwrap_or_default()),
            entry.stand.as_ref().map(|stand| stand.word.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
        let mut end = Vec::new();
        if let Some(shortcut) = &entry.shortcut {
            end.push(End::Key(shortcut.clone()));
        }
        if entry.acts.as_ref().is_some_and(|acts| acts.len() > 1) {
            end.push(End::More);
        }
        let item = Item {
            key: entry.id.clone(),
            run: Run::Entry(entry.clone()),
        };
        let row = Row {
            key: entry.id.clone(),
            label: label.join(" · "),
            icon: entry.icon,
            title,
            facts,
            stand: entry.stand.clone(),
            end,
            passage: if !said {
                found.and_then(|found| found.passage.clone())
            } else {
                None
            },
            danger: entry.danger == Some(true),
            top,
            selected: false,
        };
        (item, row)
    }

    /// The rows that ask the coordinator what was typed, one for each project that could answer.
    fn askable(&self, core: &Core, hits: &[Hit]) -> Vec<ContextProject> {
        let named = core
            .context
            .project
            .clone()
            .or_else(|| hits.iter().find_map(|one| one.entry.project.clone()));
        match core
            .context
            .projects
            .iter()
            .find(|one| Some(&one.id) == named.as_ref())
        {
            Some(one) => vec![one.clone()],
            None => core.context.projects.iter().take(4).cloned().collect(),
        }
    }

    fn ask_row(
        &self,
        core: &Core,
        text: &str,
        project: &ContextProject,
        start: bool,
        end: End,
    ) -> (Item, Row) {
        let one_box = &words().app.projects.one_box;
        let quoted = one_box.quoted(text);
        let parts = if start {
            one_box.start_row(quoted)
        } else {
            one_box.ask_row(quoted)
        };
        let title: Vec<Piece> = parts
            .into_iter()
            .map(|part| match part {
                althar_words::Part::Words(words) => Piece::Plain(words.into_owned()),
                althar_words::Part::Item(quoted) => Piece::Quoted(quoted),
            })
            .collect();
        let label: String = title
            .iter()
            .map(|piece| match piece {
                Piece::Plain(text) | Piece::Hit(text) | Piece::Quoted(text) => text.as_str(),
            })
            .collect();
        let mut label = label;
        let key = format!("{}:{}", if start { "start" } else { "ask" }, project.id);
        let facts = if start || core.context.projects.len() > 1 {
            vec![Fact {
                text: project.name.clone(),
                style: FactStyle::Plain,
            }]
        } else {
            Vec::new()
        };
        let end = if start { Vec::new() } else { vec![end] };
        // It has no name of its own: all its words are, each a space apart.
        let held = end.iter().filter_map(|end| match end {
            End::Key(key) => Some(key),
            End::More => None,
        });
        for words in facts.iter().map(|fact| &fact.text).chain(held) {
            label = format!("{label} {words}");
        }
        (
            Item {
                key: key.clone(),
                run: Run::Ask {
                    project: project.id.clone(),
                    text: text.to_owned(),
                    start,
                },
            },
            Row {
                key,
                label,
                icon: if start {
                    IconName::Plus
                } else {
                    IconName::Comment
                },
                title,
                facts,
                stand: None,
                end,
                passage: None,
                danger: false,
                top: false,
                selected: false,
            },
        )
    }

    /// What it lists, from what is ranked, and where the person is in the box.
    fn listing(&self, core: &Core) -> Listing {
        let text = &words().app.projects.one_box;
        let ranked = self.ranked(core);
        let query = Self::query(core);
        let entries: &[Entry] = &core.given.entries;
        let mut sections: Vec<Group> = Vec::new();
        let enter = || End::Key(enter_key());

        if let Some(acting) = &core.acting {
            let current = entries
                .iter()
                .find(|one| one.id == acting.entry.id)
                .unwrap_or(&acting.entry);
            let all = current.acts.clone().unwrap_or_else(|| {
                vec![Act {
                    id: "open".to_owned(),
                    title: text.open.to_owned(),
                    icon: IconName::Arrow,
                    go: acting.entry.go.clone(),
                    shortcut: None,
                    danger: None,
                }]
            });
            let by = words_of(&core.filter);
            let rows: Vec<(Item, Row)> = all
                .into_iter()
                .filter(|act| {
                    by.iter()
                        .all(|word| fold(&act.title).contains(word.as_str()))
                })
                .map(|act| {
                    let key = format!("act:{}", act.id);
                    (
                        Item {
                            key: key.clone(),
                            run: Run::Act {
                                go: act.go.clone(),
                                entry: acting.entry.clone(),
                            },
                        },
                        Row {
                            key,
                            label: act.title.clone(),
                            icon: act.icon,
                            title: vec![Piece::Plain(act.title.clone())],
                            facts: Vec::new(),
                            stand: None,
                            end: act
                                .shortcut
                                .iter()
                                .map(|key| End::Key(key.clone()))
                                .collect(),
                            passage: None,
                            danger: act.danger == Some(true),
                            top: false,
                            selected: false,
                        },
                    )
                })
                .collect();
            sections.push(("acts".to_owned(), None, rows));
        } else if core.asking {
            if !query.is_empty() {
                let rows: Vec<(Item, Row)> = self
                    .askable(core, ranked)
                    .iter()
                    .map(|project| self.ask_row(core, &query, project, false, enter()))
                    .collect();
                sections.push(("ask".to_owned(), None, rows));
                let read: Vec<(Item, Row)> = ranked
                    .iter()
                    .take(5)
                    .map(|one| self.entry_row(&one.entry, Some(one), false))
                    .collect();
                if !read.is_empty() {
                    sections.push((
                        "reads".to_owned(),
                        Some(text.related_passages.to_owned()),
                        read,
                    ));
                }
            }
        } else if let Some((narrow, _)) = core.narrowed {
            let rows = ranked
                .iter()
                .take(40)
                .map(|one| self.entry_row(&one.entry, Some(one), false))
                .collect();
            sections.push((
                format!("scope:{}", narrow.id()),
                Some(narrow.name().to_owned()),
                rows,
            ));
        } else if query.is_empty() && self.open.placing {
            // Choosing where something goes: the projects, and the tasks lately opened, and only what is typed after
            // that.
            let projects: Vec<(Item, Row)> = entries
                .iter()
                .filter(|one| one.id.starts_with("project:"))
                .map(|one| self.entry_row(one, None, false))
                .collect();
            let lately: Vec<(Item, Row)> = recent(entries, &core.context, 8, (self.open.now)())
                .into_iter()
                .filter(|one| one.kind == Kind::Task)
                .take(5)
                .map(|one| self.entry_row(one, None, false))
                .collect();
            if !projects.is_empty() {
                sections.push((
                    "projects".to_owned(),
                    Some(text.projects.to_owned()),
                    projects,
                ));
            }
            if !lately.is_empty() {
                sections.push(("recent".to_owned(), Some(text.recent.to_owned()), lately));
            }
        } else if query.is_empty() {
            let here = actions_here(entries, &core.context);
            let needs: Vec<&Entry> = needs_you(entries, &core.context)
                .into_iter()
                .filter(|one| one.place != core.context.task)
                .collect();
            // What shows above isn't repeated: a task waiting on you, its pull request, an action listed here.
            let mut shown: Vec<Option<String>> =
                needs.iter().map(|one| one.place.clone()).collect();
            if core.context.task.is_some() {
                shown.push(core.context.task.clone());
            }
            let lately: Vec<&Entry> = recent(entries, &core.context, 8, (self.open.now)())
                .into_iter()
                .filter(|one| {
                    !shown.contains(&one.place)
                        && !(core.context.task.is_none()
                            && here.iter().take(4).any(|action| action.id == one.id))
                })
                .take(4)
                .collect();
            let rows = |list: &[&Entry]| -> Vec<(Item, Row)> {
                list.iter()
                    .map(|one| self.entry_row(one, None, false))
                    .collect()
            };
            if core.context.task.is_some() {
                let part: Vec<&Entry> = here.iter().take(5).copied().collect();
                sections.push((
                    "task".to_owned(),
                    Some(text.this_task.to_owned()),
                    rows(&part),
                ));
            }
            if !needs.is_empty() {
                let part: Vec<&Entry> = needs.iter().take(3).copied().collect();
                sections.push((
                    "needs".to_owned(),
                    Some(text.needs_you.to_owned()),
                    rows(&part),
                ));
            }
            if !lately.is_empty() {
                sections.push((
                    "recent".to_owned(),
                    Some(text.recent.to_owned()),
                    rows(&lately),
                ));
            }
            if core.context.task.is_none() {
                let part: Vec<&Entry> = here.iter().take(4).copied().collect();
                sections.push((
                    "actions".to_owned(),
                    Some(text.actions.to_owned()),
                    rows(&part),
                ));
            }
            let only: Vec<(Item, Row)> = Narrow::ALL
                .into_iter()
                .map(|one| {
                    let key = format!("only:{}", one.id());
                    (
                        Item {
                            key: key.clone(),
                            run: Run::Only(one),
                        },
                        Row {
                            key,
                            label: one.name().to_owned(),
                            icon: one.icon(),
                            title: vec![Piece::Plain(one.name().to_owned())],
                            facts: Vec::new(),
                            stand: None,
                            end: vec![End::Key(one.prefix().to_string())],
                            passage: None,
                            danger: false,
                            top: false,
                            selected: false,
                        },
                    )
                })
                .collect();
            sections.push(("only".to_owned(), Some(text.search_only.to_owned()), only));
        } else {
            // One thing, one row: a task stands for its pull request and its issue, whose keys it shows.
            let tasks: Vec<&Option<String>> = ranked
                .iter()
                .filter(|one| one.entry.kind == Kind::Task)
                .map(|one| &one.entry.place)
                .collect();
            let found: Vec<&Hit> = ranked
                .iter()
                .filter(|one| {
                    !(matches!(one.entry.kind, Kind::Pull | Kind::Issue)
                        && tasks.contains(&&one.entry.place))
                })
                .collect();
            let top = found.first().copied();
            let mut by_kind: Vec<(Kind, Vec<&Hit>)> = Vec::new();
            for one in found.iter().skip(1) {
                match by_kind.iter_mut().find(|(kind, _)| *kind == one.entry.kind) {
                    Some((_, list)) => list.push(one),
                    None => by_kind.push((one.entry.kind, vec![one])),
                }
            }
            // Each group where its best match is; a tie keeps the usual order of kinds.
            by_kind.sort_by(|(a, one), (b, other)| {
                let best = |list: &Vec<&Hit>| list.first().map_or(0.0, |hit| hit.score);
                best(other).total_cmp(&best(one)).then_with(|| {
                    let at = |kind: &Kind| ORDER.iter().position(|one| one == kind);
                    at(a).cmp(&at(b))
                })
            });
            let mut words_rows: Vec<(Item, Row)> = self
                .askable(core, ranked)
                .iter()
                .map(|project| {
                    self.ask_row(
                        core,
                        &query,
                        project,
                        false,
                        End::Key(text.tab_key.to_owned()),
                    )
                })
                .collect();
            words_rows.extend(
                self.askable(core, ranked)
                    .iter()
                    .map(|project| self.ask_row(core, &query, project, true, enter())),
            );
            let coordinator = (
                "words".to_owned(),
                Some(text.use_the_words.to_owned()),
                words_rows,
            );
            match top {
                None => {
                    if !self.open.placing {
                        sections.push(coordinator);
                    }
                }
                Some(top) => {
                    let question = asks_something(&query) && !self.open.placing;
                    if question {
                        sections.push(coordinator.clone());
                    }
                    sections.push((
                        "top".to_owned(),
                        Some(text.top_hit.to_owned()),
                        vec![self.entry_row(&top.entry, Some(top), true)],
                    ));
                    for (kind, list) in by_kind {
                        sections.push((
                            format!("kind:{}", kind.as_str()),
                            Some(kind_named(kind).to_owned()),
                            list.into_iter()
                                .take(few(kind))
                                .map(|one| self.entry_row(&one.entry, Some(one), false))
                                .collect(),
                        ));
                    }
                    if !(question || self.open.placing) {
                        sections.push(coordinator);
                    }
                }
            }
        }
        let items = sections
            .iter()
            .flat_map(|(_, _, rows)| rows.iter().map(|(item, _)| item.clone()))
            .collect();
        Listing { sections, items }
    }

    fn shown(&self) -> Shown {
        let text = &words().app.projects.one_box;
        let view = &words().app.projects.finder_view;
        let core = self.core.borrow();
        let listing = self.listing(&core);
        let reset = self.reset_of(&core);
        let at = core.selection_of(&listing.items, &reset);
        let mut index = 0;
        let sections = listing
            .sections
            .into_iter()
            .map(|(key, label, rows)| Section {
                key,
                label,
                rows: rows
                    .into_iter()
                    .map(|(_, mut row)| {
                        row.selected = Some(index) == at;
                        index += 1;
                        row
                    })
                    .collect(),
            })
            .collect();
        let query = Self::query(&core);
        let placeholder = if core.acting.is_some() {
            text.search_actions.to_owned()
        } else if core.asking {
            text.ask_about.to_owned()
        } else if let Some((narrow, _)) = core.narrowed {
            narrow.search().to_owned()
        } else if self.open.placing {
            text.place_it.to_owned()
        } else {
            text.search_or_do.to_owned()
        };
        let chip = if let Some(acting) = &core.acting {
            Some(Chip {
                icon: acting.entry.icon,
                text: if acting.entry.kind == Kind::Said {
                    cut(&acting.entry.title, 40)
                } else {
                    acting.entry.title.clone()
                },
                asking: false,
                from: ChipFrom::Row(acting.entry.id.clone()),
            })
        } else if core.asking {
            Some(Chip {
                icon: IconName::Comment,
                text: text.ask.to_owned(),
                asking: true,
                from: ChipFrom::Hint,
            })
        } else {
            core.narrowed.as_ref().map(|(narrow, from)| Chip {
                icon: narrow.icon(),
                text: narrow.name().to_owned(),
                asking: false,
                from: from.clone().map_or(ChipFrom::Typed, ChipFrom::Row),
            })
        };
        let catalog_failed = core
            .catalog
            .as_ref()
            .is_some_and(|one| one.failed().is_some())
            || core
                .legacy
                .as_ref()
                .is_some_and(|one| one.failed().is_some());
        let files_failed = core
            .files
            .as_ref()
            .is_some_and(|one| one.failed().is_some());
        let status = if catalog_failed || files_failed {
            Some(Status {
                text: if catalog_failed {
                    view.not_refreshed
                } else {
                    view.files_unread
                }
                .to_owned(),
                retry: true,
            })
        } else if Self::reads_documents(&core.search) && self.searching(&core) {
            Some(Status {
                text: view.reading.to_owned(),
                retry: false,
            })
        } else if Self::reads_documents(&core.search) && Self::indexing(&core) {
            Some(Status {
                text: view.indexing.to_owned(),
                retry: false,
            })
        } else {
            None
        };
        Shown {
            label: text.label,
            results_label: text.results,
            field: if core.acting.is_some() {
                core.filter.clone()
            } else {
                core.typed.clone()
            },
            placeholder,
            chip,
            hint: (core.acting.is_none() && !core.asking && !self.open.placing)
                .then(|| (text.ask.to_owned(), text.tab_key.to_owned())),
            status,
            ranking_failed: core.ranking_failed,
            quiet: (core.asking && query.is_empty()).then_some(text.write_question),
            sections,
            selected: at,
            acting: core.acting.is_some(),
            closed: core.closed,
            went: core.went.clone().filter(|_| core.closed),
            notice: core.notice.as_ref().map(|notice| notice.message.clone()),
        }
    }
}

fn marked(parts: &[Part]) -> Vec<Piece> {
    parts
        .iter()
        .map(|part| {
            if part.hit {
                Piece::Hit(part.text.clone())
            } else {
                Piece::Plain(part.text.clone())
            }
        })
        .collect()
}
