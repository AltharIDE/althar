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
#[cfg(feature = "wip-frame")]
pub mod about_althar;
#[cfg(feature = "wip-agents")]
pub mod agent_install;
#[cfg(feature = "wip-agents")]
pub mod agent_tabs;
#[cfg(feature = "wip-agents")]
pub mod agents_away;
#[cfg(feature = "wip-frame")]
pub mod app_version;
#[cfg(feature = "wip-project")]
pub mod charter;
#[cfg(feature = "wip-walk")]
pub mod co_author;
#[cfg(feature = "wip-connect")]
pub mod connections;
#[cfg(feature = "wip-project")]
pub mod conventions;
#[cfg(feature = "wip-walk")]
pub mod edge_mini;
#[cfg(feature = "wip-project")]
pub mod empty_state;
#[cfg(feature = "wip-connect")]
pub mod first_connections;
#[cfg(feature = "wip-frame")]
pub mod instructions;
#[cfg(feature = "wip-agents")]
pub mod model_switches;
#[cfg(feature = "wip-agents")]
pub mod new_project_defaults;
#[cfg(feature = "wip-agents")]
pub mod own_setup;
#[cfg(feature = "wip-previews")]
pub mod plans_and_reviews;
#[cfg(feature = "wip-project")]
pub mod project_notes;
#[cfg(feature = "wip-project")]
pub mod project_pulse;
#[cfg(feature = "wip-repos")]
pub mod repository_clone;
#[cfg(feature = "wip-repos")]
pub mod repository_files;
#[cfg(feature = "wip-repos")]
pub mod repository_map;
#[cfg(feature = "wip-repos")]
pub mod repository_pick;
#[cfg(feature = "wip-previews")]
pub mod review_seal;
#[cfg(feature = "wip-agents")]
pub mod runtimes;
#[cfg(feature = "wip-frame")]
pub mod setting_parts;
#[cfg(feature = "wip-frame")]
pub mod settings_layout;
#[cfg(feature = "wip-frame")]
pub mod settings_nav;
#[cfg(feature = "wip-walk")]
pub mod setup_timeline;
#[cfg(feature = "wip-walk")]
pub mod setup_walk;
#[cfg(feature = "wip-connect")]
pub mod skills;
#[cfg(feature = "wip-frame")]
pub mod storage;
#[cfg(feature = "wip-repos")]
pub mod task_folder_place;
#[cfg(feature = "wip-repos")]
pub mod task_folders;
#[cfg(feature = "wip-previews")]
pub mod task_previews;
#[cfg(feature = "wip-previews")]
pub mod tracker_binding;
#[cfg(feature = "wip-connect")]
pub mod upstream_offer;
// (second half: end)
