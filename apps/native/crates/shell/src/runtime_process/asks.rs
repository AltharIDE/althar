//! What the app asks the runtime and the answers it waits for (apps/desktop/src/main/report/reports.ts's `factsAsker`,
//! runtimeProcess.ts's grants and settling): each ask goes with an id of its own, and its answer comes back to whoever
//! asked. The runtime host answers an ask the runtime went without answering as gone, as Electron's main does, so
//! every ask is answered; a wait can still be cut short (Quit waits four seconds for `work`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;

use serde_json::Value;

use crate::runtime::{FromRuntime, ToRuntime};

#[derive(Default)]
pub struct Asks {
    waiting: Mutex<HashMap<String, SyncSender<FromRuntime>>>,
}

impl Asks {
    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<String, SyncSender<FromRuntime>>> {
        self.waiting.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Asks: `asked` makes the message from its new id, `post` sends it. Where it can't be posted, the answer is
    /// nothing at once.
    pub fn ask(
        &self,
        asked: impl FnOnce(String) -> ToRuntime,
        post: impl FnOnce(ToRuntime) -> bool,
    ) -> Receiver<FromRuntime> {
        let request_id = uuid::Uuid::new_v4().to_string();
        let (answer, answered) = mpsc::sync_channel(1);
        self.waiting().insert(request_id.clone(), answer);
        if !post(asked(request_id.clone())) {
            self.waiting().remove(&request_id);
        }
        answered
    }

    /// Asks, and waits at most `wait` for the answer's value; none where it didn't come, or said nothing.
    pub fn ask_value(
        &self,
        asked: impl FnOnce(String) -> ToRuntime,
        post: impl FnOnce(ToRuntime) -> bool,
        wait: Duration,
    ) -> Option<Value> {
        self.ask(asked, post)
            .recv_timeout(wait)
            .ok()
            .and_then(|said| value_of(&said))
    }

    /// Hands an answer to whoever asked: whether it was one of the app's.
    pub fn answered(&self, said: &FromRuntime) -> bool {
        let Some(request_id) = said.answers() else {
            return false;
        };
        match self.waiting().remove(request_id) {
            Some(answer) => {
                let _ = answer.try_send(said.clone());
                true
            }
            None => false,
        }
    }
}

/// What an answer says: its value, a folder's grant, the owners settled; none for nothing.
pub fn value_of(said: &FromRuntime) -> Option<Value> {
    match said {
        FromRuntime::Facts { answer, .. }
        | FromRuntime::Names { answer, .. }
        | FromRuntime::Work { answer, .. }
        | FromRuntime::OwnServers { answer, .. }
        | FromRuntime::OwnSkills { answer, .. } => {
            answer.value.clone().filter(|value| !value.is_null())
        }
        FromRuntime::FolderAllowed { grant, .. } => grant.clone().map(Value::String),
        FromRuntime::SettledAmong { value, .. } => Some(Value::from(value.clone())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::runtime::Answer;

    #[test]
    fn hands_each_answer_to_whoever_asked_and_nothing_where_it_couldnt_be_posted() {
        let asks = Asks::default();
        let mut posted = None;
        let answered = asks.ask(
            |request_id| ToRuntime::Work { request_id },
            |message| {
                posted = Some(message);
                true
            },
        );
        let Some(ToRuntime::Work { request_id }) = posted else {
            panic!("an ask")
        };
        assert!(!asks.answered(&FromRuntime::Work {
            request_id: "other".into(),
            answer: Answer::default()
        }));
        assert!(asks.answered(&FromRuntime::Work {
            request_id: request_id.clone(),
            answer: Answer {
                value: Some(json!({ "leads": 1 })),
                error: None
            },
        }));
        assert_eq!(
            value_of(&answered.recv().unwrap()),
            Some(json!({ "leads": 1 }))
        );
        let unposted = asks.ask_value(
            |request_id| ToRuntime::Names { request_id },
            |_| false,
            Duration::from_millis(10),
        );
        assert_eq!(unposted, None);
        assert_eq!(
            value_of(&FromRuntime::FolderAllowed {
                request_id: "r".into(),
                grant: Some("g".into())
            }),
            Some(json!("g"))
        );
    }
}
