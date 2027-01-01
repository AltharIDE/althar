//! The store's readers, beside its writer, as the TypeScript store's (`readLane.ts`): two lanes, one for what the
//! person waits on and one for the rest, each a thread with a read-only connection of its own that reads what was
//! committed and never waits for the writer. A lane holds thirty-two reads, eight of them sent to its thread at once;
//! one past that waits for room in the order it came, rather than fail or go to the writer, so however many reads
//! come at once, each is answered, and no thread that answers the person runs any of them.

use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};
use tokio::sync::{Semaphore, oneshot};

use crate::error::StoreError;

/// How many reads a lane holds, those sent to its thread among them.
pub(crate) const MAX_WAITING: usize = 32;

/// How many reads a lane sends its thread at once, which it reads one after another, in the order sent.
pub(crate) const SENT_AT_ONCE: usize = 8;

/// How long a read may wait for room before the log says so; once in a while at most.
const WAITED_LONG: Duration = Duration::from_millis(250);
const TOLD_EVERY: Duration = Duration::from_secs(5);

/// Which reader a read goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// What the person waits on.
    Interactive,
    /// Everything else: the default.
    Background,
}

impl Lane {
    /// Its name, as the TypeScript store's `ReadPriority` names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Background => "background",
        }
    }
}

/// Where the store stands as a lane's connection sees it: SQLite's `data_version`, with which of the lane's
/// connections it is, since a new one counts afresh. Alike twice, nothing was committed between, so whatever was read
/// after the first saw all the second would. A store in memory, which has no readers, counts the rows its writer
/// changed instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    /// A lane's connection's count.
    Lane {
        /// The lane.
        lane: Lane,
        /// Which of the lane's connections, counted from its first.
        connection: u64,
        /// What SQLite's `data_version` said.
        data_version: i64,
    },
    /// The writer's `total_changes()`, where there are no readers.
    Writer(i64),
}

impl fmt::Display for Version {
    /// As the TypeScript store's `ReadLane.version` says it: `interactive 1 5`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lane {
                lane,
                connection,
                data_version,
            } => write!(f, "{} {connection} {data_version}", lane.name()),
            Self::Writer(changes) => write!(f, "{changes}"),
        }
    }
}

/// Where the readers read, how long they wait for a lock, and how many prepared statements each keeps: as the writer.
#[derive(Clone, Debug)]
pub(crate) struct Readers {
    pub(crate) filename: PathBuf,
    pub(crate) busy_timeout: Duration,
    pub(crate) keep: usize,
}

/// A lane's thread's connection, opened at its first read and again after one that panicked.
struct Reader {
    #[cfg(feature = "heard")]
    lane: Lane,
    readers: Readers,
    connection: Option<Connection>,
    opened: u64,
}

impl Reader {
    fn connection(&mut self) -> rusqlite::Result<(&Connection, u64)> {
        if self.connection.is_none() {
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            #[cfg_attr(not(feature = "heard"), expect(unused_mut))]
            let mut connection = Connection::open_with_flags(&self.readers.filename, flags)?;
            #[cfg(feature = "heard")]
            crate::heard::hear(self.lane, &mut connection)?;
            connection.busy_timeout(self.readers.busy_timeout)?;
            connection.execute_batch("PRAGMA query_only = ON")?;
            connection.set_prepared_statement_cache_capacity(self.readers.keep);
            self.opened += 1;
            self.connection = Some(connection);
        }
        Ok((self.connection.as_ref().expect("opened above"), self.opened))
    }
}

type Job = Box<dyn FnOnce(&mut Reader) + Send>;
type Answer<R> = Result<R, Box<dyn std::any::Any + Send>>;

/// One lane: its thread, the room it holds, and when a wait for room was last said.
pub(crate) struct ReadLane {
    lane: Lane,
    room: Arc<Semaphore>,
    sent: Arc<Semaphore>,
    open: Mutex<Option<(mpsc::Sender<Job>, JoinHandle<()>)>>,
    told: Mutex<Option<Instant>>,
}

impl ReadLane {
    pub(crate) fn start(lane: Lane, readers: Readers) -> std::io::Result<Self> {
        let (jobs, received) = mpsc::channel::<Job>();
        let thread = thread::Builder::new()
            .name(format!("althar-record-{}", lane.name()))
            .spawn(move || {
                let mut reader = Reader {
                    #[cfg(feature = "heard")]
                    lane,
                    readers,
                    connection: None,
                    opened: 0,
                };
                for job in received {
                    job(&mut reader);
                }
            })?;
        Ok(Self {
            lane,
            room: Arc::new(Semaphore::new(MAX_WAITING)),
            sent: Arc::new(Semaphore::new(SENT_AT_ONCE)),
            open: Mutex::new(Some((jobs, thread))),
            told: Mutex::new(None),
        })
    }

    /// Reads with `read` on the lane's connection, after those before it. One whose caller stops waiting before it is
    /// sent leaves the lane; one sent whose caller has gone by its turn is never read.
    pub(crate) async fn run<R: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection, u64) -> rusqlite::Result<R> + Send + 'static,
    ) -> Result<R, StoreError> {
        let asked = Instant::now();
        let room = Arc::clone(&self.room)
            .acquire_owned()
            .await
            .map_err(|_| StoreError::Closed)?;
        self.waited(asked);
        let sent = Arc::clone(&self.sent)
            .acquire_owned()
            .await
            .map_err(|_| StoreError::Closed)?;
        let (answer, answered) = oneshot::channel::<Answer<rusqlite::Result<R>>>();
        let lane = self.lane;
        let job: Job = Box::new(move |reader: &mut Reader| {
            let held = (room, sent);
            if answer.is_closed() {
                return;
            }
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                let (connection, opened) = reader.connection()?;
                read(connection, opened)
            }));
            if result.is_err() {
                // A read that panicked may have left its connection anywhere: the next read opens another.
                reader.connection = None;
                tracing::warn!(
                    lane = lane.name(),
                    "A store reader stopped; the next read starts another"
                );
            }
            // Its place is free before it answers: whoever hears the answer finds the lane without it.
            drop(held);
            let _ = answer.send(result);
        });
        let sent = self.open().as_ref().map(|(jobs, _)| jobs.send(job));
        sent.ok_or(StoreError::Closed)?
            .map_err(|_| StoreError::Closed)?;
        match answered.await {
            Ok(Ok(result)) => result.map_err(StoreError::from),
            Ok(Err(panicked)) => panic::resume_unwind(panicked),
            Err(_) => Err(StoreError::Closed),
        }
    }

    /// A read that waited long for room, said in the log, at most once in a while.
    fn waited(&self, asked: Instant) {
        let now = Instant::now();
        let waited = now.duration_since(asked);
        if waited < WAITED_LONG {
            return;
        }
        let mut told = self
            .told
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if told.is_some_and(|told| now.duration_since(told) < TOLD_EVERY) {
            return;
        }
        *told = Some(now);
        tracing::warn!(
            lane = self.lane.name(),
            waited_ms = waited.as_millis(),
            "A read waited for room on a store reader"
        );
    }

    /// How many reads the lane holds now: waiting for their turn, or being read.
    pub(crate) fn held(&self) -> usize {
        MAX_WAITING - self.room.available_permits()
    }

    fn open(&self) -> MutexGuard<'_, Option<(mpsc::Sender<Job>, JoinHandle<()>)>> {
        let open = self.open.lock();
        open.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Stops the thread once the reads before this are done, and waits for it.
    pub(crate) fn close(&self) {
        self.room.close();
        self.sent.close();
        let open = self.open().take();
        if let Some((jobs, thread)) = open {
            drop(jobs);
            // Closed from its own thread, by a read that held the store's last handle, it stops once that read is done.
            if thread.thread().id() != thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for ReadLane {
    fn drop(&mut self) {
        self.close();
    }
}
