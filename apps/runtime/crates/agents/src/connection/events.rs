//! What an agent's updates become inside Althar, which the runtime turns into thread items. An update this version doesn't
//! know is kept as `Other` with its raw payload, never dropped and never fatal (docs/architecture/03).
//!
//! Each is written as JSON as the TypeScript writes it, its fields in the same order.

/// How a tool call stands.
pub use agent_client_protocol_schema::v1::ToolCallStatus;
use agent_client_protocol_schema::v1::ToolKind;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use super::activity::{SubAgentCall, WebCall};
use crate::failures::Classified;
use crate::servers::{AgentCommand, McpCall, SeenSkill, ServerStatus};
use crate::usage::UsageWindow;

/// How far an answer to a permission request reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    /// This action.
    Once,
    /// The rest of the turn.
    Turn,
    /// The session.
    Session,
}

/// What Althar decided of a permission request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decided {
    /// The agent may.
    Allow,
    /// It may not.
    Reject,
}

/// How many tokens a turn used, as the agent counts them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)] // Each is its name.
pub struct TokenUsage {
    pub input_tokens: Number,
    pub output_tokens: Number,
    pub total_tokens: Number,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_tokens: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_read_tokens: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_write_tokens: Option<Number>,
}

/// What an option is set to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum OptionValue {
    /// One of a select option's values.
    Text(String),
    /// On or off.
    Switch(bool),
}

impl OptionValue {
    /// The value of a select option.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Switch(_) => None,
        }
    }

    /// It as words: `true` or `false` of a switch.
    pub fn said(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Switch(on) => on.to_string(),
        }
    }
}

/// How an option is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    /// To one of its values.
    Select,
    /// On or off.
    Boolean,
}

/// A value of an option, with the name the agent gives it and what it says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    /// The value.
    pub value: String,
    /// Its name.
    pub name: String,
    /// What the agent says of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// One of a session's options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigOption {
    /// The agent's name for it.
    pub id: String,
    /// Its name as a person reads it.
    pub name: String,
    /// What it is about (`mode`, `model`, `thought_level`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// How it is set.
    #[serde(rename = "type")]
    pub kind: OptionKind,
    /// What it is set to.
    pub current_value: OptionValue,
    /// Every value a select option allows, flattened out of any groups. Empty for a boolean.
    pub values: Vec<String>,
    /// The same values, each with its name.
    pub choices: Vec<Choice>,
}

/// A file a tool call touches, and the line, when it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolLocation {
    /// Where the file is.
    pub path: String,
    /// The line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// What a message or a tool's result carries beside its words, as the agent sent it. The runtime decides what of it to
/// keep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "_tag", rename_all_fields = "camelCase")]
pub enum Handed {
    /// A picture, its bytes in base64 as ACP carries them, and where it came from, when the agent says.
    #[allow(missing_docs)] // Each is its name.
    Image {
        data: String,
        mime_type: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        uri: Option<String>,
    },
    /// A file or a resource it points at, not its contents.
    #[allow(missing_docs)] // Each is its name.
    Link {
        uri: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<i64>,
    },
    /// A resource's contents: text, or bytes in base64.
    #[allow(missing_docs)] // Each is its name.
    Embedded {
        uri: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        blob: Option<String>,
    },
}

/// What a tool call holds, as its content says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "_tag", rename_all_fields = "camelCase")]
pub enum Held {
    /// Words: a result, or a command's output where the agent has no other way to send it.
    Text {
        /// The words.
        text: String,
    },
    /// A file it changes: its path, and whether it is new, never its text. What it changes is only a digest
    /// (`change_of`), to tell one edit from another.
    Diff {
        /// Where the file is.
        path: String,
        /// It is new.
        created: bool,
        /// The digest of what it changes.
        change: String,
    },
    /// The terminal its command runs in.
    Terminal {
        /// The agent's name for it.
        terminal_id: String,
    },
}

/// What a tool call holds: that, or what it hands back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolContent {
    /// Words, a change or a terminal.
    Held(Held),
    /// What it hands back.
    Handed(Handed),
}

/// How a command ended: its exit code, or the signal that stopped it, where it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerminalExit {
    /// Its exit code.
    pub code: Option<Number>,
    /// The signal.
    pub signal: Option<String>,
}

/// A command's output as it comes, and how it ended: what Claude Code's and Codex's adapters send in a tool call's `_meta`
/// (`terminal_output_delta`, `terminal_exit`) to a client that asks for it, as Althar does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerminalReport {
    /// More of what it printed, after what came before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// It ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<TerminalExit>,
}

/// One of the person's MCP servers, as a notice says it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServerNotice {
    /// Its name.
    pub name: String,
    /// How it stands.
    pub status: ServerStatus,
    /// Which of the person's agents keeps it, as the notice's own format says.
    pub keeper: &'static str,
}

/// How a compaction stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // Each is its name.
pub enum CompactionStatus {
    InProgress,
    Completed,
    Failed,
    Cancelled,
}

/// One step of an agent's plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    /// What it will do.
    pub content: String,
    /// How it stands.
    pub status: String,
}

/// What a session has cost so far.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cost {
    /// How much.
    pub amount: f64,
    /// In which currency.
    pub currency: String,
}

/// How a command left running ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundEnd {
    /// By itself, well.
    Completed,
    /// By itself, not well.
    Failed,
    /// It was stopped.
    Stopped,
}

/// How grave a failure an agent reported is.
pub use crate::failures::Severity;

/// The agent ended its turn as cancelled though Althar asked no stop.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct StoppedItself {
    /// The refusal it stopped on, said for the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// A tool call as it starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// Its id.
    pub tool_call_id: String,
    /// What the agent calls it.
    pub title: String,
    /// What it does.
    pub kind: ToolKind,
    /// How it stands.
    pub status: ToolCallStatus,
    /// What it is asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    /// What came back, where the call arrives already ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    /// What else it says.
    #[serde(flatten)]
    pub says: Says,
    /// The tool of Althar's own server it calls, by its name there, where it is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub althar: Option<String>,
}

/// More of a tool call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallUpdate {
    /// The call.
    pub tool_call_id: String,
    /// How it stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ToolCallStatus>,
    /// What the agent calls it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Some agents, Claude Code's among them, send a call's input only once they have all of it, in an update.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    /// What came back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    /// What else it says.
    #[serde(flatten)]
    pub says: Says,
}

/// What a tool call, and an update of one, say alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Says {
    /// The files it touches, when it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<ToolLocation>>,
    /// What it holds now, whole: each update that has content says all of it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<ToolContent>>,
    /// Its command's output, and how it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalReport>,
    /// The skill it loads, where it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    /// The person's MCP server and tool it calls, where it is a call to one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpCall>,
    /// The person's MCP server it calls, where it is a call to one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// A search on the web, or a page it reads, where it is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web: Option<WebCall>,
    /// The sub-agent it starts, where it starts one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_agent: Option<SubAgentCall>,
    /// The call of the sub-agent that makes it, by its id, where it is a sub-agent's (Claude Code).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

/// What a session says as it runs.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "_tag", rename_all_fields = "camelCase")]
pub enum SessionEvent {
    /// Words of the agent's.
    AgentMessage {
        /// The words.
        text: String,
        /// The message they are of.
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
        /// Whether the message is the agent's answer, ending its turn, or a word on the way between its steps, where it
        /// says.
        #[serde(skip_serializing_if = "Option::is_none")]
        answer: Option<bool>,
    },
    /// Something in a message that isn't words: a picture, or a file it points at.
    AgentContent {
        /// What it is.
        content: Handed,
        /// The message it is of.
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    /// What it thinks.
    AgentThought {
        /// The words.
        text: String,
    },
    /// A tool call starts.
    ToolCall(Box<ToolCall>),
    /// More of a tool call.
    ToolCallUpdate(Box<ToolCallUpdate>),
    /// The skills it could see, as it says, whole each time.
    SkillsSeen {
        /// The skills.
        skills: Vec<SeenSkill>,
    },
    /// The commands it says it has, whole each time, skills and its own alike, for the composer's `/`; and the skills it
    /// could see among them, where it says which are.
    CommandsSeen {
        /// The commands.
        commands: Vec<AgentCommand>,
        /// The skills.
        #[serde(skip_serializing_if = "Option::is_none")]
        skills: Option<Vec<SeenSkill>>,
    },
    /// The agent compacting its context: how it stands, the summary it kept, whole, where it says one, and why it failed.
    /// Its summary may also come in pieces as it is written (`CompactionSummary`).
    Compaction {
        /// The compaction.
        compaction_id: String,
        /// How it stands.
        status: CompactionStatus,
        /// The summary.
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Why it failed.
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// More of the summary a compaction under way keeps, after what came before.
    CompactionSummary {
        /// The compaction.
        compaction_id: String,
        /// The words.
        text: String,
    },
    /// The agent's plan, whole each time.
    Plan {
        /// Its steps.
        entries: Vec<PlanEntry>,
    },
    /// How full its context is.
    ContextUsage {
        /// The tokens in it.
        used: u64,
        /// The most it holds.
        size: u64,
        /// What the session has cost so far.
        #[serde(skip_serializing_if = "Option::is_none")]
        cost: Option<Cost>,
        /// Claude Code's adapter sends the plan's windows with the usage it streams, each it tracks.
        #[serde(skip_serializing_if = "Option::is_none")]
        plan_windows: Option<Vec<UsageWindow>>,
    },
    /// Plan windows with no context figure to go with them: the context is as it was.
    PlanWindows {
        /// The windows.
        windows: Vec<UsageWindow>,
    },
    /// Its options changed.
    OptionsChanged {
        /// Every one, as they are now.
        options: Vec<ConfigOption>,
    },
    /// The mode changed.
    ModeChanged {
        /// What it is now.
        mode_id: String,
        /// Althar didn't ask for it, such as a plan session leaving plan mode.
        by_agent: bool,
    },
    /// Something the agent tells the person.
    Notice {
        /// How grave it is.
        severity: String,
        /// What it is, in a line.
        title: String,
        /// More of it.
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        /// Where the notice is a server's status.
        #[serde(skip_serializing_if = "Option::is_none")]
        server: Option<ServerNotice>,
    },
    /// Althar answered a permission request.
    PermissionAnswered {
        /// The call it was about.
        tool_call_id: String,
        /// What Althar decided.
        decision: Decided,
        /// What was sent to the agent; none when the request was cancelled.
        option_id: Option<String>,
        /// How far it reaches.
        scope: Option<PermissionScope>,
        /// The agent stops the turn on it; the session then resumes the turn itself.
        stops_turn: bool,
    },
    /// A permission request was dropped before Althar decided it: the turn was cancelled, by Althar or the agent.
    PermissionWithdrawn {
        /// The call it was about.
        tool_call_id: String,
    },
    /// The session resumed a turn the agent stopped on a rejection, telling it why.
    Resumed {
        /// What it was told.
        reason: String,
    },
    /// The agent reported a failure in structured form, during a turn or between turns.
    AgentFailure {
        /// How grave it is.
        severity: Severity,
        /// What it is.
        classified: Classified,
        /// The agent lost its worker, rather than a request to the model service failing.
        #[serde(skip_serializing_if = "Option::is_none")]
        connection_lost: Option<bool>,
    },
    /// An update this version doesn't know.
    Other {
        /// What the agent calls it.
        update: String,
        /// The whole of it.
        raw: Value,
    },
    /// A command it left running started.
    BackgroundStarted {
        /// The agent's id for it.
        id: String,
        /// What the agent calls it.
        name: String,
        /// The tool call that started it, whose command it runs.
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        /// The file its output goes to, where the agent says (Claude Code).
        #[serde(skip_serializing_if = "Option::is_none")]
        output_path: Option<String>,
    },
    /// Where a command's output goes, said after it started.
    BackgroundOutput {
        /// The agent's id for it.
        id: String,
        /// The file.
        output_path: String,
    },
    /// A command left running ended.
    BackgroundEnded {
        /// The agent's id for it.
        id: String,
        /// How.
        end: BackgroundEnd,
    },
    /// The turn is over.
    TurnEnded {
        /// Why it stopped, as ACP says it.
        stop_reason: String,
        /// What it used.
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<TokenUsage>,
        /// The failure the agent reported in structured form, even if the turn itself ended normally, as Claude does when
        /// its account runs out.
        #[serde(skip_serializing_if = "Option::is_none")]
        failure: Option<Classified>,
        /// The agent ended its turn as cancelled though Althar asked no stop, as Codex does on a refusal it was given its
        /// `cancel` for: never the person's interruption.
        #[serde(skip_serializing_if = "Option::is_none")]
        stopped_itself: Option<StoppedItself>,
    },
}
