//! A worker's streams to its home, side by side: one waits for work while the others serve theirs, so the home starts
//! as many tasks here at once as it likes; and the runs it keeps going after their home's stream ends, for the home to
//! take up again.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    future::Future,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use futures_util::stream::{FuturesUnordered, StreamExt as _};
use tokio::{
    io::AsyncReadExt,
    net::TcpListener,
    sync::{Notify, oneshot},
    task::JoinHandle,
    time::{Instant, MissedTickBehavior, interval},
};
use tonic::transport::Channel;

use crate::{
    agent::{AgentUnit, CHUNK_BYTES, Failure, MAX_LEASE, SlotEnd, stop_group, update_unit_lease},
    agent_managed::ManagedCommands,
    agent_reservation::Reservation,
    agent_skills::SkillDirectory,
    agent_workspace_set::AgentWorkspace,
    althar_relay::{PreviewPace, RelayNames},
    home_addresses::HomeAddresses,
    wire::AgentRunStart,
};

/// How long a run is kept going, its folder with it, after its home's last stream for it ended: a week, for a home that
/// restarts, a laptop that sleeps the weekend, a connection that's down. Then it stops, and its folder waits for its
/// home to reconcile it, as any run's does.
pub(crate) const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A run kept going with no stream: its unit, its lease renewed here, and what it holds until its home takes it up.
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

/// Renews a kept run's lease itself, as its stream did, its helpers' with it, until it is taken back, it ends, or it has
/// been kept long enough. Its helpers stop with it.
async fn keep(
    mut unit: AgentUnit,
    managed: ManagedCommands,
    mut take: oneshot::Receiver<()>,
    until: Instant,
) -> Option<(AgentUnit, ManagedCommands)> {
    let mut renew = interval(Duration::from_secs(1));
    renew.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut buffer = [0; CHUNK_BYTES];
    loop {
        tokio::select! {
            biased;
            _ = &mut take => return Some((unit, managed)),
            _ = tokio::time::sleep_until(until) => {
                eprintln!("Run {} was kept for its home long enough: it stops.", unit.name);
                stop_group(&unit.name, &unit.group).await;
                return None;
            }
            _ = renew.tick() => {
                if update_unit_lease(&mut unit.input, Instant::now() + MAX_LEASE).await.is_err() {
                    stop_group(&unit.name, &unit.group).await;
                    return None;
                }
                managed.renew(Instant::now() + MAX_LEASE);
            }
            // What it prints meanwhile has no one to go to. Its end, it was gone.
            read = unit.output.read(&mut buffer) => if !matches!(read, Ok(count) if count > 0) {
                stop_group(&unit.name, &unit.group).await;
                return None;
            },
        }
    }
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
    /// Its one connection through Althar's relay, which its streams there share, by the name it was dialled by and which
    /// dial it was: HTTP/2 carries their calls side by side, so a busy worker holds one of the relay's streams, not one a
    /// run, and opens few of its connections.
    relayed: RefCell<Option<(String, u64, Channel)>>,
    dials: Cell<u64>,
    /// Counts the times its home answered at one of its addresses again while its streams went through the relay.
    direct_count: Cell<u64>,
    direct_again: Notify,
    /// How many streams wait for work: one, but between one taking work and the next opening.
    waiting: Cell<usize>,
    took: Notify,
    detached: RefCell<BTreeMap<String, Detached>>,
    /// The runs a stream serves now: none is taken up, reconciled or stopped from another.
    serving: RefCell<BTreeSet<String>>,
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

    /// The connection through Althar's relay by `name` that its streams share, and which dial it is: `dial`led where it has
    /// none by that name.
    pub(crate) async fn relayed<F>(
        &self,
        name: &str,
        dial: impl FnOnce() -> F,
    ) -> Result<(Channel, u64), Failure>
    where
        F: Future<Output = Result<Channel, Failure>>,
    {
        let shared = self
            .relayed
            .borrow()
            .as_ref()
            .filter(|(by, _, _)| by == name)
            .map(|(_, dialled, channel)| (channel.clone(), *dialled));
        if let Some(shared) = shared {
            return Ok(shared);
        }
        let channel = dial().await?;
        let dialled = self.dials.get() + 1;
        self.dials.set(dialled);
        *self.relayed.borrow_mut() = Some((name.to_owned(), dialled, channel.clone()));
        Ok((channel, dialled))
    }

    /// Lets the connection through the relay go where it is still the one `dialled`: the next stream there dials anew. The
    /// streams on it keep it until they end.
    pub(crate) fn forget_relayed(&self, dialled: u64) {
        let mut relayed = self.relayed.borrow_mut();
        if relayed
            .as_ref()
            .is_some_and(|(_, shared, _)| *shared == dialled)
        {
            *relayed = None;
        }
    }

    /// Its home answered at one of its addresses again: the stream waiting through the relay ends, for the next to open
    /// there, and the connection through the relay goes once the runs on it end.
    pub fn direct_again(&self) {
        self.relayed.borrow_mut().take();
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

    /// Keeps a run going after its stream ended, its lease renewed here, for its home to take up again.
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
        let keeper = tokio::spawn(keep(unit, managed, taken, Instant::now() + KEPT_FOR));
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
    async fn streams_through_the_relay_share_one_connection_until_it_is_let_go()
    -> Result<(), Failure> {
        let slots = AgentSlots::default();
        let dials = Cell::new(0);
        let dial = || async {
            dials.set(dials.get() + 1);
            unused()
        };
        let (_, first) = slots.relayed("w-eu", dial).await?;
        let (_, again) = slots.relayed("w-eu", dial).await?;
        assert_eq!((first, again, dials.get()), (1, 1, 1));
        // Another name is another connection, the one they share from then on.
        let (_, other) = slots.relayed("w-na", dial).await?;
        assert_eq!((other, dials.get()), (2, 2));
        // A stream that ended in error on a connection already let go lets nothing else go.
        slots.forget_relayed(first);
        assert_eq!(slots.relayed("w-na", dial).await?.1, 2);
        // One on the shared connection does: the next dials anew.
        slots.forget_relayed(other);
        assert_eq!(slots.relayed("w-na", dial).await?.1, 3);
        // A dial that fails keeps nothing.
        slots.forget_relayed(3);
        assert!(
            slots
                .relayed("w-na", || async {
                    Err::<Channel, Failure>("refused".into())
                })
                .await
                .is_err()
        );
        assert_eq!(slots.relayed("w-na", dial).await?.1, 4);
        Ok(())
    }

    #[tokio::test]
    async fn a_home_answering_directly_again_ends_the_wait_through_the_relay() -> Result<(), Failure>
    {
        let slots = AgentSlots::default();
        slots.relayed("w-eu", || async { unused() }).await?;
        let seen = slots.direct_so_far();
        assert!(!over_at_once(slots.direct_since(seen)));
        slots.direct_again();
        assert!(over_at_once(slots.direct_since(seen)));
        // Its connection through the relay goes with it: the next stream there dials again.
        assert_eq!(slots.relayed("w-eu", || async { unused() }).await?.1, 2);
        // A stream opened since waits for the next time.
        assert!(!over_at_once(slots.direct_since(slots.direct_so_far())));
        Ok(())
    }
}
