//! JSON-RPC 2.0 both ways, over messages already read (`@agentclientprotocol/sdk`'s `Connection`): requests are answered
//! in the order their answers come, what the agent asks is answered once, and once closed, everything still waiting is
//! told why. A message that is none of JSON-RPC's is said to be, and never ends the connection.
//!
//! What an error is, is what JavaScript's would hold: `{ code, message, data }` of the agent's, or `{ message }` of one
//! of Althar's own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::Queue;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::json::{Fields, stringify};

/// The notification that asks the other side to drop a request.
const CANCEL_REQUEST: &str = "$/cancel_request";

/// What a request is answered with: its result, or its error.
pub type Answer = Result<Value, Value>;

/// What is done with an answer, the moment it is read: before anything read after it.
type Answered = Box<dyn FnOnce(Answer) + Send>;

/// What is done, in the same way, when a request of the agent's is withdrawn: told whether it is because the connection
/// closes, the agent itself having said nothing.
type Withdrawn = Box<dyn FnOnce(bool) + Send>;

/// Who hears what the agent sends. It is told each message in the order they came, and must not wait.
pub trait Peer: Send + Sync {
    /// The agent says this.
    fn notified(&self, method: &str, params: Option<Value>);
    /// The agent asks this, and is answered through `reply`.
    fn asked(&self, method: &str, params: Option<Value>, reply: Reply);
}

/// An error as an agent reads it.
fn error_of(code: i64, message: String, data: Option<Value>) -> Value {
    let mut error = Map::new();
    error.insert("code".to_owned(), code.into());
    error.insert("message".to_owned(), message.into());
    if let Some(data) = data {
        error.insert("data".to_owned(), data);
    }
    Value::Object(error)
}

fn invalid_request(message: &Value) -> Value {
    error_of(-32600, "Invalid request".to_owned(), Some(message.clone()))
}

/// What a message that isn't JSON is answered with.
pub(super) fn parse_error() -> Value {
    protocol_error(error_of(-32700, "Parse error".to_owned(), None))
}

/// A method Althar doesn't take.
pub(crate) fn method_not_found(method: &str) -> Value {
    let data = json!({ "method": method });
    error_of(
        -32601,
        format!("\"Method not found\": {method}"),
        Some(data),
    )
}

/// Params that aren't what the method takes.
pub(super) fn invalid_params(why: &str) -> Value {
    let data = json!({ "_errors": [why] });
    error_of(-32602, "Invalid params".to_owned(), Some(data))
}

/// An error answering what has no id that could be read.
fn protocol_error(error: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": null, "error": error })
}

/// What closed a connection that said nothing else.
pub(super) fn closed_error() -> Value {
    json!({ "message": "ACP connection closed" })
}

fn envelope(value: &Value) -> Option<&Fields> {
    let fields = value.as_object()?;
    (fields.get("jsonrpc")?.as_str()? == "2.0").then_some(fields)
}

fn is_id(value: &Value) -> bool {
    value.is_null() || value.is_string() || value.is_number()
}

fn is_request(value: &Value) -> bool {
    envelope(value).is_some_and(|fields| {
        fields.get("method").is_some_and(Value::is_string) && fields.get("id").is_some_and(is_id)
    })
}

fn is_notification(value: &Value) -> bool {
    envelope(value).is_some_and(|fields| {
        !fields.contains_key("id") && fields.get("method").is_some_and(Value::is_string)
    })
}

fn is_response(value: &Value) -> bool {
    let error = |error: &Value| {
        let whole = |code: &Value| code.is_i64() || code.is_u64();
        error.get("code").is_some_and(whole) && error.get("message").is_some_and(Value::is_string)
    };
    envelope(value).is_some_and(|fields| {
        !fields.contains_key("method")
            && fields.get("id").is_some_and(is_id)
            && match (fields.contains_key("result"), fields.get("error")) {
                (true, None) => true,
                (false, Some(said)) => error(said),
                _ => false,
            }
    })
}

/// Whether it is meant as a response, well made or not: never answered.
fn is_response_shaped(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| {
        let has = |key: &str| fields.contains_key(key);
        !has("method") && (has("id") || has("result") || has("error"))
    })
}

#[derive(Default)]
struct State {
    next: u64,
    pending: HashMap<u64, Answered>,
    /// Each request of the agent's still open, by its id as JSON: which of that id it is, and what its withdrawal does.
    open: HashMap<String, (u64, Option<Withdrawn>)>,
    opened: u64,
    /// Why it closed, once it has.
    closed: Option<Value>,
}

struct Inner {
    state: Mutex<State>,
    out: Queue<String>,
    /// Over once it is closed.
    over: CancellationToken,
}

/// One end of a JSON-RPC connection.
#[derive(Clone)]
pub struct Rpc(Arc<Inner>);

impl Rpc {
    /// An end whose messages go to `out`, a line each.
    pub fn new(out: Queue<String>) -> Self {
        Self(Arc::new(Inner {
            state: Mutex::default(),
            out,
            over: CancellationToken::new(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        let state = self.0.state.lock();
        state.unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, message: &Value) {
        self.0.out.offer(stringify(message));
    }

    /// Whether it has closed.
    pub fn is_closed(&self) -> bool {
        self.0.over.is_cancelled()
    }

    /// Over once it has closed.
    pub async fn closed(&self) {
        self.0.over.cancelled().await;
    }

    /// Closes it, telling everything still waiting why.
    pub fn close(&self, why: Value) {
        let (pending, open) = {
            let mut state = self.state();
            if state.closed.is_some() {
                return;
            }
            state.closed = Some(why.clone());
            (
                std::mem::take(&mut state.pending),
                std::mem::take(&mut state.open),
            )
        };
        self.0.over.cancel();
        let mut pending: Vec<_> = pending.into_iter().collect();
        pending.sort_unstable_by_key(|(id, _)| *id);
        for (_, answered) in pending {
            answered(Err(why.clone()));
        }
        let mut open: Vec<_> = open.into_values().collect();
        open.sort_unstable_by_key(|(opened, _)| *opened);
        for withdrawn in open.into_iter().filter_map(|open| open.1) {
            withdrawn(true);
        }
    }

    /// Has what writes to the agent let go of its input, which ends: an agent whose input ends has nobody to work for, and
    /// goes. Nothing more is written.
    pub fn hangs_up(&self) {
        self.0.out.close();
    }

    /// Says something to the agent.
    pub fn notify(&self, method: &str, params: Value) -> Result<(), Value> {
        if let Some(why) = &self.state().closed {
            return Err(why.clone());
        }
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
        Ok(())
    }

    /// Asks the agent something. `answered` is told the moment its answer is read, or that the connection closed first.
    pub fn request(
        &self,
        method: &str,
        params: Value,
        answered: impl FnOnce(Answer) + Send + 'static,
    ) -> Option<u64> {
        let mut state = self.state();
        if let Some(why) = state.closed.clone() {
            drop(state);
            answered(Err(why));
            return None;
        }
        let id = state.next;
        state.next += 1;
        state.pending.insert(id, Box::new(answered));
        // Sent before the lock is let go, so requests go in the order of their ids.
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        Some(id)
    }

    /// Asks the agent something and waits for its answer. Cut short, the agent is asked to drop it.
    pub async fn ask(&self, method: &str, params: Value) -> Answer {
        let (told, answer) = oneshot::channel();
        let id = self.request(method, params, move |answer| {
            let _ = told.send(answer);
        });
        let mut asked = Asked { rpc: self, id };
        let answer = answer.await.unwrap_or_else(|_| Err(closed_error()));
        asked.id = None;
        answer
    }

    /// Reads one message. ACP has no batches: one is answered as what it isn't.
    pub fn received(&self, message: Value, peer: &dyn Peer) {
        if self.is_closed() {
            return;
        }
        match message {
            message if is_request(&message) || is_notification(&message) => {
                self.called(message, peer);
            }
            message if is_response_shaped(&message) => self.answered(message),
            message => self.send(&protocol_error(invalid_request(&message))),
        }
    }

    /// A request or a notification of the agent's.
    fn called(&self, message: Value, peer: &dyn Peer) {
        let Value::Object(mut message) = message else {
            return;
        };
        let method = match message.shift_remove("method") {
            Some(Value::String(method)) => method,
            _ => return,
        };
        let params = message.shift_remove("params");
        let Some(id) = message.shift_remove("id") else {
            if method == CANCEL_REQUEST {
                self.withdraw(params.as_ref());
            }
            return peer.notified(&method, params);
        };
        let opened = {
            let mut state = self.state();
            state.opened += 1;
            let opened = state.opened;
            state.open.insert(stringify(&id), (opened, None));
            opened
        };
        let reply = Reply {
            rpc: self.clone(),
            id,
            opened,
        };
        peer.asked(&method, params, reply);
    }

    /// The agent asks for one of its requests to be dropped.
    fn withdraw(&self, params: Option<&Value>) {
        let id = params.and_then(|params| params.get("requestId"));
        let withdrawn = id.and_then(|id| {
            let mut state = self.state();
            state.open.get_mut(&stringify(id))?.1.take()
        });
        if let Some(withdrawn) = withdrawn {
            withdrawn(false);
        }
    }

    fn answered(&self, response: Value) {
        let id = response.get("id").and_then(Value::as_u64);
        let answered = id.and_then(|id| self.state().pending.remove(&id));
        let Some(answered) = answered else {
            tracing::debug!("an agent answered what it wasn't asked");
            return;
        };
        if !is_response(&response) {
            return answered(Err(invalid_request(&response)));
        }
        let Value::Object(mut response) = response else {
            return;
        };
        answered(match response.shift_remove("error") {
            Some(error) => Err(error),
            None => Ok(response.shift_remove("result").unwrap_or_default()),
        });
    }
}

/// A request waited on: let go of before it is answered, the agent is asked to drop it.
struct Asked<'a> {
    rpc: &'a Rpc,
    id: Option<u64>,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            // Its answer, where it still comes, is let go.
            let _ = self.rpc.notify(CANCEL_REQUEST, json!({ "requestId": id }));
        }
    }
}

/// What answers one request of the agent's, once.
pub struct Reply {
    rpc: Rpc,
    id: Value,
    opened: u64,
}

impl Reply {
    /// Has `withdrawn` told, the moment it is read, that the agent withdraws its request, or that the connection closes.
    /// Only while the request is being heard (`Peer::asked`), so nothing of it is missed.
    pub fn on_withdrawn(&self, withdrawn: impl FnOnce(bool) + Send + 'static) {
        let mut state = self.rpc.state();
        let open = state.open.get_mut(&stringify(&self.id));
        if let Some(open) = open.filter(|open| open.0 == self.opened) {
            open.1 = Some(Box::new(withdrawn));
        }
    }

    /// Answers it.
    pub fn send(self, answer: Answer) {
        let id = stringify(&self.id);
        {
            let mut state = self.rpc.state();
            // Another of the same id may be open since.
            if state
                .open
                .get(&id)
                .is_some_and(|open| open.0 == self.opened)
            {
                state.open.remove(&id);
            }
            if state.closed.is_some() {
                return;
            }
        }
        let mut message = Map::new();
        message.insert("jsonrpc".to_owned(), "2.0".into());
        message.insert("id".to_owned(), self.id);
        match answer {
            Ok(result) => message.insert("result".to_owned(), result),
            Err(error) => message.insert("error".to_owned(), error),
        };
        self.rpc.send(&Value::Object(message));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Says what it is asked back, and keeps what it is told.
    #[derive(Default)]
    struct Echo {
        told: Mutex<Vec<String>>,
        held: Mutex<Vec<Reply>>,
    }

    impl Peer for Echo {
        fn notified(&self, method: &str, _: Option<Value>) {
            self.told
                .lock()
                .expect("held by no one")
                .push(method.to_owned());
        }

        fn asked(&self, method: &str, params: Option<Value>, reply: Reply) {
            match method {
                "echo" => reply.send(Ok(params.unwrap_or_default())),
                _ => self.held.lock().expect("held by no one").push(reply),
            }
        }
    }

    async fn said(out: &Queue<String>) -> String {
        out.take().await.expect("it is open")
    }

    #[tokio::test]
    async fn what_is_not_json_rpc_is_answered_and_the_connection_goes_on() {
        let out = Queue::unbounded();
        let rpc = Rpc::new(out.clone());
        let peer = Echo::default();
        for wrong in [
            json!([]),
            json!([{ "jsonrpc": "2.0", "method": "a" }]),
            json!(1),
        ] {
            rpc.received(wrong.clone(), &peer);
            let answer = json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32600, "message": "Invalid request", "data": wrong },
            });
            assert_eq!(said(&out).await, stringify(&answer));
        }
        // What is meant as an answer never is.
        rpc.received(json!({ "id": 9, "result": 1 }), &peer);
        rpc.received(
            json!({ "jsonrpc": "2.0", "id": "a", "method": "echo", "params": [1] }),
            &peer,
        );
        assert_eq!(
            said(&out).await,
            r#"{"jsonrpc":"2.0","id":"a","result":[1]}"#
        );
        assert!(!rpc.is_closed());
    }

    #[tokio::test]
    async fn a_request_let_go_of_is_dropped_by_the_other_side_too() {
        let out = Queue::unbounded();
        let rpc = Rpc::new(out.clone());
        tokio::select! {
            biased;
            _ = rpc.ask("slow", json!({})) => panic!("it was answered"),
            () = std::future::ready(()) => {}
        }
        assert!(said(&out).await.contains(r#""method":"slow""#));
        let dropped =
            json!({ "jsonrpc": "2.0", "method": CANCEL_REQUEST, "params": { "requestId": 0 } });
        assert_eq!(said(&out).await, stringify(&dropped));
    }

    #[tokio::test]
    async fn closing_tells_everything_that_waits_why_once() {
        let rpc = Rpc::new(Queue::unbounded());
        let peer = Echo::default();
        let heard = Arc::new(Mutex::new(Vec::new()));
        for id in 0..3 {
            let (one, other) = (heard.clone(), heard.clone());
            rpc.request("a", json!({}), move |answer| {
                one.lock()
                    .expect("held by no one")
                    .push(format!("{id} {answer:?}"));
            });
            rpc.received(
                json!({ "jsonrpc": "2.0", "id": id, "method": "hold" }),
                &peer,
            );
            let held = peer.held.lock().expect("held by no one");
            held.last()
                .expect("it is held")
                .on_withdrawn(move |closing| {
                    other
                        .lock()
                        .expect("held by no one")
                        .push(format!("{id} withdrawn {closing}"));
                });
        }
        rpc.close(json!("over"));
        rpc.close(json!("again"));
        let over = |id| format!("{id} {:?}", Answer::Err(json!("over")));
        let expected = [over(0), over(1), over(2)].into_iter();
        let expected = expected.chain((0..3).map(|id| format!("{id} withdrawn true")));
        assert_eq!(
            *heard.lock().expect("held by no one"),
            expected.collect::<Vec<_>>()
        );
        assert_eq!(rpc.ask("b", json!({})).await, Err(json!("over")));
    }
}
