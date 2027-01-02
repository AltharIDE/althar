//! What a test holds of the runtime it started. The conformance harness's hold on it (packages/runtime-conformance), over
//! the pipe its app has: the clock and the ids it starts on ([`stand`]), and what it asks once it is up ([`control`]), in the
//! contract's wire form (packages/contracts/src/testing/control.ts), which the TypeScript runtime keeps too
//! (packages/runtime/src/api/testing), and only where `ALTHAR_TEST_CONTROL` is set. And what the app's end-to-end specs
//! set of it, in the environment they start the app with (apps/desktop/e2e/support.ts, `appEnv`), read as the TypeScript
//! reads it (apps/desktop/src/runtime): the agents ([`agents`]), the code hosts and trackers ([`connectors`], [`demo`]),
//! the calls it refuses ([`refusals`]), and the rest ([`specs`]). Compiled only with the feature `testing`, which no build
//! for people has.

pub mod agents;
pub mod connectors;
pub mod control;
pub mod demo;
pub mod refusals;
pub mod specs;
pub mod stand;

/// The variable a runtime under test control is started with: the clock it stands at and its ids' seed, as JSON.
pub const TEST_CONTROL: &str = "ALTHAR_TEST_CONTROL";

/// Whether the environment asks for fakes in place of the person's agents, their services and their computer.
pub fn is_faked(text: &impl Fn(&str) -> Option<String>) -> bool {
    text("ALTHAR_FAKE_AGENTS").as_deref() == Some("1")
}
