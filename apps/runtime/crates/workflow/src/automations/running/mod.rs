//! An automation's runs, started as their times come or as the person says, and seen to their end (packages/runtime/src/
//! workflow/tasks/automations.ts). A run is kept first, once for its slot, then a task is made from its prompt, whose plan
//! starts as any does; `clock` looks for what came, and `watching` for what ended.

mod asking;
mod clock;
mod hearing;
mod limits;
mod occurrences;
mod reviewing;
mod seen;
mod starting;
mod watching;

use std::sync::Arc;

use althar_kit::background::{Background, Queue, Scope, contained};
use althar_kit::time::Zone;
use althar_record::Ledger;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::connections::Connections;
use althar_rt_place::projects::tasks::Tasks;
use althar_rt_read::automations::Automation;
use althar_rt_store::live::Live;
use althar_rt_store::{ActError, Instance, Lane, Reads};

use self::occurrences::Went;
use super::{is_approved, refused};
use crate::changes::{Changes, Says};
use crate::course::Course;
use crate::plans::Plans;
use crate::reviews::of_others::Reviews;
use crate::runs::Runs;

pub(super) use occurrences::misses_what_came;
pub use starting::{brief_of, title_of};

/// What automations run with.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub tasks: Arc<Tasks>,
    pub plans: Plans,
    /// Which stops the task of a run that worked too long.
    pub course: Arc<Course>,
    pub changes: Changes,
    /// Which goes on without the review of a run that worked too long.
    pub runs: Runs,
    /// Which starts the reviews one ends in.
    pub reviews: Reviews,
    /// The runtime's words for why a review couldn't start.
    pub says: Says,
    /// Where one on an event looks for what happened.
    pub connections: Connections,
    /// Whether its agents can work now.
    pub limits: Limits,
    pub live: Live,
    pub background: Background,
}

/// The automations' runs. Cloning it shares them.
#[derive(Clone)]
pub struct Automations(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    tasks: Arc<Tasks>,
    plans: Plans,
    course: Arc<Course>,
    changes: Changes,
    runs: Runs,
    reviews: Reviews,
    says: Says,
    connections: Connections,
    limits: Limits,
    live: Live,
    background: Background,
    /// Told as an automation is made or moved, so the clock looks again.
    wake: Queue<()>,
    /// One run starts at a time, so that two never take the last there is room for.
    admitting: tokio::sync::Mutex<()>,
}

impl Automations {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            tasks: parts.tasks,
            plans: parts.plans,
            course: parts.course,
            changes: parts.changes,
            runs: parts.runs,
            reviews: parts.reviews,
            says: parts.says,
            connections: parts.connections,
            limits: parts.limits,
            live: parts.live,
            background: parts.background,
            wake: Queue::sliding(1),
            admitting: tokio::sync::Mutex::new(()),
        }))
    }

    /// Looks for what came, and what ended, until `scope` closes; first at what an earlier launch left starting.
    pub fn begin(&self, scope: &Scope) {
        clock::begin(self.0.clone(), scope);
    }

    /// One was made or moved, or all were let go on: when each runs next may have changed.
    pub fn changed(&self) {
        self.0.wake.offer(());
    }

    /// The person's press: runs one once now, with every limit a run has, on or not yet, as they saw it at `seen` or on the
    /// card that asked.
    pub async fn run_now(
        &self,
        automation_id: &str,
        item_id: Option<&str>,
        seen: Option<i64>,
    ) -> Result<(), ActError> {
        self.0.run_now(automation_id, item_id, seen).await
    }

    /// The same where what asks shows only its name, as a question of Althar's: only as the person said yes to it.
    pub async fn run_as_approved(&self, automation_id: &str) -> Result<(), ActError> {
        let id = automation_id.to_owned();
        let read = move |connection: &Connection| {
            let row = Automation::load(connection, &id)?;
            let approved = is_approved(connection, &row.id, row.revision)?;
            Ok((row, approved))
        };
        let (row, approved) = self.0.reads.run(Lane::Interactive, read).await?;
        if !approved {
            return Err(refused(format!(
                "“{}” changed since you last said yes to it. Look at it in Automations before you run it.",
                row.name
            )));
        }
        self.run_now(automation_id, None, Some(row.revision)).await
    }
}

impl Inner {
    fn now(&self) -> i64 {
        self.background.clock().now_millis()
    }

    /// Where the computer is, whose times an automation keeps, wherever it was made.
    fn zone(&self) -> Zone {
        Zone::local()
    }

    /// Ends a run: how it went, and why, in a sentence.
    async fn end(&self, id: &str, went: Went, why: Option<&str>) -> Result<(), ActError> {
        let (id, why) = (id.to_owned(), why.map(str::to_owned));
        let system = self.instance.system_id.clone();
        let ended = self.ledger.write(None, move |writing| {
            occurrences::end(writing, &id, (went, why.as_deref()), &system)
        });
        ended.await?;
        self.wake.offer(());
        Ok(())
    }

    /// One automation's part of a round, or one run's: whatever it meets, the others go on.
    async fn went<T>(
        &self,
        part: &'static str,
        work: impl Future<Output = Result<T, ActError>>,
    ) -> Option<T> {
        match contained(work).await? {
            Ok(done) => Some(done),
            Err(error) => {
                tracing::warn!(place = part, error = %error, "An automation's part failed");
                None
            }
        }
    }
}
