//! The conformance harness's hold on the runtime it started (packages/runtime-conformance), over the pipe its app has:
//! the clock and the ids it starts on ([`stand`]), and what it asks once it is up ([`control`]). The wire form is the
//! contract's (packages/contracts/src/testing/control.ts), which the TypeScript runtime keeps too
//! (packages/runtime/src/api/testing). Compiled only with the feature `testing`, which no build for people has, and
//! started only where `ALTHAR_TEST_CONTROL` is set.

pub mod agents;
pub mod connectors;
pub mod control;
pub mod stand;

/// The variable a runtime under test control is started with: the clock it stands at and its ids' seed, as JSON.
pub const TEST_CONTROL: &str = "ALTHAR_TEST_CONTROL";
