//! The tools whose conversations Althar brings in (packages/runtime/src/store/tools/broughtTools.ts), each as it runs and
//! keeps them, so the parts that read one ask it rather than its name.

/// How a conversation of a tool is told open in another process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenBy {
    /// By its records of the processes that have one open.
    Records,
    /// By the lock a process holds on it.
    Lock,
}

/// A tool whose conversations Althar brings in.
#[derive(Debug, PartialEq, Eq)]
pub struct BroughtTool {
    /// Its name, as an item or a key keeps it.
    pub tool: &'static str,
    /// The agent of Althar's whose words a conversation of it carries, as a brief names who said them.
    pub agent_id: &'static str,
    /// The names its program goes by, as a process runs it.
    pub programs: &'static [&'static str],
    /// Where its script sits in a package.
    pub script: &'static str,
    pub open: OpenBy,
}

pub const BROUGHT_TOOLS: [BroughtTool; 2] = [
    BroughtTool {
        tool: "claude_code",
        agent_id: "claude-code",
        programs: &["claude"],
        script: "/@anthropic-ai/claude-code/",
        open: OpenBy::Records,
    },
    BroughtTool {
        tool: "codex",
        agent_id: "codex",
        programs: &["codex"],
        script: "/@openai/codex/",
        open: OpenBy::Lock,
    },
];

/// The tool a conversation brought in names; none for any other.
pub fn brought_tool(tool: &str) -> Option<&'static BroughtTool> {
    BROUGHT_TOOLS.iter().find(|one| one.tool == tool)
}
