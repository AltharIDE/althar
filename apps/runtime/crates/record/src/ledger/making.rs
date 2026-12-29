//! What every row is made with: the time, ids, and what becomes of a move a lifecycle forbids. One a runtime, shared by
//! the writer's transactions and the harness, which moves the clock and seeds the ids.

use std::sync::{Arc, Mutex, MutexGuard};

use althar_domain::{IdGenerator, Kind, MovePolicy, OsRandom, Random, Timestamp, kinds};

use crate::ledger::WriteError;

/// Reads the runtime's clock: milliseconds since the epoch.
pub type Now = Arc<dyn Fn() -> i64 + Send + Sync>;

type AnyRandom = Box<dyn Random + Send>;

/// The clock, the ids and the moves' policy a runtime makes its rows with.
#[derive(Clone)]
pub struct Making {
    now: Now,
    ids: Arc<Mutex<IdGenerator<AnyRandom>>>,
    moves: MovePolicy,
}

impl Making {
    /// Times from `now`, ids from the platform's randomness.
    pub fn new(now: Now, moves: MovePolicy) -> Self {
        Self::random_by(now, moves, OsRandom)
    }

    /// Times from `now`, ids random only by `random`, as a test's are.
    pub fn random_by(now: Now, moves: MovePolicy, random: impl Random + Send + 'static) -> Self {
        Self {
            now,
            ids: Arc::new(Mutex::new(IdGenerator::new(Box::new(random)))),
            moves,
        }
    }

    fn ids(&self) -> MutexGuard<'_, IdGenerator<AnyRandom>> {
        self.ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The time in milliseconds since the epoch.
    pub fn millis(&self) -> i64 {
        (self.now)()
    }

    /// The time as a column has it.
    pub fn timestamp(&self) -> Result<String, WriteError> {
        Ok(Timestamp::from_millis(self.millis())?.to_string())
    }

    /// A new id, after every one made before it.
    pub fn id<K: Kind>(&self) -> Result<String, WriteError> {
        Ok(self.ids().new_id::<K>(self.millis())?.to_string())
    }

    /// A new id of a row whose table has no kind of id of its own, as `fpull_…`.
    pub fn id_as(&self, prefix: &str) -> Result<String, WriteError> {
        let made = self.id::<kinds::Observation>()?;
        let unique = made.rsplit('_').next().unwrap_or_default();
        Ok(format!("{prefix}_{unique}"))
    }

    /// What becomes of a move a lifecycle forbids.
    pub fn moves(&self) -> &MovePolicy {
        &self.moves
    }
}
