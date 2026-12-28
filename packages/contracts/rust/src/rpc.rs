//! What a call is, as data: its name, its area, whether it streams, and the rules the workspace holds it to
//! (`api/rpc.ts`). The generated `calls` module has a type for each call that says these and what it takes and answers,
//! bound so a client can send and read it and a workspace read and answer it.

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A call, a command (which takes the client's `commandId`, so sending it again is a safe retry) or a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallKind {
    Call,
    Command,
    Stream,
}

/// Where the workspace runs a call: as it comes, or behind everything else, a few at a time, when nobody waits on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lane {
    #[default]
    Immediate,
    Background,
}

/// A call's rules, as `api.schema.json` records them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallRules {
    pub tag: &'static str,
    /// The area of the API it is in (`packages/contracts/src/api/<area>.ts`), whose trait a workspace answers it in.
    pub area: &'static str,
    pub kind: CallKind,
    /// Whether a socket may make it: a client of the profile's private socket, or a device paired with the workspace.
    pub socket: bool,
    /// Whether only the person's own clients may make it, as pairing a device.
    pub admin: bool,
    /// Whether only a window on the workspace's own computer may make it, as opening an editor there.
    pub here: bool,
    /// The lane a read nobody waits on may go in.
    pub lane: Lane,
}

/// A call that answers once. A client sends its payload and reads its success, which is all these bounds ask, so a client
/// may read a call as types of its own. A workspace's side reads and checks the payload and sends the success, and asks
/// for that where it answers (`server::answer`).
pub trait Call {
    const RULES: CallRules;
    type Payload: Serialize + Send + 'static;
    type Success: DeserializeOwned + Send + 'static;
}

/// A call that answers in chunks until it ends, or until the client stops it.
pub trait StreamCall {
    const RULES: CallRules;
    type Payload: Serialize + Send + 'static;
    type Chunk: DeserializeOwned + Send + 'static;
}

/// What a call that takes nothing is sent: `{}`, as an empty struct is. It reads from anything but null, as one does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoPayload;

impl Serialize for NoPayload {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_map(Some(0))?.end()
    }
}

impl<'de> Deserialize<'de> for NoPayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        IgnoredAny::deserialize(deserializer).map(|_| NoPayload)
    }
}

/// A call's rules by its name, for one this client knows.
pub fn rules(tag: &str) -> Option<&'static CallRules> {
    let calls = &crate::generated::calls::CALLS;
    calls
        .binary_search_by(|rules| rules.tag.cmp(tag))
        .ok()
        .map(|at| &calls[at])
}
