//! The Rust store held to the TypeScript one: each vector in tests/vectors is a seeded run of the TypeScript store as its
//! oracle drives it (apps/native/scripts/storeVectors.ts says how they are made and what they hold). This replays every
//! call it records on a Rust store, and requires the same of it: what each call gave, whether it moved the snapshot,
//! and after each step how many times the stores told their listeners, what moved in the snapshot, each screen's view
//! that moved, and what the store says of itself. The scripted vector is a run written out by hand, of what the seeded
//! ones come to rarely or never.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use althar_store::screens::{self, Board, HomeScreen, Selector, Thread};
use althar_store::store::{
    CollectionView, Edit, KeptChanges, KeptCollection, KeptEntry, KeptState, Made, Need, Press,
    Projections, Shown, ShownById, Snapshot, Start, Store, Want,
};
use althar_store::wire::{
    CollectionAsk, CollectionKey, CollectionPlace, CollectionsRead, FeedPositions, HeardEvent,
    KeptObject, ObjectKind,
};
use indexmap::{IndexMap, IndexSet};
use serde_json::{Map, Value, json};

/* ---- Reading a vector ----------------------------------------------------------------------------------------- */

/// The text with each short id padded back to its 32 hex digits (`~1f` for `0000…001f`).
fn expand(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        let mut hex = String::new();
        while let Some(&digit) = chars.peek() {
            if !digit.is_ascii_hexdigit() || digit.is_ascii_uppercase() {
                break;
            }
            hex.push(digit);
            chars.next();
        }
        out.push_str(&"0".repeat(32 - hex.len()));
        out.push_str(&hex);
    }
    out
}

/// The table's entries, each read whole: one written as changes to one before it, made from that one.
fn table(entries: &[Value]) -> Vec<Value> {
    let mut values: Vec<Value> = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = entry.as_array().expect("an entry is an array");
        if entry.len() == 1 {
            values.push(entry[0].clone());
            continue;
        }
        let mut value = values[entry[0].as_u64().expect("a base") as usize].clone();
        for set in entry[1].as_array().expect("sets") {
            let path = set[0].as_array().expect("a path");
            *at_path(&mut value, path) = set[1].clone();
        }
        for path in entry[2].as_array().expect("dels") {
            let path = path.as_array().expect("a path");
            let (last, parent) = path.split_last().expect("a path to take away");
            let parent = at_path(&mut value, parent);
            parent
                .as_object_mut()
                .expect("an object")
                .remove(last.as_str().expect("a key"));
        }
        values.push(value);
    }
    values
}

fn at_path<'a>(value: &'a mut Value, path: &[Value]) -> &'a mut Value {
    path.iter().fold(value, |value, segment| match segment {
        Value::String(key) => value
            .as_object_mut()
            .expect("an object")
            .entry(key.clone())
            .or_insert(Value::Null),
        Value::Number(index) => {
            &mut value.as_array_mut().expect("an array")[index.as_u64().expect("an index") as usize]
        }
        _ => panic!("a path is keys and indexes"),
    })
}

/// A vector, read.
struct Vector {
    seed: u64,
    table: Vec<Value>,
    steps: Vec<Value>,
}

fn read_vector(path: &Path) -> Vector {
    let text = expand(&fs::read_to_string(path).expect("a vector"));
    let value: Value = serde_json::from_str(&text).expect("a vector is JSON");
    Vector {
        seed: value["seed"].as_u64().expect("a seed"),
        table: table(value["table"].as_array().expect("a table")),
        steps: value["steps"].as_array().expect("steps").clone(),
    }
}

/* ---- What the store is given, from the vector ----------------------------------------------------------------- */

impl Vector {
    fn value(&self, reference: &Value) -> Value {
        self.table[reference.as_u64().expect("a reference") as usize].clone()
    }

    fn object(&self, reference: &Value) -> Arc<KeptObject> {
        Arc::new(KeptObject::from_json(self.value(reference)).expect("an object the store keeps"))
    }

    fn values(&self, references: &Value) -> Value {
        Value::Array(
            references
                .as_array()
                .expect("references")
                .iter()
                .map(|one| self.value(one))
                .collect(),
        )
    }

    fn ask(&self, ask: &Value) -> CollectionAsk {
        CollectionAsk {
            key: key(&ask["k"]),
            limit: ask.get("limit").and_then(Value::as_i64),
            before: ask
                .get("before")
                .map(|before| serde_json::from_value(before.clone()).expect("a place")),
            since: ask
                .get("since")
                .map(|since| serde_json::from_value(since.clone()).expect("a since")),
        }
    }

    fn asks(&self, asks: &Value) -> Vec<CollectionAsk> {
        asks.as_array()
            .expect("asks")
            .iter()
            .map(|ask| self.ask(ask))
            .collect()
    }

    fn event(&self, event: &Value) -> HeardEvent {
        let wire = match event {
            Value::Array(change) => {
                let mut wire = json!({
                    "_tag": "Changed",
                    "cursor": change[0], "log": change[1], "sequence": change[2], "checkpoint": change[3],
                    "aggregateType": change[4], "aggregateId": change[5], "projectId": change[6], "threadId": change[7],
                });
                if !change[8].is_null() {
                    wire["objects"] = self.values(&change[8]);
                }
                if !change[9].is_null() {
                    wire["command"] = change[9].clone();
                }
                wire
            }
            other => other.clone(),
        };
        serde_json::from_value(wire).expect("an event the feed sends")
    }

    fn answer(&self, answer: &Value) -> CollectionsRead {
        let collections: Vec<Value> = answer["collections"]
            .as_array()
            .expect("collections")
            .iter()
            .map(|one| {
                let mut one = one.clone();
                if let Some(members) = one.get("members").cloned() {
                    one["members"] = self.values(&members);
                }
                one
            })
            .collect();
        let wire = json!({ "cursor": answer["cursor"], "positions": self.value(&answer["positions"]), "collections": collections });
        serde_json::from_value(wire).expect("an answer the workspace gives")
    }

    fn positions(&self, reference: &Value) -> Option<FeedPositions> {
        (!reference.is_null())
            .then(|| serde_json::from_value(self.value(reference)).expect("positions"))
    }

    fn kept(&self, kept: &Value) -> KeptState {
        KeptState {
            positions: self.positions(&kept["p"]),
            cursor: kept["c"].as_i64().expect("a cursor"),
            projections: projections(&kept["j"]),
            objects: kept["o"]
                .as_array()
                .expect("objects")
                .iter()
                .map(|one| KeptEntry {
                    object: self.object(&one[0]),
                    holds: one[1].as_i64().expect("holds"),
                })
                .collect(),
            collections: kept["cl"]
                .as_array()
                .expect("collections")
                .iter()
                .map(kept_collection)
                .collect(),
        }
    }

    /// A press from what the exporter made: a rename, one that waits until it shows, a message sent, a card hidden.
    fn press(&self, press: &Value) -> Press {
        let edits = press["e"]
            .as_array()
            .expect("edits")
            .iter()
            .map(|spec| {
                let id = spec["id"].as_str().expect("an id").to_owned();
                if let Some(title) = spec.get("rename").and_then(Value::as_str) {
                    let edit = Edit::new(ObjectKind::Card, id, renaming(title.to_owned()));
                    match spec.get("until").and_then(Value::as_str) {
                        Some(until) => {
                            let until = until.to_owned();
                            edit.until(move |synced| title_of(synced) == Some(until.as_str()))
                        }
                        None => edit,
                    }
                } else if spec.get("hide").is_some() {
                    Edit::new(ObjectKind::Card, id, |_| None)
                } else {
                    let mine = self.object(&spec["send"]);
                    let words = words_of(&mine).expect("a message").to_owned();
                    let made = match spec["made"].as_str() {
                        Some("words") => Made::As(Arc::new(move |object: &KeptObject| {
                            words_of(object) == Some(words.as_str())
                        })),
                        _ => Made::ByCause,
                    };
                    Edit::new(ObjectKind::Item, id, move |_| Some(mine.clone())).made(made)
                }
            })
            .collect();
        Press {
            command_id: press["c"].as_str().expect("a command").to_owned(),
            edits,
        }
    }
}

fn key(name: &Value) -> CollectionKey {
    CollectionKey::from_name(name.as_str().expect("a collection's name")).expect("a collection")
}

fn projections(value: &Value) -> Projections {
    serde_json::from_value(value.clone()).expect("projections")
}

fn kept_collection(one: &Value) -> KeptCollection {
    KeptCollection {
        key: key(&one[0]),
        from: (!one[1].is_null())
            .then(|| Arc::new(serde_json::from_value(one[1].clone()).expect("a place"))),
        version: one[2].as_i64(),
        log: one[3].as_str().map(str::to_owned),
        as_of: one[4].as_i64().expect("as of"),
        stale_from: one[5].as_i64(),
    }
}

fn title_of(object: &KeptObject) -> Option<&str> {
    object
        .task()
        .and_then(|task| task.get("title"))
        .and_then(Value::as_str)
}

fn words_of(object: &KeptObject) -> Option<&str> {
    let item = object.item()?;
    (item["kind"] == "user_message")
        .then(|| item["content"]["text"].as_str())
        .flatten()
}

fn renaming(
    title: String,
) -> impl Fn(Option<&Arc<KeptObject>>) -> Option<Arc<KeptObject>> + Send + Sync {
    move |synced| {
        let synced =
            synced.filter(|object| object.kind() == ObjectKind::Card && object.has_task())?;
        Some(Arc::new(
            synced
                .with(|json| json["task"]["title"] = Value::String(title.clone()))
                .expect("a card"),
        ))
    }
}

/* ---- What the store gives, as the vector says it -------------------------------------------------------------- */

fn place_value(place: &CollectionPlace) -> Value {
    serde_json::to_value(place).expect("a place")
}

fn need(need: Option<Need>) -> Value {
    match need.map(|need| need.want) {
        None => Value::Null,
        Some(Want::Newest) => json!("newest"),
        Some(Want::Older { before }) => json!(["older", place_value(&before)]),
        Some(Want::Since { cursor, version }) => json!(["since", cursor, version]),
    }
}

fn positions_value(positions: Option<FeedPositions>) -> Value {
    positions.map_or(Value::Null, |positions| {
        serde_json::to_value(positions).expect("positions")
    })
}

fn collection_value(one: &KeptCollection) -> Value {
    json!([
        one.key.name(),
        one.from.as_deref().map(place_value),
        one.version,
        one.log,
        one.as_of,
        one.stale_from
    ])
}

fn changes_value(changes: &KeptChanges) -> Value {
    json!({
        "w": changes.whole,
        "p": positions_value(changes.positions.clone()),
        "c": changes.cursor,
        "j": changes.projections,
        "o": changes.objects.iter().map(|entry| json!([entry.object.to_json(), entry.holds])).collect::<Vec<_>>(),
        "og": changes.objects_gone,
        "cl": changes.collections.iter().map(collection_value).collect::<Vec<_>>(),
        "cg": changes.collections_gone,
    })
}

impl Vector {
    /// What the exporter wrote of what `keep` gave, with each object and positions in place of its reference.
    fn changes(&self, out: &Value) -> Value {
        let mut out = out.clone();
        if !out["p"].is_null() {
            out["p"] = self.value(&out["p"]);
        }
        for one in out["o"].as_array_mut().expect("objects") {
            one[0] = self.value(&one[0]);
        }
        out
    }
}

fn bits(part: (bool, bool, bool, bool, bool)) -> Value {
    let (read, whole, stale, failed, missing) = part;
    Value::String(
        [read, whole, stale, failed, missing]
            .iter()
            .map(|one| if *one { '1' } else { '0' })
            .collect(),
    )
}

fn held_bits(part: &screens::HeldPart) -> Value {
    bits((part.read, part.whole, part.stale, part.failed, part.missing))
}

fn start_value(from: &Start) -> Value {
    match from {
        Start::Unread => Value::Bool(false),
        Start::Whole => Value::Null,
        Start::At(place) => place_value(place),
    }
}

fn view_value(view: &CollectionView) -> Value {
    json!([
        view.members
            .iter()
            .map(|member| member.to_json())
            .collect::<Vec<_>>(),
        start_value(&view.from),
        bits((view.read, view.whole, view.stale, view.failed, view.missing)),
        view.version,
    ])
}

/// FNV-1a over the keys in order, as the exporter hashes them.
fn order_of<'a>(keys: impl Iterator<Item = &'a String>) -> u32 {
    let text = keys.map(String::as_str).collect::<Vec<_>>().join("\n");
    text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// A map of the snapshot that moved, as the exporter says it: its order, the entries whose identity moved, the keys
/// gone; none where it is the same map.
fn delta<V>(
    before: &Arc<IndexMap<String, V>>,
    now: &Arc<IndexMap<String, V>>,
    same: impl Fn(&V, &V) -> bool,
    encode: impl Fn(&V, Option<&V>) -> Value,
) -> Option<Value> {
    if Arc::ptr_eq(before, now) {
        return None;
    }
    let mut sets = Map::new();
    for (key, value) in now.iter() {
        let was = before.get(key);
        if !was.is_some_and(|was| same(was, value)) {
            sets.insert(key.clone(), encode(value, was));
        }
    }
    let gone: Vec<&String> = before
        .keys()
        .filter(|key| !now.contains_key(*key))
        .collect();
    Some(json!({ "o": order_of(now.keys()), "s": sets, "d": gone }))
}

fn objects_delta(before: &Arc<ShownById>, now: &Arc<ShownById>) -> Option<Value> {
    delta(before, now, Arc::ptr_eq, |object, _| object.to_json())
}

fn snapshot_delta(before: &Snapshot, now: &Snapshot) -> Value {
    let mut snap = Map::new();
    if let Some(cards) = objects_delta(&before.cards, &now.cards) {
        snap.insert("cards".into(), cards);
    }
    if let Some(projects) = objects_delta(&before.projects, &now.projects) {
        snap.insert("projects".into(), projects);
    }
    let items = delta(&before.items, &now.items, Arc::ptr_eq, |by_id, was| {
        objects_delta(was.unwrap_or(&Arc::default()), by_id).unwrap_or(Value::Null)
    });
    if let Some(items) = items {
        snap.insert("items".into(), items);
    }
    if let Some(collections) = delta(
        &before.collections,
        &now.collections,
        Arc::ptr_eq,
        |view, _| view_value(view),
    ) {
        snap.insert("collections".into(), collections);
    }
    if !Arc::ptr_eq(&before.presses, &now.presses) {
        snap.insert("presses".into(), json!(*now.presses));
    }
    Value::Object(snap)
}

impl Vector {
    /// What the exporter wrote of a snapshot's moves, with each object in place of its reference.
    fn snap(&self, snap: &Value) -> Value {
        let mut snap = snap.clone();
        let Some(maps) = snap.as_object_mut() else {
            return snap;
        };
        for (name, map) in maps.iter_mut() {
            if name == "presses" {
                continue;
            }
            for (_, value) in map["s"].as_object_mut().expect("sets").iter_mut() {
                *value = match name.as_str() {
                    "cards" | "projects" => self.value(value),
                    "items" => self.objects_moved(value),
                    _ => {
                        let mut view = value.clone();
                        view[0] = self.values(&value[0]);
                        view
                    }
                };
            }
        }
        snap
    }

    fn objects_moved(&self, moved: &Value) -> Value {
        let mut moved = moved.clone();
        for (_, value) in moved["s"].as_object_mut().expect("sets").iter_mut() {
            *value = self.value(value);
        }
        moved
    }
}

/* ---- Each screen's view, as the exporter reads it ------------------------------------------------------------- */

enum View {
    Home(Selector<HomeScreen>),
    Presses(Selector<IndexSet<String>>),
    Cards(Selector<Vec<Option<Shown>>>),
    Board(Selector<Board>),
    Thread(String, Selector<Thread>),
}

/// What a view gave last, by what it is: a screen keeps one it was given again.
enum Last {
    Home(Arc<HomeScreen>),
    Presses(Arc<IndexSet<String>>),
    Cards(Arc<Vec<Option<Shown>>>),
    Board(Arc<Board>),
    Thread(Arc<Thread>),
}

fn same<A>(last: Option<&Arc<A>>, now: &Arc<A>) -> bool {
    last.is_some_and(|last| Arc::ptr_eq(last, now))
}

fn object_or_null(object: Option<&Shown>) -> Value {
    object.map_or(Value::Null, |object| object.to_json())
}

fn objects(list: &[Shown]) -> Value {
    Value::Array(list.iter().map(|object| object.to_json()).collect())
}

impl View {
    fn of(name: &str, of: &Value) -> View {
        match name {
            "home" => View::Home(screens::home()),
            "presses" => View::Presses(screens::presses_held()),
            "cards" => View::Cards(screens::cards_by_id(
                of.as_array()
                    .expect("ids")
                    .iter()
                    .map(|id| id.as_str().expect("an id").to_owned())
                    .collect(),
            )),
            _ if name.starts_with('b') => {
                View::Board(screens::board(of.as_str().expect("a project")))
            }
            _ => {
                let thread = of.as_str().expect("a thread").to_owned();
                View::Thread(thread.clone(), screens::thread(thread))
            }
        }
    }

    /// What it reads now, and its value as the exporter writes it where it is another than it gave last.
    fn read(&self, snapshot: &Snapshot, last: Option<&Last>) -> (Last, Option<Value>) {
        match self {
            View::Home(select) => {
                let home = select.read(snapshot);
                let moved = !same(
                    match last {
                        Some(Last::Home(last)) => Some(last),
                        _ => None,
                    },
                    &home,
                );
                let value = moved.then(|| {
                    json!({
                        "cards": objects(&home.cards),
                        "calls": home.calls.iter().map(|call| json!([call.card.to_json(), call.call()["id"]])).collect::<Vec<_>>(),
                        "held": held_bits(&home.held),
                    })
                });
                (Last::Home(home), value)
            }
            View::Presses(select) => {
                let presses = select.read(snapshot);
                let moved = !same(
                    match last {
                        Some(Last::Presses(last)) => Some(last),
                        _ => None,
                    },
                    &presses,
                );
                let value = moved.then(|| json!(presses.iter().collect::<Vec<_>>()));
                (Last::Presses(presses), value)
            }
            View::Cards(select) => {
                let cards = select.read(snapshot);
                let moved = !same(
                    match last {
                        Some(Last::Cards(last)) => Some(last),
                        _ => None,
                    },
                    &cards,
                );
                let value = moved.then(|| {
                    Value::Array(
                        cards
                            .iter()
                            .map(|one| object_or_null(one.as_ref()))
                            .collect(),
                    )
                });
                (Last::Cards(cards), value)
            }
            View::Board(select) => {
                let board = select.read(snapshot);
                let moved = !same(
                    match last {
                        Some(Last::Board(last)) => Some(last),
                        _ => None,
                    },
                    &board,
                );
                let value = moved.then(|| {
                    json!({
                        "own": object_or_null(board.own.as_ref()),
                        "open": objects(&board.open),
                        "settled": objects(&board.settled),
                        "total": board.settled_total,
                        "oh": held_bits(&board.open_held),
                        "sh": held_bits(&board.settled_held),
                    })
                });
                (Last::Board(board), value)
            }
            View::Thread(thread_id, select) => {
                let thread = select.read(snapshot);
                let moved = !same(
                    match last {
                        Some(Last::Thread(last)) => Some(last),
                        _ => None,
                    },
                    &thread,
                );
                let value = moved.then(|| {
                    let own = snapshot.items.get(thread_id).is_some_and(|by_id| Arc::ptr_eq(by_id, &thread.by_id));
                    json!({
                        "items": thread.items.iter().map(|item| item.item().cloned().unwrap_or(Value::Null)).collect::<Vec<_>>(),
                        "held": held_bits(&thread.held),
                        "version": thread.version,
                        "byId": if own { 1 } else if thread.by_id.is_empty() { 0 } else { -1 },
                    })
                });
                (Last::Thread(thread), value)
            }
        }
    }
}

impl Vector {
    /// What the exporter wrote of a view's value, with each object in place of its reference.
    fn view(&self, name: &str, value: &Value) -> Value {
        let mut value = value.clone();
        let resolve = |reference: &Value| {
            if reference.is_null() {
                Value::Null
            } else {
                self.value(reference)
            }
        };
        match name {
            "home" => {
                value["cards"] = self.values(&value["cards"]);
                for call in value["calls"].as_array_mut().expect("calls") {
                    call[0] = self.value(&call[0]);
                }
            }
            "presses" => {}
            "cards" => {
                for one in value.as_array_mut().expect("cards") {
                    *one = resolve(one);
                }
            }
            _ if name.starts_with('b') => {
                value["own"] = resolve(&value["own"]);
                value["open"] = self.values(&value["open"]);
                value["settled"] = self.values(&value["settled"]);
            }
            _ => value["items"] = self.values(&value["items"]),
        }
        value
    }
}

/* ---- The replay ------------------------------------------------------------------------------------------------ */

/// A store, with what the replay last saw of it.
struct Replayed {
    store: Store,
    snapshot: Arc<Snapshot>,
    views: IndexMap<String, View>,
    last: HashMap<String, Last>,
    /// What it says of itself, as the exporter last wrote it.
    asked: BTreeMap<String, Value>,
    held: Map<String, Value>,
}

impl Replayed {
    fn new(store: Store) -> Replayed {
        let snapshot = store.snapshot();
        Replayed {
            store,
            snapshot,
            views: IndexMap::new(),
            last: HashMap::new(),
            asked: BTreeMap::new(),
            held: Map::new(),
        }
    }
}

/// What the replay was at, for a failure to say.
struct At<'a> {
    file: &'a str,
    seed: u64,
    step: usize,
}

impl At<'_> {
    fn same(&self, what: &str, rust: &Value, typescript: &Value) {
        if rust != typescript {
            panic!(
                "{} (seed {}), step {}: {what} differs\n  rust:       {}\n  typescript: {}",
                self.file,
                self.seed,
                self.step,
                truncated(rust),
                truncated(typescript)
            );
        }
    }
}

fn truncated(value: &Value) -> String {
    let text = value.to_string();
    if text.len() > 4_000 {
        format!("{}…", &text[..4_000])
    } else {
        text
    }
}

fn now(value: &Value) -> u64 {
    value.as_u64().expect("a time")
}

/// How many times the stores told their listeners since the last step: that one moved, and that one heard the feed.
#[derive(Clone, Default)]
struct Told(Arc<[AtomicUsize; 2]>);

impl Told {
    fn listen(&self, store: &mut Store) {
        let moved = self.clone();
        store.subscribe(move |_| {
            moved.0[0].fetch_add(1, Ordering::Relaxed);
        });
        let heard = self.clone();
        store.on_heard(move || {
            heard.0[1].fetch_add(1, Ordering::Relaxed);
        });
    }

    /// The counts since the last step, as the exporter writes them, and none again from here.
    fn take(&self) -> Value {
        let counts = self
            .0
            .each_ref()
            .map(|count| count.swap(0, Ordering::Relaxed));
        if counts == [0, 0] {
            Value::Null
        } else {
            json!(counts)
        }
    }
}

fn replay(vector: &Vector, file: &str) -> usize {
    let mut stores: Vec<Replayed> = Vec::new();
    let told = Told::default();
    let mut calls = 0;
    for (index, step) in vector.steps.iter().enumerate() {
        let at = At {
            file,
            seed: vector.seed,
            step: index,
        };
        for (number, call) in step["calls"].as_array().expect("calls").iter().enumerate() {
            calls += 1;
            let name = call[0].as_str().expect("a call's name");
            let args = &call[1];
            if name == "open" {
                let mut store = Store::new();
                if !args[0].is_null() {
                    store.restore(vector.kept(&args[0]));
                }
                if !args[1].is_null() {
                    store.projections(&projections(&args[1]));
                }
                for name in args[2].as_array().expect("forgotten") {
                    store.forget(&key(name));
                }
                told.listen(&mut store);
                stores.push(Replayed::new(store));
                continue;
            }
            let which = call
                .get(3)
                .and_then(Value::as_u64)
                .map_or(stores.len() - 1, |which| which as usize);
            let store = &mut stores[which].store;
            let before = store.snapshot();
            let out: Value = match name {
                "hold" => {
                    store.hold(&key(&args[0]));
                    Value::Null
                }
                "release" => {
                    store.release(&key(&args[0]));
                    Value::Null
                }
                "forget" => {
                    store.forget(&key(&args[0]));
                    Value::Null
                }
                "stuck" => {
                    store.stuck(&key(&args[0]));
                    Value::Null
                }
                "heard" => {
                    let events = args[0]
                        .as_array()
                        .expect("events")
                        .iter()
                        .map(|event| vector.event(event))
                        .collect();
                    store.heard(events, now(&args[1]));
                    Value::Null
                }
                "read" => {
                    let asks = vector.asks(&args[0]);
                    store.read(
                        &asks,
                        vector.answer(&args[1]),
                        now(&args[2]),
                        args[3].as_i64(),
                    );
                    Value::Null
                }
                "failed" => {
                    store.failed(&vector.asks(&args[0]), args[1].as_i64().expect("a mark"));
                    Value::Null
                }
                "watching" => {
                    let threads = args[0].as_array().expect("threads");
                    store.watching(
                        threads
                            .iter()
                            .map(|one| one.as_str().expect("a thread").to_owned()),
                    );
                    Value::Null
                }
                "press" => {
                    store.press(vector.press(&args[0]), now(&args[1]));
                    Value::Null
                }
                "answered" => {
                    store.answered(args[0].as_str().expect("a command"), now(&args[1]));
                    Value::Null
                }
                "refused" => {
                    store.refused(args[0].as_str().expect("a command"));
                    Value::Null
                }
                "lost" => {
                    store.lost(args[0].as_str().expect("a command"), now(&args[1]));
                    Value::Null
                }
                "tick" => {
                    store.tick(now(&args[0]));
                    Value::Null
                }
                "projections" => {
                    store.projections(&projections(&args[0]));
                    Value::Null
                }
                "startOver" => {
                    store.start_over();
                    Value::Null
                }
                "restore" => {
                    store.restore(vector.kept(&args[0]));
                    Value::Null
                }
                "mark" => json!(store.mark()),
                "overtaken" => {
                    json!(store.overtaken(&key(&args[0]), args[1].as_i64().expect("a mark")))
                }
                "needs" => need(store.needs(&key(&args[0]))),
                "older" => need(store.older(&key(&args[0]))),
                "keep" => changes_value(&store.keep()),
                "keepAgainWhole" => {
                    store.keep_again_whole();
                    Value::Null
                }
                other => panic!("{file}: a call the replay doesn't know: {other}"),
            };
            let moved = !Arc::ptr_eq(&before, &store.snapshot());
            let what = format!("call {number} ({name})");
            match name {
                "mark" | "overtaken" | "needs" | "older" => at.same(&what, &out, &call[2]),
                "keep" => at.same(&what, &out, &vector.changes(&call[2])),
                _ if call[2].is_null() => {}
                _ => at.same(
                    &format!("{what}, whether the snapshot moved"),
                    &json!(u8::from(moved)),
                    &call[2],
                ),
            }
        }
        if let Some(obs) = step.get("obs") {
            at.same(
                "how many times the stores told their listeners",
                &told.take(),
                obs.get("l").unwrap_or(&Value::Null),
            );
            let replayed = stores.last_mut().expect("a store observed");
            observe(vector, &at, replayed, obs);
        }
    }
    calls
}

/// The store after a step, held to what the exporter saw of the TypeScript one.
fn observe(vector: &Vector, at: &At<'_>, replayed: &mut Replayed, obs: &Value) {
    let snapshot = replayed.store.snapshot();
    let moved = snapshot_delta(&replayed.snapshot, &snapshot);
    at.same(
        "what moved in the snapshot",
        &moved,
        &vector.snap(obs.get("snap").unwrap_or(&json!({}))),
    );
    replayed.snapshot = snapshot.clone();

    if let Some(names) = obs.get("vn").and_then(Value::as_object) {
        for (name, of) in names {
            replayed.views.insert(name.clone(), View::of(name, of));
        }
    }
    let empty = Map::new();
    let values = obs.get("v").and_then(Value::as_object).unwrap_or(&empty);
    for (name, view) in &replayed.views {
        let (last, value) = view.read(&snapshot, replayed.last.get(name));
        replayed.last.insert(name.clone(), last);
        let expected = values.get(name).map(|value| vector.view(name, value));
        at.same(
            &format!("the view {name}"),
            &value.unwrap_or(Value::Null),
            &expected.unwrap_or(Value::Null),
        );
    }
    for name in values.keys() {
        assert!(
            replayed.views.contains_key(name),
            "{}: a view the replay never made: {name}",
            at.file
        );
    }

    let store = &replayed.store;
    if let Some(said) = obs.get("q").and_then(Value::as_object) {
        for (name, value) in said {
            if name == "held" {
                for (one, needs) in value["s"].as_object().expect("held") {
                    replayed.held.insert(one.clone(), needs.clone());
                }
                for one in value["d"].as_array().expect("gone") {
                    replayed.held.remove(one.as_str().expect("a name"));
                }
            } else if name == "positions" {
                let positions = if value.is_null() {
                    Value::Null
                } else {
                    vector.value(value)
                };
                replayed.asked.insert(name.clone(), positions);
            } else {
                replayed.asked.insert(name.clone(), value.clone());
            }
        }
    }
    let keys: Vec<CollectionKey> = store.holding().into_iter().chain(store.kept()).collect();
    let held: Map<String, Value> = keys
        .iter()
        .map(|key| {
            (
                key.name(),
                json!([
                    need(store.needs(key)),
                    need(store.older(key)),
                    store.holders(key)
                ]),
            )
        })
        .collect();
    at.same(
        "what each collection needs",
        &Value::Object(held),
        &Value::Object(replayed.held.clone()),
    );
    let asked: BTreeMap<String, Value> = BTreeMap::from([
        (
            "checks".into(),
            json!(
                store
                    .checks()
                    .into_iter()
                    .map(|one| json!([one.key.name(), need(Some(one))]))
                    .collect::<Vec<_>>()
            ),
        ),
        ("nextWait".into(), json!(store.next_wait())),
        (
            "holding".into(),
            json!(
                store
                    .holding()
                    .iter()
                    .map(CollectionKey::name)
                    .collect::<Vec<_>>()
            ),
        ),
        (
            "kept".into(),
            json!(
                store
                    .kept()
                    .iter()
                    .map(CollectionKey::name)
                    .collect::<Vec<_>>()
            ),
        ),
        ("positions".into(), positions_value(store.positions())),
        ("cursor".into(), json!(store.cursor())),
        ("keptGone".into(), json!(store.kept_gone())),
        ("unkept".into(), json!(store.unkept())),
        (
            "watched".into(),
            json!(store.watched().iter().collect::<Vec<_>>()),
        ),
    ]);
    for (name, value) in &asked {
        at.same(
            &format!("what it says of {name}"),
            value,
            replayed.asked.get(name).unwrap_or(&Value::Null),
        );
    }
}

fn vectors() -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let mut files: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("the vectors' folder")
        .map(|entry| entry.expect("an entry").path())
        // The seeded runs and the scripted one; the driver's scenarios and what the schemas decode have tests of their own.
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    (name.starts_with("seed-") || name.starts_with("scripted"))
                        && name.ends_with(".json")
                })
        })
        .collect();
    files.sort();
    files
}

#[test]
fn the_rust_store_shows_what_the_typescript_store_shows() {
    let files = vectors();
    assert!(
        files.len() >= 50,
        "the vectors are written by apps/native/scripts/storeVectors.ts"
    );
    let mut calls = 0;
    let mut steps = 0;
    for path in &files {
        let vector = read_vector(path);
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("a vector");
        steps += vector.steps.len();
        calls += replay(&vector, file);
    }
    assert!(
        steps > 5_000 && calls > 8_000,
        "{steps} steps and {calls} calls replayed: fewer than the vectors hold"
    );
}

/// A short id is read back as its 32 hex digits.
#[test]
fn reads_short_ids_back_whole() {
    assert_eq!(
        expand(r#"{"a":"proj_~1f","c":"~0"}"#),
        format!(
            r#"{{"a":"proj_{}1f","c":"{}"}}"#,
            "0".repeat(30),
            "0".repeat(32)
        )
    );
}
