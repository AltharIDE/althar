//! What agents' tools ask of the app that hosts the runtime, which has the pages, Chromium and this computer's apps
//! (`RuntimeOptions.screenshot`, `page`, `computer` and `computerEnded`, packages/runtime/src/store/instance/config.ts):
//! each answered with what it came to, or why it couldn't, in words for the agent.

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};

/// What came of asking, or why nothing did, in words for the agent.
pub type Answered<T> = BoxFuture<'static, Result<T, String>>;

/// A picture taken of a page, and the page's title.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Screenshot {
    /// A PNG, in base64.
    pub png: String,
    pub width: f64,
    pub height: f64,
    pub title: String,
}

/// What a page answers: words, and a picture of it where one was asked for.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PageAnswer {
    pub text: String,
    pub picture: Option<PagePicture>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PagePicture {
    /// A PNG, in base64.
    pub png: String,
}

/// What the computer answers: words, and a picture of a window or the display where one was asked for.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ComputerAnswer {
    pub text: String,
    pub picture: Option<ComputerPicture>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerPicture {
    /// Its bytes, in base64.
    pub data: String,
    pub mime_type: String,
}

/// Whose turn drives the computer: taken from the session that calls, never from what it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub task_id: String,
    pub session_id: String,
    pub thread_id: String,
    pub turn_id: String,
    pub title: String,
}

impl Owner {
    /// It, as the app reads it.
    pub fn told(&self) -> Value {
        json!({
            "taskId": self.task_id,
            "sessionId": self.session_id,
            "threadId": self.thread_id,
            "turnId": self.turn_id,
            "title": self.title,
        })
    }
}

/// The app, as the tools ask it. One who stops waiting for an answer, as its turn is stopped, has the app told, so nothing is
/// driven for nobody.
pub trait App: Send + Sync + 'static {
    /// A picture of a web page nobody has open.
    fn screenshot(&self, shot: Value) -> Answered<Screenshot>;
    /// Something of the page beside a conversation, `owner`'s: a task's or a project's.
    fn page(&self, owner: &str, call: Value) -> Answered<PageAnswer>;
    /// Something of this computer's apps, for a turn.
    fn computer(&self, owner: &Owner, call: Value) -> Answered<ComputerAnswer>;
    /// A turn that drove the computer is over: whatever it held goes.
    fn computer_ended(&self, owner: &Owner);
}
