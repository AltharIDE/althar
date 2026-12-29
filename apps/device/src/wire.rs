//! What is asked and answered over the pipes: a JSON object a line each way, an answer carrying its request's `id`.
//! Requests for different tasks are done side by side, so answers come as they are ready, not in the order asked.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A request, and the number its answer is known by.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

/// What can be asked.
#[derive(Debug, Deserialize)]
#[serde(tag = "call", rename_all = "camelCase")]
pub enum Call {
    /// Every task's simulator, running or not.
    List,
    /// The task's simulator, made if it has none, and running once this answers.
    Start { task: Task },
    /// Puts a built app on it.
    Install { task: Task, app: PathBuf },
    /// Opens an installed app from its start, and says what its screen shows.
    Open { task: Task, app: String },
    /// One thing read or done on its screen.
    Act { task: Task, act: Act },
    /// Its screen as a picture, written to `to`.
    Screenshot { task: Task, to: PathBuf },
    /// Shuts it down, keeping what is on it.
    Stop { task: Task },
    /// Shuts it down and deletes it, with all that is on it.
    Remove { task: Task },
}

/// What a lead does on a screen. An element is named as the screen's own reading names it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Act {
    Look,
    Tap {
        name: String,
    },
    Fill {
        name: String,
        text: String,
    },
    TapAt {
        at: Point,
        screen: Size,
    },
    Swipe {
        from: Point,
        to: Point,
        screen: Size,
    },
    Press {
        button: Button,
    },
}

/// A place on the screen, in the device's points.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// The screen's size in the same points, as its reading gives it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// A button a phone has, or stands in for one.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Button {
    Home,
    Lock,
    AppSwitcher,
}

/// A task's id, safe to name a simulator by: letters, digits, `-` and `_`, 64 at most.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct Task(String);

impl Task {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Task {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        let safe = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
        if (1..=64).contains(&id.len()) && id.bytes().all(safe) {
            Ok(Self(id))
        } else {
            Err("a task's id is 1 to 64 letters, digits, - or _")
        }
    }
}

/// An answer: what was asked for, or why not.
#[derive(Debug, Serialize)]
pub struct Answer {
    /// None where the line asked couldn't be read, so has no number to answer by.
    pub id: Option<u64>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Ok(Value),
    Error(Refusal),
}

/// Why not: a code to decide by, and the facts for whoever reads the log.
#[derive(Debug, Serialize)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

/// What stops a request.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the request can't be read: {0}")]
    Unreadable(String),
    #[error("{running} simulators run already, of {cap} at most")]
    Full { running: usize, cap: usize },
    #[error("the task has no simulator running")]
    NotRunning,
    #[error("no iPhone simulator is installed")]
    NoPhone,
    #[error("{program} isn't installed")]
    Missing { program: String },
    #[error("{program} didn't answer in {seconds} s")]
    Slow { program: String, seconds: u64 },
    #[error("{program} failed: {said}")]
    Failed { program: String, said: String },
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => "unreadable",
            Self::Full { .. } => "full",
            Self::NotRunning => "notRunning",
            Self::NoPhone => "noPhone",
            Self::Missing { .. } => "missing",
            Self::Slow { .. } => "slow",
            Self::Failed { .. } => "failed",
        }
    }
}

impl From<Result<Value, Error>> for Outcome {
    fn from(result: Result<Value, Error>) -> Self {
        match result {
            Ok(value) => Self::Ok(value),
            Err(error) => Self::Error(Refusal {
                code: error.code(),
                message: error.to_string(),
            }),
        }
    }
}
