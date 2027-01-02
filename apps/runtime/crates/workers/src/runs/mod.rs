//! The agents' runs the workspace gives its workers (packages/worker-protocol/src/agentRuns): a task's folder there, what works in
//! it, its files and its changes, the tools its agents call here, and what its commands serve.

pub mod brought;
pub mod checkout;
pub mod commands;
pub mod files;
pub(crate) mod outbox;
pub mod pool;
pub(crate) mod previews;
pub mod process;
pub(crate) mod receive;
pub mod received;
pub mod said;
pub mod settled;
pub mod starts;
pub mod state;
pub(crate) mod tools;
pub mod updates;

#[cfg(test)]
mod tests;
