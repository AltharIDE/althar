//! The operational record and the client change feed (packages/persistence-sqlite/src/writes; docs/architecture/07):
//! every write of the runtime's is a [`Ledger::write`], one transaction on the writer's thread, given a [`Writing`],
//! through which rows are made and changed, facts recorded and changes said, each with what caused it. A change is on the
//! feed in the transaction that makes it, and whoever listens is told once that is committed.

mod error;
mod feed;
mod making;
pub mod pressed;
mod receipts;
mod rows;
mod statement;

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, Transaction};

pub use error::WriteError;
pub use feed::{Change, Fact};
pub use making::{Making, Now};
pub use receipts::Envelope;
#[doc(hidden)]
pub use rows::may_set;
pub use rows::{Set, Table};
pub use statement::Statement;

use crate::open::Store;

/// What a change made now is caused by (`ChangeCause`): the actor making it, and the command it answers, where one is. It is
/// given to the writes a command's handler makes as it is answered; what is written after, or by Althar's own work, is
/// given none, and names nobody but the actor of the facts it records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    /// Who makes it.
    pub actor_id: String,
    /// The command being answered.
    pub command_id: Option<String>,
}

/// What a task answers, for as long as it does.
#[derive(Clone)]
struct Answering {
    cause: Cause,
    /// Whether it is still being answered; none where it is as long as the work goes on.
    still: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

tokio::task_local! {
    /// What the task's writes are caused by where they don't say, as it answers a command.
    static ANSWERED: Answering;
}

impl Cause {
    /// Does `work`, all of whose own writes this causes, wherever in the layers below they are made. What it starts in the
    /// background is that work's own.
    pub async fn over<F: Future>(self, work: F) -> F::Output {
        let answering = Answering {
            cause: self,
            still: None,
        };
        ANSWERED.scope(answering, work).await
    }

    /// What is answered now, where something is: for work started on its own that is still part of the answer, as it is
    /// waited for.
    pub fn answered() -> Option<Self> {
        let answering = ANSWERED.try_with(Clone::clone).ok()?;
        let still = answering.still.is_none_or(|still| still());
        still.then_some(answering.cause)
    }

    /// The same `work`, caused as what the task asking for it now is, where that answers a command: for a part of the
    /// answer done by work of its own. It is from the same device too ([`pressed`]).
    pub fn carried<F: Future>(work: F) -> impl Future<Output = F::Output> {
        pressed::carried(Self::over_where(Self::answered(), work))
    }

    /// Does `work` as [`Cause::over`] does, where a command was answered as it was asked for ([`Cause::answered`]).
    pub async fn over_where<F: Future>(answering: Option<Self>, work: F) -> F::Output {
        match answering {
            Some(cause) => cause.over(work).await,
            None => work.await,
        }
    }

    /// The same, for a part of the answer that goes on once it was given: what it writes once `still` says it is no longer
    /// being answered is caused by nothing.
    pub fn carried_while<F: Future>(
        still: impl Fn() -> bool + Send + Sync + 'static,
        work: F,
    ) -> impl Future<Output = F::Output> {
        let answering = Self::answered().map(|cause| Answering {
            cause,
            still: Some(Arc::new(still)),
        });
        pressed::carried(async move {
            match answering {
                Some(answering) => ANSWERED.scope(answering, work).await,
                None => work.await,
            }
        })
    }
}

type Told = Arc<dyn Fn() + Send + Sync>;

/// The record as the runtime writes it. Cloning it shares it.
#[derive(Clone)]
pub struct Ledger {
    store: Store,
    making: Making,
    grown: Told,
}

impl Ledger {
    /// The record in `store`, its rows made with `making`. `grown` is told each time the feed grows, once what was added is
    /// committed and before whoever wrote it goes on: on the writer's thread, so it only passes it on.
    pub fn new(store: Store, making: Making, grown: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            store,
            making,
            grown: Arc::new(grown),
        }
    }

    /// The clock, the ids and the moves' policy its rows are made with.
    pub fn making(&self) -> &Making {
        &self.making
    }

    /// The store it writes to.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Writes with `body` in one transaction, caused by `cause`, or by the command it is made to answer where none is given
    /// ([`Cause::over`]): committed where it gives `Ok`, rolled back where it gives
    /// `Err` or panics. `body` is synchronous, so nothing awaits while it holds the writer.
    pub async fn write<R, E>(
        &self,
        cause: Option<Cause>,
        body: impl FnOnce(&Writing<'_>) -> Result<R, E> + Send + 'static,
    ) -> Result<R, E>
    where
        R: Send + 'static,
        E: From<WriteError> + Send + 'static,
    {
        let cause = cause.or_else(Cause::answered);
        let (making, grown) = (self.making.clone(), self.grown.clone());
        self.store
            .write_then(
                move |transaction| {
                    let writing = Writing {
                        transaction,
                        making: &making,
                        cause,
                        fed: Cell::new(false),
                        after: RefCell::new(Vec::new()),
                    };
                    let given = body(&writing).map_err(Failed::Body)?;
                    Ok((given, writing.fed.get(), Mutex::new(writing.after.take())))
                },
                move |(_, fed, after)| {
                    let after = after.lock().map(|mut after| std::mem::take(&mut *after));
                    for then in after.unwrap_or_default() {
                        then();
                    }
                    if *fed {
                        grown();
                    }
                },
            )
            .await
            .map(|(given, _, _)| given)
            .map_err(|failed| match failed {
                Failed::Body(error) => error,
                Failed::Store(error) => E::from(WriteError::Store(error)),
            })
    }
}

/// How a write failed: its body did, or the store did around it.
enum Failed<E> {
    Body(E),
    Store(crate::error::StoreError),
}

impl<E> From<crate::error::StoreError> for Failed<E> {
    fn from(error: crate::error::StoreError) -> Self {
        Failed::Store(error)
    }
}

/// One write transaction, as a body writes in it.
pub struct Writing<'t> {
    pub(crate) transaction: &'t Transaction<'t>,
    pub(crate) making: &'t Making,
    cause: Option<Cause>,
    /// Whether anything was put on the feed.
    fed: Cell<bool>,
    /// What is done once it is committed.
    after: RefCell<Vec<Then>>,
}

type Then = Box<dyn FnOnce() + Send>;

impl Writing<'_> {
    /// Does this once what is written is committed, before whoever wrote it goes on, and never where it isn't: on the
    /// writer's thread, so it only passes it on.
    pub fn once_kept(&self, then: impl FnOnce() + Send + 'static) {
        self.after.borrow_mut().push(Box::new(then));
    }

    /// The time in milliseconds since the epoch.
    pub fn millis(&self) -> i64 {
        self.making.millis()
    }

    /// The time as a column has it.
    pub fn timestamp(&self) -> Result<String, WriteError> {
        self.making.timestamp()
    }

    /// A new id of the kind `K`.
    pub fn id<K: althar_domain::Kind>(&self) -> Result<String, WriteError> {
        self.making.id::<K>()
    }

    /// A new id of a row whose table has no kind of id of its own ([`Making::id_as`]).
    pub fn id_as(&self, prefix: &str) -> Result<String, WriteError> {
        self.making.id_as(prefix)
    }

    /// Reads the store as it stands in this transaction, what it wrote itself included. A read that writes fails the
    /// transaction: what is written goes through this, so the tables with a module of their own are written by it alone.
    pub fn read<T, E: From<WriteError>>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let before = self.transaction.total_changes();
        let given = read(self.transaction)?;
        if self.transaction.total_changes() != before {
            return Err(WriteError::WroteInARead.into());
        }
        Ok(given)
    }
}
