//! `packages/ui/src/setup`' stories, whose components are `crates/kit-setup`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").
//!
//! Two porters write this area at once, each in its own blocks below (the first half's components, then the second
//! half's), so their branches merge without touching each other's lines.

// (first half: modules begin)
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
fn first_half(_registry: &mut Registry) {
    // (first half: register begin)
    // (first half: register end)
}

/// The rest of `packages/ui/src/setup`.
fn second_half(_registry: &mut Registry) {
    // (second half: register begin)
    // (second half: register end)
}
