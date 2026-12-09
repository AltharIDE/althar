//! A worker's streams to its home, side by side, on one connection: one waits for work, carrying the connection's
//! heartbeat, while the others serve theirs, so the home starts as many tasks here at once as it likes; and the runs it
//! keeps going after their home's stream ends, for the home to take up again. A run is the worker's: no stream's end
//! ends it.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    fs::File,
    future::Future,
    io::{self, Read as _},
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

use futures_util::stream::{FuturesUnordered, StreamExt as _};
use tokio::{
    io::AsyncReadExt,
    net::TcpListener,
    sync::{Notify, oneshot, watch},
    task::JoinHandle,
    time::timeout,
};
use tonic::transport::Channel;

use crate::{
    agent::{AgentUnit, CHUNK_BYTES, Failure, SlotEnd, stop_group},
    agent_managed::ManagedCommands,
    agent_reservation::Reservation,
    agent_skills::SkillDirectory,
    agent_workspace_set::AgentWorkspace,
    althar_relay::{PreviewPace, RelayNames},
    home_addresses::HomeAddresses,
    wire::AgentRunStart,
};

/// A run kept going with no stream: its unit, and what it holds until its home takes it up.
pub(crate) struct Detached {
    pub(crate) run: AgentRunStart,
    pub(crate) workspace: AgentWorkspace,
    pub(crate) skills: Option<SkillDirectory>,
    pub(crate) tools: Vec<String>,
    pub(crate) reservation: Reservation,
    listener: Option<TcpListener>,
    take: oneshot::Sender<()>,
    keeper: JoinHandle<Option<(AgentUnit, ManagedCommands)>>,
}

impl Detached {
    /// Its unit back, for a stream to serve again, with its helpers kept meanwhile: none where it ended meanwhile.
    pub(crate) async fn reclaim(self) -> (Option<AgentUnit>, Reclaimed) {
        let _ = self.take.send(());
        let (unit, managed) = match self.keeper.await.ok().flatten() {
            Some((unit, managed)) => (Some(unit), Some(managed)),
            None => (None, None),
        };
        (
            unit,
            Reclaimed {
                run: self.run,
                workspace: self.workspace,
                skills: self.skills,
                tools: self.tools,
                reservation: self.reservation,
                managed,
                listener: self.listener,
            },
        )
    }
}

/// What a kept run holds once its unit is taken back.
pub(crate) struct Reclaimed {
    pub(crate) run: AgentRunStart,
    pub(crate) workspace: AgentWorkspace,
    pub(crate) skills: Option<SkillDirectory>,
    pub(crate) tools: Vec<String>,
    pub(crate) reservation: Reservation,
    pub(crate) managed: Option<ManagedCommands>,
    pub(crate) listener: Option<TcpListener>,
}

/// Holds a kept run, its commands, helpers and terminals going on as they were, until it is taken back or it ends. It is
/// the worker's: however long its home is away, nothing here ends it. Its home stops it, or reconciles it once back.
async fn keep(
    mut unit: AgentUnit,
    managed: ManagedCommands,
    mut take: oneshot::Receiver<()>,
) -> Option<(AgentUnit, ManagedCommands)> {
    let mut buffer = [0; CHUNK_BYTES];
    loop {
        tokio::select! {
            biased;
            _ = &mut take => return Some((unit, managed)),
            // What it prints meanwhile has no one to go to. Its end, it was gone.
            read = unit.output.read(&mut buffer) => if !matches!(read, Ok(count) if count > 0) {
                stop_group(&unit.name, &unit.group).await;
                return None;
            },
        }
    }
}

/// How long a new connection waits for the streams on the one lost before it to end, their runs kept: then its hello
/// names them all.
const LET_GO_WITHIN: Duration = Duration::from_secs(10);

/// A worker's connection to its home, which all its streams share, by the name each of their hellos gives it: one
/// heartbeat, on the stream that waits for work, keeps it, and once that stream finds it gone quiet, or it ends, every
/// stream on it ends, each run kept for the next connection to take up again.
pub(crate) struct Connection {
    /// `wcn_` and 32 hexadecimal digits, new each time it is dialled.
    pub(crate) id: String,
    pub(crate) channel: Channel,
    /// Through Althar's relay.
    pub(crate) relayed: bool,
    lost: watch::Sender<bool>,
}

impl Connection {
    /// Says once it is lost.
    pub(crate) fn lost(&self) -> watch::Receiver<bool> {
        self.lost.subscribe()
    }
}

/// Settles once `lost` says its connection is, or nothing can say it any more.
pub(crate) async fn gone(lost: &mut watch::Receiver<bool>) {
    let _ = lost.wait_for(|lost| *lost).await;
}

fn connection_id() -> io::Result<String> {
    let mut random = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    Ok(random
        .iter()
        .fold(String::from("wcn_"), |id, byte| id + &format!("{byte:02x}")))
}

/// What a worker process's streams share.
#[derive(Default)]
pub struct AgentSlots {
    pub(crate) provisioning: crate::agent::Provisioning,
    /// The home's names for its workers at Althar's relay, as its heartbeats say them, where the worker keeps them.
    pub(crate) relays: Option<RelayNames>,
    /// Its addresses, as its heartbeats say them, where the worker keeps them: its enrollment.
    pub(crate) addresses: Option<HomeAddresses>,
    /// What its previews through Althar's relay take of their streams, all of them together.
    pub(crate) relayed_previews: Arc<PreviewPace>,
    /// Its one connection to its home, which all its streams share: HTTP/2 carries their calls side by side, one heartbeat
    /// keeps them all, and through the relay a busy worker holds one of the relay's streams, not one a run. None until it
    /// is dialled, or once it is lost.
    connection: RefCell<Option<Rc<Connection>>>,
    /// The connection lost last, while a stream on it hasn't ended: the next isn't dialled before they have.
    lost: RefCell<Weak<Connection>>,
    /// A stream ended: one waiting for the streams on a lost connection to end looks again.
    ended: Notify,
    /// Counts the times its home answered at one of its addresses again while its streams went through the relay.
    direct_count: Cell<u64>,
    direct_again: Notify,
    /// How many streams wait for work: one, but between one taking work and the next opening.
    waiting: Cell<usize>,
    took: Notify,
    detached: RefCell<BTreeMap<String, Detached>>,
    /// The runs a stream serves now: none is taken up, reconciled or stopped from another.
    serving: RefCell<BTreeSet<String>>,
    /// A stream let go of a run it served: kept, or ended.
    let_go: Notify,
    /// Counts the runs kept, for a stream that waits to tell its hello no longer names them all.
    kept_count: Cell<u64>,
    kept_more: Notify,
}

/// A run served on a stream, for as long as it is.
pub(crate) struct Serving<'a> {
    slots: &'a AgentSlots,
    run_id: String,
}

impl Drop for Serving<'_> {
    fn drop(&mut self) {
        self.slots.serving.borrow_mut().remove(&self.run_id);
        self.slots.let_go.notify_waiters();
    }
}

/// How many kept runs a hello names at most; the rest, in the next.
const MAX_NAMED: usize = 64;

impl AgentSlots {
    /// Streams that keep the names the home's heartbeats give them at Althar's relay in `relays`, and the addresses they
    /// give in `addresses`.
    pub fn hearing(relays: RelayNames, addresses: HomeAddresses) -> Self {
        Self {
            relays: Some(relays),
            addresses: Some(addresses),
            ..Self::default()
        }
    }

    /// The connection its streams share now: `dial`led, `relayed` or not, where it has none. A new one waits first for the
    /// streams on the one lost before it to end, so its hello names every run they kept.
    pub(crate) async fn connection<F>(
        &self,
        relayed: bool,
        dial: impl FnOnce() -> F,
    ) -> Result<Rc<Connection>, Failure>
    where
        F: Future<Output = Result<Channel, Failure>>,
    {
        if let Some(connection) = self.connection.borrow().clone() {
            return Ok(connection);
        }
        let _ = timeout(LET_GO_WITHIN, async {
            loop {
                let ended = self.ended.notified();
                tokio::pin!(ended);
                ended.as_mut().enable();
                if self.lost.borrow().strong_count() == 0 {
                    return;
                }
                ended.await;
            }
        })
        .await;
        let channel = dial().await?;
        let connection = Rc::new(Connection {
            id: connection_id()?,
            channel,
            relayed,
            lost: watch::channel(false).0,
        });
        *self.connection.borrow_mut() = Some(connection.clone());
        Ok(connection)
    }

    /// Gives `connection` up: every stream on it ends, its runs kept, and the next stream dials anew.
    pub(crate) fn lose(&self, connection: &Rc<Connection>) {
        connection.lost.send_replace(true);
        let mut current = self.connection.borrow_mut();
        if current
            .as_ref()
            .is_some_and(|now| Rc::ptr_eq(now, connection))
        {
            *current = None;
        }
        *self.lost.borrow_mut() = Rc::downgrade(connection);
    }

    /// A stream ended, and let go of its connection.
    pub(crate) fn stream_ended(&self) {
        self.ended.notify_waiters();
    }

    /// Its home answered at one of its addresses again: its connection through the relay is given up, the runs on it kept
    /// for the next, which opens there.
    pub fn direct_again(&self) {
        let relayed = self
            .connection
            .borrow()
            .clone()
            .filter(|connection| connection.relayed);
        if let Some(relayed) = relayed {
            self.lose(&relayed);
        }
        self.direct_count.set(self.direct_count.get() + 1);
        self.direct_again.notify_waiters();
    }

    /// How many times its home answered directly again so far: what a stream opened through the relay saw.
    pub(crate) fn direct_so_far(&self) -> u64 {
        self.direct_count.get()
    }

    /// Settles once its home answers directly again since `seen`.
    pub(crate) async fn direct_since(&self, seen: u64) {
        loop {
            let notified = self.direct_again.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.direct_count.get() != seen {
                return;
            }
            notified.await;
        }
    }

    /// A stream took work: another opens to wait beside it.
    pub(crate) fn took(&self, flag: &Cell<bool>) {
        if !flag.replace(true) {
            self.waiting.set(self.waiting.get().saturating_sub(1));
            self.took.notify_one();
        }
    }

    /// Keeps a run going after its stream ended, for its home to take up again.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn detach(
        &self,
        run: AgentRunStart,
        unit: AgentUnit,
        workspace: AgentWorkspace,
        skills: Option<SkillDirectory>,
        tools: Vec<String>,
        reservation: Reservation,
        managed: ManagedCommands,
        listener: Option<TcpListener>,
    ) {
        let (take, taken) = oneshot::channel();
        let keeper = tokio::spawn(keep(unit, managed, taken));
        eprintln!(
            "Keeping run {} going for its home to take up again.",
            run.run_id
        );
        // A stream that waits said its hello before this: it says it again, naming this one too, for its home to take it up.
        self.kept_count.set(self.kept_count.get() + 1);
        self.kept_more.notify_waiters();
        self.detached.borrow_mut().insert(
            run.run_id.clone(),
            Detached {
                run,
                workspace,
                skills,
                tools,
                reservation,
                listener,
                take,
                keeper,
            },
        );
    }

    /// The runs kept going now, for a hello: those whose keeper ended are let go.
    pub(crate) fn detached_runs(&self) -> Vec<String> {
        self.detached
            .borrow_mut()
            .retain(|_, kept| !kept.keeper.is_finished());
        self.detached
            .borrow()
            .keys()
            .take(MAX_NAMED)
            .cloned()
            .collect()
    }

    /// How many runs it has kept so far: what a stream's hello named.
    pub(crate) fn kept_so_far(&self) -> u64 {
        self.kept_count.get()
    }

    /// Settles once it keeps a run since `named`: a waiting stream's hello no longer names all it keeps.
    pub(crate) async fn kept_since(&self, named: u64) {
        loop {
            let notified = self.kept_more.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.kept_count.get() != named {
                return;
            }
            notified.await;
        }
    }

    /// Whether it keeps more runs than a hello names: a run its home doesn't see named may be kept all the same.
    pub(crate) fn more_detached(&self) -> bool {
        self.detached.borrow().len() > MAX_NAMED
    }

    /// Marks a run served on a stream until what this gives is dropped: none where another stream serves it now.
    pub(crate) fn serve(&self, run_id: &str) -> Option<Serving<'_>> {
        self.serving
            .borrow_mut()
            .insert(run_id.to_owned())
            .then(|| Serving {
                slots: self,
                run_id: run_id.to_owned(),
            })
    }

    /// A kept run, for the stream its home takes it up on.
    pub(crate) fn take(&self, run_id: &str) -> Option<Detached> {
        self.detached.borrow_mut().remove(run_id)
    }

    /// A kept run, for the stream its home takes up or reconciles it on, once a stream that still serves it lets go of it:
    /// its home can hear that stream end before this worker does, and ask for the run on another at once. None where it
    /// isn't kept then; an error where a stream still holds it after `LET_GO_WITHIN`.
    pub(crate) async fn take_when_let_go(&self, run_id: &str) -> Result<Option<Detached>, Failure> {
        timeout(LET_GO_WITHIN, async {
            loop {
                let notified = self.let_go.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if let Some(kept) = self.take(run_id) {
                    return Some(kept);
                }
                if !self.serving.borrow().contains(run_id) {
                    return None;
                }
                notified.await;
            }
        })
        .await
        .map_err(|_| "Another stream serves this run".into())
    }
}

/// Keeps one stream waiting for work, opening another each time one takes some, until the home removes this worker.
/// `open` connects one, after the delay given; `ended` says what the next waiting stream waits for after one that ended
/// before it took work (a connection that failed, say). A stream that ends after it took work ends only its own.
pub async fn serve_streams<'a, Fut>(
    slots: &'a AgentSlots,
    mut open: impl FnMut(Duration, Rc<Cell<bool>>) -> Fut,
    mut ended: impl FnMut(&Result<SlotEnd, Failure>) -> Duration,
) -> SlotEnd
where
    Fut: Future<Output = Result<SlotEnd, Failure>> + 'a,
{
    let mut streams = FuturesUnordered::new();
    let mut delay = Duration::ZERO;
    loop {
        if slots.waiting.get() == 0 {
            slots.waiting.set(1);
            let took = Rc::new(Cell::new(false));
            let stream = open(delay, took.clone());
            streams.push(async move {
                let result = stream.await;
                (result, took.get())
            });
        }
        tokio::select! {
            () = slots.took.notified() => delay = Duration::ZERO,
            Some((result, took)) = streams.next() => {
                if matches!(result, Ok(SlotEnd::Removed)) {
                    return SlotEnd::Removed;
                }
                if took {
                    if let Err(error) = &result {
                        eprintln!("A run's stream to the home ended: {error}");
                    }
                } else {
                    slots.waiting.set(slots.waiting.get().saturating_sub(1));
                    delay = ended(&result);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Waker};
    use tonic::transport::Endpoint;

    /// Whether `future` is over at once.
    fn over_at_once(future: impl Future<Output = ()>) -> bool {
        let future = std::pin::pin!(future);
        future
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_ready()
    }

    /// A channel that connects only once it is used, which these tests never do.
    fn unused() -> Result<Channel, Failure> {
        Ok(Endpoint::from_static("http://w.eu.althar-relay.net").connect_lazy())
    }

    #[tokio::test]
    async fn streams_share_one_connection_and_the_next_after_it_is_lost_waits_for_theirs_to_end()
    -> Result<(), Failure> {
        let slots = AgentSlots::default();
        let dials = Cell::new(0);
        let dial = || async {
            dials.set(dials.get() + 1);
            unused()
        };
        let first = slots.connection(false, dial).await?;
        let again = slots.connection(false, dial).await?;
        assert!(Rc::ptr_eq(&first, &again));
        assert_eq!(dials.get(), 1);
        assert!(crate::valid_id(&first.id, "wcn_"), "{}", first.id);
        let mut lost = first.lost();
        assert!(!over_at_once(gone(&mut lost)));
        // Lost: each stream on it hears so, and the next isn't dialled while one of them hasn't ended.
        slots.lose(&first);
        assert!(over_at_once(gone(&mut lost)));
        let first_id = first.id.clone();
        drop((again, lost));
        let next = slots.connection(false, dial);
        tokio::pin!(next);
        assert!(
            next.as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        drop(first);
        slots.stream_ended();
        let next = next.await?;
        assert_eq!(dials.get(), 2);
        assert_ne!(next.id, first_id);
        // A dial that fails keeps nothing.
        slots.lose(&next);
        drop(next);
        assert!(
            slots
                .connection(false, || async {
                    Err::<Channel, Failure>("refused".into())
                })
                .await
                .is_err()
        );
        slots.connection(false, dial).await?;
        assert_eq!(dials.get(), 3);
        Ok(())
    }

    #[tokio::test]
    async fn a_run_another_stream_serves_is_asked_for_once_that_stream_lets_go_of_it()
    -> Result<(), Failure> {
        let slots = AgentSlots::default();
        let run = "war_00000000000000000000000000000001";
        // Kept nowhere and served nowhere: none, at once, for the journal to say how it ended.
        assert!(slots.take_when_let_go(run).await?.is_none());
        // Its home heard a stream that serves it end before the worker did: asked for it, this waits for that stream.
        let serving = slots.serve(run).ok_or("not served")?;
        let asked = slots.take_when_let_go(run);
        tokio::pin!(asked);
        assert!(
            asked
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        drop(serving);
        assert!(asked.await?.is_none());
        assert!(slots.serve(run).is_some());
        Ok(())
    }

    #[tokio::test]
    async fn a_home_answering_directly_again_gives_the_connection_through_the_relay_up()
    -> Result<(), Failure> {
        let slots = AgentSlots::default();
        let relayed = slots.connection(true, || async { unused() }).await?;
        let mut lost = relayed.lost();
        let seen = slots.direct_so_far();
        assert!(!over_at_once(slots.direct_since(seen)));
        slots.direct_again();
        assert!(over_at_once(slots.direct_since(seen)));
        // Its streams end, their runs kept, and the next connection is dialled at its address.
        assert!(over_at_once(gone(&mut lost)));
        drop((lost, relayed));
        slots.stream_ended();
        let direct = slots.connection(false, || async { unused() }).await?;
        let mut kept = direct.lost();
        // Once it is no longer through the relay, there is nothing to give up.
        slots.direct_again();
        assert!(!over_at_once(gone(&mut kept)));
        assert!(!over_at_once(slots.direct_since(slots.direct_so_far())));
        Ok(())
    }
}
