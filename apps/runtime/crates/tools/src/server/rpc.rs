//! JSON-RPC as MCP writes it: the messages of a request's body, and the answers to them, field for field as the
//! TypeScript's SDK reads and writes them, since every agent's client reads the raw answer.

use althar_rules::json::{Json, Object};

use crate::json::{quoted, written};

/// The largest whole number JavaScript holds exactly.
const MOST: f64 = 9_007_199_254_740_991.0;

/// A request's id: a text, or a whole number.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Id(Json);

impl Id {
    fn read(value: &Json) -> Option<Self> {
        is_id(value).then(|| Self(value.clone()))
    }

    /// Nothing can be called off by an id JavaScript takes for false.
    fn is_said(&self) -> bool {
        !matches!(&self.0, Json::Number(id) if *id == 0.0) && self.0.text() != Some("")
    }
}

/// A text or a whole number, as an id and a progress token are.
fn is_id(value: &Json) -> bool {
    match value {
        Json::String(_) => true,
        Json::Number(id) => id.fract() == 0.0 && id.abs() <= MOST,
        _ => false,
    }
}

/// A request to be answered.
pub(super) struct Request {
    pub id: Id,
    pub method: String,
    pub params: Option<Json>,
}

/// A message of a body, as far as this server heeds it.
pub(super) enum Message {
    /// To be answered.
    Request(Request),
    /// Calls off a request sent before it on the same stream: its answer is never said, though its tool goes on.
    CallsOff(Id),
    /// A notification, or an answer to nothing asked here.
    Other,
}

/// `_meta`, where a message has it: an object, with a progress token and a task of the kinds they are.
fn meta_is_right(value: Option<&Json>) -> bool {
    let Some(value) = value else {
        return true;
    };
    let Some(meta) = value.object() else {
        return false;
    };
    let task = meta.get("io.modelcontextprotocol/related-task");
    meta.get("progressToken").is_none_or(is_id)
        && task.is_none_or(|task| task.field("taskId").is_some_and(|id| id.text().is_some()))
}

fn only(fields: &Object, names: &[&str]) -> bool {
    fields.keys().iter().all(|name| names.contains(name))
}

impl Message {
    /// A message, where it is one of JSON-RPC's.
    pub(super) fn read(value: &Json) -> Option<Self> {
        let fields = value.object()?;
        if fields.get("jsonrpc").and_then(Json::text) != Some("2.0") {
            return None;
        }
        let id = fields.get("id");
        if let Some(method) = fields.get("method") {
            let method = method.text()?;
            let params = fields.get("params");
            if params.is_some_and(|params| {
                params.object().is_none() || !meta_is_right(params.field("_meta"))
            }) {
                return None;
            }
            return match id {
                Some(id) => {
                    let known = only(fields, &["jsonrpc", "id", "method", "params"]);
                    let request = Request {
                        id: Id::read(id)?,
                        method: method.to_owned(),
                        params: params.cloned(),
                    };
                    known.then_some(Self::Request(request))
                }
                None => only(fields, &["jsonrpc", "method", "params"])
                    .then(|| Self::notified(method, params)),
            };
        }
        let answers = match (fields.get("result"), fields.get("error")) {
            (Some(result), None) => {
                only(fields, &["jsonrpc", "id", "result"])
                    && id.is_some_and(is_id)
                    && result.object().is_some()
                    && meta_is_right(result.field("_meta"))
            }
            (None, Some(error)) => {
                let code = error.field("code");
                only(fields, &["jsonrpc", "id", "error"])
                    && id.is_none_or(is_id)
                    && matches!(code, Some(Json::Number(_)))
                    && code.is_some_and(is_id)
                    && error
                        .field("message")
                        .is_some_and(|said| said.text().is_some())
            }
            _ => false,
        };
        answers.then_some(Self::Other)
    }

    fn notified(method: &str, params: Option<&Json>) -> Self {
        if method != "notifications/cancelled" {
            return Self::Other;
        }
        let field = |name| params.and_then(|params| params.field(name));
        let reads = field("reason").is_none_or(|why| why.text().is_some());
        (field("requestId").and_then(Id::read))
            .filter(|id| reads && id.is_said())
            .map_or(Self::Other, Self::CallsOff)
    }
}

/// The codes JSON-RPC has for what went wrong.
pub(super) const PARSE: i32 = -32700;
pub(super) const INVALID_REQUEST: i32 = -32600;
pub(super) const NO_METHOD: i32 = -32601;
pub(super) const INTERNAL: i32 = -32603;
pub(super) const SERVER: i32 = -32000;

/// A request's answer, from its result as JSON.
pub(super) fn result(id: &Id, result: &str) -> String {
    format!(
        r#"{{"result":{result},"jsonrpc":"2.0","id":{}}}"#,
        written(&id.0)
    )
}

/// A request's answer, where it failed.
pub(super) fn failed(id: &Id, code: i32, message: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{},"error":{{"code":{code},"message":{}}}}}"#,
        written(&id.0),
        quoted(message)
    )
}

/// What is wrong with a body as a whole, which answers none of its messages.
pub(super) fn refused(code: i32, message: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","error":{{"code":{code},"message":{}}},"id":null}}"#,
        quoted(message)
    )
}
