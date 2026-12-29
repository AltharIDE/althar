//! The person's MCP servers and skills (`provider-adapters/src/servers`): as an agent says them, which server a call goes
//! to, how one stands and which skills and commands it has; and as the agents keep them on this computer, read, written
//! and shown each agent's own way.

mod calls;
mod files;
mod found_skills;
mod in_place;
pub mod keepers;
mod setup_names;
mod skills;
mod spec;
mod status;

pub use calls::{
    McpCall, althar_tool_of, any_mcp_call_of, mcp_arguments_of, mcp_call_in_input, mcp_call_of,
};
pub use files::{
    AgentServers, ServerFile, agent_servers, claude_servers_in, codex_servers_in,
    opencode_servers_in, parse_jsonc, repository_servers, server_file,
};
pub use found_skills::{skills_found_in, skills_in};
pub use in_place::{NotWritten, edit_in_place, put_back_in_place};
pub use setup_names::{CLAUDE_NAMES, ClaudeNames, toml_problem};
pub(crate) use skills::air_of;
pub use skills::{AgentCommand, SeenSkill, commands_among, skill_loaded_by, skills_among};
pub use spec::{
    ServerSpec, ServerTransport, SyncedAgent, as_written, is_reference, reference_of, same_server,
};
pub use status::{ServerStatus, server_of_call, server_status_of};
