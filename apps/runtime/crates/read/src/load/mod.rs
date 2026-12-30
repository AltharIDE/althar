//! How hard this computer works, and Althar's part of it, for the window's bar (`MachineLoad`,
//! packages/runtime/src/read/usage/machineLoad.ts). A window asks every few seconds while it is in view, and it is read at
//! most once every [`EVERY`] however many ask: each asking within it hears the reading before. What used how much is worked
//! out between that reading and the one before it, so the first, or one after a gap, waits a moment for a second.
//!
//! While the app says the meter is on ([`MachineLoad::meter`]), it is also read on its own, every few seconds, whenever no
//! window has just asked: a window hidden, or behind another app, asks for nothing, and the trace the peek shows would be
//! empty when it came back. Such a reading is lean: the cores' time and the processes, without the memory, nor the part of
//! each piece of work. The meter off, nothing is read until a window asks.
//!
//! Althar's part is its work and itself. Its work is each agent this launch started, as the store records it, and each run of
//! a project still running, with everything they started ([`works`]). Each is started with its work in its environment, which
//! everything it starts inherits, so a process that has left the tree, such as a server an agent started in the background, or
//! one an earlier launch's agent left running, is its work's still, as long as the store knows that work. Each process's
//! environment is read once, for one no tree reaches. Althar itself is the app, its windows and the runtime. The last two
//! minutes of readings are kept in memory, one at most every [`EVERY`], and a gap, the computer asleep or the meter off for a
//! while, starts them afresh: the trace begins where the readings do, and is never padded.

mod works;

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_kit::background::{Background, First, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::machine::owners::{ALTHAR, owners_of, same_process, used_of};
use althar_kit::machine::pressure::MemoryLevel;
use althar_kit::machine::reader::{Listed, Listing};
use althar_kit::machine::reading::{Reading, marks_of, read_machine};
use althar_kit::machine::work::WORK;
use althar_rt_place::agents::Agents;
use althar_rt_place::launches::RunningLaunch;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::{Lane, ReadError, Reads};
use althar_wire::generated::{Load, LoadOwn, LoadPoint, LoadShare, LoadSwap, MemoryPressure};
use futures_util::future::BoxFuture;
use tokio::sync::Mutex;

pub use works::{Root, Work};
use works::{named, roots};

/// The least time between two readings.
pub const EVERY: Duration = Duration::from_millis(2_500);
/// How long a first reading waits for the second, to measure between them.
pub const SETTLE: Duration = Duration::from_millis(500);
/// How often it is read in the background while the meter is on, where no window has just asked.
pub const SAMPLE: Duration = Duration::from_secs(3);
/// How many readings are kept: two minutes of one every three seconds.
pub const HISTORY: usize = 40;
/// A reading older than this many of [`EVERY`] is too old to measure from: the readings start afresh.
const GAP: i64 = 4;

/// The computer as it is read, off the threads that answer: this one, or one a test stands in for it.
pub trait Computer: Send + Sync {
    /// It as it stands at `at`; `lean`, no more of it than the parts of the CPU are measured from.
    fn read(&self, at: i64, lean: bool) -> BoxFuture<'static, Option<Reading>>;
    /// Whose work each of these processes carries in its environment, for those that carry one.
    fn marks(&self, pids: Vec<u32>) -> BoxFuture<'static, BTreeMap<u32, String>>;
}

/// The one this runs on.
pub struct ThisComputer;

impl Computer for ThisComputer {
    fn read(&self, at: i64, lean: bool) -> BoxFuture<'static, Option<Reading>> {
        Box::pin(on_disk(move || read_machine(at, lean)))
    }

    fn marks(&self, pids: Vec<u32>) -> BoxFuture<'static, BTreeMap<u32, String>> {
        Box::pin(async move { (on_disk(move || marks_of(&pids, WORK)).await).unwrap_or_default() })
    }
}

/// What it is worked out from.
pub struct Parts {
    pub reads: Reads,
    /// This launch, whose agents are Althar's work.
    pub launch_id: String,
    pub agents: Agents,
    /// The projects' runs still running.
    pub runs: Arc<dyn Fn() -> Vec<RunningLaunch> + Send + Sync>,
    pub computer: Arc<dyn Computer>,
    /// The app's own process, which Althar itself is with what it started; none where a test's computer has none.
    pub app: Option<u32>,
    pub clock: SharedClock,
    pub background: Background,
    pub scope: Scope,
}

/// The last readings, and what was made of them.
#[derive(Default)]
struct Kept {
    /// The last reading, and when by the clock: how old it is decides whether to measure from it.
    last: Option<(i64, Arc<Reading>)>,
    answer: Option<(i64, Arc<Load>)>,
    history: Vec<LoadPoint>,
    /// When the history's last point was read: a reading less than [`EVERY`] after it adds none.
    point_at: Option<i64>,
    /// Whose work each process no tree reached carries in its environment, as read once: by pid, with the process it was.
    marked: BTreeMap<u32, (Listed, Option<String>)>,
}

impl Kept {
    fn start_afresh(&mut self) {
        self.history.clear();
        self.point_at = None;
    }
}

struct Inner {
    parts: Parts,
    /// Whether the app says the meter is on.
    metering: AtomicBool,
    /// One reading at a time.
    kept: Mutex<Kept>,
}

/// How hard this computer works. Cheap to clone.
#[derive(Clone)]
pub struct MachineLoad(Arc<Inner>);

/// A reading, and what used how much since the one before.
struct Taken {
    now: i64,
    reading: Arc<Reading>,
    cpu: f64,
    parts: Shares,
}

/// Each piece of work's part, most CPU first, and Althar's own; none where it isn't known.
#[derive(Default)]
struct Shares {
    shares: Option<Vec<LoadShare>>,
    althar: Option<LoadOwn>,
    /// All of Althar's part, each piece clamped as its row is: the trace needs no more than this.
    total: f64,
}

/// A part of a whole.
fn part(of: f64) -> f64 {
    of.clamp(0.0, 1.0)
}

fn millis(of: Duration) -> i64 {
    i64::try_from(of.as_millis()).unwrap_or(i64::MAX)
}

impl MachineLoad {
    /// It, reading in the background from here on whenever the meter is on.
    pub fn begin(parts: Parts) -> Self {
        let load = Self(Arc::new(Inner {
            parts,
            metering: AtomicBool::new(false),
            kept: Mutex::default(),
        }));
        let Parts {
            background, scope, ..
        } = &load.0.parts;
        let sampled = load.clone();
        let sample = move || {
            let load = sampled.clone();
            async move { load.sampled().await }
        };
        background.every("MachineLoad.sample", scope, SAMPLE, First::Interval, sample);
        load
    }

    /// How hard this computer works now: read afresh, or the reading of a moment ago.
    pub async fn now(&self) -> Result<Arc<Load>, ReadError> {
        let mut kept = self.0.kept.lock().await;
        let at = self.0.parts.clock.now_millis();
        if let Some((read, load)) = &kept.answer
            && at - read < millis(EVERY)
        {
            return Ok(load.clone());
        }
        let Taken {
            now,
            reading,
            cpu,
            parts,
        } = self.taken(&mut kept, false).await?;
        let level = reading.level.map(|level| match level {
            MemoryLevel::Normal => MemoryPressure::Normal,
            MemoryLevel::Warning => MemoryPressure::Warning,
            MemoryLevel::Critical => MemoryPressure::Critical,
        });
        let swap = reading.swap.map(|swap| LoadSwap {
            used: (swap.used as f64).into(),
            total: (swap.total as f64).into(),
            extra: Default::default(),
        });
        let load = Arc::new(Load {
            cpu: cpu.into(),
            memory_used: reading.memory.used.into(),
            memory_total: reading.memory.total.into(),
            swap,
            pressure: level,
            shares: parts.shares,
            althar: parts.althar,
            history: kept.history.clone(),
            extra: Default::default(),
        });
        kept.answer = Some((now, load.clone()));
        Ok(load)
    }

    /// The app says whether the meter is on. As it turns on, the first counters are read at once, so the window's first asking
    /// measures from these instead of waiting for a second reading.
    pub fn meter(&self, on: bool) {
        if self.0.metering.swap(on, Ordering::SeqCst) || !on {
            return;
        }
        let load = self.clone();
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        background.fork("MachineLoad.meter", scope, async move {
            load.seeded().await;
        });
    }

    fn metering(&self) -> bool {
        self.0.metering.load(Ordering::SeqCst)
    }

    async fn seeded(&self) {
        let mut kept = self.0.kept.lock().await;
        if !self.metering() {
            return;
        }
        let at = self.0.parts.clock.now_millis();
        if (kept.last.as_ref()).is_some_and(|(read, _)| at - read <= millis(EVERY) * GAP) {
            return;
        }
        let reading = self.0.parts.computer.read(at, true).await;
        if let Some(reading) = reading.filter(|_| self.metering()) {
            kept.last = Some((at, Arc::new(reading)));
            kept.start_afresh();
        }
    }

    /// A lean reading, where the meter is on and no reading, a window's or the last sample's, is as new as [`EVERY`].
    async fn sampled(&self) {
        let mut kept = self.0.kept.lock().await;
        let at = self.0.parts.clock.now_millis();
        let new = (kept.last.as_ref()).is_some_and(|(read, _)| at - read < millis(EVERY));
        if !self.metering() || new {
            return;
        }
        // One that fails is tried again next time.
        if let Err(error) = self.taken(&mut kept, true).await {
            tracing::debug!(%error, "Could not read how hard this computer works");
        }
    }

    /// A reading, and what used how much since the one before: a window's, with everything the meter shows, or `lean`.
    async fn taken(&self, kept: &mut Kept, lean: bool) -> Result<Taken, ReadError> {
        let clock = &self.0.parts.clock;
        let read = async || {
            let now = clock.now_millis();
            let reading = self.0.parts.computer.read(now, lean).await;
            let reading = reading.ok_or_else(|| {
                ReadError::unreadable("How hard this computer works", "the reading ended early")
            })?;
            Ok::<_, ReadError>((now, Arc::new(reading)))
        };
        let (mut now, mut reading) = read().await?;
        let last = kept.last.clone();
        let before = last.filter(|(at, _)| now - at <= millis(EVERY) * GAP);
        let before = match before {
            Some((_, before)) => before,
            // A first reading or one after a gap needs a moment's start to measure from, and begins the history afresh.
            None => {
                kept.start_afresh();
                let before = reading;
                clock.sleep(SETTLE).await;
                (now, reading) = read().await?;
                before
            }
        };
        // A seed followed at once by a read can fall within the same tick of the system's: a useful interval is waited for,
        // rather than no CPU drawn as though it were measured.
        if reading.cores.total <= before.cores.total {
            clock.sleep(SETTLE).await;
            (now, reading) = read().await?;
        }
        let ticks = reading.cores.total - before.cores.total;
        let cpu = if ticks > 0.0 {
            part((reading.cores.busy - before.cores.busy) / ticks)
        } else {
            0.0
        };
        // Where one of the two lists the processes and the other can't, the cores compare and the processes' time doesn't: the
        // parts are unknown until the next reading, never made up as none.
        let comparable = before.reaped() == reading.reaped();
        let parts = if comparable {
            self.shares(kept, &before, &reading, lean).await?
        } else {
            Shares::default()
        };
        if !comparable {
            kept.start_afresh();
        } else if kept.point_at.is_none_or(|at| now - at >= millis(EVERY)) {
            let work = cpu.min(part(parts.total));
            kept.history.push(LoadPoint {
                cpu: cpu.into(),
                work: work.into(),
                extra: Default::default(),
            });
            let over = kept.history.len().saturating_sub(HISTORY);
            kept.history.drain(..over);
            kept.point_at = Some(now);
        }
        kept.last = Some((now, reading.clone()));
        Ok(Taken {
            now,
            reading,
            cpu,
            parts,
        })
    }

    /// Each part of the CPU and the memory: its processes' CPU time over all the cores' time between the readings.
    async fn shares(
        &self,
        kept: &mut Kept,
        before: &Reading,
        after: &Reading,
        lean: bool,
    ) -> Result<Shares, ReadError> {
        let Some(listing) = &after.listing else {
            return Ok(Shares::default());
        };
        let parts = &self.0.parts;
        let lane = if lean {
            Lane::Background
        } else {
            Lane::Interactive
        };
        let (launch_id, runs) = (parts.launch_id.clone(), (parts.runs)());
        let agents = parts.agents.clone();
        let read = move |connection: &_| roots(connection, &launch_id, runs, &agents);
        let roots = parts.reads.run(lane, read).await?;
        let (owners, named) = self.ownership(kept, lane, listing, &roots).await?;
        // Without a listing before, there is nothing to measure from: what each holds shows, and no CPU yet.
        let used = used_of(&owners, before.listing.as_ref().unwrap_or(listing), listing);
        let capacity = ((after.at - before.at) as f64 * f64::from(after.cores.count)).max(1.0);
        let cpu = |used: u64| part(used as f64 / capacity);
        let althar = used.get(ALTHAR).map(|own| LoadOwn {
            cpu: cpu(own.cpu).into(),
            memory: (own.memory as f64).into(),
            processes: own.processes,
            extra: Default::default(),
        });
        let total = used.values().map(|its| cpu(its.cpu)).sum();
        if lean {
            return Ok(Shares {
                shares: None,
                althar,
                total,
            });
        }
        // A piece of work's row is its first process's, but for its agent: a task's lead names it, before a step's, and a run
        // has none.
        let mut works: Vec<(&str, Work)> = Vec::new();
        let rooted = roots.iter().map(|root| (root.key.as_str(), &root.work));
        for (key, work) in rooted {
            match works.iter_mut().find(|(known, _)| *known == key) {
                None => works.push((key, work.clone())),
                Some((_, was)) => {
                    let agent = match &work.agent {
                        Some(agent) if work.leads || was.agent.is_none() => Some(agent.clone()),
                        _ => was.agent.take(),
                    };
                    *was = Work {
                        agent,
                        ..work.clone()
                    };
                }
            }
        }
        let known: HashSet<&str> = works.iter().map(|(key, _)| *key).collect();
        let named = (named.iter())
            .filter(|(key, _)| !known.contains(key.as_str()))
            .map(|(key, work)| (key.as_str(), work.clone()));
        let named: Vec<_> = named.collect();
        works.extend(named);
        let shares = works.into_iter().filter_map(|(key, work)| {
            let its = used.get(key)?;
            Some((
                *its,
                work.share(cpu(its.cpu), its.memory as f64, its.processes),
            ))
        });
        let mut shares: Vec<_> = shares.collect();
        shares.sort_by(|(one, _), (other, _)| {
            (cpu(other.cpu).total_cmp(&cpu(one.cpu))).then(other.memory.cmp(&one.memory))
        });
        Ok(Shares {
            shares: Some(shares.into_iter().map(|(_, share)| share).collect()),
            althar,
            total,
        })
    }

    /// Whose work each process is, with the work each names that no root of this launch is: the environment read of each
    /// process no tree reaches and that wasn't read before, once.
    async fn ownership(
        &self,
        kept: &mut Kept,
        lane: Lane,
        listing: &Listing,
        roots: &[Root],
    ) -> Result<(BTreeMap<u32, String>, BTreeMap<String, Work>), ReadError> {
        let parts = &self.0.parts;
        let started: Vec<(u32, String)> = (roots.iter())
            .map(|root| (root.pid, root.key.clone()))
            .collect();
        let reached = owners_of(listing, &started, parts.app, &BTreeMap::new());
        let marked = &mut kept.marked;
        marked.retain(|pid, (was, _)| same_process(Some(was), listing.processes.get(pid)));
        let unread: Vec<u32> = (listing.processes.keys())
            .filter(|pid| !reached.contains_key(pid) && !marked.contains_key(pid))
            .copied()
            .collect();
        if !unread.is_empty() {
            let mut read = parts.computer.marks(unread.clone()).await;
            let read = unread.into_iter().filter_map(|pid| {
                let listed = *listing.processes.get(&pid)?;
                Some((pid, (listed, read.remove(&pid))))
            });
            marked.extend(read);
        }
        let mut marks: BTreeMap<u32, String> = (marked.iter())
            .filter(|(pid, _)| !reached.contains_key(pid))
            .filter_map(|(&pid, (_, work))| Some((pid, work.clone()?)))
            .collect();
        let known: HashSet<&str> = roots.iter().map(|root| root.key.as_str()).collect();
        let unknown: HashSet<String> = (marks.values())
            .filter(|key| !known.contains(key.as_str()))
            .cloned()
            .collect();
        let mut works = BTreeMap::new();
        if !unknown.is_empty() {
            let agents = parts.agents.clone();
            let read = move |connection: &_| named(connection, unknown, &agents);
            works = parts.reads.run(lane, read).await?;
        }
        // What the store knows nothing of isn't Althar's work, or is another Althar's.
        marks.retain(|_, key| known.contains(key.as_str()) || works.contains_key(key));
        Ok((owners_of(listing, &started, parts.app, &marks), works))
    }
}
