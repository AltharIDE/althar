//! `setup/ToolTiles`: the tools agents are given, MCP servers and skills, as tiles: each one a quick card that turns
//! it on or off and opens its sheet. One file per web file; their look is one module, `ToolTiles.module.css`.

use althar_kit::css::Module;

mod tool_parts;
mod tools;

mod add_server_dialog;
mod add_skill_dialog;
mod server_sheet;
mod server_tiles;
mod skill_sheet;
mod skill_tiles;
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

pub use add_server_dialog::{AddServerDialog, split_command};
pub use server_sheet::ServerSheet;
pub use server_tiles::{ServerTiles, server_waits};
pub use starters::server_starters;

pub use add_skill_dialog::AddSkillDialog;
pub use skill_sheet::SkillSheet;
pub use skill_tiles::SkillTiles;
