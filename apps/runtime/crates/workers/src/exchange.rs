//! A worker's exchange beside its agents' runs (`Connect`, packages/worker-protocol/src/grpc/grpc.ts): it says hello, and is
//! offered what waits for it, a diagnostic or a project's command, which it claims on a lease, renews, says its output of, and
//! ends. One exchange at a time a worker, and each frame held to the attempt and the fence the exchange was offered.
//!
//! A frame the ledger was busy for is taken again shortly, for two seconds at most, with those behind it unread meanwhile: its own
//! checks still refuse what ran out as it waited.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::clock::SharedClock;
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use prost::Message;
use tokio::sync::mpsc;
use tonic::Status;

use crate::ledger::{
    Ended, LEASE, Ledger, LedgerError, MOST_CHUNK, MOST_OUTPUT, MOST_PROJECT_LOG, Offer, RENEWAL,
};
use crate::peer::Peer;
use crate::protocol::wire::{self, home_frame, worker_frame};
use crate::protocol::{Binding, HelloRefused, greet};
use crate::{is_protocol_id, new_id};

/// How long a worker has to say hello, in milliseconds.
const HELLO_WITHIN: i64 = 5_000;
/// How long an exchange may take past its offer's lease.
const PAST_LEASE: i64 = 5_000;
/// How long a project's command runs at most, and a diagnostic.
const COMMAND_RUNS: i64 = 60_000;
const DIAGNOSTIC_RUNS: i64 = 3_000;
const MOST_RENEWALS: u32 = 8;
const MOST_COMMAND_RENEWALS: u32 = 240;
const MOST_CHUNKS: u32 = 16;
const MOST_COMMAND_CHUNKS: u32 = 1024;
/// How often a busy ledger is asked again, and for how long.
const AGAIN: Duration = Duration::from_millis(25);
const BUSY_FOR: i64 = 2_000;
/// What a stream says as it ends because the ledger was busy: never that the worker sent something invalid.
pub(crate) const LEDGER_BUSY: &str = "The workspace’s worker ledger was busy. Try again.";

/// The workers in an exchange now.
#[derive(Clone, Default)]
pub struct Exchanging(Arc<Mutex<HashSet<String>>>);

impl Exchanging {
    fn workers(&self) -> MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, worker_id: &str) -> Option<Place> {
        let is_first = self.workers().insert(worker_id.to_owned());
        is_first.then(|| Place(self.clone(), worker_id.to_owned()))
    }
}

/// A worker's one exchange, over as it is dropped.
struct Place(Exchanging, String);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.workers().remove(&self.1);
    }
}

/// What an exchange stands on.
#[derive(Clone)]
pub struct Ground {
    pub workspace_id: Arc<str>,
    pub ledger: Ledger,
    pub clock: SharedClock,
    pub exchanging: Exchanging,
}

/// Why a frame ended the exchange, or is to be taken again.
enum Stopped {
    Refused(Status),
    /// The ledger failed before the frame had changed anything: taken again where it was only busy.
    Ledger(LedgerError),
}

impl From<Status> for Stopped {
    fn from(status: Status) -> Self {
        Self::Refused(status)
    }
}

impl From<LedgerError> for Stopped {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

/// What a ledger that failed is said as.
pub(crate) fn failed(error: &LedgerError, otherwise: &str) -> Status {
    if error.is_busy() {
        return Status::unavailable(LEDGER_BUSY);
    }
    tracing::warn!(%error, "The worker ledger failed");
    Status::internal(otherwise)
}

/// The lease an attempt runs on.
struct Lease {
    until: i64,
    ends: i64,
    sequence: u32,
}

/// An exchange past its hello.
struct Begun {
    worker_id: String,
    offer: Option<Offer>,
    renews: bool,
    logs: bool,
    claimed: bool,
    lease: Option<Lease>,
    chunks: u32,
    cancelled: bool,
    _place: Option<Place>,
}

struct Exchange {
    on: Ground,
    peer: Peer,
    says: mpsc::Sender<Result<Bytes, Status>>,
    begun: Option<Begun>,
    /// When it is given up.
    until: i64,
}

/// Holds an exchange over a worker's frames until it is over, saying its own through `says`.
pub async fn exchange(
    on: Ground,
    peer: Peer,
    frames: impl Stream<Item = Result<Bytes, Status>> + Send,
    says: mpsc::Sender<Result<Bytes, Status>>,
) {
    let until = on.clock.now_millis() + HELLO_WITHIN;
    let mut exchange = Exchange {
        on,
        peer,
        says: says.clone(),
        begun: None,
        until,
    };
    let held = exchange.hold(frames);
    // The worker gone, nothing more of it is taken.
    let ended = tokio::select! {
        biased;
        () = says.closed() => return,
        ended = held => ended,
    };
    if let Err(status) = ended {
        // It went meanwhile.
        let _ = says.send(Err(status)).await;
    }
}

impl Exchange {
    async fn hold(
        &mut self,
        frames: impl Stream<Item = Result<Bytes, Status>> + Send,
    ) -> Result<(), Status> {
        let mut frames = std::pin::pin!(frames);
        let expired =
            || Status::deadline_exceeded("The worker did not finish the protocol exchange");
        loop {
            let left = self.until - self.on.clock.now_millis();
            let left = Duration::from_millis(u64::try_from(left).unwrap_or(0));
            let next = tokio::select! {
                biased;
                next = frames.next() => next,
                () = self.on.clock.sleep(left) => return Err(expired()),
            };
            let bytes = match next {
                Some(Ok(bytes)) => bytes,
                None => {
                    let why = "The worker exchange ended before completion";
                    return Err(Status::invalid_argument(why));
                }
                // The stream broke, or a frame was too long: said as gRPC has it.
                Some(Err(status)) => return Err(status),
            };
            if self.taken(&bytes).await? {
                return Ok(());
            }
        }
    }

    /// Takes a frame, again where the ledger was busy: whether the exchange is over.
    async fn taken(&mut self, bytes: &[u8]) -> Result<bool, Status> {
        let since = self.on.clock.now_millis();
        loop {
            match self.take(bytes).await {
                Ok(over) => return Ok(over),
                Err(Stopped::Refused(status)) => return Err(status),
                Err(Stopped::Ledger(error)) => {
                    let waits = self.on.clock.now_millis() - since < BUSY_FOR;
                    if !error.is_busy() || !waits {
                        return Err(failed(&error, "Could not complete the worker exchange"));
                    }
                }
            }
            self.on.clock.sleep(AGAIN).await;
        }
    }

    async fn say(&self, payload: home_frame::Payload) {
        let frame = wire::HomeFrame {
            payload: Some(payload),
        };
        // It went meanwhile, which ends the exchange.
        let _ = self.says.send(Ok(frame.encode_to_vec().into())).await;
    }

    async fn take(&mut self, bytes: &[u8]) -> Result<bool, Stopped> {
        let enrolled = self.peer.enrolled(&self.on.ledger)?;
        let of = self.begun.as_ref().map(|begun| &begun.worker_id);
        let worker_id = enrolled
            .filter(|enrolled| of.is_none_or(|of| of == enrolled))
            .ok_or_else(|| Status::unauthenticated("The worker certificate is not enrolled"))?;
        if self.begun.is_none() {
            return Ok(self.greeted(bytes, worker_id).await?);
        }
        let not_its =
            || Status::permission_denied("This stream does not own the attempt and fence");
        let frame = wire::WorkerFrame::decode(bytes);
        let payload =
            frame.map_err(|_| Status::internal("Could not complete the worker exchange"))?;
        match payload.payload.ok_or_else(not_its)? {
            worker_frame::Payload::DiagnosticClaim(claim) => {
                self.owns(&claim.attempt_id, &claim.fence)?;
                self.claim().await?;
                Ok(false)
            }
            worker_frame::Payload::DiagnosticRenew(renew) => {
                self.owns(&renew.attempt_id, &renew.fence)?;
                self.renew(renew.sequence).await?;
                Ok(false)
            }
            worker_frame::Payload::DiagnosticLog(log) => {
                self.owns(&log.attempt_id, &log.fence)?;
                self.log(&log)?;
                Ok(false)
            }
            worker_frame::Payload::DiagnosticResult(result) => {
                self.owns(&result.attempt_id, &result.fence)?;
                self.end(&result)?;
                Ok(true)
            }
            worker_frame::Payload::Hello(_) => Err(not_its().into()),
        }
    }

    /// Answers its hello, and offers it what waits: whether that is all.
    async fn greeted(&mut self, bytes: &[u8], worker_id: String) -> Result<bool, Status> {
        let session = new_id("wsn").map_err(|error| Status::internal(error.message))?;
        let binding = Binding {
            workspace_id: &self.on.workspace_id,
            worker_id: &worker_id,
            session_id: &session,
        };
        let hello = greet(bytes, binding).map_err(|refused| match refused {
            HelloRefused::WrongWorker => Status::permission_denied("WrongWorker"),
            HelloRefused::Invalid(why) => Status::invalid_argument(why),
        })?;
        let (diagnostics, commands) = (hello.supports_diagnostics, hello.supports_project_commands);
        let mut begun = Begun {
            worker_id,
            offer: None,
            renews: hello.supports_diagnostic_lease_renewal,
            logs: hello.supports_diagnostic_logs,
            claimed: false,
            lease: None,
            chunks: 0,
            cancelled: false,
            _place: None,
        };
        self.say(home_frame::Payload::Hello(hello)).await;
        if diagnostics {
            let place = self.on.exchanging.begin(&begun.worker_id);
            let taken = || Status::already_exists("This worker already has an active exchange");
            begun._place = Some(place.ok_or_else(taken)?);
            let next = self.on.ledger.next(&begun.worker_id, commands);
            begun.offer =
                next.map_err(|error| failed(&error, "Could not complete the worker exchange"))?;
        }
        let Some(offer) = &begun.offer else {
            return Ok(true);
        };
        let runs = if offer.command.is_some() {
            COMMAND_RUNS
        } else {
            0
        };
        self.until = self.on.clock.now_millis() + LEASE + PAST_LEASE + runs;
        let said = wire::DiagnosticOffer {
            attempt_id: offer.attempt_id.clone(),
            fence: offer.fence.clone(),
            claimable_for_ms: millis(offer.claimable_for),
            project_command: offer.command.as_ref().map(|command| wire::ProjectCommand {
                project_id: command.project_id.clone(),
                command_name: command.name.clone(),
            }),
        };
        self.begun = Some(begun);
        self.say(home_frame::Payload::DiagnosticOffer(said)).await;
        Ok(false)
    }

    /// Whether a frame is of the attempt this exchange was offered.
    fn owns(&self, attempt_id: &str, fence: &str) -> Result<(), Status> {
        let offer = self.begun.as_ref().and_then(|begun| begun.offer.as_ref());
        match offer.is_some_and(|offer| offer.attempt_id == attempt_id && offer.fence == fence) {
            true => Ok(()),
            false => Err(Status::permission_denied(
                "This stream does not own the attempt and fence",
            )),
        }
    }

    /// The exchange and its offer, once `owns` said it has one.
    fn offered(&mut self) -> Result<(&mut Begun, Offer), Status> {
        let gone = || Status::permission_denied("This stream does not own the attempt and fence");
        let begun = self.begun.as_mut().ok_or_else(gone)?;
        let offer = begun.offer.clone().ok_or_else(gone)?;
        Ok((begun, offer))
    }

    async fn claim(&mut self) -> Result<(), Stopped> {
        let (ledger, at) = (self.on.ledger.clone(), self.on.clock.now_millis());
        let (begun, offer) = self.offered()?;
        if begun.claimed || offer.claimable_for == 0 {
            return Err(Status::failed_precondition("This attempt cannot start again").into());
        }
        let most = if begun.renews { RENEWAL } else { LEASE };
        let runs = ledger.claim(&begun.worker_id, &offer.attempt_id, &offer.fence, most)?;
        begun.claimed = true;
        if runs == 0 {
            let why = "The start lease is no longer available";
            return Err(Status::failed_precondition(why).into());
        }
        let budget = if offer.command.is_some() {
            COMMAND_RUNS
        } else {
            DIAGNOSTIC_RUNS
        };
        begun.lease = begun.renews.then_some(Lease {
            until: at + runs,
            ends: at + budget,
            sequence: 0,
        });
        let start = wire::DiagnosticStart {
            attempt_id: offer.attempt_id,
            fence: offer.fence,
            run_for_ms: millis(runs),
        };
        self.say(home_frame::Payload::DiagnosticStart(start)).await;
        Ok(())
    }

    async fn renew(&mut self, sequence: u32) -> Result<(), Stopped> {
        let (ledger, at) = (self.on.ledger.clone(), self.on.clock.now_millis());
        let (begun, offer) = self.offered()?;
        let is_command = offer.command.is_some();
        let most = if is_command {
            MOST_COMMAND_RENEWALS
        } else {
            MOST_RENEWALS
        };
        let current = |lease: &&mut Lease| sequence == lease.sequence + 1 && at < lease.until;
        let lease = begun.lease.as_mut().filter(current);
        let Some(lease) = lease.filter(|_| !begun.cancelled && sequence <= most) else {
            let why = "There is no current execution lease to renew on this stream";
            return Err(Status::failed_precondition(why).into());
        };
        let (worker, attempt, fence) = (&begun.worker_id, &offer.attempt_id, &offer.fence);
        let asked = || -> Result<bool, LedgerError> {
            Ok(is_command && ledger.cancellation_requested(worker, attempt, fence)?)
        };
        let mut runs = 0;
        // The person asked for it to stop: a lease of nothing says so.
        let mut cancels = asked()?;
        if !cancels {
            let left = RENEWAL.min(lease.ends - at);
            if left <= 0 {
                let why = "The diagnostic has reached its execution limit";
                return Err(Status::failed_precondition(why).into());
            }
            runs = ledger.renew(worker, attempt, fence, left)?;
            if runs == 0 {
                cancels = asked()?;
                if !cancels {
                    let why = "The execution lease has expired";
                    return Err(Status::failed_precondition(why).into());
                }
            }
        }
        if cancels {
            begun.cancelled = true;
        } else {
            (lease.until, lease.sequence) = (at + runs, sequence);
        }
        let renewed = wire::DiagnosticLease {
            attempt_id: offer.attempt_id,
            fence: offer.fence,
            sequence,
            run_for_ms: millis(runs),
        };
        self.say(home_frame::Payload::DiagnosticLease(renewed))
            .await;
        Ok(())
    }

    fn log(&mut self, log: &wire::DiagnosticLog) -> Result<(), Stopped> {
        let (ledger, at) = (self.on.ledger.clone(), self.on.clock.now_millis());
        let (begun, offer) = self.offered()?;
        if !begun.logs || begun.lease.as_ref().is_none_or(|lease| at >= lease.until) {
            let why = "This stream has no live grant for diagnostic logs";
            return Err(Status::failed_precondition(why).into());
        }
        let (chunks, most) = match offer.command {
            None => (MOST_CHUNKS, MOST_OUTPUT),
            Some(_) => (MOST_COMMAND_CHUNKS, MOST_PROJECT_LOG),
        };
        let offset = usize::try_from(log.offset).unwrap_or(usize::MAX);
        let past = offset.saturating_add(log.output.len());
        let size = log.output.len();
        if begun.chunks >= chunks || size == 0 || size > MOST_CHUNK || past > most {
            let why = "The diagnostic log chunk exceeds its size limit";
            return Err(Status::invalid_argument(why).into());
        }
        let (worker, attempt) = (&begun.worker_id, &offer.attempt_id);
        if !ledger.append_log(worker, attempt, &offer.fence, offset, &log.output)? {
            let why = "The diagnostic log cursor or lease is no longer current";
            return Err(Status::failed_precondition(why).into());
        }
        begun.chunks += 1;
        Ok(())
    }

    fn end(&mut self, result: &wire::DiagnosticResult) -> Result<(), Stopped> {
        let ledger = self.on.ledger.clone();
        let (begun, offer) = self.offered()?;
        let prefix = if offer.command.is_some() {
            "wpr_"
        } else {
            "watt_"
        };
        let ended = match result.outcome() {
            wire::DiagnosticOutcome::Succeeded => Some(Ended::Succeeded),
            wire::DiagnosticOutcome::Failed => Some(Ended::Failed),
            wire::DiagnosticOutcome::Unknown => Some(Ended::Unknown),
            wire::DiagnosticOutcome::Cancelled => offer.command.as_ref().map(|_| Ended::Cancelled),
            wire::DiagnosticOutcome::Unspecified => None,
        };
        let says_too_much = result.output.len() > MOST_OUTPUT
            || (ended == Some(Ended::Unknown) && !result.output.is_empty());
        let ids =
            is_protocol_id(&result.attempt_id, prefix) && is_protocol_id(&result.fence, "wfn_");
        let Some(ended) = ended.filter(|_| ids && !says_too_much) else {
            let why = "The worker returned an invalid diagnostic result";
            return Err(Status::invalid_argument(why).into());
        };
        let (worker, attempt) = (&begun.worker_id, &offer.attempt_id);
        if !ledger.complete(worker, attempt, &offer.fence, ended, &result.output)? {
            return Err(Status::failed_precondition("The attempt is no longer active").into());
        }
        Ok(())
    }
}

/// A length of time for the wire: each is within what it holds.
fn millis(length: i64) -> u32 {
    u32::try_from(length).unwrap_or(0)
}
