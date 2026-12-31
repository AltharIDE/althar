//! One welcomed link as it is served, until it ends: HTTP/2 with the roles turned round. The relay's first stream is its
//! control stream, on which it says what becomes of the link and is given renewed passes; each after is a phone's, given to
//! the workspace's door.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use althar_relay::h2io::{H2Reader, H2Writer};
use althar_relay::names::Door;
use bytes::Bytes;
use futures_util::future::{Either, pending};
use h2::server::{Connection, SendResponse};
use h2::{Ping, PingPong, Reason, RecvStream};
use hyper::{Method, Request, Response, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc, watch};
use tokio_rustls::client::TlsStream;
use tokio_util::sync::CancellationToken;

use super::going_away::Watched;
use super::link::{
    DoorAsked, Held, LINK_WITHIN, LinkEvent, PassNeed, Refusal, RelayClient, Shared, Welcome,
    frame, is_node, message, refusal,
};
use super::pass::is_instant;

const CONTROL: &str = "control.althar-link:0";
/// How long after a GOAWAY the workspace waits for the control stream to say why.
const GOING_AWAY_REASON: Duration = Duration::from_secs(2);
/// A draining node closes what is left after a minute; past this, the workspace closes it itself.
const RETIRING_MOST: Duration = Duration::from_secs(90);
/// Drained links kept for their phones at once; past this, a drained link closes at once.
const RETIRING_LINKS_MOST: usize = 4;
/// Passes that wait for the relay to read them, before the link is given up on.
const PASSES_WAITING: usize = 4;
const STREAMS: u32 = 256;
const STREAM_WINDOW: u32 = 1024 * 1024;
const CONNECTION_WINDOW: u32 = 16 * 1024 * 1024;
const MAX_HEADERS: u32 = 16 * 1024;

/// How one link ended: its first ending stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    /// Gone; or going away for no reason told, its streams kept a while after, where it retires.
    Lost {
        retires: bool,
    },
    Draining,
    Displaced {
        at: Option<String>,
    },
    /// Refusing the pass the relay last had, by its serial.
    Refused {
        reason: Refusal,
        serial: String,
    },
}

const LOST: Ending = Ending::Lost { retires: false };

/// A phone's stream, as the relay brought it. Let go of before it has ended, it is aborted, as the protocol has it.
pub struct RelayStream {
    reader: Arc<Mutex<H2Reader>>,
    writer: H2Writer,
}

/// The end of a phone's stream still to come, once what served it is done.
pub(super) struct Rest(Arc<Mutex<H2Reader>>);

/// How long a phone has to end its side of a stream the workspace has ended.
const LINGERS: Duration = Duration::from_secs(2);

impl RelayStream {
    /// What [`Rest::over`] waits for, taken before the stream is served.
    pub(super) fn rest(&self) -> Rest {
        Rest(self.reader.clone())
    }
}

impl Rest {
    /// Waits, a moment at most, for the phone to end its side: a stream let go of before it has is aborted, and that can
    /// overtake the last of what it was answered.
    pub(super) async fn over(self) {
        let mut passed = [0; 1024];
        let ending = std::future::poll_fn(|context| {
            loop {
                let mut buffer = ReadBuf::new(&mut passed);
                match poll_reader(&self.0, context, &mut buffer) {
                    Poll::Ready(Ok(())) if !buffer.filled().is_empty() => {}
                    Poll::Ready(_) => return Poll::Ready(()),
                    Poll::Pending => return Poll::Pending,
                }
            }
        });
        // The computer's own time, as the network is.
        let _ = tokio::time::timeout(LINGERS, ending).await;
    }
}

fn poll_reader(
    reader: &Mutex<H2Reader>,
    context: &mut Context<'_>,
    buffer: &mut ReadBuf<'_>,
) -> Poll<io::Result<()>> {
    // Only one reads at a time: what serves the stream, then what waits for its end.
    let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
    Pin::new(&mut *reader).poll_read(context, buffer)
}

impl AsyncRead for RelayStream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        poll_reader(&self.reader, context, buffer)
    }
}

impl AsyncWrite for RelayStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.writer).poll_write(context, buffer)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_shutdown(context)
    }
}

type Relayed = Connection<Watched<TlsStream<TcpStream>>, Bytes>;

/// What a session's parts share.
struct Session {
    link: Arc<Shared>,
    /// How it ended, once it has.
    ended: watch::Sender<Option<Ending>>,
    /// The connection is to be let go of, with every stream on it.
    destroyed: CancellationToken,
}

impl Session {
    fn end(&self, ending: Ending) {
        self.ended.send_if_modified(|ended| {
            let first = ended.is_none();
            if first {
                *ended = Some(ending);
            }
            first
        });
    }

    fn destroy(&self, ending: Ending) {
        self.end(ending);
        self.destroyed.cancel();
    }
}

/// Serves a welcomed link until it ends: how it did, and how long it was up. One that retires goes on with the phones on it.
pub(super) async fn serve(
    link: &Arc<Shared>,
    stream: TlsStream<TcpStream>,
    welcome: Welcome,
    region: &str,
    carried: Held,
) -> (Ending, i64) {
    let going_away = Arc::new(Notify::new());
    let session = Arc::new(Session {
        link: link.clone(),
        ended: watch::Sender::new(None),
        destroyed: CancellationToken::new(),
    });
    let handshake = h2::server::Builder::new()
        .max_concurrent_streams(STREAMS)
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_header_list_size(MAX_HEADERS)
        .handshake(Watched::new(stream, going_away.clone()));
    let names = [Door::Api, Door::Workers]
        .map(|door| format!("{}:443", link.names.home(&link.workspace, door, region)));
    let driven = drive(session.clone(), handshake, names, welcome.ping, carried);
    let closed = CancellationToken::new();
    let closing = closed.clone().drop_guard();
    let own = session.clone();
    // Its own, so a link that retires goes on while another is made.
    link.background
        .run("relayLink.session", &link.scope, |_| async move {
            let _closing = closing;
            tokio::select! {
                biased;
                () = own.destroyed.cancelled() => {}
                () = driven => {}
            }
            own.end(LOST);
        });
    // Held by whoever waits for it: gone, as its link's scope closes, takes the session with it.
    let holding = session.destroyed.clone().drop_guard();
    let linked_at = link.clock.now_millis();
    link.told(LinkEvent::Linked {
        region: region.to_owned(),
        node: welcome.node,
        link: welcome.link,
    });
    let mut ended = session.ended.subscribe();
    let ending = async {
        let ended = ended.wait_for(Option::is_some).await.ok();
        ended.and_then(|ended| ended.clone()).unwrap_or(LOST)
    };
    tokio::pin!(ending);
    let ending = tokio::select! {
        biased;
        ending = &mut ending => ending,
        () = going_away.notified() => tokio::select! {
            biased;
            ending = &mut ending => ending,
            () = link.clock.sleep(GOING_AWAY_REASON) => Ending::Lost { retires: true },
        },
    };
    let up_for = link.clock.now_millis() - linked_at;
    let retires = matches!(ending, Ending::Draining | Ending::Lost { retires: true });
    if retires && link.retires(RETIRING_LINKS_MOST) {
        let link = link.clone();
        let own = link.clone();
        own.background
            .run("relayLink.retiring", &own.scope, |_| async move {
                // Kept for the phones on it until the node closes them, or the workspace does.
                let _holding = holding;
                tokio::select! {
                    () = closed.cancelled() => {}
                    () = link.clock.sleep(RETIRING_MOST) => {}
                }
                link.retired();
            });
    }
    (ending, up_for)
}

/// Runs the connection until it ends, or the session is let go of.
async fn drive(
    session: Arc<Session>,
    handshake: impl Future<Output = Result<Relayed, h2::Error>>,
    names: [String; 2],
    ping: Duration,
    carried: Held,
) {
    let clock = session.link.clock.clone();
    let mut unopened = clock.sleep(LINK_WITHIN);
    let connection = tokio::select! {
        connection = handshake => connection,
        () = &mut unopened => return,
    };
    let Ok(mut connection) = connection else {
        return;
    };
    let pings = connection.ping_pong();
    let beating = beat(&session, pings, ping);
    tokio::pin!(beating);
    let mut control = Either::Left(pending::<()>());
    let mut carried = Some(carried);
    loop {
        tokio::select! {
            accepted = connection.accept() => match accepted {
                Some(Ok((request, respond))) => match carried.take() {
                    None => phone(&session, &names, request, respond),
                    // The relay's first stream is its control stream, or this is no relay.
                    Some(carried) => match controls(&session, request, respond, carried) {
                        Some(controlling) => control = Either::Right(Box::pin(controlling)),
                        None => return,
                    },
                },
                Some(Err(_)) | None => return,
            },
            () = &mut control => return,
            () = &mut beating => return,
            // A link without a control stream can't be told anything, or renewed.
            () = &mut unopened, if carried.is_some() => return,
        }
    }
}

/// Pings the relay every so often: over once two intervals pass without an answer, which is a dead link.
async fn beat(session: &Session, pings: Option<PingPong>, every: Duration) {
    let Some(mut pings) = pings else { return };
    let clock = &session.link.clock;
    let dead = i64::try_from(every.as_millis()).unwrap_or(i64::MAX) * 2;
    let mut answered = clock.now_millis();
    let mut waiting = false;
    let mut next = clock.sleep(every);
    loop {
        tokio::select! {
            biased;
            pong = std::future::poll_fn(|context| pings.poll_pong(context)), if waiting => {
                if pong.is_err() {
                    return;
                }
                answered = clock.now_millis();
                waiting = false;
            }
            () = &mut next => {
                if clock.now_millis() - answered >= dead {
                    return;
                }
                if !waiting && pings.send_ping(Ping::opaque()).is_err() {
                    return;
                }
                waiting = true;
                next = clock.sleep(every);
            }
        }
    }
}

fn authority(request: &Request<RecvStream>) -> String {
    let authority = request.uri().authority();
    authority
        .map(|authority| authority.as_str().to_lowercase())
        .unwrap_or_default()
}

/// The relay's control stream, answered: hears what it says and gives it each renewed pass, until it ends.
fn controls(
    session: &Arc<Session>,
    request: Request<RecvStream>,
    mut respond: SendResponse<Bytes>,
    carried: Held,
) -> Option<impl Future<Output = ()> + use<>> {
    if request.method() != Method::CONNECT || authority(&request) != CONTROL {
        return None;
    }
    let mut writer = H2Writer::new(respond.send_response(Response::new(()), false).ok()?);
    let mut reader = H2Reader::new(request.into_body());
    let (gives, mut given) = mpsc::channel::<Held>(PASSES_WAITING);
    session.link.controlled(gives, carried.serial());
    // The pass this link's relay holds: the hello's, then each it is given.
    let (has, had) = watch::channel(carried.serial().to_owned());
    let session = session.clone();
    Some(async move {
        let hearing = async {
            // Too long, not JSON, or a message the workspace knows written wrong: the relay broke the protocol.
            while let Some((kind, message)) = message(&mut reader).await {
                let serial = had.borrow().clone();
                if hears(&session, &kind, &message, serial).is_none() {
                    return;
                }
            }
        };
        let giving = async {
            while let Some(pass) = given.recv().await {
                let Some(frame) = frame(&json!({ "type": "pass", "pass": pass.raw })) else {
                    continue;
                };
                if writer.write_all(&frame).await.is_err() {
                    return;
                }
                let serial = pass.serial().to_owned();
                has.send_replace(serial.clone());
                session.link.told(LinkEvent::Renewed { serial });
            }
            // No pass is given any more, as while it retires; it is still heard.
            pending::<()>().await;
        };
        tokio::select! {
            () = hearing => {}
            () = giving => {}
        }
    })
}

/// Does as the relay says on the control stream; none where what it says ends the session. What it says that this release
/// doesn't know is passed over.
fn hears(session: &Session, kind: &str, message: &Value, serial: String) -> Option<()> {
    let link = &session.link;
    let instant = |value: &Value| {
        value
            .as_str()
            .filter(|at| is_instant(at))
            .map(str::to_owned)
    };
    match kind {
        "expiring" => {
            let not_after = instant(&message["notAfter"])?;
            // Acted on once a pass: a relay repeating it can't flood the log or the search for a renewal.
            if !link.is_ending_told(&serial) {
                link.told(LinkEvent::Expiring { not_after });
                let why = PassNeed::Expiring;
                link.told(LinkEvent::NeedsPass { why });
            }
        }
        "draining" => session.end(Ending::Draining),
        "displaced" => {
            let at = match message.get("at") {
                None => None,
                Some(at) => Some(instant(at)?),
            };
            session.end(Ending::Displaced { at });
        }
        "refused" => {
            let reason = refusal(message)?;
            session.destroy(Ending::Refused { reason, serial });
        }
        _ => {}
    }
    Some(())
}

/// The phone the relay says it brings, where what it says is an address and a node's name. A zone is the relay's own
/// business, and no key for a limit.
fn client(request: &Request<RecvStream>, door: DoorAsked) -> Option<RelayClient> {
    let said = |name: &str| request.headers().get(name)?.to_str().ok();
    Some(RelayClient {
        address: said("althar-client")?.parse().ok()?,
        node: said("althar-relay-node")
            .filter(|node| is_node(node))?
            .to_owned(),
        door,
    })
}

/// A phone's stream, given to the workspace's door, or turned away.
fn phone(
    session: &Session,
    [api, workers]: &[String; 2],
    request: Request<RecvStream>,
    mut respond: SendResponse<Bytes>,
) {
    let asked = authority(&request);
    if request.method() != Method::CONNECT || asked == CONTROL {
        return respond.send_reset(Reason::PROTOCOL_ERROR);
    }
    let door = if asked == *api {
        Ok(DoorAsked::Api)
    } else if asked == *workers {
        Ok(DoorAsked::Workers)
    } else {
        Err(StatusCode::NOT_FOUND)
    };
    let client = door.and_then(|door| client(&request, door).ok_or(StatusCode::BAD_REQUEST));
    match client.and_then(|client| session.link.door.answer(&client)) {
        Err(status) => {
            let mut answer = Response::new(());
            *answer.status_mut() = status;
            // Gone already, where it can't be said.
            let _ = respond.send_response(answer, true);
        }
        Ok(takes) => {
            if let Ok(writer) = respond.send_response(Response::new(()), false) {
                takes(RelayStream {
                    reader: Arc::new(Mutex::new(H2Reader::new(request.into_body()))),
                    writer: H2Writer::new(writer),
                });
            }
        }
    }
}
