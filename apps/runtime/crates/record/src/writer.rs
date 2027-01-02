//! The store's one writer: a thread of its own with the one connection that writes, taking each transaction as a
//! synchronous closure. A closure can't await, so nothing outside the database happens inside a transaction while it
//! holds the writer: an effect outside goes through `work_items` as intent, done after the commit (the TypeScript
//! store's "no I/O inside a transaction").

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{self, JoinHandle};

use rusqlite::{Connection, Transaction, TransactionBehavior};
use tokio::sync::oneshot;

use crate::error::StoreError;
use crate::owner::Owner;

/// A job for the writer's thread, given its connection.
pub(crate) type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// What a job gives back: its result, or the panic it raised, raised again for whoever asked.
type Answer<R> = Result<R, Box<dyn std::any::Any + Send>>;

/// The writer's thread and the way to it.
pub(crate) struct Writer {
    open: Mutex<Option<(mpsc::Sender<Job>, JoinHandle<()>)>>,
}

impl Writer {
    /// Starts the thread with the connection that writes, and the profile's lock, which it lets go of only once that
    /// connection has closed, however the store was closed.
    pub(crate) fn start(
        mut connection: Connection,
        owner: Option<Arc<Owner>>,
    ) -> std::io::Result<Self> {
        let (jobs, received) = mpsc::channel::<Job>();
        let thread = thread::Builder::new()
            .name(String::from("althar-record-writer"))
            .spawn(move || {
                for job in received {
                    job(&mut connection);
                }
                drop(connection);
                drop(owner);
            })?;
        Ok(Self {
            open: Mutex::new(Some((jobs, thread))),
        })
    }

    /// Runs `job` on the writer's connection after those before it, unless whoever asked has stopped waiting by then.
    pub(crate) async fn run<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Connection) -> R + Send + 'static,
    ) -> Result<R, StoreError> {
        let (answer, answered) = oneshot::channel::<Answer<R>>();
        let job: Job = Box::new(move |connection| {
            if answer.is_closed() {
                return;
            }
            let _ = answer.send(panic::catch_unwind(AssertUnwindSafe(|| job(connection))));
        });
        let sent = self.open().as_ref().map(|(jobs, _)| jobs.send(job));
        sent.ok_or(StoreError::Closed)?
            .map_err(|_| StoreError::Closed)?;
        match answered.await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(panicked)) => panic::resume_unwind(panicked),
            Err(_) => Err(StoreError::Closed),
        }
    }

    fn open(&self) -> MutexGuard<'_, Option<(mpsc::Sender<Job>, JoinHandle<()>)>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the thread once the jobs before this are done, and waits for it: its connection closes with it. Closed from
    /// its own thread, by a job that held the store's last handle, it stops once that job is done, unwaited.
    pub(crate) fn close(&self) {
        let open = self.open().take();
        if let Some((jobs, thread)) = open {
            drop(jobs);
            if thread.thread().id() != thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.close();
    }
}

/// Runs `body` in a transaction begun `IMMEDIATE`, as the TypeScript store begins one: committed where it gives `Ok`,
/// rolled back where it gives `Err` or panics.
pub(crate) fn transaction<R, E: From<StoreError>>(
    connection: &mut Connection,
    body: impl FnOnce(&Transaction<'_>) -> Result<R, E>,
) -> Result<R, E> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| E::from(StoreError::from(error)))?;
    // Dropped without a commit, as when `body` fails or panics, the transaction rolls back.
    let result = body(&transaction)?;
    transaction
        .commit()
        .map_err(|error| E::from(StoreError::from(error)))?;
    Ok(result)
}
