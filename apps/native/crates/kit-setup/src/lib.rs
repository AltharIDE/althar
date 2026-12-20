//! The kit's setup area, `packages/ui/src/setup`: settings, projects, tools and setup. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.
//!
//! Two porters write this crate at once, each in its own block below (the first half's components, then the second
//! half's), so their branches merge without touching each other's lines.

// The first half: Computers, ToolTiles, Preferences, ProjectSetup, Accounts, ControlCenter, ConnectCard, Phones,
// Relay, AgentCatalog, Runnables, OtherTools.
// (first half: begin)
#[cfg(feature = "wip-accounts")]
pub mod accounts;
#[cfg(feature = "wip-agent-catalog")]
pub mod agent_catalog;
#[cfg(feature = "wip-computers")]
pub mod computers;
#[cfg(feature = "wip-connect-card")]
pub mod connect_card;
#[cfg(feature = "wip-control-center")]
pub mod control_center;
#[cfg(feature = "wip-other-tools")]
pub mod other_tools;
#[cfg(feature = "wip-phones")]
pub mod phones;
#[cfg(feature = "wip-preferences")]
pub mod preferences;
#[cfg(feature = "wip-project-setup")]
pub mod project_setup;
#[cfg(feature = "wip-relay")]
pub mod relay;
#[cfg(feature = "wip-runnables")]
pub mod runnables;
#[cfg(feature = "wip-tool-tiles")]
pub mod tool_tiles;
// (first half: end)

// The second half: the rest of `packages/ui/src/setup`.
// (second half: begin)
// (second half: end)
