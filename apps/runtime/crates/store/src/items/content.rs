//! What a thread item keeps, by its kind (packages/runtime/src/store/threads/itemContent.ts): its content as its writer
//! gave it, which is what the store writes, and as the store has it, read through its kind's shape.
//!
//! A row an older release wrote is read as it was written: a field it kept of another shape, or didn't keep, is read as
//! absent, and a reader says what absent means, as it did. A field a shape doesn't name, at any depth, is kept as it is;
//! one it names but read otherwise is written back as it was kept, unless its writer changes it. So a row read and
//! written back loses nothing its writer didn't change. Cards Althar writes whole from a record are the contract's: read
//! whole, or as they were kept, for a writer to write back with what it changes.

use althar_domain::ThreadItemKind;
use althar_record::json::Json;

use super::shape::{Field, names, with_the_rest};
use super::{shapes, whole};

/// The fields a kind's content names, in the order they are read.
const fn fields_of(kind: ThreadItemKind) -> &'static [Field] {
    match kind {
        ThreadItemKind::UserMessage => shapes::USER_MESSAGE,
        ThreadItemKind::AgentMessage | ThreadItemKind::AgentThought => shapes::AGENT_TEXT,
        ThreadItemKind::ToolCall => shapes::TOOL_CALL,
        ThreadItemKind::Plan => shapes::PLAN,
        ThreadItemKind::StepResult => shapes::STEP_RESULT,
        ThreadItemKind::Notice => shapes::NOTICE,
        ThreadItemKind::Task => shapes::TASK,
        ThreadItemKind::Arrival => shapes::ARRIVAL,
        ThreadItemKind::Question => shapes::QUESTION,
        ThreadItemKind::Run => shapes::RUN,
        ThreadItemKind::Setup => shapes::SETUP,
        ThreadItemKind::Pictures => shapes::SHOWN,
        ThreadItemKind::Canvas => shapes::CANVAS,
        ThreadItemKind::Artifact => shapes::ARTIFACT,
        ThreadItemKind::IssueDraft => whole::ISSUE_DRAFT,
        ThreadItemKind::PushRequest => whole::PUSH_REQUEST,
        ThreadItemKind::ReviewDraft => whole::REVIEW_DRAFT,
        ThreadItemKind::IssueChanges => whole::ISSUE_CHANGES,
        ThreadItemKind::Automation => whole::AUTOMATION,
        ThreadItemKind::TaskAsk => whole::TASK_ASK,
        ThreadItemKind::Setting => whole::SETTING,
        ThreadItemKind::SmallChange => whole::SMALL_CHANGE,
        ThreadItemKind::ModelMove => whole::MODEL_MOVE,
        ThreadItemKind::MergeLine => whole::MERGE_LINE,
    }
}

/// Whether a kind is one of the cards Althar writes whole.
const fn is_whole(kind: ThreadItemKind) -> bool {
    matches!(
        kind,
        ThreadItemKind::IssueDraft
            | ThreadItemKind::PushRequest
            | ThreadItemKind::ReviewDraft
            | ThreadItemKind::IssueChanges
            | ThreadItemKind::Automation
            | ThreadItemKind::TaskAsk
            | ThreadItemKind::Setting
            | ThreadItemKind::SmallChange
            | ThreadItemKind::ModelMove
            | ThreadItemKind::MergeLine
    )
}

/// The field of a kind's content that names the record its item stands for, kept beside it in `thread_items.subject_id`
/// (`SUBJECTS`): what finds the card of a task, a draft or a question finds it by that column. None for a kind that stands
/// for nothing.
const fn subject_field(kind: ThreadItemKind) -> Option<&'static str> {
    match kind {
        ThreadItemKind::Task | ThreadItemKind::Artifact => Some("taskId"),
        ThreadItemKind::IssueDraft | ThreadItemKind::ReviewDraft => Some("draftId"),
        ThreadItemKind::IssueChanges => Some("changesId"),
        ThreadItemKind::Automation => Some("automationId"),
        ThreadItemKind::Question => Some("attentionId"),
        _ => None,
    }
}

/// Whether a kind's content names a field, known as the program is built ([`crate::content!`]).
#[doc(hidden)]
pub const fn names_a_field(kind: ThreadItemKind, name: &str) -> bool {
    names(fields_of(kind), name)
}

/// A field read otherwise than it was kept (`AS_KEPT`).
#[derive(Clone, Debug)]
struct Otherwise {
    name: String,
    /// Whether it read at all: absent where it didn't.
    read: bool,
    kept: Json,
}

/// What an item of a kind keeps.
#[derive(Clone, Debug)]
pub struct Content {
    kind: ThreadItemKind,
    fields: Json,
    otherwise: Vec<Otherwise>,
}

/// An item's content, its fields in the order given, as [`althar_record::fields`] takes them, each one its kind names:
/// one it doesn't doesn't build. `content!(Notice; "source" => "runtime", "title" => title, "details" if details)`.
#[macro_export]
macro_rules! content {
    ($kind:ident; $($name:literal $(if $maybe:expr)? $(=> $value:expr)?),* $(,)?) => {{
        $(const { assert!(
            $crate::items::names_a_field(::althar_domain::ThreadItemKind::$kind, $name),
            "this kind of item keeps no field of that name (items/shapes.rs)"
        ) };)*
        $crate::items::Content::made(
            ::althar_domain::ThreadItemKind::$kind,
            ::althar_record::fields! { $($name $(if $maybe)? $(=> $value)?),* },
        )
    }};
}

impl Content {
    /// The content a writer made, each field as its kind's shape has it: a build that checks itself stops at one that isn't.
    pub fn made(kind: ThreadItemKind, fields: Json) -> Self {
        let made = Self::of(kind, fields);
        debug_assert!(
            made.reads_as_written(),
            "a {kind} its shape doesn't read: {}",
            made.fields.text()
        );
        made
    }

    /// Whether every field reads through its kind's shape as it was written.
    fn reads_as_written(&self) -> bool {
        let given = self.fields.fields().unwrap_or_default();
        let read = with_the_rest(fields_of(self.kind), &self.fields, given);
        read.is_some_and(|read| Json::Fields(read).canonical() == self.fields.canonical())
    }

    fn of(kind: ThreadItemKind, fields: Json) -> Self {
        let otherwise = Vec::new();
        Self {
            kind,
            fields,
            otherwise,
        }
    }

    /// An item's content as the store has it, read through its kind's shape (`contentOf`). None for a card written whole
    /// whose JSON isn't an object; any other kind reads as nothing at all where it isn't one.
    pub fn read(kind: ThreadItemKind, json: &str) -> Option<Self> {
        let kept = Json::parse(json).unwrap_or(Json::Null);
        let Some(given) = kept.fields() else {
            return (!is_whole(kind)).then(|| Self::of(kind, Json::Fields(Vec::new())));
        };
        let Some(read) = with_the_rest(fields_of(kind), &kept, given) else {
            return Some(Self::of(kind, kept));
        };
        let read = Json::Fields(read);
        let changed = given.iter().filter_map(|(name, was)| {
            let now = read.get(name);
            let same = now.is_some_and(|now| now == was || now.canonical() == was.canonical());
            (!same).then(|| Otherwise {
                name: name.clone(),
                read: now.is_some(),
                kept: was.clone(),
            })
        });
        let otherwise = changed.collect();
        Some(Self {
            kind,
            fields: read,
            otherwise,
        })
    }

    /// What kind of item keeps it.
    pub fn kind(&self) -> ThreadItemKind {
        self.kind
    }

    /// Its fields, as they read.
    pub fn json(&self) -> &Json {
        &self.fields
    }

    /// One of its fields, as it reads.
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.fields.get(name)
    }

    /// One of its fields that is text.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.fields.text_of(name)
    }

    /// Whether one of its fields is `true`.
    pub fn is(&self, name: &str) -> bool {
        self.get(name) == Some(&Json::Bool(true))
    }

    /// One of its fields as the store kept it, where its shape read it otherwise (`asKept`).
    pub fn as_kept(&self, name: &str) -> Option<&Json> {
        let otherwise = self.otherwise.iter().find(|one| one.name == name);
        otherwise.map_or_else(|| self.get(name), |one| Some(&one.kept))
    }

    /// Changes one of its fields where it stands, or adds it last, as a spread with it does.
    pub fn set(&mut self, name: &str, value: impl Into<Json>) {
        self.otherwise.retain(|one| one.name != name);
        self.fields.set_before(name, value, &[]);
    }

    /// It with each field another object holds, in its order: `{ ...this, ...given }`.
    pub fn set_all(&mut self, given: Json) {
        if let Json::Fields(given) = given {
            for (name, value) in given {
                self.set(&name, value);
            }
        }
    }

    /// Takes one of its fields away. One that didn't read stays as it was kept.
    pub fn remove(&mut self, name: &str) {
        self.otherwise.retain(|one| one.name != name || !one.read);
        self.fields.remove(name);
    }

    /// It as the store keeps it (`storedOf`): as its writer gave it, with each field its writer left as it was read written
    /// as it was kept.
    pub fn stored(&self) -> String {
        if self.otherwise.is_empty() {
            return self.fields.text();
        }
        let mut written = self.fields.clone();
        for one in &self.otherwise {
            written.set_before(&one.name, one.kept.clone(), &[]);
        }
        written.text()
    }

    /// The record its item stands for (`subjectOf`); none for a kind that stands for none.
    pub fn subject(&self) -> Option<&str> {
        let subject = self.text_of(subject_field(self.kind)?);
        subject.filter(|subject| !subject.is_empty())
    }

    /// A step result's step, kept beside it in `thread_items.step` (`stepOf`): what finds a step's latest report, or a
    /// review's, finds it by that column. None for any other kind, and for a report that names no step.
    pub fn step(&self) -> Option<&str> {
        let step = (self.kind == ThreadItemKind::StepResult).then(|| self.text_of("step"));
        step.flatten().filter(|step| !step.is_empty())
    }

    /// Whether two contents say the same, whatever the order of their fields (`sameContent`).
    pub fn says_the_same(&self, other: &Self) -> bool {
        self.fields.canonical() == other.fields.canonical()
    }
}
