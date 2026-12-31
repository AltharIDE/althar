//! Althar's own tools for the agents of a run on a worker (`AgentTools`, packages/worker-protocol/src/agentRuns/agentTools.ts): a
//! connection the worker opens for its run is carried to the tool server here, on this computer alone, for as long as the run is the
//! worker's.

use std::net::Ipv4Addr;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use prost::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tonic::Status;

use crate::exchange::failed;
use crate::is_protocol_id;
use crate::ledger::LedgerError;
use crate::peer::Peer;
use crate::protocol::wire::{self, agent_tools_request::Payload};
use crate::runs::commands::MOST_CHUNK;
use crate::runs::pool::Pool;
use crate::runs::previews::asked;
use crate::runs::state::{Phase, Stream as WorkerStream};

const OPENS_WITHIN: Duration = Duration::from_secs(5);
/// The most of a run's tool connections at once.
const MOST: usize = 4;

/// A run's tool connection: where to, and over as its run ends or stops.
struct Lease {
    worker_id: String,
    run_id: String,
    port: u16,
    over: CancellationToken,
}

/// Gives its place back as it is over.
struct Place(CancellationToken);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Pool {
    fn lease(&self, worker_id: &str, run_id: &str) -> Option<Lease> {
        self.with(|state, on| {
            if !state.owns(on, worker_id, run_id) {
                return None;
            }
            let id = state.stream_with(worker_id, run_id)?;
            let run = state.streams.get_mut(&id).and_then(WorkerStream::run_mut)?;
            let port = run.tool_port.filter(|_| run.phase == Phase::Running)?;
            run.tunnels.retain(|one| !one.is_cancelled());
            if run.tunnels.len() >= MOST {
                return None;
            }
            let over = CancellationToken::new();
            run.tunnels.push(over.clone());
            Some(Lease {
                worker_id: worker_id.to_owned(),
                run_id: run_id.to_owned(),
                port,
                over,
            })
        })
    }
}

fn broke(error: &LedgerError) -> Status {
    failed(error, "The workspace’s tool connection failed.")
}

/// Serves a run's tool connection, until either end is over.
pub(crate) async fn serve(
    pool: Pool,
    peer: Peer,
    frames: impl Stream<Item = Result<Bytes, Status>> + Send,
    says: mpsc::Sender<Result<Bytes, Status>>,
) {
    let frames = std::pin::pin!(frames);
    if let Err(status) = carry(&pool, &peer, frames, &says).await {
        // It went meanwhile.
        let _ = says.send(Err(status)).await;
    }
}

async fn carry(
    pool: &Pool,
    peer: &Peer,
    mut frames: impl Stream<Item = Result<Bytes, Status>> + Unpin,
    says: &mpsc::Sender<Result<Bytes, Status>>,
) -> Result<(), Status> {
    let ledger = &pool.on().ledger;
    let read = |bytes: Bytes| {
        let frame = wire::AgentToolsRequest::decode(bytes);
        let invalid = |_| Status::invalid_argument("The worker sent an invalid tool frame.");
        frame.map(|frame| frame.payload).map_err(invalid)
    };
    let first = tokio::time::timeout(OPENS_WITHIN, frames.next()).await;
    let first = first
        .map_err(|_| Status::deadline_exceeded("The worker did not open the tool connection."))?;
    let first = first
        .ok_or_else(|| Status::invalid_argument("The worker did not open a tool connection."))?;
    let first = read(first?)?;
    let enrolled = asked(|| peer.enrolled(ledger)).await;
    let not_enrolled = || Status::unauthenticated("The worker certificate is not enrolled.");
    let worker_id = enrolled
        .map_err(|error| broke(&error))?
        .ok_or_else(not_enrolled)?;
    let run_id = match first {
        Some(Payload::RunId(id)) if is_protocol_id(&id, "war_") => id,
        _ => {
            let why = "The first tool frame needs its agent run ID.";
            return Err(Status::invalid_argument(why));
        }
    };
    let none = || Status::permission_denied("This worker has no tool connection for that run.");
    let permits = asked(|| ledger.permits_run(&worker_id, &run_id)).await;
    if !permits.map_err(|error| broke(&error))? {
        return Err(none());
    }
    let lease = pool.lease(&worker_id, &run_id).ok_or_else(none)?;
    let _place = Place(lease.over.clone());
    let ended = || Status::permission_denied("The agent tool connection has ended.");
    let holds = async || {
        let holds = asked(|| {
            let is_its = peer.enrolled(ledger)?.as_deref() == Some(lease.worker_id.as_str());
            Ok(is_its && ledger.permits_run(&lease.worker_id, &lease.run_id)?)
        });
        match holds.await {
            Ok(true) => Ok(()),
            Ok(false) => Err(ended()),
            Err(error) => Err(broke(&error)),
        }
    };
    let unreached = |_| Status::unavailable("The workspace tool server could not be reached.");
    let carried = async {
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, lease.port));
        let (mut from_server, mut to_server) = socket.await.map_err(unreached)?.into_split();
        let up = async {
            while let Some(frame) = frames.next().await {
                let payload = read(frame?)?;
                holds().await?;
                let data = match payload {
                    Some(Payload::Data(data)) if (1..=MOST_CHUNK).contains(&data.len()) => data,
                    _ => {
                        let why = "The worker sent invalid tool data.";
                        return Err(Status::invalid_argument(why));
                    }
                };
                to_server.write_all(&data).await.map_err(unreached)?;
            }
            holds().await?;
            // It has no more to say: what it is answered still comes.
            to_server.shutdown().await.map_err(unreached)?;
            std::future::pending().await
        };
        let down = async {
            let mut held = vec![0; MOST_CHUNK];
            loop {
                let count = from_server.read(&mut held).await.map_err(unreached)?;
                if count == 0 {
                    return Ok(());
                }
                holds().await?;
                let data = held[..count].to_vec();
                let frame = wire::AgentToolsResponse { data }.encode_to_vec();
                if says.send(Ok(frame.into())).await.is_err() {
                    return Ok(());
                }
            }
        };
        tokio::select! {
            ended = up => ended,
            ended = down => ended,
        }
    };
    tokio::select! {
        biased;
        () = lease.over.cancelled() => Err(ended()),
        () = says.closed() => Ok(()),
        ended = carried => ended,
    }
}
