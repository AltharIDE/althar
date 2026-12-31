//! Connections to what a command serves on its worker (`AgentPreview`, packages/worker-protocol/src/agentRuns/agentPreviews.ts): the
//! workspace asks for one on the run's stream, by a ticket good for one use, and the worker opens a stream of its own with it. Both
//! ends end as the command stops, its run is lost, or whoever reads the preview goes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use prost::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use tonic::Status;

use crate::exchange::failed;
use crate::is_protocol_id;
use crate::ledger::LedgerError;
use crate::peer::Peer;
use crate::protocol::wire::{self, agent_home_frame, agent_preview_request::Payload};
use crate::runs::commands::MOST_CHUNK;
use crate::runs::pool::Pool;
use crate::runs::settled::Refused;

const OPENS_WITHIN: Duration = Duration::from_secs(4);
/// The most previews open at once on a worker.
const MOST: usize = 4;
/// How much waits to be read, each way.
const HELD: usize = 16 * MOST_CHUNK;
/// How often a busy ledger is asked again, and how many times.
const AGAIN: Duration = Duration::from_millis(25);
const TRIES: usize = 80;

/// A preview asked for, by its ticket, until its worker opens it or it is over.
struct Offered {
    worker_id: String,
    run_id: String,
    /// Taken as its worker opens it.
    attaches: Option<oneshot::Sender<DuplexStream>>,
    /// Over as its command stops, or its run's stream ends.
    over: CancellationToken,
}

#[derive(Clone, Default)]
pub(crate) struct Previews(Arc<Mutex<HashMap<String, Offered>>>);

/// A ticket let go of once its preview is over.
struct Ticket(Previews, String);

impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.offered().remove(&self.1);
    }
}

/// A preview its worker opened: the pool's end of it, and whose it is.
struct Opened {
    socket: DuplexStream,
    run_id: String,
    over: CancellationToken,
}

impl Previews {
    fn offered(&self) -> MutexGuard<'_, HashMap<String, Offered>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Pool {
    /// Opens a preview of a command, asked for on its run's stream.
    pub(crate) async fn preview(
        &self,
        stream: u64,
        worker_id: &str,
        (run_id, command_id): (&str, &str),
        port: u16,
        over: CancellationToken,
    ) -> Result<DuplexStream, Refused> {
        let ended = || Refused::new("This worker preview has ended.");
        let id = crate::new_id("prv").map_err(|error| Refused::new(error.message))?;
        let (attaches, attached) = oneshot::channel();
        if over.is_cancelled() {
            return Err(ended());
        }
        {
            let mut offered = self.previews().offered();
            let its = offered.values().filter(|one| one.worker_id == worker_id);
            if its.count() >= MOST {
                let why = "This worker has too many open previews.";
                return Err(Refused::new(why));
            }
            let one = Offered {
                worker_id: worker_id.to_owned(),
                run_id: run_id.to_owned(),
                attaches: Some(attaches),
                over: over.clone(),
            };
            offered.insert(id.clone(), one);
        }
        let mut ticket = Ticket(self.previews().clone(), id.clone());
        let opens = wire::AgentPreviewOpen {
            managed: Some(wire::AgentManagedRef {
                run_id: run_id.to_owned(),
                command_id: command_id.to_owned(),
            }),
            tunnel_id: id,
            port: u32::from(port),
        };
        self.with(|state, _| state.say(stream, agent_home_frame::Payload::PreviewOpen(opens)));
        tokio::select! {
            biased;
            () = over.cancelled() => Err(ended()),
            attached = tokio::time::timeout(OPENS_WITHIN, attached) => {
                let late = || Refused::new("The worker could not open the preview port.");
                let socket = attached.map_err(|_| late())?.map_err(|_| ended())?;
                // Its place is held until its worker's stream of it ends.
                ticket.1.clear();
                Ok(socket)
            }
        }
    }

    /// Whether a preview's command is at work on its worker still.
    fn previews_still(&self, worker_id: &str, run_id: &str) -> Result<bool, LedgerError> {
        self.on().ledger.permits_run(worker_id, run_id)
    }
}

/// Asks the ledger, again while it is busy.
pub(crate) async fn asked<T>(ask: impl Fn() -> Result<T, LedgerError>) -> Result<T, LedgerError> {
    for _ in 0..TRIES {
        match ask() {
            Err(error) if error.is_busy() => tokio::time::sleep(AGAIN).await,
            asked => return asked,
        }
    }
    ask()
}

fn unchecked(error: &LedgerError) -> Status {
    failed(error, "The workspace couldn’t check the preview.")
}

/// Serves a preview's stream, from its ticket until either end is over.
pub(crate) async fn serve(
    pool: Pool,
    peer: Peer,
    frames: impl Stream<Item = Result<Bytes, Status>> + Send,
    says: mpsc::Sender<Result<Bytes, Status>>,
) {
    let mut frames = std::pin::pin!(frames);
    let first = tokio::time::timeout(OPENS_WITHIN, frames.next()).await;
    let ended = match first {
        Err(_) => Err(Status::deadline_exceeded(
            "The worker did not attach its preview.",
        )),
        Ok(None) => Err(Status::invalid_argument(
            "The worker did not attach its preview.",
        )),
        Ok(Some(Err(status))) => Err(status),
        Ok(Some(Ok(bytes))) => match opened(&pool, &peer, &bytes).await {
            Err(status) => Err(status),
            Ok((worker_id, opened, ticket)) => {
                let carried = carry(&pool, &peer, &worker_id, opened, frames, &says).await;
                drop(ticket);
                carried
            }
        },
    };
    if let Err(status) = ended {
        // It went meanwhile.
        let _ = says.send(Err(status)).await;
    }
}

async fn opened(
    pool: &Pool,
    peer: &Peer,
    bytes: &[u8],
) -> Result<(String, Opened, Ticket), Status> {
    let enrolled = asked(|| peer.enrolled(&pool.on().ledger)).await;
    let enrolled = enrolled.map_err(|error| unchecked(&error))?;
    let not_enrolled = || Status::unauthenticated("The certificate is no longer enrolled.");
    let worker_id = enrolled.ok_or_else(not_enrolled)?;
    let id = match wire::AgentPreviewRequest::decode(bytes).map(|frame| frame.payload) {
        Ok(Some(Payload::TunnelId(id))) if is_protocol_id(&id, "prv_") => id,
        Ok(_) => {
            let why = "The first preview frame needs its ticket.";
            return Err(Status::invalid_argument(why));
        }
        Err(_) => return Err(Status::invalid_argument(INVALID)),
    };
    let none = || Status::permission_denied("There is no active preview with that ticket.");
    let run_id = {
        let offered = pool.previews().offered();
        let one = offered.get(&id);
        let one = one.filter(|one| one.worker_id == worker_id && one.attaches.is_some());
        one.map(|one| one.run_id.clone()).ok_or_else(none)?
    };
    let permits = asked(|| pool.previews_still(&worker_id, &run_id)).await;
    if !permits.map_err(|error| unchecked(&error))? {
        return Err(none());
    }
    let (ours, theirs) = tokio::io::duplex(HELD);
    let mut offered = pool.previews().offered();
    let one = offered.get_mut(&id).ok_or_else(none)?;
    let attaches = one.attaches.take().filter(|_| !one.over.is_cancelled());
    let taken = attaches.and_then(|attaches| attaches.send(theirs).ok());
    taken.ok_or_else(none)?;
    let opened = Opened {
        socket: ours,
        run_id: one.run_id.clone(),
        over: one.over.clone(),
    };
    Ok((worker_id, opened, Ticket(pool.previews().clone(), id)))
}

const INVALID: &str = "The worker sent an invalid preview frame.";

async fn carry(
    pool: &Pool,
    peer: &Peer,
    worker_id: &str,
    opened: Opened,
    mut frames: impl Stream<Item = Result<Bytes, Status>> + Unpin,
    says: &mpsc::Sender<Result<Bytes, Status>>,
) -> Result<(), Status> {
    let Opened {
        socket,
        run_id,
        over,
    } = opened;
    let (mut from_reader, mut to_reader) = tokio::io::split(socket);
    let ended = || Status::permission_denied("The preview has ended.");
    let holds = async || {
        let holds = asked(|| {
            let is_its = peer.enrolled(&pool.on().ledger)?.as_deref() == Some(worker_id);
            Ok(is_its && pool.previews_still(worker_id, &run_id)?)
        });
        match holds.await {
            Ok(true) if !over.is_cancelled() => Ok(()),
            Ok(_) => Err(ended()),
            Err(error) => Err(unchecked(&error)),
        }
    };
    let closed = || Status::cancelled("The worker preview was closed.");
    // What the browser asks, to what the command serves.
    let up = async {
        let mut held = vec![0; MOST_CHUNK];
        loop {
            // Nothing more to ask: what it is answered still comes.
            let Ok(count @ 1..) = from_reader.read(&mut held).await else {
                return std::future::pending::<Result<(), Status>>().await;
            };
            holds().await?;
            let data = held[..count].to_vec();
            let frame = wire::AgentPreviewResponse { data }.encode_to_vec();
            if says.send(Ok(frame.into())).await.is_err() {
                return Ok(());
            }
        }
    };
    let down = async {
        while let Some(frame) = frames.next().await {
            let frame = wire::AgentPreviewRequest::decode(frame?);
            let payload = frame
                .map_err(|_| Status::invalid_argument(INVALID))?
                .payload;
            holds().await?;
            let data = match payload {
                Some(Payload::Data(data)) if (1..=MOST_CHUNK).contains(&data.len()) => data,
                _ => {
                    let why = "The worker sent invalid preview data.";
                    return Err(Status::invalid_argument(why));
                }
            };
            // A reload can close the browser's socket first, even mid-response: the worker's place for it is freed too.
            to_reader.write_all(&data).await.map_err(|_| closed())?;
        }
        // All it had to answer is here.
        let _ = to_reader.shutdown().await;
        Ok(())
    };
    tokio::select! {
        biased;
        () = over.cancelled() => Err(Status::cancelled("This worker preview has ended.")),
        () = says.closed() => Ok(()),
        ended = up => ended,
        ended = down => ended,
    }
}
