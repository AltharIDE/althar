//! Objects and events as a workspace sends them, in its shape, for the store's own tests (tests/support/objects.ts),
//! and waiting until the store is current (tests/support/idle.ts).
#![allow(dead_code)]

use std::sync::Arc;

use althar_store::store::{Edit, Made, Need, Store, Want};
use althar_store::sync::{Driver, GATHER, Workspace};
use althar_store::testing::{
    BoardTask, FakeWorkspace, TestRuntime, board_task, kept_object, listed_project, message,
    object, task_card, words_of,
};
use althar_store::wire::{
    Changed, CollectionAsk, CollectionKey, CollectionPlace, CollectionRead, CollectionsRead,
    FeedObject, FeedPosition, FeedPositions, GoneObject, HeardEvent, KeptObject, ObjectKind,
    PlaceTerm, Restart, Since,
};
use serde_json::Value;

/// A place's checkpoint, as a change's at that cursor has it (`changed`).
pub fn checkpoint_of(n: i64) -> String {
    format!("{n:032x}")
}

pub const HOME: &str = "home_00000000000000000000000000000001";
pub const PROJECT: &str = "proj_00000000000000000000000000000002";
pub const OTHER: &str = "proj_00000000000000000000000000000003";
pub const THREAD: &str = "thread_a";

pub fn command_of(n: i64) -> String {
    format!("cmd_{n:032x}")
}

/// What a card says beyond its id and where it was made.
#[derive(Default)]
pub struct CardMore<'a> {
    pub project_id: Option<&'a str>,
    pub title: Option<&'a str>,
    pub created_at: Option<&'a str>,
    pub settled_at: Option<&'a str>,
}

pub fn card_json(id: &str, at: i64, more: CardMore<'_>) -> Value {
    let suffix = &id[id.len().saturating_sub(2)..];
    let created_at = more.created_at.map_or_else(
        || format!("2026-01-01T00:00:{suffix:0>2}.000Z"),
        str::to_owned,
    );
    task_card(
        more.project_id.unwrap_or(PROJECT),
        at,
        board_task(BoardTask {
            id,
            thread_id: &format!("thread_{id}"),
            title: more.title.unwrap_or(id),
            created_at: &created_at,
            settled_at: more.settled_at,
        }),
        Vec::new(),
    )
}

pub fn card(id: &str, at: i64) -> FeedObject {
    object(card_json(id, at, CardMore::default()))
}

pub fn card_with(id: &str, at: i64, more: CardMore<'_>) -> FeedObject {
    object(card_json(id, at, more))
}

pub fn titled(id: &str, at: i64, title: &str) -> FeedObject {
    card_with(
        id,
        at,
        CardMore {
            title: Some(title),
            ..CardMore::default()
        },
    )
}

pub fn settled_card(id: &str, at: i64, settled_at: &str) -> FeedObject {
    card_with(
        id,
        at,
        CardMore {
            settled_at: Some(settled_at),
            ..CardMore::default()
        },
    )
}

/// What an item says beyond its id, its place and where it was made.
#[derive(Default)]
pub struct ItemMore<'a> {
    pub thread_id: Option<&'a str>,
    pub text: Option<&'a str>,
    pub withdrawn: bool,
}

pub fn item(id: &str, sequence: i64, at: i64) -> FeedObject {
    item_with(id, sequence, at, ItemMore::default())
}

pub fn item_with(id: &str, sequence: i64, at: i64, more: ItemMore<'_>) -> FeedObject {
    object(message(
        id,
        more.thread_id.unwrap_or(THREAD),
        sequence,
        at,
        more.text.unwrap_or(id),
        more.withdrawn,
    ))
}

/// What a project says beyond its id and where it was made.
#[derive(Default)]
pub struct ProjectMore<'a> {
    pub name: Option<&'a str>,
    pub coordinator: Option<&'a str>,
    pub settled_total: i64,
}

pub fn project(id: &str, at: i64) -> FeedObject {
    project_with(id, at, ProjectMore::default())
}

pub fn project_with(id: &str, at: i64, more: ProjectMore<'_>) -> FeedObject {
    object(listed_project(
        id,
        at,
        more.name.unwrap_or(id),
        more.coordinator,
        more.settled_total,
    ))
}

pub fn gone(of: &str, id: &str, at: i64) -> FeedObject {
    FeedObject::Gone(GoneObject {
        of: of.to_owned(),
        id: id.to_owned(),
        at,
    })
}

/// The object a feed object is, where it shows.
pub fn kept(one: &FeedObject) -> Arc<KeptObject> {
    match one {
        FeedObject::Kept(kept) => kept.clone(),
        FeedObject::Gone(_) => panic!("a gone object"),
    }
}

/// A change on a log: by default a task's card's, on the project's log, at its own place there.
pub struct Change {
    changed: Changed,
    log: Option<String>,
}

pub fn changed(cursor: i64) -> Change {
    Change {
        changed: Changed {
            cursor,
            log: String::new(),
            sequence: cursor,
            checkpoint: checkpoint_of(cursor),
            aggregate_type: "card".into(),
            aggregate_id: "task_01".into(),
            project_id: Some(PROJECT.into()),
            thread_id: None,
            objects: None,
            command: None,
            renamed_to: None,
            renamed_by_agent: None,
        },
        log: None,
    }
}

impl Change {
    pub fn log(mut self, log: &str) -> Change {
        self.log = Some(log.into());
        self
    }

    pub fn sequence(mut self, sequence: i64) -> Change {
        self.changed.sequence = sequence;
        self
    }

    pub fn checkpoint(mut self, checkpoint: &str) -> Change {
        self.changed.checkpoint = checkpoint.into();
        self
    }

    pub fn aggregate_type(mut self, aggregate_type: &str) -> Change {
        self.changed.aggregate_type = aggregate_type.into();
        self
    }

    pub fn aggregate_id(mut self, aggregate_id: &str) -> Change {
        self.changed.aggregate_id = aggregate_id.into();
        self
    }

    pub fn project(mut self, project_id: Option<&str>) -> Change {
        self.changed.project_id = project_id.map(str::to_owned);
        self
    }

    pub fn thread(mut self, thread_id: &str) -> Change {
        self.changed.thread_id = Some(thread_id.into());
        self
    }

    pub fn objects(mut self, objects: Vec<FeedObject>) -> Change {
        self.changed.objects = Some(objects);
        self
    }

    pub fn command(mut self, command: &str) -> Change {
        self.changed.command = Some(command.into());
        self
    }

    /// Sent to a watch that doesn't follow its thread: without its objects.
    pub fn unsent(mut self) -> Change {
        self.changed.objects = None;
        self
    }

    pub fn heard(self) -> HeardEvent {
        let mut changed = self.changed;
        changed.log = self
            .log
            .or_else(|| changed.project_id.clone())
            .unwrap_or_else(|| PROJECT.into());
        HeardEvent::Changed(changed)
    }
}

/// A message said on the thread, and its item, as the feed sends it to a watch that follows the thread.
pub fn said(cursor: i64, one: &FeedObject) -> Change {
    let kept = kept(one);
    changed(cursor)
        .aggregate_type("user_input")
        .aggregate_id(kept.id())
        .thread(kept.thread_id().expect("an item's thread"))
        .objects(vec![one.clone()])
}

/// A log the workspace can't go on with.
pub fn restarted(log: &str, why: &str, position: Option<FeedPosition>) -> HeardEvent {
    HeardEvent::SnapshotRequired(Restart {
        log: log.into(),
        why: why.into(),
        position,
    })
}

/// An answer to a read, at a cursor, with every log where it stood.
pub fn answer(cursor: i64, collections: Vec<CollectionRead>) -> CollectionsRead {
    CollectionsRead {
        cursor,
        positions: FeedPositions {
            workspace_id: HOME.into(),
            logs: vec![FeedPosition {
                log: PROJECT.into(),
                sequence: cursor,
                checkpoint: if cursor == 0 {
                    None
                } else {
                    Some(checkpoint_of(cursor))
                },
            }],
        },
        collections,
    }
}

pub fn range(members: Vec<FeedObject>) -> CollectionRead {
    CollectionRead::Range {
        members,
        from: None,
        version: None,
        log: Some(PROJECT.into()),
        restarted: None,
    }
}

/// What a range says beyond its members.
pub trait Ranged {
    fn starting(self, from: CollectionPlace) -> Self;
    fn version(self, version: i64) -> Self;
    fn log(self, log: Option<&str>) -> Self;
}

impl Ranged for CollectionRead {
    fn starting(mut self, place: CollectionPlace) -> Self {
        if let CollectionRead::Range { from, .. } = &mut self {
            *from = Some(place);
        }
        self
    }

    fn version(mut self, to: i64) -> Self {
        if let CollectionRead::Range { version, .. } | CollectionRead::Changes { version, .. } =
            &mut self
        {
            *version = Some(to);
        }
        self
    }

    fn log(mut self, to: Option<&str>) -> Self {
        if let CollectionRead::Range { log, .. } | CollectionRead::Changes { log, .. } = &mut self {
            *log = to.map(str::to_owned);
        }
        self
    }
}

pub fn changes(members: Vec<FeedObject>, version: i64) -> CollectionRead {
    CollectionRead::Changes {
        members,
        version: Some(version),
        log: Some(PROJECT.into()),
    }
}

/// A term of a place: words or a number.
pub trait Term {
    fn term(self) -> PlaceTerm;
}

impl Term for &str {
    fn term(self) -> PlaceTerm {
        PlaceTerm::Text(self.into())
    }
}

impl Term for i32 {
    fn term(self) -> PlaceTerm {
        PlaceTerm::Number(f64::from(self))
    }
}

#[macro_export]
macro_rules! place {
    ($($term:expr),* $(,)?) => { vec![$($crate::support::Term::term($term)),*] };
}

pub fn ask(key: CollectionKey) -> CollectionAsk {
    CollectionAsk::newest(key)
}

pub fn items() -> CollectionAsk {
    ask(CollectionKey::items(THREAD))
}

pub fn open() -> CollectionAsk {
    ask(CollectionKey::open(PROJECT))
}

pub fn settled() -> CollectionAsk {
    ask(CollectionKey::settled(PROJECT))
}

pub fn projects() -> CollectionAsk {
    ask(CollectionKey::Projects)
}

/// What moved in a collection since a change, as a client asks it.
pub fn since(key: CollectionKey, cursor: i64, version: Option<i64>) -> CollectionAsk {
    CollectionAsk {
        key,
        limit: None,
        before: None,
        since: Some(Since { cursor, version }),
    }
}

/// An older page of a collection, before a place.
pub fn before(key: CollectionKey, place: CollectionPlace) -> CollectionAsk {
    CollectionAsk {
        key,
        limit: None,
        before: Some(place),
        since: None,
    }
}

pub fn newest(key: &CollectionKey) -> Option<Need> {
    Some(Need {
        key: key.clone(),
        want: Want::Newest,
    })
}

pub fn wants_since(key: &CollectionKey, cursor: i64, version: Option<i64>) -> Option<Need> {
    Some(Need {
        key: key.clone(),
        want: Want::Since { cursor, version },
    })
}

/// A press that renames a card, over whatever the workspace last said of it.
pub fn renaming(id: &str, title: &str) -> Edit {
    let title = title.to_owned();
    Edit::new(ObjectKind::Card, id, move |synced| {
        let synced = synced?;
        if !synced.has_task() {
            return None;
        }
        let renamed = synced.with(|json| {
            if let Some(Value::Object(task)) = json.get_mut("task") {
                task.insert("title".into(), Value::String(title.clone()));
            }
        });
        renamed.ok().map(Arc::new)
    })
}

/// A press that sends a message, shown on its way as the item it makes; tied to the workspace's own by its words,
/// where asked.
pub fn sending(one: &FeedObject, by_words: bool) -> Edit {
    let shown = kept(one);
    let words = words_of(&shown).map(str::to_owned);
    let made = if by_words {
        Made::As(Arc::new(move |object: &KeptObject| {
            words_of(object).map(str::to_owned) == words
        }))
    } else {
        Made::ByCause
    };
    let to = shown.clone();
    Edit::new(ObjectKind::Item, shown.id(), move |_| Some(to.clone())).made(made)
}

/// A press that hides a card.
pub fn hiding(id: &str) -> Edit {
    Edit::new(ObjectKind::Card, id, |_| None)
}

/// A card's title, or any other object's id.
pub fn title_of(member: &KeptObject) -> String {
    match member.task() {
        Some(task) => task
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        None => member.id().to_owned(),
    }
}

pub fn titles<'a>(members: impl IntoIterator<Item = &'a Arc<KeptObject>>) -> Vec<String> {
    members.into_iter().map(|member| title_of(member)).collect()
}

pub fn titles_of(store: &Store, name: &str) -> Vec<String> {
    store
        .snapshot()
        .collections
        .get(name)
        .map(|view| titles(&view.members))
        .unwrap_or_default()
}

/// Objects as JSON, to hold what a screen shows to what a read gives.
pub fn json_of<'a>(members: impl IntoIterator<Item = &'a Arc<KeptObject>>) -> Vec<Value> {
    members.into_iter().map(|member| member.to_json()).collect()
}

pub fn fresh_json(members: &[FeedObject]) -> Vec<Value> {
    members.iter().map(FeedObject::to_json).collect()
}

/// A kept object, read from its JSON.
pub fn shown(value: Value) -> Arc<KeptObject> {
    kept_object(value)
}

/// Waits on the test's clock until the store is current with what the workspace sent: every watch has taken what it
/// was sent, and no read is gathered or under way. A gather waits its moment out on the clock, which this moves on by
/// that moment alone, so a test's other waits stay its own.
pub fn idle<W: Workspace>(driver: &Driver<W>, fake: &FakeWorkspace, runtime: &TestRuntime) {
    let mut quiet = 0;
    let mut round = 0;
    while round < 2_000 && quiet < 8 {
        runtime.run();
        let busy = driver.busy();
        if busy.gathering {
            quiet = 0;
            runtime.adjust(GATHER);
        } else {
            quiet = if !busy.reading && fake.drained() {
                quiet + 1
            } else {
                0
            };
        }
        round += 1;
    }
    assert!(quiet >= 8, "The store never settled");
}

/// The workspace sends what changed, and the store takes it.
pub fn delivered<W: Workspace>(driver: &Driver<W>, fake: &FakeWorkspace, runtime: &TestRuntime) {
    fake.deliver();
    idle(driver, fake, runtime);
}

/// A screen holds a collection, and the store reads what it lacks: its read waits out the moment on the test's clock.
pub fn held<W: Workspace>(
    driver: &Driver<W>,
    fake: &FakeWorkspace,
    runtime: &TestRuntime,
    key: CollectionKey,
) {
    runtime.start(driver.hold(key));
    idle(driver, fake, runtime);
}
