//! Althar's tools as the TypeScript defines them, from packages/runtime/tools.json: what each is listed as, who has it, how
//! its input is read and how a failure of it is worded. The file is written by the TypeScript's own test
//! (packages/runtime/tests/agents/tools/toolCatalog.test.ts), so nothing of a tool is said twice; what a tool does is its
//! area's, registered by its key (`registry`).

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::takes::Takes;

const WRITTEN: &str = include_str!("../../../../../packages/runtime/tools.json");

/// Where a description names the computer it is read on.
const DEVICE: &str = "{thisDevice}";

/// Which of a task's agents a session is, or the project's coordinator.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The project's coordinator.
    Coordinator,
    /// A task's lead, or a helper of its.
    Lead,
    /// A review's reviewer.
    Reviewer,
}

/// One of Althar's tools.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    /// Its name, and its role after it where two roles have a tool of one name: what its handler is registered by.
    pub key: String,
    /// Its name, as its agent calls it.
    pub name: String,
    /// Who is offered it.
    pub roles: Vec<Role>,
    /// Given to the lead of a review of someone else's pull request too.
    #[serde(default)]
    pub in_review: bool,
    /// Given to a lead's helper too.
    #[serde(default)]
    pub in_helper: bool,
    /// Given to a chat with no project too.
    #[serde(default)]
    pub in_chat: bool,
    /// Its input stays out of what is kept of its calls.
    #[serde(default)]
    pub private_input: bool,
    /// Its call stops where its agent leaves.
    #[serde(default)]
    pub cancel_with_request: bool,
    /// What it does is asked for by the person: authorized and kept with a receipt before it is done.
    #[serde(default)]
    pub asked_for: bool,
    /// How its input is read.
    pub(crate) takes: Reads,
    /// What its agent is told of an input that isn't read, `{why}` where the reading's words go.
    pub(crate) unreadable: Option<String>,
    /// How a failure is worded, where it isn't as every other tool's.
    pub(crate) failed: Option<Failed>,
    description: String,
    input_schema: Box<RawValue>,
}

/// How a tool's input is read.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Reads {
    /// Not at all, or by a reading of the tool's own (`reading`).
    Said(Without),
    /// By its schema.
    Takes(Takes),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub(crate) enum Without {
    #[serde(rename = "nothing")]
    Nothing,
    #[serde(rename = "its own")]
    ItsOwn,
}

/// How a tool words a failure in its own way.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Failed {
    /// What didn't happen, in place of `Althar could not do that`.
    pub did: Option<String>,
    /// The error's own message, as it is.
    pub own: bool,
    /// These words, whatever it was: where `own`, only for one with no message.
    pub always: Option<String>,
    /// The runtime's words, after these, but for a failure they have none for.
    pub after: Option<String>,
}

/// An operation of the `computer` tool: how a call of it is read, and one that is right.
#[derive(Debug, Deserialize)]
pub(crate) struct Operation {
    pub op: String,
    pub takes: Takes,
    pub example: String,
}

/// What one kind of session is offered, for the tests to hold the listing to.
#[derive(Debug, Deserialize)]
pub struct Session {
    /// What it is, in words.
    pub who: String,
    /// Its role.
    pub role: Role,
    /// The keys of the tools it is offered, in order.
    pub offered: Vec<String>,
}

/// Every tool, in the order they are served.
#[derive(Debug, Deserialize)]
pub struct Catalog {
    /// Every tool, in the order they are listed.
    pub tools: Vec<Tool>,
    pub(crate) computer: Vec<Operation>,
    /// One session of each kind, as the TypeScript offers it its tools.
    pub sessions: Vec<Session>,
}

/// Why a catalog couldn't be read: the file's own mistake, at a place in it.
#[derive(Debug, thiserror::Error)]
#[error("the tools' catalog couldn't be read: {0}")]
pub struct Unread(#[from] serde_json::Error);

impl Catalog {
    /// A catalog from its JSON, in tools.json's shape.
    pub fn read(written: &str) -> Result<Self, Unread> {
        Ok(serde_json::from_str(written)?)
    }

    /// Althar's own, read once.
    pub fn althar() -> Result<&'static Self, Unread> {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        if let Some(read) = CATALOG.get() {
            return Ok(read);
        }
        let read = Self::read(WRITTEN)?;
        Ok(CATALOG.get_or_init(|| read))
    }

    /// The tools of a role, in the order they are listed.
    pub fn of(&self, role: Role) -> impl Iterator<Item = &Tool> {
        self.tools
            .iter()
            .filter(move |tool| tool.roles.contains(&role))
    }

    /// The tool of a key.
    pub fn tool(&self, key: &str) -> Option<&Tool> {
        self.tools.iter().find(|tool| tool.key == key)
    }
}

impl Tool {
    /// What its agent reads of it, on this computer.
    pub fn description(&self) -> String {
        self.description_on(this_device())
    }

    /// The same, on a computer called so.
    pub fn description_on(&self, device: &str) -> String {
        self.description.replace(DEVICE, device)
    }

    /// The input it is listed with, as JSON Schema, byte for byte as the TypeScript lists it.
    pub fn input_schema(&self) -> &RawValue {
        &self.input_schema
    }
}

/// What this computer is called in words (`thisDevice`, packages/runtime/src/store/words/device.ts).
fn this_device() -> &'static str {
    if cfg!(target_os = "macos") {
        "this Mac"
    } else if cfg!(windows) {
        "this PC"
    } else {
        "this computer"
    }
}
