//! Following the command line's own thread (apps/cli/src/local/following.ts): what its watch hears and the thread read again
//! after each change to it, printed in the order they came, and a watch that breaks watched again from where it was.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use althar_contract::{
    ApiError, FeedPosition, FeedPositions, HeardEvent, Subscription, ThreadSnapshot,
};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::{Shared, printing};
use crate::failure::Failure;
use crate::local::printer::Settle;

/// What the printer is told, in the order it came.
pub enum Step {
    /// What the watch heard.
    Heard(Box<HeardEvent>),
    /// A change to read the thread again for.
    Changed,
    /// The same, to settle the end of these turns, which waited for the thread to say how they went, as it tells it now.
    Settles(Vec<String>),
    /// The same, for what was heard that waits for a read to go through.
    Again,
    /// The person's answer to a permission here: whether they allowed it.
    Answered(bool),
    /// A line of the CLI's own, without its line break.
    Said(String),
    /// Everything told before it printed, as the person leaves.
    Settled(oneshot::Sender<()>),
}

impl Step {
    fn is_change(&self) -> bool {
        matches!(self, Self::Changed | Self::Settles(_) | Self::Again)
    }
}

pub type Tell = mpsc::UnboundedSender<Step>;

/// How long a turn's end waits for the thread to say how it went, at most, before it is said as the thread tells it then;
/// and how often a read that failed is tried again for what waits on it.
const HOLD: Duration = Duration::from_secs(1);

/// How long what was heard waits for a read of the thread that keeps failing, at most, before it is written all the same.
const WAITS: Duration = Duration::from_secs(5);

/// How long the read as the person leaves may take before what waited is written as it is: leaving never waits on it.
const LEAVING_READ: Duration = Duration::from_secs(2);

/// What was heard that waits for a read to go through, with what came after it, and since when.
struct Waiting {
    since: Instant,
    steps: Vec<HeardEvent>,
}

/// Prints each step in the order it came: what the watch heard as it is, and a change as the thread reads again in its place,
/// so nothing heard after a change comes out before what the change brought, however long the read takes. Changes in a row are
/// read once. A read that fails says so, and the next change reads again. A turn's end the printer holds (`holding`) is read
/// again, to settle, [`HOLD`] after; and before what a later turn says (`holds`), or the person leaving. Where that read fails,
/// or reads are failing, what was heard waits, with all after it, for a change or [`HOLD`] on to read the thread again, and is
/// written once a read goes through or it has waited [`WAITS`]: it isn't read again for each piece.
struct InOrder<'a, R, W> {
    out: &'a Shared,
    read: R,
    write: W,
    /// What the last read that failed said: said once, until a read goes through or another failure says otherwise.
    last_failed: Option<String>,
    /// The turns whose end a read to settle is on its way for.
    settling: HashSet<String>,
    waiting: Option<Waiting>,
    /// Whether a read for what waits is on its way. One to settle a turn's end, on its way, reads for it too.
    again: bool,
    /// What is told [`HOLD`] on.
    later: mpsc::UnboundedSender<(Instant, Step)>,
}

/// Prints what is told, until what it writes to closes.
pub async fn in_order<R, W>(
    out: &Shared,
    read: R,
    write: W,
    (tell, steps): (Tell, mpsc::UnboundedReceiver<Step>),
) -> Result<(), Failure>
where
    R: AsyncFn() -> Result<ThreadSnapshot, Failure>,
    W: AsyncFn(&str) -> Result<(), Failure>,
{
    let (later, mut due) = mpsc::unbounded_channel();
    let printing = InOrder {
        out,
        read,
        write,
        last_failed: None,
        settling: HashSet::new(),
        waiting: None,
        again: false,
        later,
    };
    // Each waits as long, so the first told is the first due.
    let tells = async {
        while let Some((at, step)) = due.recv().await {
            sleep_until(at).await;
            let _ = tell.send(step);
        }
        std::future::pending().await
    };
    tokio::select! {
        printed = printing.run(steps) => printed,
        never = tells => never,
    }
}

impl<R, W> InOrder<'_, R, W>
where
    R: AsyncFn() -> Result<ThreadSnapshot, Failure>,
    W: AsyncFn(&str) -> Result<(), Failure>,
{
    async fn run(mut self, mut steps: mpsc::UnboundedReceiver<Step>) -> Result<(), Failure> {
        while let Some(first) = steps.recv().await {
            let mut taken = VecDeque::from([first]);
            while let Ok(step) = steps.try_recv() {
                taken.push_back(step);
            }
            let mut settle = Vec::new();
            while let Some(step) = taken.pop_front() {
                match step {
                    Step::Settled(done) => {
                        self.leaves().await?;
                        let _ = done.send(());
                    }
                    Step::Heard(event) => self.heard(event, &taken).await?,
                    // What the CLI says itself goes as it is said; only what was heard waits for what it follows.
                    Step::Said(text) => self.says(&text).await?,
                    Step::Answered(allowed) => {
                        let said = printing(self.out).answered(allowed);
                        (self.write)(&said).await?;
                    }
                    Step::Changed | Step::Settles(_) | Step::Again => {
                        match step {
                            Step::Settles(turns) => {
                                self.settling.retain(|turn| !turns.contains(turn));
                                settle.extend(turns);
                            }
                            Step::Again => self.again = false,
                            _ => {}
                        }
                        if !taken.front().is_some_and(Step::is_change) {
                            self.changed(std::mem::take(&mut settle)).await?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    async fn says(&self, text: &str) -> Result<(), Failure> {
        let said = printing(self.out).own(text);
        (self.write)(&said).await
    }

    /// The thread read and printed, or what went wrong; whether it was read.
    async fn printed(&mut self, settle: &Settle) -> Result<bool, Failure> {
        match (self.read)().await {
            Ok(thread) => {
                self.last_failed = None;
                let said = printing(self.out).read(&thread, Some(settle));
                (self.write)(&said).await?;
                Ok(true)
            }
            Err(failure) => {
                let said = format!("! {}", failure.words());
                if self.last_failed.as_ref() != Some(&said) {
                    self.says(&said).await?;
                    self.last_failed = Some(said);
                }
                Ok(false)
            }
        }
    }

    /// The person leaves: a turn's end that waits is said as the thread tells it now, where it can be read in a moment, and
    /// what was heard after it goes after it, read or not.
    async fn leaves(&mut self) -> Result<(), Failure> {
        let holds = !printing(self.out).holding().is_empty();
        if holds || self.waiting.is_some() {
            timeout(LEAVING_READ, self.printed(&Settle::All))
                .await
                .unwrap_or(Ok(false))?;
        }
        self.release().await
    }

    async fn heard(
        &mut self,
        event: Box<HeardEvent>,
        after: &VecDeque<Step>,
    ) -> Result<(), Failure> {
        if let Some(waiting) = &mut self.waiting {
            waiting.steps.push(*event);
            return Ok(());
        }
        let waits = |event: Box<HeardEvent>| Waiting {
            since: Instant::now(),
            steps: vec![*event],
        };
        if printing(self.out).holds(&event) {
            // A change taken with it reads for it: it waits for that read rather than reading twice.
            if after.iter().any(Step::is_change) {
                self.waiting = Some(waits(event));
                return Ok(());
            }
            // Read first, unless reads are failing: then a change, or the time on, reads again.
            if self.last_failed.is_some() || !self.printed(&Settle::All).await? {
                self.waiting = Some(waits(event));
                self.reads_again();
                return Ok(());
            }
        }
        self.shows(&event).await
    }

    async fn shows(&self, event: &HeardEvent) -> Result<(), Failure> {
        let said = printing(self.out).heard(event);
        (self.write)(&said).await
    }

    async fn changed(&mut self, settle: Vec<String>) -> Result<(), Failure> {
        let settle = match self.waiting {
            None => Settle::These(settle),
            Some(_) => Settle::All,
        };
        let was_read = self.printed(&settle).await?;
        let waited = |waiting: &Waiting| waiting.since.elapsed() >= WAITS;
        if was_read || self.waiting.as_ref().is_some_and(waited) {
            self.release().await?;
        }
        // Each turn whose end it holds, read again to settle it once its time is up: after a read that failed too, a time on,
        // so a turn's end isn't left for the next change to say.
        let mut fresh = printing(self.out).holding();
        fresh.retain(|turn| self.settling.insert(turn.clone()));
        if !fresh.is_empty() {
            self.later(Step::Settles(fresh));
        }
        self.reads_again();
        Ok(())
    }

    fn reads_again(&mut self) {
        if self.waiting.is_some() && !self.again && self.settling.is_empty() {
            self.again = true;
            self.later(Step::Again);
        }
    }

    fn later(&self, step: Step) {
        let _ = self.later.send((Instant::now() + HOLD, step));
    }

    /// What waited, written in order.
    async fn release(&mut self) -> Result<(), Failure> {
        for event in self
            .waiting
            .take()
            .map(|waiting| waiting.steps)
            .unwrap_or_default()
        {
            self.shows(&event).await?;
        }
        Ok(())
    }
}

/// How long before a watch that broke is watched again: at first, and at most, as the pause doubles while it keeps breaking;
/// and how long one stays up before it is taken to be back without hearing a change.
const FIRST: Duration = Duration::from_secs(1);
const MOST: Duration = Duration::from_secs(30);
const STEADY: Duration = Duration::from_secs(30);

/// What is watched: the events heard together, until it ends or fails.
pub trait Watched {
    async fn next(&mut self) -> Option<Result<Vec<HeardEvent>, Box<ApiError>>>;
}

impl Watched for Subscription<HeardEvent> {
    async fn next(&mut self) -> Option<Result<Vec<HeardEvent>, Box<ApiError>>> {
        self.next_chunk().await
    }
}

/// The watch of one thread.
struct Watching<'a> {
    thread_id: &'a str,
    tell: &'a Tell,
    workspace_id: String,
    /// Each log's place, the workspace's own among them.
    places: HashMap<String, FeedPosition>,
    pause: Duration,
    broken: bool,
    /// Whether the places were read afresh since the watch was last back.
    refreshed: bool,
}

/// The thread watched from `from`, where it was read in each of the workspace's logs, told step by step: a change to it as a
/// change, the rest as heard; and as a change too, a log the workspace can't go on with from where the watch stood
/// (`SnapshotRequired`), or one that went on without it, as anything of the thread may have been missed there. A watch that
/// breaks, or ends, is watched again from the last change it heard in each log, so nothing in between is missed, after a pause
/// that doubles while it keeps breaking. It is back once it hears a change, or stays up a while: a watch replays what is being
/// drafted as it starts, which says nothing of whether the changes come. The person is told once that it broke, and once it is
/// back. A watch the workspace refuses whole, none of its places the workspace's now, is watched again from where each log
/// stands as `afresh` reads it, and the thread read again: at once the first time, and after the pause where the workspace
/// refuses those too.
pub async fn watching<S: Watched>(
    watch: impl Fn(FeedPositions) -> S,
    from: FeedPositions,
    afresh: impl AsyncFn() -> Option<FeedPositions>,
    thread_id: &str,
    tell: &Tell,
) -> ! {
    let mut watching = Watching {
        thread_id,
        tell,
        workspace_id: String::new(),
        places: HashMap::new(),
        pause: FIRST,
        broken: false,
        refreshed: false,
    };
    watching.stands(from);
    loop {
        let why = watching.until_it_breaks(watch(watching.positions())).await;
        let refused = why.as_ref().and_then(|error| error.code_name());
        if refused.as_deref() == Some("SnapshotRequired")
            && let Some(read) = afresh().await
        {
            watching.stands(read);
            watching.tells(Step::Changed);
            if !std::mem::replace(&mut watching.refreshed, true) {
                continue;
            }
        }
        if !std::mem::replace(&mut watching.broken, true) {
            let why = why.map_or_else(
                || "it ended".to_owned(),
                |error| Failure::Call(error).words(),
            );
            let said = format!("! The watch of the thread stopped ({why}); watching it again.");
            watching.tells(Step::Said(said));
        }
        sleep(watching.pause).await;
        watching.pause = (watching.pause * 2).min(MOST);
    }
}

impl Watching<'_> {
    fn tells(&self, step: Step) {
        let _ = self.tell.send(step);
    }

    fn stands(&mut self, from: FeedPositions) {
        self.workspace_id = from.workspace_id;
        self.places = from
            .logs
            .into_iter()
            .map(|place| (place.log.clone(), place))
            .collect();
    }

    fn positions(&self) -> FeedPositions {
        FeedPositions {
            workspace_id: self.workspace_id.clone(),
            logs: self.places.values().cloned().collect(),
            ..Default::default()
        }
    }

    /// The watch is back: the next break waits the least again, and the person hears it, if they heard it broke.
    fn back(&mut self) {
        self.pause = FIRST;
        self.refreshed = false;
        if std::mem::take(&mut self.broken) {
            self.tells(Step::Said("● Watching the thread again.".to_owned()));
        }
    }

    /// Hears what is watched, until it ends, or fails as it says.
    async fn until_it_breaks(&mut self, mut watched: impl Watched) -> Option<Box<ApiError>> {
        let steady = sleep(STEADY);
        tokio::pin!(steady);
        let mut is_steady = false;
        loop {
            let chunk = tokio::select! {
                chunk = watched.next() => chunk,
                () = &mut steady, if !is_steady => {
                    is_steady = true;
                    self.back();
                    continue;
                }
            };
            match chunk {
                None => return None,
                Some(Err(error)) => return Some(error),
                Some(Ok(events)) => events.into_iter().for_each(|event| self.hears(event)),
            }
        }
    }

    fn hears(&mut self, event: HeardEvent) {
        match event {
            // One of a newer runtime's, of which nothing is known here.
            HeardEvent::Unknown(_) => {}
            HeardEvent::SnapshotRequired(event) => {
                match event.position {
                    None => drop(self.places.remove(&event.log)),
                    Some(position) => drop(self.places.insert(event.log, position)),
                }
                self.tells(Step::Changed);
            }
            HeardEvent::Changed(event) => {
                self.back();
                let held = self.places.get(&event.log).map(|held| held.sequence);
                if held.is_some_and(|held| event.sequence <= held) {
                    return;
                }
                // A log that went on without the watch may have said anything of the thread. One it held no place in begins here:
                // a project made meanwhile, from its start, or an archived one's, which the workspace only follows.
                let skipped = held.is_some_and(|held| event.sequence > held + 1);
                let place = FeedPosition {
                    log: event.log.clone(),
                    sequence: event.sequence,
                    checkpoint: Some(event.checkpoint),
                    ..Default::default()
                };
                self.places.insert(event.log, place);
                if skipped || event.thread_id.as_deref() == Some(self.thread_id) {
                    self.tells(Step::Changed);
                }
            }
            event => self.tells(Step::Heard(Box::new(event))),
        }
    }
}
