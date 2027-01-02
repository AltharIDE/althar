//! A workspace's side of a call, before the transport: its payload read from the wire's JSON and checked, given to its
//! handler, and what it answers or streams written back as JSON. The generated `areas::route` routes the whole API to a
//! workspace's handlers (`areas::Api`, through [`Routes`]); a server that answers only some calls, as a test's does,
//! routes by hand with [`answer`], [`stream`] and [`unanswered`].
//!
//! How a call ends follows Effect's RPC server: it succeeds with a value, fails with its `ApiError` (`Failure::Fail`),
//! or dies (`Failure::Die`), which Effect's server says to the client as a defect of the whole connection.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use futures_core::Stream;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::generated::ApiError;
use crate::rpc::{Call, CallKind, StreamCall, rules};
use crate::validate::Validate;
use crate::wire;

/// How a call didn't succeed: it failed with its error, or it died, with what Effect calls its defect (text, or an
/// error's `{ name, message }`).
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Fail(Box<ApiError>),
    Die(Value),
}

impl Failure {
    /// A death, said in words.
    pub fn die(said: impl Into<String>) -> Self {
        Failure::Die(Value::String(said.into()))
    }
}

impl From<Box<ApiError>> for Failure {
    fn from(error: Box<ApiError>) -> Self {
        Failure::Fail(error)
    }
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Failure::Fail(Box::new(error))
    }
}

/// What a handler answers: its success, or how it didn't.
pub type Answered<T> = Result<T, Failure>;

/// A call's answer on its way, as JSON.
pub type Answering = Pin<Box<dyn Future<Output = Answered<Value>> + Send>>;
/// A stream's chunks on their way, each as the JSON of its values: the stream ends with the first failure.
pub type Streaming = Pin<Box<dyn Stream<Item = Answered<Vec<Value>>> + Send>>;

/// A command not yet run: given why its rules refuse it, where they do, that is what it answers, so what a workspace keeps
/// of the command (its receipt) says so too.
pub type Command = Box<dyn FnOnce(Option<Box<ApiError>>) -> Answering + Send>;

/// A call given to its handler, its payload read and checked; nothing of the handler's has run yet.
pub enum Routed {
    /// A call that answers once.
    Answer(Answering),
    /// A command whose workspace keeps a receipt of it, a refusal by its rules included.
    Command(Command),
    /// A stream.
    Stream(Streaming),
    /// A payload that didn't read or check, and why, as Effect's server says it: the call dies with it.
    Refused(String),
}

/// What routes calls by name to their handlers: [`Routes`] for a whole API, or a test server's own. `None` for a name it
/// doesn't have.
pub trait Router<Cx>: Send + Sync + 'static {
    fn route(&self, cx: &Arc<Cx>, tag: &str, payload: Value) -> Option<Routed>;
}

/// A workspace's handlers of the whole API, routed by the generated `route`.
pub struct Routes<H>(pub Arc<H>);

impl<Cx: Send + Sync + 'static, H: crate::generated::areas::Api<Cx> + 'static> Router<Cx>
    for Routes<H>
{
    fn route(&self, cx: &Arc<Cx>, tag: &str, payload: Value) -> Option<Routed> {
        crate::generated::areas::route(&self.0, cx, tag, payload)
    }
}

/// Reads a payload from the wire's JSON, and checks it, as Effect's server decodes it: why, where it doesn't.
pub fn decode<P: DeserializeOwned + Validate>(payload: Value) -> Result<P, String> {
    P::admits(&payload).map_err(|invalid| invalid.to_string())?;
    let read: P = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    read.validate().map_err(|invalid| invalid.to_string())?;
    Ok(read)
}

/// Writes what a call answers as JSON, refusing a number JSON can't say (NaN or an infinity where the schema has a
/// finite number), as Effect's encoder refuses it rather than send null.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> Answered<Value> {
    wire::check_finite(value)
        .map_err(|error| Failure::die(format!("Failed to encode response: {error}")))?;
    serde_json::to_value(value)
        .map_err(|error| Failure::die(format!("Failed to encode response: {error}")))
}

/// A call that answers once, its payload read and checked before `handle` is given it.
pub fn answer<C, F>(payload: Value, handle: impl FnOnce(C::Payload) -> F) -> Routed
where
    C: Call<Payload: DeserializeOwned + Validate, Success: Serialize>,
    F: Future<Output = Answered<C::Success>> + Send + 'static,
{
    match decode::<C::Payload>(payload) {
        Ok(payload) => {
            let answering = handle(payload);
            Routed::Answer(Box::pin(async move {
                let success = answering.await?;
                encode(&success)
            }))
        }
        Err(why) => Routed::Refused(why),
    }
}

/// A stream, its payload read and checked before `handle` is given it. Each item of `handle`'s stream is one chunk, sent
/// as it comes, the next only once the client has taken it; an empty one is no chunk.
pub fn stream<C, S>(payload: Value, handle: impl FnOnce(C::Payload) -> S) -> Routed
where
    C: StreamCall<Payload: DeserializeOwned + Validate, Chunk: Serialize>,
    S: Stream<Item = Answered<Vec<C::Chunk>>> + Send + 'static,
{
    match decode::<C::Payload>(payload) {
        Ok(payload) => Routed::Stream(Box::pin(Encoded {
            chunks: Box::pin(handle(payload)),
        })),
        Err(why) => Routed::Refused(why),
    }
}

/// A call a server knows but doesn't answer, as a test's server leaves every call it doesn't use: its payload read and
/// checked as any call's is, then it dies, a stream as it starts, as `Effect.die('unused')` and `Stream.die('unused')`
/// do. `None` for a name the API doesn't have.
pub fn unanswered(tag: &str, payload: Value) -> Option<Routed> {
    let rules = rules(tag)?;
    if let Err(why) = crate::generated::areas::check(tag, payload)? {
        return Some(Routed::Refused(why));
    }
    Some(if rules.kind == CallKind::Stream {
        Routed::Stream(Box::pin(Died(Some(Failure::die("unused")))))
    } else {
        Routed::Answer(Box::pin(async { Err(Failure::die("unused")) }))
    })
}

/// A stream whose chunks are written as JSON as they come.
struct Encoded<T> {
    chunks: Pin<Box<dyn Stream<Item = Answered<Vec<T>>> + Send>>,
}

impl<T: Serialize> Stream for Encoded<T> {
    type Item = Answered<Vec<Value>>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.chunks.as_mut().poll_next(context).map(|chunk| {
            chunk.map(|chunk| chunk.and_then(|values| values.iter().map(encode).collect()))
        })
    }
}

/// A stream that dies as it starts.
struct Died(Option<Failure>);

impl Stream for Died {
    type Item = Answered<Vec<Value>>;

    fn poll_next(mut self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Ready(self.0.take().map(Err))
    }
}
