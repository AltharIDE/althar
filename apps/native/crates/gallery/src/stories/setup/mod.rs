//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").
//!
//! Two porters write this area at once, each in its own blocks below (the first half's components, then the second
//! half's), so their branches merge without touching each other's lines.

// (first half: modules begin)
#[cfg(feature = "setup-accounts")]
pub mod accounts;
#[cfg(feature = "setup-agent-catalog")]
pub mod agent_catalog;
#[cfg(feature = "setup-computers")]
pub mod computers;
#[cfg(feature = "setup-connect-card")]
pub mod connect_card;
#[cfg(feature = "setup-control-center")]
pub mod control_center;
#[cfg(feature = "setup-other-tools")]
pub mod other_tools;
#[cfg(feature = "setup-phones")]
pub mod phones;
#[cfg(feature = "setup-preferences")]
pub mod preferences;
#[cfg(feature = "setup-project-setup")]
pub mod project_setup;
#[cfg(feature = "setup-relay")]
pub mod relay;
#[cfg(feature = "setup-runnables")]
pub mod runnables;
#[cfg(feature = "setup-tool-tiles")]
pub mod tool_tiles;
// (first half: modules end)

// (second half: modules begin)
// (second half: modules end)

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    first_half(registry);
    second_half(registry);
}

/// Computers, ToolTiles, Preferences, ProjectSetup, Accounts, ControlCenter, ConnectCard, Phones, Relay,
/// AgentCatalog, Runnables, OtherTools.
#[allow(unused_variables)]
fn first_half(registry: &mut Registry) {
    // (first half: register begin)
    #[cfg(feature = "setup-accounts")]
    accounts::register(registry);
    #[cfg(feature = "setup-agent-catalog")]
    agent_catalog::register(registry);
    #[cfg(feature = "setup-computers")]
    computers::register(registry);
    #[cfg(feature = "setup-connect-card")]
    connect_card::register(registry);
    #[cfg(feature = "setup-control-center")]
    control_center::register(registry);
    #[cfg(feature = "setup-other-tools")]
    other_tools::register(registry);
    #[cfg(feature = "setup-phones")]
    phones::register(registry);
    #[cfg(feature = "setup-preferences")]
    preferences::register(registry);
    #[cfg(feature = "setup-project-setup")]
    project_setup::register(registry);
    #[cfg(feature = "setup-relay")]
    relay::register(registry);
    #[cfg(feature = "setup-runnables")]
    runnables::register(registry);
    #[cfg(feature = "setup-tool-tiles")]
    tool_tiles::register(registry);
    // (first half: register end)
}

/// The rest of `packages/ui/src/setup`.
fn second_half(_registry: &mut Registry) {
    // (second half: register begin)
    // (second half: register end)
}
