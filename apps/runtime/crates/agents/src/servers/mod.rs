//! The person's MCP servers and skills as an agent says them (`provider-adapters/src/servers`): which server a call goes
//! to, how one stands, and which skills and commands it has.
//!
//! What finds and keeps them on this computer (`agentServers.ts`, `serverKeepers.ts`, `serverLists.ts`, `setupNames.ts`,
//! and the folders `skills.ts` reads) is still the TypeScript's.

mod calls;
mod skills;
mod status;

pub use calls::{
    McpCall, althar_tool_of, any_mcp_call_of, mcp_arguments_of, mcp_call_in_input, mcp_call_of,
};
pub(crate) use skills::air_of;
pub use skills::{AgentCommand, SeenSkill, commands_among, skill_loaded_by, skills_among};
pub use status::{ServerStatus, server_of_call, server_status_of};
