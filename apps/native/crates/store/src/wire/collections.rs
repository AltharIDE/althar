//! Collections (the contract's `sync/collections.ts`): every list a screen shows is a parent and its members of one
//! kind, in an order. One rule says where an object belongs (`collections_of`), the same the workspace reads members by,
//! so the two never disagree; and one says which collections a change moves that came without its objects
//! (`collections_touched`, from the contract's `touches`).

use std::cmp::Ordering;
use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::feed::Changed;
use super::objects::{Facts, KeptObject, ObjectKind};
use super::text_order;

/// A collection by its parent (`CollectionKey`): what a client asks for and keeps it by.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "of", rename_all = "lowercase")]
pub enum CollectionKey {
    /// A thread's items, by sequence.
    Items {
        #[serde(rename = "threadId")]
        thread_id: String,
    },
    /// A project's open cards, oldest first, after its own card.
    Open {
        #[serde(rename = "projectId")]
        project_id: String,
    },
    /// A project's settled cards, by when each settled.
    Settled {
        #[serde(rename = "projectId")]
        project_id: String,
    },
    /// The projects, as listed.
    Projects,
}

impl CollectionKey {
    pub fn items(thread_id: impl Into<String>) -> CollectionKey {
        CollectionKey::Items {
            thread_id: thread_id.into(),
        }
    }

    pub fn open(project_id: impl Into<String>) -> CollectionKey {
        CollectionKey::Open {
            project_id: project_id.into(),
        }
    }

    pub fn settled(project_id: impl Into<String>) -> CollectionKey {
        CollectionKey::Settled {
            project_id: project_id.into(),
        }
    }

    /// Its key as text (`collectionName`): the same for the same collection, wherever it is made.
    pub fn name(&self) -> String {
        match self {
            CollectionKey::Items { thread_id } => format!("items:{thread_id}"),
            CollectionKey::Open { project_id } => format!("open:{project_id}"),
            CollectionKey::Settled { project_id } => format!("settled:{project_id}"),
            CollectionKey::Projects => "projects".into(),
        }
    }

    /// A key from its name.
    pub fn from_name(name: &str) -> Option<CollectionKey> {
        if name == "projects" {
            return Some(CollectionKey::Projects);
        }
        let (of, id) = name.split_once(':')?;
        match of {
            "items" => Some(CollectionKey::items(id)),
            "open" => Some(CollectionKey::open(id)),
            "settled" => Some(CollectionKey::settled(id)),
            _ => None,
        }
    }

    /// Which kind of collection it is, as the wire says it (`of`).
    pub fn of(&self) -> &'static str {
        match self {
            CollectionKey::Items { .. } => "items",
            CollectionKey::Open { .. } => "open",
            CollectionKey::Settled { .. } => "settled",
            CollectionKey::Projects => "projects",
        }
    }
}

/// The kind of object a collection holds (`memberKind`).
pub fn member_kind(key: &CollectionKey) -> ObjectKind {
    match key {
        CollectionKey::Items { .. } => ObjectKind::Item,
        CollectionKey::Projects => ObjectKind::Project,
        _ => ObjectKind::Card,
    }
}

/// One term of a place: text, or a number.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaceTerm {
    Text(String),
    Number(f64),
}

/// A place in a collection's order (`CollectionPlace`): its terms compared in turn, a shorter place before a longer one
/// it begins.
pub type CollectionPlace = Vec<PlaceTerm>;

impl Serialize for PlaceTerm {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            PlaceTerm::Text(text) => serializer.serialize_str(text),
            // A whole number as the workspace writes it, with no fraction.
            PlaceTerm::Number(number) if number.fract() == 0.0 && number.abs() < 9e15 => {
                serializer.serialize_i64(*number as i64)
            }
            PlaceTerm::Number(number) => serializer.serialize_f64(*number),
        }
    }
}

impl<'de> Deserialize<'de> for PlaceTerm {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<PlaceTerm, D::Error> {
        struct Term;
        impl Visitor<'_> for Term {
            type Value = PlaceTerm;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("text or a number")
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<PlaceTerm, E> {
                Ok(PlaceTerm::Text(text.to_owned()))
            }
            fn visit_string<E: de::Error>(self, text: String) -> Result<PlaceTerm, E> {
                Ok(PlaceTerm::Text(text))
            }
            fn visit_i64<E: de::Error>(self, number: i64) -> Result<PlaceTerm, E> {
                Ok(PlaceTerm::Number(number as f64))
            }
            fn visit_u64<E: de::Error>(self, number: u64) -> Result<PlaceTerm, E> {
                Ok(PlaceTerm::Number(number as f64))
            }
            fn visit_f64<E: de::Error>(self, number: f64) -> Result<PlaceTerm, E> {
                Ok(PlaceTerm::Number(number))
            }
        }
        deserializer.deserialize_any(Term)
    }
}

/// Two places in one order (`comparePlaces`): text before numbers, where a newer workspace's place mixes them.
pub fn compare_places(a: &[PlaceTerm], b: &[PlaceTerm]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let order = match (x, y) {
            (PlaceTerm::Number(x), PlaceTerm::Number(y)) => {
                x.partial_cmp(y).unwrap_or(Ordering::Equal)
            }
            (PlaceTerm::Text(x), PlaceTerm::Text(y)) => text_order(x, y),
            (PlaceTerm::Text(_), PlaceTerm::Number(_)) => Ordering::Less,
            (PlaceTerm::Number(_), PlaceTerm::Text(_)) => Ordering::Greater,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

/// Where an object belongs (`Membership`): a collection, and its place there.
#[derive(Clone, Debug, PartialEq)]
pub struct Membership {
    pub key: CollectionKey,
    pub place: CollectionPlace,
}

/// Where an object belongs, each collection once (`collectionsOf`): an item in its thread's, but for a message taken
/// back; a card in its project's open or settled cards, its project's own card among the open ahead of every task, an
/// artifact's own chat only while it is open; a project in the projects.
pub fn collections_of(object: &KeptObject) -> Vec<Membership> {
    match object.facts() {
        Facts::Item { thread_id, item } => match item {
            Some(item) if !item.withdrawn => vec![Membership {
                key: CollectionKey::items(thread_id.clone()),
                place: vec![PlaceTerm::Number(item.sequence)],
            }],
            _ => vec![],
        },
        Facts::Card {
            project_id,
            settled,
            task,
            ..
        } => match task {
            None if object.id() == project_id => vec![Membership {
                key: CollectionKey::open(project_id.clone()),
                place: vec![
                    PlaceTerm::Text(String::new()),
                    PlaceTerm::Text(object.id().to_owned()),
                ],
            }],
            None => vec![],
            Some(task) if task.artifact && !task.open => vec![],
            Some(task) if *settled => vec![Membership {
                key: CollectionKey::settled(project_id.clone()),
                place: vec![
                    PlaceTerm::Text(
                        task.settled_at
                            .clone()
                            .unwrap_or_else(|| task.created_at.clone()),
                    ),
                    PlaceTerm::Text(object.id().to_owned()),
                ],
            }],
            Some(task) => vec![Membership {
                key: CollectionKey::open(project_id.clone()),
                place: vec![
                    PlaceTerm::Text(task.created_at.clone()),
                    PlaceTerm::Text(object.id().to_owned()),
                ],
            }],
        },
        Facts::Project { .. } => {
            vec![Membership {
                key: CollectionKey::Projects,
                place: vec![PlaceTerm::Text(object.id().to_owned())],
            }]
        }
    }
}

/// Whether an object belongs in a collection, and where (`placeIn`).
pub fn place_in(key: &CollectionKey, object: &KeptObject) -> Option<CollectionPlace> {
    collections_of(object)
        .into_iter()
        .find(|one| one.key == *key)
        .map(|one| one.place)
}

/// What moves the projects as listed (`touches`' PROJECTS).
const PROJECTS: [&str; 8] = [
    "project",
    "policy",
    "card",
    "task",
    "run",
    "provider_session",
    "turn_delivery",
    "attention_request",
];
/// What moves a project's board.
const BOARD: [&str; 2] = ["card", "project"];
/// What moves a card in a coordinator's conversation.
const CARDS: [&str; 7] = [
    "card",
    "provider_session",
    "attention_request",
    "task_plan",
    "run",
    "task",
    "folder",
];
/// What moves a project's automations.
const AUTOMATIONS: [&str; 3] = ["automation", "automation_occurrence", "attention_request"];

/// The collections a change of the feed moves (`collectionsTouched`), for one that came without the objects it moved:
/// from the places it touches (`touches`), in the order it names them, of which only these four are collections: the
/// projects, every coordinator's conversation for a connection, the change's thread, and its project's board and
/// coordinator. Each once.
pub fn collections_touched(
    change: &Changed,
    coordinators: impl Fn(Option<&str>) -> Vec<String>,
) -> Vec<CollectionKey> {
    let kind = change.aggregate_type.as_str();
    let mut keys = Vec::new();
    if PROJECTS.contains(&kind) {
        keys.push(CollectionKey::Projects);
    }
    if kind == "connection" {
        keys.extend(coordinators(None).into_iter().map(CollectionKey::items));
    }
    if let Some(thread_id) = &change.thread_id {
        keys.push(CollectionKey::items(thread_id.clone()));
    }
    if let Some(project_id) = &change.project_id {
        if BOARD.contains(&kind) {
            keys.push(CollectionKey::open(project_id.clone()));
            keys.push(CollectionKey::settled(project_id.clone()));
        }
        if CARDS.contains(&kind) || AUTOMATIONS.contains(&kind) || kind == "project" {
            keys.extend(
                coordinators(Some(project_id))
                    .into_iter()
                    .map(CollectionKey::items),
            );
        }
    }
    let mut seen = std::collections::HashSet::new();
    keys.retain(|key| seen.insert(key.name()));
    keys
}
