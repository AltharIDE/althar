//! Objects on the feed (the contract's `sync/objects.ts`): a task's card, a thread's item, a project as listed, each as
//! the workspace made it, and what went (`gone`). The store keeps each as the workspace sent it, its JSON whole, with the
//! few fields its rules read taken out once (`KeptObject`).

use std::fmt;
use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::shapes::decoded;

/// The kinds of object the store keeps (`ObjectKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Card,
    Item,
    Project,
}

impl ObjectKind {
    pub fn name(self) -> &'static str {
        match self {
            ObjectKind::Card => "card",
            ObjectKind::Item => "item",
            ObjectKind::Project => "project",
        }
    }

    pub fn from_name(name: &str) -> Option<ObjectKind> {
        match name {
            "card" => Some(ObjectKind::Card),
            "item" => Some(ObjectKind::Item),
            "project" => Some(ObjectKind::Project),
            _ => None,
        }
    }
}

/// An object's key: its kind and id. A gone object's is the key of what it was.
pub fn object_key(kind: &str, id: &str) -> String {
    format!("{kind}:{id}")
}

/// What the store reads of a task, as its board shows it.
#[derive(Clone, Debug)]
pub(crate) struct TaskFacts {
    pub created_at: String,
    pub settled_at: Option<String>,
    /// Its state is `open`.
    pub open: bool,
    /// It is an artifact's own chat (`artifact` is there).
    pub artifact: bool,
}

/// What the store reads of a thread's item.
#[derive(Clone, Debug)]
pub(crate) struct ItemFacts {
    pub sequence: f64,
    /// A message taken back, which takes no place on its page.
    pub withdrawn: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Facts {
    Card {
        project_id: String,
        settled: bool,
        on_home: bool,
        task: Option<TaskFacts>,
    },
    Item {
        thread_id: String,
        item: Option<ItemFacts>,
    },
    Project {
        coordinator: Option<String>,
        settled_total: i64,
    },
}

/// An object the store keeps: a card (`CardObject`), an item (`ItemObject`) or a project (`ProjectObject`), as the
/// workspace sent it. A screen reads its fields from its JSON (`json`); the store's rules read what it took out of it.
#[derive(Clone)]
pub struct KeptObject {
    json: Map<String, Value>,
    kind: ObjectKind,
    id: String,
    at: i64,
    facts: Facts,
}

impl fmt::Debug for KeptObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", Value::Object(self.json.clone()))
    }
}

/// Object equality is its JSON's: the same plain data, as the TypeScript store compares two it is sent.
impl PartialEq for KeptObject {
    fn eq(&self, other: &KeptObject) -> bool {
        self.json == other.json
    }
}

fn text(json: &Map<String, Value>, field: &str) -> Result<String, String> {
    json.get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("no text `{field}`"))
}

fn flag(json: &Map<String, Value>, field: &str) -> Result<bool, String> {
    json.get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("no flag `{field}`"))
}

fn whole(json: &Map<String, Value>, field: &str) -> Result<i64, String> {
    json.get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("no whole number `{field}`"))
}

/// A number as the wire says it: one that isn't finite as its text, as the contract's JSON says it.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::String(text) => match text.as_str() {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            _ => None,
        },
        _ => value.as_f64(),
    }
}

impl KeptObject {
    /// An object from its JSON, as the workspace sends it; an error names what it lacks.
    pub fn from_json(value: Value) -> Result<KeptObject, String> {
        let Value::Object(json) = value else {
            return Err("an object is a JSON object".into());
        };
        let kind = text(&json, "kind")?;
        let kind =
            ObjectKind::from_name(&kind).ok_or_else(|| format!("no object of kind `{kind}`"))?;
        let id = text(&json, "id")?;
        let at = whole(&json, "at")?;
        let facts = match kind {
            ObjectKind::Card => {
                let task = match json.get("task") {
                    None | Some(Value::Null) => None,
                    Some(Value::Object(task)) => Some(TaskFacts {
                        created_at: text(task, "createdAt")?,
                        settled_at: task
                            .get("settledAt")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        open: task.get("state").and_then(Value::as_str) == Some("open"),
                        artifact: task.contains_key("artifact"),
                    }),
                    Some(_) => return Err("a card's task is an object or null".into()),
                };
                Facts::Card {
                    project_id: text(&json, "projectId")?,
                    settled: flag(&json, "settled")?,
                    on_home: flag(&json, "onHome")?,
                    task,
                }
            }
            ObjectKind::Item => {
                let item = match json.get("item") {
                    None | Some(Value::Null) => None,
                    Some(Value::Object(item)) => Some(ItemFacts {
                        sequence: item
                            .get("sequence")
                            .and_then(number)
                            .ok_or("no item sequence")?,
                        withdrawn: item.get("kind").and_then(Value::as_str) == Some("user_message")
                            && item
                                .get("input")
                                .and_then(|input| input.get("state"))
                                .and_then(Value::as_str)
                                == Some("withdrawn"),
                    }),
                    Some(_) => return Err("an item's item is an object or null".into()),
                };
                Facts::Item {
                    thread_id: text(&json, "threadId")?,
                    item,
                }
            }
            ObjectKind::Project => {
                let project = json
                    .get("project")
                    .and_then(Value::as_object)
                    .ok_or("no project")?;
                Facts::Project {
                    coordinator: project
                        .get("coordinatorThreadId")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    settled_total: whole(&json, "settledTotal")?,
                }
            }
        };
        Ok(KeptObject {
            json,
            kind,
            id,
            at,
            facts,
        })
    }

    /// The same object with its JSON changed, its fields read again: what a press shows of it.
    pub fn with(&self, change: impl FnOnce(&mut Map<String, Value>)) -> Result<KeptObject, String> {
        let mut json = self.json.clone();
        change(&mut json);
        KeptObject::from_json(Value::Object(json))
    }

    pub fn kind(&self) -> ObjectKind {
        self.kind
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Where the workspace's order stood as it was made.
    pub fn at(&self) -> i64 {
        self.at
    }

    pub fn key(&self) -> String {
        object_key(self.kind.name(), &self.id)
    }

    /// The object as the workspace sent it.
    pub fn json(&self) -> &Map<String, Value> {
        &self.json
    }

    pub fn to_json(&self) -> Value {
        Value::Object(self.json.clone())
    }

    /// One field of it, as sent.
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.json.get(name)
    }

    pub(crate) fn facts(&self) -> &Facts {
        &self.facts
    }

    /// A card's project.
    pub fn project_id(&self) -> Option<&str> {
        match &self.facts {
            Facts::Card { project_id, .. } => Some(project_id),
            _ => None,
        }
    }

    /// An item's thread.
    pub fn thread_id(&self) -> Option<&str> {
        match &self.facts {
            Facts::Item { thread_id, .. } => Some(thread_id),
            _ => None,
        }
    }

    /// A card's task as its board shows it; none for a project's own card or another kind.
    pub fn task(&self) -> Option<&Map<String, Value>> {
        match self.kind {
            ObjectKind::Card => self.json.get("task").and_then(Value::as_object),
            _ => None,
        }
    }

    /// Whether a card is a task's: a project's own has none.
    pub fn has_task(&self) -> bool {
        matches!(&self.facts, Facts::Card { task: Some(_), .. })
    }

    /// When a card's task was made, as its board orders it.
    pub fn task_created_at(&self) -> Option<&str> {
        match &self.facts {
            Facts::Card {
                task: Some(task), ..
            } => Some(&task.created_at),
            _ => None,
        }
    }

    /// Home shows a card (`onHome`).
    pub fn on_home(&self) -> bool {
        matches!(&self.facts, Facts::Card { on_home: true, .. })
    }

    /// A card is among its board's settled ones.
    pub fn settled(&self) -> bool {
        matches!(&self.facts, Facts::Card { settled: true, .. })
    }

    /// The calls a card waits on, as sent.
    pub fn calls(&self) -> &[Value] {
        match self.json.get("calls") {
            Some(Value::Array(calls)) if self.kind == ObjectKind::Card => calls,
            _ => &[],
        }
    }

    /// An item's own, as its page shows it; none for one this client can't show.
    pub fn item(&self) -> Option<&Value> {
        match self.kind {
            ObjectKind::Item => self.json.get("item").filter(|item| !item.is_null()),
            _ => None,
        }
    }

    /// A project's coordinator's thread.
    pub fn coordinator_thread_id(&self) -> Option<&str> {
        match &self.facts {
            Facts::Project { coordinator, .. } => coordinator.as_deref(),
            _ => None,
        }
    }

    /// How many tasks a project settled, as listed.
    pub fn settled_total(&self) -> Option<i64> {
        match &self.facts {
            Facts::Project { settled_total, .. } => Some(*settled_total),
            _ => None,
        }
    }

    /// Two alike, as the workspace sends them: the same plain data, but for where each was made (`at`).
    pub fn alike(&self, other: &KeptObject) -> bool {
        let fields = |json: &Map<String, Value>| json.keys().filter(|key| *key != "at").count();
        fields(&self.json) == fields(&other.json)
            && self
                .json
                .iter()
                .all(|(key, value)| key == "at" || other.json.get(key) == Some(value))
    }
}

impl Serialize for KeptObject {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.json.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for KeptObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<KeptObject, D::Error> {
        KeptObject::from_json(Value::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// An object that no longer shows (`GoneObject`): a client lets it go.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoneObject {
    /// What it was: a kind, or one this client doesn't know.
    pub of: String,
    pub id: String,
    pub at: i64,
}

/// An object as the workspace sends it (`FeedObject`). One of a kind this client doesn't know is passed over as it is
/// read (`FeedObjects`), so none is here.
#[derive(Clone, Debug)]
pub enum FeedObject {
    Kept(Arc<KeptObject>),
    Gone(GoneObject),
}

impl FeedObject {
    pub fn key(&self) -> String {
        match self {
            FeedObject::Kept(object) => object.key(),
            FeedObject::Gone(gone) => object_key(&gone.of, &gone.id),
        }
    }

    pub fn at(&self) -> i64 {
        match self {
            FeedObject::Kept(object) => object.at(),
            FeedObject::Gone(gone) => gone.at,
        }
    }

    /// The object read from its JSON as the contract's schemas decode it (`shapes`): what a newer workspace added left
    /// out, and what it says that this client doesn't know as the schemas read it; none for one of a kind this client
    /// doesn't know.
    pub fn from_json(value: Value) -> Result<Option<FeedObject>, String> {
        let kind = match value.get("kind").and_then(Value::as_str) {
            Some(kind @ "gone") => kind.to_owned(),
            Some(kind) if ObjectKind::from_name(kind).is_some() => kind.to_owned(),
            Some(_) => return Ok(None),
            None => return Err("an object says its kind".into()),
        };
        let value = decoded(&kind, value);
        if kind == "gone" {
            serde_json::from_value(value)
                .map(|gone| Some(FeedObject::Gone(gone)))
                .map_err(|error| error.to_string())
        } else {
            KeptObject::from_json(value).map(|object| Some(FeedObject::Kept(Arc::new(object))))
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            FeedObject::Kept(object) => object.to_json(),
            FeedObject::Gone(gone) => {
                serde_json::json!({ "kind": "gone", "of": gone.of, "id": gone.id, "at": gone.at })
            }
        }
    }
}

impl Serialize for FeedObject {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// Objects as a client reads them (`FeedObjects`): one of a kind it doesn't know is passed over.
pub(crate) fn feed_objects<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<FeedObject>, D::Error> {
    let values = Vec::<Value>::deserialize(deserializer)?;
    let mut objects = Vec::with_capacity(values.len());
    for value in values {
        if let Some(object) = FeedObject::from_json(value).map_err(D::Error::custom)? {
            objects.push(object);
        }
    }
    Ok(objects)
}

pub(crate) fn some_feed_objects<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<FeedObject>>, D::Error> {
    feed_objects(deserializer).map(Some)
}
