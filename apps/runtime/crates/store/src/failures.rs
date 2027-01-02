//! What failed that Althar didn't expect (`Failures`, packages/runtime/src/store/instance/failures.ts; ADR-047), said to the
//! app beside its line in the log: it sends each as a crash report while the person allows it, masked there. What the person
//! caused or can put right is theirs to see, and never comes here. What a loop keeps to one part of a round comes by its line in
//! the log, which names its `place` (crates/runtime/src/log.rs).

use std::borrow::Cow;

use althar_kit::background::Queue;

/// How many are kept for a listener that is behind: the newest, as a storm's first ones say enough.
const KEPT: usize = 64;

/// One that was kept to what it belonged to, and carried on past.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Althar's own name for the place it failed: never anything the person wrote or named.
    pub place: Cow<'static, str>,
    /// Whose it was, by its agent's id.
    pub agent: Option<String>,
    /// What kind of error it is.
    pub name: Cow<'static, str>,
    /// What it says: never what an agent wrote.
    pub message: String,
}

/// One launch's failures, from where they happen to its host. Cloning it shares it.
#[derive(Clone, Debug)]
pub struct Failures(Queue<Failure>);

impl Default for Failures {
    fn default() -> Self {
        Self(Queue::sliding(KEPT))
    }
}

impl Failures {
    /// Says one to the host, where one listens.
    pub fn report(&self, failure: Failure) {
        self.0.offer(failure);
    }

    /// Those not told yet, for the one host that tells them.
    pub fn told(&self) -> &Queue<Failure> {
        &self.0
    }
}
