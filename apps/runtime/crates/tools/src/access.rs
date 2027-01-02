//! Who calls Althar's tools: a session of an agent's, and the turn it is in as it calls (`ToolAccess`,
//! packages/runtime/src/agents/tools/toolServer.ts).

use crate::catalog::Role;

/// A session, and what its call may be taken for.
#[derive(Clone, Debug)]
pub struct Access {
    /// Which of a task's agents it is.
    pub role: Role,
    /// Its project.
    pub project_id: String,
    /// Its thread.
    pub thread_id: String,
    /// The provider session it is.
    pub session_id: String,
    /// Its task, where it has one: the coordinator has none.
    pub task_id: Option<String>,
    /// The turn it is in, read again for each request; none on a session as it was let in.
    pub turn: Option<Turn>,
}

/// What began a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Origin {
    /// A person's message.
    Person,
    /// News Althar brought.
    News,
    /// Althar itself.
    #[default]
    System,
}

/// The session's turn now, as the record has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// Which it is: none where none is live.
    pub id: Option<String>,
    /// What began it.
    pub origin: Origin,
    /// The person did, in the window or on a paired device.
    pub by_person: bool,
    /// Their messages in it, by id.
    pub messages: Vec<String>,
    /// Those from a client on the local socket, which give none of their word.
    pub socket_messages: Vec<String>,
}
