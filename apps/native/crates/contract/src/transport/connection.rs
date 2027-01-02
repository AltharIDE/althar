//! Effect's RPC over a byte stream, as the contract's `clientProtocol` runs it over a port: the client sends `[0, request]`
//! and `[1]` to close, the server answers `[1, response]`. Many calls are in flight at once, each by its own id: one
//! [`Driver`] reads every answer and hands each to the call that waits on it, decoded, so neither a long stream nor a
//! large answer holds up the rest, and no caller's thread decodes. A stream's chunks are acknowledged one by one as the
//! caller takes them, which is all that lets the server send the next: a slow reader holds the stream back, never
//! the connection.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_channel::{mpsc, oneshot};
use futures_lite::{AsyncRead, AsyncWrite, AsyncWriteExt, FutureExt as _, StreamExt as _};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::frames::{MAX_FRAME, read_frame, write_frame};
use super::handshake::{Handshake, shake};
use crate::generated::ClientIdentity;
use crate::rpc::Lane;
use crate::{API_VERSION, ApiError, wire};

/// The header naming the API version a request speaks: a workspace refuses one of another, or one without it.
pub const API_VERSION_HEADER: &str = "x-althar-api-version";
/// The header a read nobody waits on carries, so the workspace runs it behind everything else.
pub const LANE_HEADER: &str = "x-althar-lane";

/// A connection to a workspace's API, shared by every clone; it closes once the last clone, and the last stream on it,
/// is gone.
#[derive(Clone)]
pub struct Connection {
    shared: Arc<Shared>,
    _open: Arc<Open>,
}

/// What the connection's callers and its driver share.
struct Shared {
    outgoing: mpsc::UnboundedSender<Outgoing>,
    pending: Mutex<Pending>,
    next: AtomicU64,
}

struct Pending {
    waiting: HashMap<u64, Waiting>,
    /// Why the connection ended, once it has: a call made after fails with it at once.
    ended: Option<Box<ApiError>>,
}

enum Waiting {
    Answer(Box<dyn FnOnce(Result<Value, Box<ApiError>>) + Send>),
    Stream(Box<dyn Chunks>),
}

/// Where a stream's chunks go, decoded.
trait Chunks: Send {
    /// Hands a chunk on: false where the caller no longer takes them, or it didn't read.
    fn chunk(&mut self, values: Vec<Value>) -> bool;
    /// Whether the caller has stopped taking them.
    fn stopped(&self) -> bool;
    fn end(self: Box<Self>, result: Result<(), Box<ApiError>>);
}

enum Outgoing {
    /// A request, encoded only as it goes, by the driver, so a large payload is never encoded on the caller's thread.
    Request {
        id: u64,
        encode: Box<dyn FnOnce() -> Result<Vec<u8>, Box<ApiError>> + Send>,
    },
    /// A frame already encoded: an acknowledgement or an interruption.
    Frame(Vec<u8>),
    Close,
}

/// Held by every handle to the connection: once the last is gone, the connection says it's closing and closes.
struct Open {
    outgoing: mpsc::UnboundedSender<Outgoing>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = self.outgoing.unbounded_send(Outgoing::Close);
    }
}

/// Reads and writes the connection: run it on any executor, or on a thread of its own ([`Driver::run_on_thread`]). It
/// ends when the connection does, failing whatever still waits; and so does dropping it before then, as an executor
/// shutting down drops what it runs, so nothing waits on a connection nobody drives.
#[must_use = "the connection does nothing until its driver runs"]
pub struct Driver {
    running: Pin<Box<dyn Future<Output = ()> + Send>>,
    shared: Arc<Shared>,
}

impl Future for Driver {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        self.running.as_mut().poll(context)
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        // Where the connection ended already, this fails nothing more: nothing waits, and its first error stands.
        self.shared
            .end(ApiError::connection_closed().with_detail("the connection's driver was dropped"));
    }
}

impl Driver {
    /// Runs the connection on a thread of its own, for a caller with no executor to give it.
    pub fn run_on_thread(self, name: &str) -> std::io::Result<std::thread::JoinHandle<()>> {
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || async_io::block_on(self))
    }
}

/// An answer on its way. The request has gone (or is queued to) as the call was made: dropping this only stops
/// waiting, and the workspace still does what it was asked.
#[must_use = "an answer says whether the call worked"]
pub struct Answer<T> {
    state: AnswerState<T>,
}

enum AnswerState<T> {
    Waiting(oneshot::Receiver<Result<T, Box<ApiError>>>),
    Refused(Option<Box<ApiError>>),
}

impl<T> Answer<T> {
    /// A call refused before it went.
    pub fn refused(error: Box<ApiError>) -> Self {
        Answer {
            state: AnswerState::Refused(Some(error)),
        }
    }
}

impl<T> Future for Answer<T> {
    type Output = Result<T, Box<ApiError>>;
    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        match &mut self.state {
            AnswerState::Waiting(answer) => match Pin::new(answer).poll(context) {
                Poll::Ready(Ok(result)) => Poll::Ready(result),
                // The driver went without answering: it ended with the connection.
                Poll::Ready(Err(_)) => Poll::Ready(Err(ApiError::connection_closed())),
                Poll::Pending => Poll::Pending,
            },
            AnswerState::Refused(error) => Poll::Ready(Err(error
                .take()
                .unwrap_or_else(|| ApiError::request_failed("an answer polled again")))),
        }
    }
}

/// A stream's chunks as the driver hands them on, each acknowledged as it's taken.
pub(crate) struct StreamChunks<T> {
    pub(crate) id: u64,
    pub(crate) chunks: mpsc::UnboundedReceiver<Result<Vec<T>, Box<ApiError>>>,
    /// The connection, kept open while the stream is taken.
    pub(crate) connection: Connection,
}

impl<T> StreamChunks<T> {
    /// The next chunk, acknowledged so the server sends the one after; `None` once the stream has ended.
    pub(crate) fn poll_chunk(
        &mut self,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Vec<T>, Box<ApiError>>>> {
        let polled = self.chunks.poll_next(context);
        if let Poll::Ready(Some(Ok(_))) = &polled {
            self.connection
                .send_frame(&json!([0, { "_tag": "Ack", "requestId": self.id }]));
        }
        polled
    }

    /// Stops the stream, where it hasn't ended: the server stops making it. Closed first, so a chunk the driver is
    /// handing on as this runs sees it and interrupts the stream itself.
    pub(crate) fn stop(&mut self) {
        self.chunks.close();
        let waiting = self.connection.shared.lock().waiting.remove(&self.id);
        if waiting.is_some() {
            self.connection
                .send_frame(&json!([0, { "_tag": "Interrupt", "requestId": self.id }]));
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        // A panic while the lock was held left nothing half-done that matters: the map is whole either way.
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn take(&self, id: u64) -> Option<Waiting> {
        self.lock().waiting.remove(&id)
    }

    /// Fails one call or stream.
    fn fail(&self, id: u64, error: Box<ApiError>) {
        match self.take(id) {
            Some(Waiting::Answer(answer)) => answer(Err(error)),
            Some(Waiting::Stream(stream)) => stream.end(Err(error)),
            None => {}
        }
    }

    /// Ends the connection: every call still waiting fails, and so does each made after.
    fn end(&self, error: Box<ApiError>) {
        let waiting = {
            let mut pending = self.lock();
            pending.ended.get_or_insert(error.clone());
            std::mem::take(&mut pending.waiting)
        };
        for (_, waiting) in waiting {
            match waiting {
                Waiting::Answer(answer) => answer(Err(error.clone())),
                Waiting::Stream(stream) => stream.end(Err(error.clone())),
            }
        }
    }
}

impl Connection {
    /// Opens a connection over any byte stream: says who it is, waits for the RPC server as long as the handshake's
    /// deadline (`Handshake::deadline`), and gives the connection and the driver that runs it, with who the workspace
    /// took it for where the handshake says.
    pub async fn open<R, W>(
        reader: R,
        writer: W,
        handshake: Handshake,
    ) -> Result<(Connection, Driver, Option<ClientIdentity>), Box<ApiError>>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let deadline = handshake.deadline();
        Connection::open_within(reader, writer, handshake, deadline).await
    }

    /// Opens a connection as `open` does, waiting for the workspace to take it and be ready until the deadline given, or
    /// for as long as the stream lasts where there is none.
    pub async fn open_within<R, W>(
        mut reader: R,
        mut writer: W,
        handshake: Handshake,
        deadline: Option<Duration>,
    ) -> Result<(Connection, Driver, Option<ClientIdentity>), Box<ApiError>>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let identity = shake(&mut reader, &mut writer, &handshake, deadline).await?;
        let (outgoing, queue) = mpsc::unbounded();
        let shared = Arc::new(Shared {
            outgoing: outgoing.clone(),
            pending: Mutex::new(Pending {
                waiting: HashMap::new(),
                ended: None,
            }),
            next: AtomicU64::new(0),
        });
        let driver = Driver {
            running: Box::pin(drive(shared.clone(), reader, writer, queue)),
            shared: shared.clone(),
        };
        Ok((
            Connection {
                shared,
                _open: Arc::new(Open { outgoing }),
            },
            driver,
            identity,
        ))
    }

    /// Makes a call by its name, its payload JSON and its answer read as `T`.
    pub fn request<T, P>(&self, tag: &'static str, payload: P, lane: Lane) -> Answer<T>
    where
        T: DeserializeOwned + Send + 'static,
        P: Serialize + Send + 'static,
    {
        let (answer, waiting) = oneshot::channel();
        let read = move |result: Result<Value, Box<ApiError>>| {
            let read =
                result.and_then(|value| serde_json::from_value::<T>(value).map_err(unreadable));
            let _ = answer.send(read);
        };
        match self.start(tag, payload, lane, Waiting::Answer(Box::new(read))) {
            Ok(_) => Answer {
                state: AnswerState::Waiting(waiting),
            },
            Err(error) => Answer::refused(error),
        }
    }

    /// Starts a stream by its name, its payload JSON, and its chunks' members read as `T`.
    pub(crate) fn stream<T, P>(
        &self,
        tag: &'static str,
        payload: P,
    ) -> Result<StreamChunks<T>, Box<ApiError>>
    where
        T: DeserializeOwned + Send + 'static,
        P: Serialize + Send + 'static,
    {
        let (sink, chunks) = mpsc::unbounded();
        let id = self.start(
            tag,
            payload,
            Lane::Immediate,
            Waiting::Stream(Box::new(Sink { chunks: sink })),
        )?;
        Ok(StreamChunks {
            id,
            chunks,
            connection: self.clone(),
        })
    }

    /// Whether the connection has ended, and why.
    pub fn ended(&self) -> Option<Box<ApiError>> {
        self.shared.lock().ended.clone()
    }

    fn start<P: Serialize + Send + 'static>(
        &self,
        tag: &'static str,
        payload: P,
        lane: Lane,
        waiting: Waiting,
    ) -> Result<u64, Box<ApiError>> {
        let id = self.shared.next.fetch_add(1, Ordering::Relaxed);
        {
            let mut pending = self.shared.lock();
            if let Some(error) = &pending.ended {
                return Err(error.clone());
            }
            pending.waiting.insert(id, waiting);
        }
        let encode = Box::new(move || {
            // Refused rather than sent as null, which is all serde_json would make of NaN or an infinity.
            wire::check_finite(&payload)
                .map_err(|error| ApiError::request_failed(error.to_string()))?;
            let payload = serde_json::to_value(&payload)
                .map_err(|error| ApiError::request_failed(error.to_string()))?;
            let mut headers = vec![json!([API_VERSION_HEADER, API_VERSION.to_string()])];
            if lane == Lane::Background {
                headers.push(json!([LANE_HEADER, "background"]));
            }
            let request = json!([0, { "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": headers }]);
            wire::encode_json(&request).map_err(|error| ApiError::request_failed(error.to_string()))
        });
        if self
            .shared
            .outgoing
            .unbounded_send(Outgoing::Request { id, encode })
            .is_err()
        {
            self.shared.fail(id, ApiError::connection_closed());
        }
        Ok(id)
    }

    /// Queues a small frame of the protocol's own.
    fn send_frame(&self, message: &Value) {
        if let Ok(body) = wire::encode_json(message) {
            let _ = self.shared.outgoing.unbounded_send(Outgoing::Frame(body));
        }
    }

    /// Closes the connection now, for every clone: what waits fails, and the workspace stops serving it.
    pub fn close(&self) {
        let _ = self.shared.outgoing.unbounded_send(Outgoing::Close);
    }
}

struct Sink<T> {
    chunks: mpsc::UnboundedSender<Result<Vec<T>, Box<ApiError>>>,
}

impl<T: DeserializeOwned + Send> Chunks for Sink<T> {
    fn chunk(&mut self, values: Vec<Value>) -> bool {
        match values
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<Vec<T>, _>>()
        {
            Ok(chunk) => self.chunks.unbounded_send(Ok(chunk)).is_ok(),
            Err(error) => {
                // A chunk that doesn't read ends the stream, as a schema's failure ends an Effect stream.
                let _ = self.chunks.unbounded_send(Err(unreadable(error)));
                false
            }
        }
    }

    fn stopped(&self) -> bool {
        self.chunks.is_closed()
    }

    fn end(self: Box<Self>, result: Result<(), Box<ApiError>>) {
        if let Err(error) = result {
            let _ = self.chunks.unbounded_send(Err(error));
        }
    }
}

fn unreadable(error: serde_json::Error) -> Box<ApiError> {
    ApiError::request_failed(format!("the workspace's answer didn't read: {error}"))
}

/// The connection's two halves, run together until either ends; then everything still waiting fails.
async fn drive<R, W>(
    shared: Arc<Shared>,
    mut reader: R,
    mut writer: W,
    mut queue: mpsc::UnboundedReceiver<Outgoing>,
) where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let reading = async {
        loop {
            let body = match read_frame(&mut reader, MAX_FRAME).await {
                Ok(Some(body)) => body,
                Ok(None) => return ApiError::connection_closed(),
                Err(error) => return ApiError::connection_closed().with_detail(error.to_string()),
            };
            let message = match wire::decode_json(&body) {
                Ok(message) => message,
                Err(error) => return ApiError::connection_closed().with_detail(error.to_string()),
            };
            drop(body);
            if let Err(why) = route(&shared, message) {
                return ApiError::connection_closed().with_detail(why);
            }
        }
    };
    let writing = async {
        while let Some(outgoing) = queue.next().await {
            let body = match outgoing {
                Outgoing::Request { id, encode } => match encode() {
                    Ok(body) if body.len() <= MAX_FRAME => body,
                    Ok(body) => {
                        shared.fail(
                            id,
                            ApiError::request_failed(format!(
                                "a request of {} bytes, past the frame's limit",
                                body.len()
                            )),
                        );
                        continue;
                    }
                    Err(error) => {
                        shared.fail(id, error);
                        continue;
                    }
                },
                Outgoing::Frame(body) => body,
                Outgoing::Close => break,
            };
            if let Err(error) = write_frame(&mut writer, &body).await {
                return ApiError::connection_closed().with_detail(error.to_string());
            }
        }
        // Closing says so, and the workspace stops serving this client.
        if let Ok(body) = wire::encode_json(&json!([1])) {
            let _ = write_frame(&mut writer, &body).await;
        }
        let _ = writer.close().await;
        ApiError::connection_closed()
    };
    let error = reading.or(writing).await;
    shared.end(error);
}

/// Hands one message from the server to what waits on it; an error where it isn't one the protocol has.
fn route(shared: &Shared, message: Value) -> Result<(), String> {
    let Value::Array(mut parts) = message else {
        return Err("a message that isn't the protocol's".into());
    };
    match parts.as_slice() {
        // The server's ready; said once, before the first request, and harmless again.
        [Value::Number(zero)] if zero.as_u64() == Some(0) => return Ok(()),
        [Value::Number(one), Value::Object(_)] if one.as_u64() == Some(1) => {}
        _ => return Err("a message that isn't the protocol's".into()),
    }
    let Some(Value::Object(mut response)) = parts.pop() else {
        unreachable!()
    };
    let id = || {
        response
            .get("requestId")
            .and_then(request_id)
            .ok_or("a response without its request's id")
    };
    match response.get("_tag").and_then(Value::as_str) {
        Some("Exit") => {
            let id = id()?;
            let exit = response
                .remove("exit")
                .ok_or("an exit without its outcome")?;
            match shared.take(id) {
                Some(Waiting::Answer(answer)) => answer(outcome(exit)),
                Some(Waiting::Stream(stream)) => stream.end(outcome(exit).map(|_| ())),
                // A call no longer waited on: a stream stopped, or one interrupted as it ended.
                None => {}
            }
        }
        Some("Chunk") => {
            let id = id()?;
            let Some(Value::Array(values)) = response.remove("values") else {
                return Err("a chunk without values".into());
            };
            if values.is_empty() {
                return Err("an empty chunk".into());
            }
            // Out of the map while it's decoded, so a call starting meanwhile doesn't wait on the lock.
            let mut stream = match shared.take(id) {
                Some(Waiting::Stream(stream)) => stream,
                Some(answer) => {
                    shared.lock().waiting.insert(id, answer);
                    return Err("a chunk for a call that isn't a stream".into());
                }
                // A chunk of a stream already stopped.
                None => return Ok(()),
            };
            let taken = stream.chunk(values);
            {
                // Back only while the caller still takes it: one that stopped meanwhile found nothing to interrupt.
                let mut pending = shared.lock();
                if taken && !stream.stopped() {
                    pending.waiting.insert(id, Waiting::Stream(stream));
                    return Ok(());
                }
            }
            if let Ok(body) =
                wire::encode_json(&json!([0, { "_tag": "Interrupt", "requestId": id }]))
            {
                let _ = shared.outgoing.unbounded_send(Outgoing::Frame(body));
            }
        }
        // The server failed outside any one call: every call in flight fails with it, as Effect's client fails them.
        Some("Defect") => {
            let defect = response.remove("defect").unwrap_or(Value::Null);
            let error =
                ApiError::request_failed(format!("the workspace failed: {}", said(&defect)));
            let waiting = std::mem::take(&mut shared.lock().waiting);
            for (_, waiting) in waiting {
                match waiting {
                    Waiting::Answer(answer) => answer(Err(error.clone())),
                    Waiting::Stream(stream) => stream.end(Err(error.clone())),
                }
            }
        }
        Some("ClientProtocolError") => {
            let ids: Vec<u64> = response
                .get("requestIds")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(request_id).collect())
                .unwrap_or_default();
            for id in ids {
                shared.fail(
                    id,
                    ApiError::request_failed("the connection couldn't carry the request"),
                );
            }
        }
        Some("Pong") => {}
        _ => return Err("a response the protocol doesn't have".into()),
    }
    Ok(())
}

/// A request's id as the server says it back: the number this client sent.
fn request_id(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// What a call's exit says: its value, or why it failed.
fn outcome(exit: Value) -> Result<Value, Box<ApiError>> {
    let Value::Object(mut exit) = exit else {
        return Err(ApiError::request_failed("an exit that isn't one"));
    };
    match exit.get("_tag").and_then(Value::as_str) {
        Some("Success") => Ok(exit.remove("value").unwrap_or(Value::Null)),
        Some("Failure") => {
            let causes = match exit.remove("cause") {
                Some(Value::Array(causes)) => causes,
                _ => Vec::new(),
            };
            // The call's own error first; else why it died; else that it was interrupted.
            if let Some(error) = causes.iter().find(|cause| cause["_tag"] == "Fail") {
                return Err(
                    serde_json::from_value::<Box<ApiError>>(error["error"].clone()).unwrap_or_else(
                        |failure| {
                            ApiError::request_failed(format!(
                                "an error that didn't read: {failure}"
                            ))
                        },
                    ),
                );
            }
            if let Some(death) = causes.iter().find(|cause| cause["_tag"] == "Die") {
                return Err(ApiError::request_failed(format!(
                    "the workspace failed: {}",
                    said(&death["defect"])
                )));
            }
            Err(
                ApiError::new("Interrupted", "Althar could not complete this action.")
                    .with_detail("interrupted"),
            )
        }
        _ => Err(ApiError::request_failed("an exit that isn't one")),
    }
}

/// A defect as a line for a log, cut short.
fn said(defect: &Value) -> String {
    let text = match defect {
        Value::String(text) => text.clone(),
        Value::Object(fields) => fields
            .get("message")
            .and_then(Value::as_str)
            .map_or_else(|| defect.to_string(), str::to_owned),
        other => other.to_string(),
    };
    text.chars().take(500).collect()
}
