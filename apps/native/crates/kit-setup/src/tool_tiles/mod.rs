//! `setup/ToolTiles`: the tools agents are given, MCP servers and skills, as tiles: each one a quick card that turns
//! it on or off and opens its sheet. One file per web file; their look is one module, `ToolTiles.module.css`.

use althar_kit::css::Module;

mod tool_parts;
mod tools;

#[cfg(feature = "wip-setup-b")]
mod add_server_dialog;
#[cfg(feature = "wip-setup-a")]
mod add_skill_dialog;
#[cfg(feature = "wip-setup-b")]
mod server_sheet;
#[cfg(feature = "wip-setup-b")]
mod server_tiles;
#[cfg(feature = "wip-setup-a")]
mod skill_sheet;
#[cfg(feature = "wip-setup-a")]
mod skill_tiles;
#[cfg(feature = "wip-setup-b")]
mod starters;

pub use tool_parts::{
    AddTile, ProjectPicks, RemoveAction, RoleSwitches, SheetFact, StarterTile, TileGrid, TileLine,
    TileTone, TilesFailed, TilesKind, TilesLoading, ToolGroup, ToolPlace, ToolTile, ToolsEmpty,
    project_name, reach_of, under,
};
pub use tools::{
    Failed, NewServerView, Reach, ServerStarter, ServerTileModel, SkillTileModel, StarterWay,
    SyncKind, TOOL_ROLES, ToolAgentView, ToolFileState, ToolFileView, ToolHereState,
    ToolProjectView, ToolRoleId, ToolSignInState, ToolSyncChange, ToolSyncModel, ToolSyncTarget,
};

/// `ToolTiles.module.css`, which every file of this folder reads.
pub(crate) static STYLES: Module = Module::new("setup/ToolTiles/ToolTiles.module.css");

#[cfg(feature = "wip-setup-b")]
pub use add_server_dialog::{AddServerDialog, split_command};
#[cfg(feature = "wip-setup-b")]
pub use server_sheet::ServerSheet;
#[cfg(feature = "wip-setup-b")]
pub use server_tiles::{ServerTiles, server_waits};
#[cfg(feature = "wip-setup-b")]
pub use starters::server_starters;

#[cfg(feature = "wip-setup-a")]
pub use add_skill_dialog::AddSkillDialog;
#[cfg(feature = "wip-setup-a")]
pub use skill_sheet::SkillSheet;
#[cfg(feature = "wip-setup-a")]
pub use skill_tiles::SkillTiles;
