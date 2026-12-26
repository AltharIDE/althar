//! What a screen reads of the store, worked out from a snapshot and kept while what it is worked out from is the same,
//! so a screen that reads it again finds the same one and draws nothing anew. A selector names its inputs, parts of the
//! snapshot, which a snapshot keeps while they don't change; it is worked out again only when one of them is another.
//! `Store::screens` gives each screen's selector, made once for its key, so a screen that asks for it on each frame is
//! given the same one, and reads the same value while the store doesn't move.

use std::any::Any;
use std::cmp::Ordering;
use std::sync::{Arc, LazyLock, Mutex};

use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;

use crate::store::{CollectionView, Shown, ShownById, Snapshot};
use crate::wire::{CollectionKey, ObjectKind};

/// A part of a snapshot a selector is worked out from, told from another by what it is, not by what it holds.
#[derive(Clone, Debug)]
pub enum Part {
    None,
    View(Arc<CollectionView>),
    Object(Shown),
    Objects(Arc<ShownById>),
    Presses(Arc<Vec<String>>),
}

impl Part {
    fn same(&self, other: &Part) -> bool {
        match (self, other) {
            (Part::None, Part::None) => true,
            (Part::View(a), Part::View(b)) => Arc::ptr_eq(a, b),
            (Part::Object(a), Part::Object(b)) => Arc::ptr_eq(a, b),
            (Part::Objects(a), Part::Objects(b)) => Arc::ptr_eq(a, b),
            (Part::Presses(a), Part::Presses(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    fn view(&self) -> Option<&CollectionView> {
        match self {
            Part::View(view) => Some(view),
            _ => None,
        }
    }

    fn object(&self) -> Option<&Shown> {
        match self {
            Part::Object(object) => Some(object),
            _ => None,
        }
    }

    fn of_view(view: Option<&Arc<CollectionView>>) -> Part {
        view.map_or(Part::None, |view| Part::View(view.clone()))
    }

    fn of_object(object: Option<&Shown>) -> Part {
        object.map_or(Part::None, |object| Part::Object(object.clone()))
    }
}

type Inputs = Box<dyn Fn(&Snapshot) -> Vec<Part> + Send + Sync>;
type Make<A> = Box<dyn Fn(&[Part]) -> A + Send + Sync>;

/// Worked out from its inputs, and the same (`Arc`) while they are.
pub struct Selector<A> {
    inputs: Inputs,
    make: Make<A>,
    last: Mutex<Option<(Vec<Part>, Arc<A>)>>,
}

impl<A> Selector<A> {
    pub fn new(
        inputs: impl Fn(&Snapshot) -> Vec<Part> + Send + Sync + 'static,
        make: impl Fn(&[Part]) -> A + Send + Sync + 'static,
    ) -> Selector<A> {
        Selector {
            inputs: Box::new(inputs),
            make: Box::new(make),
            last: Mutex::new(None),
        }
    }

    /// What it reads of a snapshot: the one it gave last, while its inputs are the same.
    pub fn read(&self, snapshot: &Snapshot) -> Arc<A> {
        let now = (self.inputs)(snapshot);
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((inputs, value)) = last.as_ref()
            && inputs.len() == now.len()
            && inputs.iter().zip(&now).all(|(a, b)| a.same(b))
        {
            return value.clone();
        }
        let value = Arc::new((self.make)(&now));
        *last = Some((now, value.clone()));
        value
    }
}

/// How much of a collection a screen has: none read yet, read, all of it, out of date meanwhile, its last read failed
/// (it is asked again in a moment), and whether the workspace has none of it. One neither read nor missing is drawn as
/// its outline, never as empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldPart {
    pub read: bool,
    pub whole: bool,
    pub stale: bool,
    pub failed: bool,
    pub missing: bool,
}

fn standing_of(view: Option<&CollectionView>) -> HeldPart {
    view.map_or(HeldPart::default(), |view| HeldPart {
        read: view.read,
        whole: view.whole,
        stale: view.stale,
        failed: view.failed,
        missing: view.missing,
    })
}

/// Several collections' standing as one: read, and whole, where each is; out of date, failed or missing where any is.
fn standing_of_all<'a>(views: impl Iterator<Item = Option<&'a CollectionView>>) -> HeldPart {
    let each: Vec<HeldPart> = views.map(standing_of).collect();
    HeldPart {
        read: each.iter().all(|one| one.read),
        whole: each.iter().all(|one| one.whole),
        stale: each.iter().any(|one| one.stale),
        failed: each.iter().any(|one| one.failed),
        missing: each.iter().any(|one| one.missing),
    }
}

fn cards_in(view: Option<&CollectionView>) -> Vec<Shown> {
    view.map(|view| {
        view.members
            .iter()
            .filter(|member| member.kind() == ObjectKind::Card)
            .cloned()
            .collect()
    })
    .unwrap_or_default()
}

/// A project's board: its own calls, its open cards oldest first, its settled cards newest first, and how many settled.
#[derive(Clone, Debug)]
pub struct Board {
    pub own: Option<Shown>,
    pub open: Vec<Shown>,
    pub settled: Vec<Shown>,
    /// How many tasks it has settled, as its project is listed; none before the projects are read.
    pub settled_total: Option<i64>,
    pub open_held: HeldPart,
    pub settled_held: HeldPart,
}

/// A project's board, from its open and settled cards held and its project.
pub fn board(project_id: impl Into<String>) -> Selector<Board> {
    let project_id: String = project_id.into();
    let (open, settled) = (
        CollectionKey::open(project_id.clone()).name(),
        CollectionKey::settled(project_id.clone()).name(),
    );
    let id = project_id.clone();
    Selector::new(
        move |snapshot| {
            vec![
                Part::of_view(snapshot.collections.get(&open)),
                Part::of_view(snapshot.collections.get(&settled)),
                Part::of_object(snapshot.projects.get(&project_id)),
            ]
        },
        move |parts| {
            let cards = cards_in(parts[0].view());
            let mut settled = cards_in(parts[1].view());
            // Held oldest first, as every collection is; shown newest first.
            settled.reverse();
            Board {
                // The project's own card has the project's id.
                own: cards.iter().find(|card| card.id() == id).cloned(),
                open: cards
                    .iter()
                    .filter(|card| card.has_task())
                    .cloned()
                    .collect(),
                settled,
                settled_total: parts[2]
                    .object()
                    .and_then(|project| project.settled_total()),
                open_held: standing_of(parts[0].view()),
                settled_held: standing_of(parts[1].view()),
            }
        },
    )
}

/// A call that waits on the person, with the card it waits on: a task's, or a project's own.
#[derive(Clone, Debug)]
pub struct HomeCall {
    pub card: Shown,
    /// Which of the card's calls it is.
    pub index: usize,
}

impl HomeCall {
    pub fn call(&self) -> &Value {
        &self.card.calls()[self.index]
    }
}

/// Home: every card held that it shows, across the projects, oldest first, and the calls that wait on the person.
#[derive(Clone, Debug)]
pub struct HomeScreen {
    pub cards: Vec<Shown>,
    pub calls: Vec<HomeCall>,
    /// How much of it is held: the projects, and the open cards of each project listed.
    pub held: HeldPart,
}

/// Text in the order the person's language sorts it, as the TypeScript store's `localeCompare` puts it (ICU's, in V8 and
/// in JavaScriptCore): English's, which is Unicode's own, case and accents after the letters, `_` before `-`.
static COLLATOR: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
    Collator::try_new(Default::default(), CollatorOptions::default())
        .expect("the collator's data is compiled in")
});

/// Two texts in the order the person's language sorts them (`localeCompare`).
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    COLLATOR.compare(a, b)
}

/// Oldest first by when each task was made, then by id, each in the person's language's order (`localeCompare`).
fn by_made(a: &Shown, b: &Shown) -> Ordering {
    COLLATOR
        .compare(
            a.task_created_at().unwrap_or(""),
            b.task_created_at().unwrap_or(""),
        )
        .then_with(|| COLLATOR.compare(a.id(), b.id()))
}

/// Home, from the projects and the cards of every project whose open cards are held: a task's card where the
/// workspace says Home shows it (`onHome`); the calls of those, and of each card of no task.
pub fn home() -> Selector<HomeScreen> {
    Selector::new(
        |snapshot| {
            let projects = snapshot.collections.get("projects");
            let mut parts = vec![
                Part::Objects(snapshot.cards.clone()),
                Part::of_view(projects),
            ];
            for member in projects
                .map(|view| view.members.as_slice())
                .unwrap_or_default()
            {
                parts.push(Part::of_view(
                    snapshot
                        .collections
                        .get(&CollectionKey::open(member.id()).name()),
                ));
            }
            parts
        },
        |parts| {
            let Part::Objects(cards) = &parts[0] else {
                unreachable!("Home's first input is the cards")
            };
            let mut all: Vec<Shown> = cards.values().cloned().collect();
            all.sort_by(by_made);
            HomeScreen {
                cards: all
                    .iter()
                    .filter(|card| card.on_home() && card.has_task())
                    .cloned()
                    .collect(),
                calls: all
                    .iter()
                    .filter(|card| card.on_home() || !card.has_task())
                    .flat_map(|card| {
                        (0..card.calls().len()).map(|index| HomeCall {
                            card: card.clone(),
                            index,
                        })
                    })
                    .collect(),
                held: standing_of_all(parts[1..].iter().map(Part::view)),
            }
        },
    )
}

/// A thread's items, in order: those this client can show, from where what is held begins.
#[derive(Clone, Debug)]
pub struct Thread {
    /// Its items held, each an item object whose `item` this client can show.
    pub items: Vec<Shown>,
    pub held: HeldPart,
    /// The conversation's version, as read: a page read at another is of another conversation.
    pub version: Option<i64>,
    /// Every item of it the store has, by id, held or not.
    pub by_id: Arc<ShownById>,
}

/// A thread, from its items held.
pub fn thread(thread_id: impl Into<String>) -> Selector<Thread> {
    let thread_id: String = thread_id.into();
    let name = CollectionKey::items(thread_id.clone()).name();
    Selector::new(
        move |snapshot| {
            vec![
                Part::of_view(snapshot.collections.get(&name)),
                snapshot
                    .items
                    .get(&thread_id)
                    .map_or(Part::None, |by_id| Part::Objects(by_id.clone())),
            ]
        },
        |parts| {
            let view = parts[0].view();
            Thread {
                items: view
                    .map(|view| {
                        view.members
                            .iter()
                            .filter(|member| {
                                member.kind() == ObjectKind::Item && member.item().is_some()
                            })
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default(),
                held: standing_of(view),
                version: view.and_then(|view| view.version),
                by_id: match &parts[1] {
                    Part::Objects(by_id) => by_id.clone(),
                    _ => Arc::default(),
                },
            }
        },
    )
}

/// Cards by id, as a coordinator's conversation shows each task it made: whichever the store holds, from any project's
/// collection; none for one it holds none of.
pub fn cards_by_id(ids: Vec<String>) -> Selector<Vec<Option<Shown>>> {
    Selector::new(
        move |snapshot| {
            ids.iter()
                .map(|id| Part::of_object(snapshot.cards.get(id)))
                .collect()
        },
        |parts| parts.iter().map(|part| part.object().cloned()).collect(),
    )
}

/// The presses held, by command: a screen that shows a press as on its way reads it.
pub fn presses_held() -> Selector<IndexSet<String>> {
    Selector::new(
        |snapshot| vec![Part::Presses(snapshot.presses.clone())],
        |parts| match &parts[0] {
            Part::Presses(presses) => presses.iter().cloned().collect(),
            _ => IndexSet::new(),
        },
    )
}

/// How many selectors of each store are kept made: past these, the one asked for longest ago is made again when asked.
const VIEWS_KEPT: usize = 256;

/// Each screen's selector of a store, made once for its key.
#[derive(Default)]
pub struct Screens {
    views: Mutex<IndexMap<String, Arc<dyn Any + Send + Sync>>>,
}

impl Screens {
    fn once<A: Send + Sync + 'static>(
        &self,
        name: String,
        make: impl FnOnce() -> Selector<A>,
    ) -> Arc<Selector<A>> {
        let mut views = self
            .views
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let view = match views
            .shift_remove(&name)
            .and_then(|view| view.downcast::<Selector<A>>().ok())
        {
            Some(view) => view,
            None => Arc::new(make()),
        };
        // The newest asked last, so the one asked for longest ago goes first.
        views.insert(name, view.clone());
        while views.len() > VIEWS_KEPT {
            views.shift_remove_index(0);
        }
        view
    }

    pub fn board(&self, project_id: &str) -> Arc<Selector<Board>> {
        self.once(format!("board {project_id}"), || board(project_id))
    }

    pub fn home(&self) -> Arc<Selector<HomeScreen>> {
        self.once("home".into(), home)
    }

    pub fn thread(&self, thread_id: &str) -> Arc<Selector<Thread>> {
        self.once(format!("thread {thread_id}"), || thread(thread_id))
    }

    pub fn cards_by_id(&self, ids: &[String]) -> Arc<Selector<Vec<Option<Shown>>>> {
        self.once(format!("cards {}", ids.join(" ")), || {
            cards_by_id(ids.to_vec())
        })
    }

    pub fn presses_held(&self) -> Arc<Selector<IndexSet<String>>> {
        self.once("presses".into(), presses_held)
    }
}
