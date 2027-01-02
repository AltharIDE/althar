//! Effect's RPC server over a byte stream, as the TypeScript runtime serves the contract over a port (`serverProtocol`
//! in `packages/contracts/src/protocol/transport.ts`, `RpcServer.make` in Effect): each frame is the wire's JSON
//! (`althar_wire::wire`) of one message. The server says it's ready, `[0]`, then answers `[0, request]` with
//! `[1, response]` until the client closes, `[1]`.
//!
//! - **Request** `{ _tag, id, tag, payload, headers }`: a call of the API, by its name. One the API doesn't have, or
//!   whose payload doesn't read or check, dies at once (an `Exit` with a `Die` cause). A request with the id of one still
//!   in flight is ignored. Each runs as a task of its own, so a slow call never holds up another: first its rules
//!   ([`crate::rules`]), then its handler, behind others in the background lane where it goes there ([`crate::lanes`]).
//! - **Exit** `{ _tag, requestId, exit }`: how a call ended. `Success` with its value (null for none); `Failure` with
//!   its cause, `Fail` and the call's `ApiError`, or `Interrupt` where it was stopped. A call whose handler dies is no
//!   `Exit` but a **Defect** `{ _tag, defect }`, which Effect's client takes as the whole connection's: every call in
//!   flight fails with it.
//! - **Chunk** `{ _tag, requestId, values }`: a stream's values, sent together; the next only once the client has sent
//!   **Ack** for it, so a slow reader holds back its stream and never the connection. A stream that ends is an `Exit`,
//!   sent once its last chunk is acknowledged.
//! - **Interrupt** `{ _tag, requestId }`: the client stops a call; it ends with an `Interrupt` cause, and nothing more is
//!   sent for it. **Ping** is answered **Pong**. **Eof** says the client sends nothing more: what it sends while calls
//!   are still in flight is ignored.
//! - A message that isn't the protocol's closes the connection, saying nothing; the client closing it (`[1]`), or going,
//!   stops every call in flight, each ending as interrupted.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll};

use althar_wire::generated::{ApiError, ClientIdentity};
use althar_wire::rpc::{CallRules, rules};
use althar_wire::server::{Answered, Failure, Routed, Router};
use althar_wire::wire;
use futures_core::Stream;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};

use crate::approval::{APPROVAL_HEADER, Approval, Asking};
use crate::frames::{Frames, FramesOut, Incoming, MAX_FRAME, Outgoing};
use crate::lanes::{Behind, in_background, queues};
use crate::rules::{Headers, Refusal, Workspace, api_version_refusal, refused_by};

/// What a call's approval came to: none where nothing it could lift refuses the call, which is refused as it was.
pub type Admitted = Result<Option<Approval>, Box<ApiError>>;

/// What says whether a connection's client may make a call, beyond the rules every call has: asked before each it makes, so one
/// whose leave to come in was taken is refused from then on.
pub trait Authority: Send + Sync + std::fmt::Debug {
    fn check<'a>(
        &'a self,
        identity: &'a ClientIdentity,
    ) -> Pin<Box<dyn Future<Output = Result<(), Box<ApiError>>> + Send + 'a>>;

    /// The approval a call its rules refuse carries, checked: refused where it doesn't hold.
    fn admit<'a>(
        &'a self,
        asking: Asking<'a>,
    ) -> Pin<Box<dyn Future<Output = Admitted> + Send + 'a>>;
}

/// A connection's client and what it may make: who the workspace took it for, the workspace's own person and device (to
/// tell the person's own clients), whether its listener takes the calls only those may make (`AdminListener`), and the
/// background lane all connections share.
#[derive(Clone, Debug)]
pub struct Connection {
    /// Its own id, no other's while the runtime runs: what is kept of it beside its calls is found by it.
    pub id: Arc<str>,
    pub identity: ClientIdentity,
    pub workspace: Workspace,
    pub admin_listener: bool,
    /// Whether it is the command line's own task's, which has a window's powers: what it answers says where it was answered.
    pub command_line: bool,
    pub behind: Behind,
    /// What says, before each call, that its client may still make it; none where no client's leave is ever taken.
    pub authority: Option<Arc<dyn Authority>>,
}

/// What a handler is told of the call it answers (the area traits' `Cx`).
#[derive(Clone, Debug)]
pub struct Caller {
    /// Its connection's own id.
    pub connection: Arc<str>,
    /// Who makes it, as the connection was taken: never from its payload.
    pub identity: ClientIdentity,
    /// The call's rules, its name among them.
    pub rules: &'static CallRules,
    pub headers: Headers,
    /// Whether its listener takes the calls only the person's own clients may make.
    pub admin_listener: bool,
    /// Whether the command line's own task makes it.
    pub command_line: bool,
    /// Whether it runs in the background lane, so its reads go to the store's background reader.
    pub background: bool,
    /// What its connection began and it alone may follow and end, by id: a socket's sign-ins. Kept as long as it lasts.
    pub began: Arc<Mutex<HashSet<String>>>,
    /// The phone's approval it is made by, where that is what let it through: set before its handler runs, for this call alone.
    pub approval: OnceLock<Arc<Approval>>,
}

/// How a connection ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The client closed it (`[1]`).
    Closed,
    /// The stream ended, or failed, under it.
    Gone,
    /// It sent what isn't the protocol's, or what can't be read: closed, nothing said.
    Broken(String),
}

/// A request's id as its client gave it, said back as it came: a number, or text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum RequestId {
    Number(u64),
    Text(String),
}

impl RequestId {
    /// An id as `transport.ts` takes one: text of 1 to 128 characters, or a whole number from 0 to 2^53 - 1.
    fn read(value: &Value) -> Option<RequestId> {
        match value {
            Value::String(text) => {
                let length = text.encode_utf16().count();
                (1..=128)
                    .contains(&length)
                    .then(|| RequestId::Text(text.clone()))
            }
            Value::Number(number) => {
                let whole = number.as_u64().or_else(|| {
                    number
                        .as_f64()
                        .filter(|float| float.fract() == 0.0 && *float >= 0.0)
                        .map(|float| float as u64)
                })?;
                (whole <= MAX_SAFE_INTEGER).then_some(RequestId::Number(whole))
            }
            _ => None,
        }
    }

    fn json(&self) -> Value {
        match self {
            RequestId::Number(number) => json!(number),
            RequestId::Text(text) => json!(text),
        }
    }
}

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// What Effect numbers a call's fiber by, in its `Interrupt` cause: one count for the whole process, as its fibers are.
static FIBERS: AtomicU64 = AtomicU64::new(1);

/// A call in flight: whoever takes it out of the map says how it ended, so it is said once.
struct Flight {
    /// When it came, so calls stopped together end in the order they came, as Effect's map keeps them.
    order: u64,
    fiber: u64,
    task: Option<AbortHandle>,
    /// A stream's acknowledgement of its last chunk.
    acked: Option<watch::Sender<bool>>,
}

#[derive(Default)]
struct Flights {
    calls: HashMap<RequestId, Flight>,
    next: u64,
    /// The client said `Eof` while calls were in flight: what else it sends is ignored until they end.
    ended: bool,
}

/// What a connection's calls share: those in flight, and the way out.
struct Shared {
    flights: Mutex<Flights>,
    out: mpsc::UnboundedSender<Out>,
    /// What its calls began that others may not touch ([`Caller::began`]).
    began: Arc<Mutex<HashSet<String>>>,
}

impl Shared {
    fn flights(&self) -> MutexGuard<'_, Flights> {
        // A panic while the lock was held left nothing half-done that matters: the map is whole either way.
        self.flights
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn send(&self, response: Value) {
        let _ = self.out.send(Out::Response(response));
    }

    /// Ends a call as it came to an end, where it's still in flight: once it's out of the map, nothing more of it goes.
    fn finish(&self, id: &RequestId, ending: Ending) {
        let mut flights = self.flights();
        if flights.calls.remove(id).is_none() {
            return;
        }
        if flights.calls.is_empty() {
            flights.ended = false;
        }
        // Sent under the lock, so nothing said of the call after it can go before it.
        match ending {
            Ending::Success(value) => self.send(exit(id, tagged("Success", [("value", value)]))),
            Ending::Fail(error) => self.send(exit(id, failure(tagged("Fail", [("error", error)])))),
            Ending::Die(defect) => self.send(tagged("Defect", [("defect", defect)])),
        }
    }

    /// Sends a stream's chunk, where the call is still in flight, and marks it waiting for its acknowledgement.
    fn chunk(&self, id: &RequestId, values: Vec<Value>) -> bool {
        let flights = self.flights();
        let Some(flight) = flights.calls.get(id) else {
            return false;
        };
        if let Some(acked) = &flight.acked {
            acked.send_replace(false);
        }
        let values = Value::Array(values);
        self.send(tagged(
            "Chunk",
            [("requestId", id.json()), ("values", values)],
        ));
        true
    }

    /// Stops a call in flight, saying it was interrupted.
    fn interrupt(&self, id: &RequestId) {
        let mut flights = self.flights();
        if let Some(flight) = flights.calls.remove(id) {
            if flights.calls.is_empty() {
                flights.ended = false;
            }
            stop(&flight);
            self.send(interrupted(id, flight.fiber));
        }
    }

    /// Stops every call in flight, in the order they came; saying each was interrupted where `say`.
    fn stop_all(&self, say: bool) {
        let mut flights = self.flights();
        let mut stopped: Vec<(RequestId, Flight)> = flights.calls.drain().collect();
        flights.ended = false;
        stopped.sort_by_key(|(_, flight)| flight.order);
        for (id, flight) in stopped {
            stop(&flight);
            if say {
                self.send(interrupted(&id, flight.fiber));
            }
        }
    }
}

fn stop(flight: &Flight) {
    if let Some(task) = &flight.task {
        task.abort();
    }
}

/// How a call came to an end, other than stopped.
enum Ending {
    Success(Value),
    Fail(Value),
    Die(Value),
}

/// A message by its tag, its parts moved into it: `json!` copies what it is given whole, which for a long thread's answer
/// is every word of it, once for each message it goes inside.
fn tagged<const PARTS: usize>(tag: &str, parts: [(&str, Value); PARTS]) -> Value {
    let tag = ("_tag".to_owned(), Value::from(tag));
    let parts = parts.map(|(name, part)| (name.to_owned(), part));
    Value::Object(std::iter::once(tag).chain(parts).collect())
}

fn exit(id: &RequestId, exit: Value) -> Value {
    tagged("Exit", [("requestId", id.json()), ("exit", exit)])
}

fn failure(cause: Value) -> Value {
    tagged("Failure", [("cause", Value::Array(vec![cause]))])
}

fn interrupted(id: &RequestId, fiber: u64) -> Value {
    exit(
        id,
        failure(json!({ "_tag": "Interrupt", "fiberId": fiber })),
    )
}

fn died(id: &RequestId, defect: &str) -> Value {
    exit(id, failure(json!({ "_tag": "Die", "defect": defect })))
}

/// Serves the API over a connection whose client has said who it is, until it closes or goes: `[0]` first, then each
/// request as it comes. Dropping the future stops every call in flight.
pub async fn serve<R, W, H>(reader: R, writer: W, connection: Connection, router: Arc<H>) -> Ended
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    H: Router<Caller>,
{
    serve_frames(Frames(reader), FramesOut(writer), connection, router).await
}

/// Serves the API as [`serve`] does, over a connection whose frames come and go some other way than a stream of its
/// own: one of the many a pipe carries ([`crate::pipe`]).
pub async fn serve_frames<I, O, H>(
    mut incoming: I,
    outgoing: O,
    connection: Connection,
    router: Arc<H>,
) -> Ended
where
    I: Incoming,
    O: Outgoing,
    H: Router<Caller>,
{
    let (out, queue) = mpsc::unbounded_channel();
    let shared = Arc::new(Shared {
        flights: Mutex::new(Flights::default()),
        out,
        began: Arc::default(),
    });
    let mut tasks = JoinSet::new();
    // Ready, before it takes a request: one sent sooner may go unheard.
    let _ = shared.out.send(Out::Ready);
    let writing = write_all(outgoing, queue);
    tokio::pin!(writing);
    let ended = {
        let reading = read_all(&mut incoming, &shared, &mut tasks, &connection, &router);
        tokio::pin!(reading);
        tokio::select! {
            ended = &mut reading => Ok(ended),
            written = &mut writing => Err(written),
        }
    };
    let ended = match ended {
        Ok(ended) => ended,
        Err(written) => {
            // The way out failed, or a response was past what a frame may hold, which closes the connection as the
            // TypeScript's port closes it: nothing more can be said.
            shared.stop_all(false);
            return written.err().unwrap_or(Ended::Gone);
        }
    };
    // The client closing, or going, stops what it asked, each said to end interrupted; a client breaking the protocol
    // hears nothing more.
    shared.stop_all(!matches!(ended, Ended::Broken(_)));
    // What's queued goes, then the stream closes; a call still ending is out of the map, so sends nothing more.
    let _ = shared.out.send(Out::Stop);
    tasks.abort_all();
    let _ = writing.await;
    ended
}

/// What goes out: the server's ready, a response, or that nothing more does.
enum Out {
    Ready,
    Response(Value),
    Stop,
}

/// Writes the server's ready, `[0]`, and each response as `[1, response]`, a frame each, until told to stop; then
/// closes the stream. A response past what a frame may hold, or a write that fails, ends it.
async fn write_all<O: Outgoing>(
    mut outgoing: O,
    mut queue: mpsc::UnboundedReceiver<Out>,
) -> Result<(), Ended> {
    while let Some(out) = queue.recv().await {
        let message = match out {
            Out::Ready => json!([0]),
            Out::Response(response) => Value::Array(vec![1.into(), response]),
            Out::Stop => break,
        };
        let body = wire::encode_json(&message).map_err(|error| Ended::Broken(error.to_string()))?;
        if body.len() > MAX_FRAME {
            return Err(Ended::Broken(format!(
                "a response of {} bytes, past the frame's limit",
                body.len()
            )));
        }
        outgoing.send(body).await.map_err(|_| Ended::Gone)?;
    }
    outgoing.close().await;
    Ok(())
}

/// Reads the client's messages until it closes, goes, or breaks the protocol.
async fn read_all<I, H>(
    incoming: &mut I,
    shared: &Arc<Shared>,
    tasks: &mut JoinSet<()>,
    connection: &Connection,
    router: &Arc<H>,
) -> Ended
where
    I: Incoming,
    H: Router<Caller>,
{
    loop {
        // What ended meanwhile is let go of.
        while tasks.try_join_next().is_some() {}
        let body = match incoming.next().await {
            Ok(Some(body)) => body,
            Ok(None) => return Ended::Gone,
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                return Ended::Broken(error.to_string());
            }
            Err(_) => return Ended::Gone,
        };
        let message = match wire::decode_json(&body) {
            Ok(message) => message,
            Err(error) => return Ended::Broken(error.to_string()),
        };
        drop(body);
        let request = match envelope(message) {
            Ok(Some(request)) => request,
            Ok(None) => return Ended::Closed,
            Err(why) => return Ended::Broken(why),
        };
        match request {
            FromClient::Request(request) => start(request, shared, tasks, connection, router),
            FromClient::Ack(id) => {
                if let Some(acked) = shared
                    .flights()
                    .calls
                    .get(&id)
                    .and_then(|flight| flight.acked.as_ref())
                {
                    acked.send_replace(true);
                }
            }
            FromClient::Interrupt(id) => shared.interrupt(&id),
            FromClient::Ping => shared.send(json!({ "_tag": "Pong" })),
            FromClient::Eof => {
                let mut flights = shared.flights();
                flights.ended = !flights.calls.is_empty();
            }
        }
    }
}

/// A message from the client, its envelope checked as `transport.ts` checks it.
enum FromClient {
    Request(Request),
    Ack(RequestId),
    Interrupt(RequestId),
    Ping,
    Eof,
}

struct Request {
    id: RequestId,
    tag: String,
    payload: Value,
    headers: Headers,
}

/// Reads `[0, message]`, or `[1]` for the client closing (`None`): anything else isn't the protocol's.
fn envelope(message: Value) -> Result<Option<FromClient>, String> {
    let broken = || "a message that isn't the protocol's".to_owned();
    let Value::Array(mut parts) = message else {
        return Err(broken());
    };
    let kind = parts.first().and_then(Value::as_f64);
    match (kind, parts.len()) {
        (Some(1.0), 1) => return Ok(None),
        (Some(0.0), 2) => {}
        _ => return Err(broken()),
    }
    let Some(Value::Object(mut message)) = parts.pop() else {
        return Err(broken());
    };
    let id_of = |message: &serde_json::Map<String, Value>| {
        message
            .get("requestId")
            .and_then(RequestId::read)
            .ok_or_else(broken)
    };
    match message.get("_tag").and_then(Value::as_str) {
        Some("Request") => {
            let id = message
                .get("id")
                .and_then(RequestId::read)
                .ok_or_else(broken)?;
            let tag = match message.get("tag") {
                Some(Value::String(tag)) if (1..=128).contains(&tag.encode_utf16().count()) => {
                    tag.clone()
                }
                _ => return Err(broken()),
            };
            let headers = headers(message.get("headers")).ok_or_else(broken)?;
            // What a JavaScript client leaves undefined comes as null.
            let optional_text = |key: &str| match message.get(key) {
                None | Some(Value::Null) => true,
                Some(Value::String(text)) => text.encode_utf16().count() <= 128,
                Some(_) => false,
            };
            let sampled = matches!(
                message.get("sampled"),
                None | Some(Value::Null | Value::Bool(_))
            );
            if !optional_text("traceId") || !optional_text("spanId") || !sampled {
                return Err(broken());
            }
            let payload = message.remove("payload").unwrap_or(Value::Null);
            Ok(Some(FromClient::Request(Request {
                id,
                tag,
                payload,
                headers,
            })))
        }
        Some("Ack") => Ok(Some(FromClient::Ack(id_of(&message)?))),
        Some("Interrupt") => Ok(Some(FromClient::Interrupt(id_of(&message)?))),
        Some("Ping") => Ok(Some(FromClient::Ping)),
        Some("Eof") => Ok(Some(FromClient::Eof)),
        _ => Err(broken()),
    }
}

/// A request's headers, as `transport.ts` takes them: at most 128, each a name and a value of at most 8192 characters.
fn headers(value: Option<&Value>) -> Option<Headers> {
    let Value::Array(pairs) = value? else {
        return None;
    };
    if pairs.len() > 128 {
        return None;
    }
    let mut read = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let Value::Array(pair) = pair else {
            return None;
        };
        let [Value::String(name), Value::String(value)] = pair.as_slice() else {
            return None;
        };
        if name.encode_utf16().count() > 8192 || value.encode_utf16().count() > 8192 {
            return None;
        }
        read.push((name.as_str(), value.as_str()));
    }
    Some(Headers::from_pairs(read))
}

/// Starts a request: one the API doesn't have, or whose payload doesn't read, dies at once; one with the id of a call in
/// flight, or sent after `Eof` while calls are, is ignored; any other runs as a task of its own.
fn start<H: Router<Caller>>(
    request: Request,
    shared: &Arc<Shared>,
    tasks: &mut JoinSet<()>,
    connection: &Connection,
    router: &Arc<H>,
) {
    let Request {
        id,
        tag,
        payload,
        headers,
    } = request;
    let unknown = || format!("Unknown request tag: {tag}");
    let Some(rules) = rules(&tag) else {
        return shared.send(died(&id, &unknown()));
    };
    let background = in_background(rules, &headers);
    let caller = Arc::new(Caller {
        connection: connection.id.clone(),
        identity: connection.identity.clone(),
        rules,
        headers,
        admin_listener: connection.admin_listener,
        command_line: connection.command_line,
        background,
        began: shared.began.clone(),
        approval: OnceLock::new(),
    });
    // Kept beside the call only where an approval is to be checked against it.
    let approving = caller.headers.get(APPROVAL_HEADER).map(|_| payload.clone());
    let routed = match router.route(&caller, &tag, payload) {
        None => return shared.send(died(&id, &unknown())),
        Some(Routed::Refused(why)) => return shared.send(died(&id, &why)),
        Some(routed) => routed,
    };
    let (acked, waiting) = match routed {
        Routed::Stream(_) => {
            let (acked, waiting) = watch::channel(false);
            (Some(acked), Some(waiting))
        }
        _ => (None, None),
    };
    {
        let mut flights = shared.flights();
        if flights.calls.contains_key(&id) || flights.ended {
            return;
        }
        let order = flights.next;
        flights.next += 1;
        flights.calls.insert(
            id.clone(),
            Flight {
                order,
                fiber: FIBERS.fetch_add(1, Ordering::Relaxed),
                task: None,
                acked,
            },
        );
    }
    let call = Call {
        id: id.clone(),
        caller,
        approving,
        connection: connection.clone(),
        shared: shared.clone(),
    };
    // Not background work: a call is its connection's, which holds it here and ends it as it closes.
    #[allow(clippy::disallowed_methods)]
    let task = tasks.spawn(call.run(routed, waiting));
    if let Some(flight) = shared.flights().calls.get_mut(&id) {
        flight.task = Some(task);
    }
}

/// One call, as its task runs it.
struct Call {
    id: RequestId,
    caller: Arc<Caller>,
    /// Its payload, where it carries an approval.
    approving: Option<Value>,
    connection: Connection,
    shared: Arc<Shared>,
}

impl Call {
    async fn run(self, routed: Routed, waiting: Option<watch::Receiver<bool>>) {
        let ending = match CatchUnwind(Box::pin(self.answer(routed, waiting))).await {
            Ok(ending) => ending,
            Err(panic) => Some(Ending::Die(
                json!({ "name": "Error", "message": panic_message(panic.as_ref()) }),
            )),
        };
        let Some(ending) = ending else { return };
        self.shared.finish(&self.id, ending);
    }

    /// The call's rules, then its handler: how it ended, or nothing where it ended already (a stream stopped).
    async fn answer(
        &self,
        routed: Routed,
        waiting: Option<watch::Receiver<bool>>,
    ) -> Option<Ending> {
        let rules = self.caller.rules;
        // Its version first, as the TypeScript's middleware refuses it, then whether its client may still ask anything, then
        // the rules the contract declares on it.
        if let Some(refusal) = api_version_refusal(&self.caller.headers) {
            return Some(fail(&refusal));
        }
        if let Some(authority) = &self.connection.authority
            && let Err(refusal) = authority.check(&self.caller.identity).await
        {
            return Some(fail(&refusal));
        }
        let refused = refused_by(
            rules,
            &self.caller.identity,
            &self.connection.workspace,
            self.connection.admin_listener,
        );
        // A phone's approval of this call alone lifts what refuses a socket (ADR-119); without one, refused as before.
        let approval = match refused {
            Some(Refusal::Socket | Refusal::Admin) => match self.approval().await {
                Ok(approval) => approval,
                Err(refusal) => return Some(fail(&refusal)),
            },
            _ => None,
        };
        let refused = refused.filter(|_| approval.is_none());
        if let Some(refusal) = refused.filter(|refusal| *refusal != Refusal::Admin) {
            return Some(fail(&refusal.error(rules.tag)));
        }
        if let Some(approval) = approval {
            // A command uses its challenge up as its receipt is made, in turn with every other's.
            if !matches!(routed, Routed::Command(_))
                && let Err(refusal) = approval.take()
            {
                return Some(fail(&refusal));
            }
            // Set once: a call is answered once.
            let _ = self.caller.approval.set(Arc::new(approval));
        }
        // A call only the person's own clients may make fails as its own handler would, in its lane.
        let _place = if queues(rules, self.caller.background) {
            Some(self.connection.behind.place().await)
        } else {
            None
        };
        let refused = refused.map(|refusal| refusal.error(rules.tag));
        match (routed, refused) {
            // Kept as the command's own failure, in its receipt.
            (Routed::Command(command), refused) => Some(ended(command(refused).await)),
            (_, Some(refused)) => Some(fail(&refused)),
            (Routed::Answer(answering), None) => Some(ended(answering.await)),
            (Routed::Stream(chunks), None) => self.stream(chunks, waiting?).await,
            (Routed::Refused(why), None) => Some(Ending::Die(json!(why))),
        }
    }

    /// The approval the call carries, checked; none where it carries none.
    async fn approval(&self) -> Admitted {
        let (Some(payload), Some(authority)) = (&self.approving, &self.connection.authority) else {
            return Ok(None);
        };
        let Some(said) = self.caller.headers.get(APPROVAL_HEADER) else {
            return Ok(None);
        };
        let asking = Asking {
            identity: &self.caller.identity,
            admin_listener: self.connection.admin_listener,
            rules: self.caller.rules,
            said,
            payload,
        };
        authority.admit(asking).await
    }

    /// Sends a stream's chunks, each once the one before it is acknowledged, then how it ended.
    async fn stream(
        &self,
        mut chunks: Pin<Box<dyn Stream<Item = Answered<Vec<Value>>> + Send>>,
        mut acked: watch::Receiver<bool>,
    ) -> Option<Ending> {
        loop {
            match Next(chunks.as_mut()).await {
                None => return Some(Ending::Success(Value::Null)),
                Some(Err(failure)) => return Some(ended(Err(failure))),
                Some(Ok(values)) if values.is_empty() => {}
                Some(Ok(values)) => {
                    if !self.shared.chunk(&self.id, values) {
                        return None;
                    }
                    // Stopped while it waits: the sender went with its call.
                    acked.wait_for(|acked| *acked).await.ok()?;
                }
            }
        }
    }
}

fn fail(error: &althar_wire::generated::ApiError) -> Ending {
    Ending::Fail(serde_json::to_value(error).unwrap_or(Value::Null))
}

fn ended(answered: Answered<Value>) -> Ending {
    match answered {
        Ok(value) => Ending::Success(value),
        Err(Failure::Fail(error)) => fail(&error),
        Err(Failure::Die(defect)) => Ending::Die(defect),
    }
}

/// The next item of a stream.
struct Next<'a, S: ?Sized>(Pin<&'a mut S>);

impl<S: Stream + ?Sized> Future for Next<'_, S> {
    type Output = Option<S::Item>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        self.0.as_mut().poll_next(context)
    }
}

/// A future whose panic is caught as it's polled, so a handler's panic ends its call, as a defect, and never the server.
struct CatchUnwind<'a, T>(Pin<Box<dyn Future<Output = T> + Send + 'a>>);

impl<T> Future for CatchUnwind<'_, T> {
    type Output = Result<T, Box<dyn Any + Send>>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let inner = self.0.as_mut();
        match std::panic::catch_unwind(AssertUnwindSafe(|| inner.poll(context))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Err(panic) => Poll::Ready(Err(panic)),
        }
    }
}

fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|said| (*said).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a handler panicked".to_owned())
}
