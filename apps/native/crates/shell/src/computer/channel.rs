//! What the runtime says of computer use over its own process, and what it is answered (`main/computer/ipc.ts`): each
//! call on a thread of its own, called off where the runtime calls it off, and all of them where the runtime goes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::Value;

use super::calls::{Call, Done, Owner};
use super::sessions::{Cancel, Sessions};
use crate::runtime::{Answer, FromRuntime};

/// The runtime's calls under way. Clones are the same.
#[derive(Clone)]
pub struct Channel {
    sessions: Sessions,
    calls: Arc<Mutex<HashMap<String, Arc<Cancel>>>>,
}

fn is_request(id: &str) -> bool {
    super::calls::is_id(id)
}

/// As the control channel carries what a call came to.
pub fn answer_of(done: Done) -> Answer {
    match done {
        Ok(said) => Answer {
            value: serde_json::to_value(said).ok(),
            error: None,
        },
        Err(why) => Answer {
            value: None,
            error: Some(why),
        },
    }
}

impl Channel {
    pub fn new(sessions: Sessions) -> Channel {
        Channel {
            sessions,
            calls: Arc::default(),
        }
    }

    fn calls(&self) -> MutexGuard<'_, HashMap<String, Arc<Cancel>>> {
        self.calls
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Hears what the runtime says, where it is of the computer; `ready` is called on the call's own thread before it
    /// is carried out, and `reply` with what it came to, unless it was called off.
    pub fn hear(
        &self,
        said: &FromRuntime,
        ready: impl FnOnce() + Send + 'static,
        reply: impl FnOnce(String, Done) + Send + 'static,
    ) {
        match said {
            FromRuntime::Computer { id, owner, call } => self.call(id, owner, call, ready, reply),
            FromRuntime::ComputerCancel { id } => {
                let cancel = self.calls().get(id).cloned();
                if let Some(cancel) = cancel {
                    self.sessions.cancel(&cancel);
                }
            }
            FromRuntime::ComputerTurnEnded { owner } => {
                if let Some(owner) = Owner::of(owner) {
                    self.sessions.ended(&owner);
                }
            }
            _ => {}
        }
    }

    fn call(
        &self,
        id: &str,
        owner: &Value,
        asked: &Value,
        ready: impl FnOnce() + Send + 'static,
        reply: impl FnOnce(String, Done) + Send + 'static,
    ) {
        if !is_request(id) || self.calls().contains_key(id) {
            return;
        }
        let id = id.to_owned();
        let (Some(owner), Some(call)) = (Owner::of(owner), Call::of(asked)) else {
            return reply(id, Err("That computer request was invalid.".into()));
        };
        let cancel = Arc::new(Cancel::default());
        self.calls().insert(id.clone(), cancel.clone());
        let (channel, asked, asking) = (self.clone(), asked.clone(), id.clone());
        let started = std::thread::Builder::new()
            .name("computer-call".into())
            .spawn(move || {
                ready();
                let done = (channel.sessions).call(&owner, &call, &asked, &cancel);
                channel.calls().remove(&id);
                if !cancel.is_off() {
                    reply(id, done);
                }
            });
        if started.is_err() {
            self.calls().remove(&asking);
        }
    }

    /// Stops every session, saying why, and calls off every call.
    pub fn stop(&self, why: &str) {
        self.sessions.stop_all(why);
        let calls: Vec<Arc<Cancel>> = self.calls().drain().map(|(_, cancel)| cancel).collect();
        for cancel in calls {
            self.sessions.cancel(&cancel);
        }
    }
}
