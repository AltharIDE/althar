//! A script served to the fake agents of a test (packages/provider-adapters/src/testing/socketScript.ts): each asks for its
//! role's next turn on a local socket, and tells what it was given and answered. A turn is its acts, as JSON.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;

/// Where the script stands, and what came of it.
#[derive(Default)]
pub struct Played {
    /// Each role's turns to come.
    pub turns: HashMap<String, VecDeque<Value>>,
    taken: usize,
    /// What each scripted turn was given, words steered into it after among them.
    pub given: Vec<Value>,
    pub answered: Vec<Value>,
    /// What went otherwise than written.
    pub wrong: Vec<Value>,
    /// Every prompt, scripted or not.
    pub prompts: Vec<String>,
    /// What each session was asked to start with.
    pub sessions: Vec<Value>,
}

impl Played {
    fn answer(&mut self, asked: &Value) -> Value {
        match asked["do"].as_str().unwrap() {
            "take" => {
                let role = asked["role"].as_str().unwrap();
                let turn = self.turns.get_mut(role).and_then(VecDeque::pop_front);
                turn.map_or(Value::Null, |acts| {
                    self.taken += 1;
                    json!({ "turn": self.taken - 1, "acts": acts })
                })
            }
            "given" => Self::keep(&mut self.given, asked),
            "answered" => Self::keep(&mut self.answered, asked),
            "wrong" => Self::keep(&mut self.wrong, asked),
            "session" => Self::keep(&mut self.sessions, asked),
            "prompt" => {
                self.prompts.push(asked["one"].as_str().unwrap().to_owned());
                Value::Null
            }
            _ => Value::Null,
        }
    }

    fn keep(list: &mut Vec<Value>, asked: &Value) -> Value {
        list.push(asked["one"].clone());
        Value::Null
    }
}

/// A script, served until it is dropped.
pub struct Script {
    played: Arc<Mutex<Played>>,
    pub path: PathBuf,
    serving: JoinHandle<()>,
}

impl Drop for Script {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

fn locked(played: &Mutex<Played>) -> MutexGuard<'_, Played> {
    played.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn talk(mut socket: UnixStream, played: Arc<Mutex<Played>>) {
    let (reading, mut writing) = socket.split();
    let mut lines = BufReader::new(reading).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let asked: Value = serde_json::from_str(&line).unwrap();
        let value = locked(&played).answer(&asked);
        let answer = format!("{}\n", json!({ "id": asked["id"], "value": value }));
        if writing.write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}

impl Script {
    /// Serves from a socket in `folder`.
    pub fn serve(folder: &Path) -> Self {
        let path = folder.join("s");
        let listener = UnixListener::bind(&path).unwrap();
        let played: Arc<Mutex<Played>> = Arc::default();
        let hears = played.clone();
        let serving = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(talk(socket, hears.clone()));
            }
        });
        Self {
            played,
            path,
            serving,
        }
    }

    /// Writes a role's next turn: its acts, in their order.
    pub fn then(&self, role: &str, acts: Value) {
        let mut played = self.played();
        played
            .turns
            .entry(role.to_owned())
            .or_default()
            .push_back(acts);
    }

    pub fn played(&self) -> MutexGuard<'_, Played> {
        locked(&self.played)
    }
}
