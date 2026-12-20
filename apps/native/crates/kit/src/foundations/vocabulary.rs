// Made by `bun crates/kit/scripts/foundations.ts` from packages/ui: never edited by hand.

//! The domain's vocabularies (`foundations/vocabulary.ts`): the fixed sets of kinds and states that data arrives in
//! and components branch on. Each is read from and written to data as the web's string enum is (`serde`), and is
//! matched exhaustively, so adding a member is a compile error wherever it is not yet handled.

#![allow(clippy::upper_case_acronyms)]

/// Where something the agent listens to lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum SourceKind {
    #[serde(rename = "github")]
    GitHub,
    #[serde(rename = "gitlab")]
    GitLab,
    #[serde(rename = "bitbucket")]
    Bitbucket,
    #[serde(rename = "linear")]
    Linear,
    #[serde(rename = "jira")]
    Jira,
    #[serde(rename = "confluence")]
    Confluence,
    #[serde(rename = "trello")]
    Trello,
    #[serde(rename = "clickup")]
    ClickUp,
    #[serde(rename = "opsgenie")]
    Opsgenie,
    #[serde(rename = "statuspage")]
    Statuspage,
    #[serde(rename = "loom")]
    Loom,
    /// Checks on a change, from whatever runs them.
    #[serde(rename = "ci")]
    Ci,
}

impl SourceKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [SourceKind; 12] = [
        SourceKind::GitHub,
        SourceKind::GitLab,
        SourceKind::Bitbucket,
        SourceKind::Linear,
        SourceKind::Jira,
        SourceKind::Confluence,
        SourceKind::Trello,
        SourceKind::ClickUp,
        SourceKind::Opsgenie,
        SourceKind::Statuspage,
        SourceKind::Loom,
        SourceKind::Ci,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::GitHub => "github",
            SourceKind::GitLab => "gitlab",
            SourceKind::Bitbucket => "bitbucket",
            SourceKind::Linear => "linear",
            SourceKind::Jira => "jira",
            SourceKind::Confluence => "confluence",
            SourceKind::Trello => "trello",
            SourceKind::ClickUp => "clickup",
            SourceKind::Opsgenie => "opsgenie",
            SourceKind::Statuspage => "statuspage",
            SourceKind::Loom => "loom",
            SourceKind::Ci => "ci",
        }
    }
}

/// A line of a diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum DiffLineKind {
    /// The `@@` line that starts a run of changes.
    #[serde(rename = "hunk")]
    Hunk,
    /// Unchanged, shown around the change.
    #[serde(rename = "context")]
    Context,
    #[serde(rename = "added")]
    Added,
    #[serde(rename = "removed")]
    Removed,
}

impl DiffLineKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [DiffLineKind; 4] = [
        DiffLineKind::Hunk,
        DiffLineKind::Context,
        DiffLineKind::Added,
        DiffLineKind::Removed,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            DiffLineKind::Hunk => "hunk",
            DiffLineKind::Context => "context",
            DiffLineKind::Added => "added",
            DiffLineKind::Removed => "removed",
        }
    }
}

/// Who made a model; decides its mark. A model from a lab not listed here shows no mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Lab {
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "openai")]
    OpenAI,
    #[serde(rename = "google")]
    Google,
    #[serde(rename = "meta")]
    Meta,
    #[serde(rename = "mistral")]
    Mistral,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(rename = "xai")]
    XAI,
    #[serde(rename = "alibaba")]
    Alibaba,
    #[serde(rename = "moonshot")]
    Moonshot,
    #[serde(rename = "zai")]
    Zai,
    #[serde(rename = "minimax")]
    MiniMax,
    #[serde(rename = "cohere")]
    Cohere,
    #[serde(rename = "microsoft")]
    Microsoft,
    #[serde(rename = "amazon")]
    Amazon,
    #[serde(rename = "nvidia")]
    Nvidia,
    #[serde(rename = "ibm")]
    IBM,
    #[serde(rename = "perplexity")]
    Perplexity,
    #[serde(rename = "ai21")]
    AI21,
    #[serde(rename = "baidu")]
    Baidu,
    #[serde(rename = "bytedance")]
    ByteDance,
    #[serde(rename = "tencent")]
    Tencent,
    #[serde(rename = "stepfun")]
    StepFun,
    #[serde(rename = "huggingface")]
    HuggingFace,
    #[serde(rename = "ai2")]
    Ai2,
    #[serde(rename = "liquid")]
    Liquid,
    #[serde(rename = "reka")]
    Reka,
    #[serde(rename = "nousresearch")]
    NousResearch,
    #[serde(rename = "inflection")]
    Inflection,
}

impl Lab {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Lab; 28] = [
        Lab::Anthropic,
        Lab::OpenAI,
        Lab::Google,
        Lab::Meta,
        Lab::Mistral,
        Lab::DeepSeek,
        Lab::XAI,
        Lab::Alibaba,
        Lab::Moonshot,
        Lab::Zai,
        Lab::MiniMax,
        Lab::Cohere,
        Lab::Microsoft,
        Lab::Amazon,
        Lab::Nvidia,
        Lab::IBM,
        Lab::Perplexity,
        Lab::AI21,
        Lab::Baidu,
        Lab::ByteDance,
        Lab::Tencent,
        Lab::StepFun,
        Lab::HuggingFace,
        Lab::Ai2,
        Lab::Liquid,
        Lab::Reka,
        Lab::NousResearch,
        Lab::Inflection,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Lab::Anthropic => "anthropic",
            Lab::OpenAI => "openai",
            Lab::Google => "google",
            Lab::Meta => "meta",
            Lab::Mistral => "mistral",
            Lab::DeepSeek => "deepseek",
            Lab::XAI => "xai",
            Lab::Alibaba => "alibaba",
            Lab::Moonshot => "moonshot",
            Lab::Zai => "zai",
            Lab::MiniMax => "minimax",
            Lab::Cohere => "cohere",
            Lab::Microsoft => "microsoft",
            Lab::Amazon => "amazon",
            Lab::Nvidia => "nvidia",
            Lab::IBM => "ibm",
            Lab::Perplexity => "perplexity",
            Lab::AI21 => "ai21",
            Lab::Baidu => "baidu",
            Lab::ByteDance => "bytedance",
            Lab::Tencent => "tencent",
            Lab::StepFun => "stepfun",
            Lab::HuggingFace => "huggingface",
            Lab::Ai2 => "ai2",
            Lab::Liquid => "liquid",
            Lab::Reka => "reka",
            Lab::NousResearch => "nousresearch",
            Lab::Inflection => "inflection",
        }
    }
}

/// What a tool call did. ACP's kinds, one for one (its execute is Run), and
/// finer kinds a consumer may pick from the tool's name where ACP has only one:
/// List and Create are reads and edits, Mcp, Agent, PullRequest, Comment and
/// Push are calls out. Anything else is Other, never a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ToolKind {
    #[serde(rename = "read")]
    Read,
    #[serde(rename = "list")]
    List,
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "edit")]
    Edit,
    #[serde(rename = "create")]
    Create,
    #[serde(rename = "delete")]
    Delete,
    #[serde(rename = "move")]
    Move,
    #[serde(rename = "run")]
    Run,
    #[serde(rename = "think")]
    Think,
    #[serde(rename = "fetch")]
    Fetch,
    #[serde(rename = "mcp")]
    Mcp,
    #[serde(rename = "agent")]
    Agent,
    #[serde(rename = "pr")]
    PullRequest,
    #[serde(rename = "comment")]
    Comment,
    #[serde(rename = "push")]
    Push,
    #[serde(rename = "skill")]
    Skill,
    #[serde(rename = "other")]
    Other,
}

impl ToolKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ToolKind; 17] = [
        ToolKind::Read,
        ToolKind::List,
        ToolKind::Search,
        ToolKind::Edit,
        ToolKind::Create,
        ToolKind::Delete,
        ToolKind::Move,
        ToolKind::Run,
        ToolKind::Think,
        ToolKind::Fetch,
        ToolKind::Mcp,
        ToolKind::Agent,
        ToolKind::PullRequest,
        ToolKind::Comment,
        ToolKind::Push,
        ToolKind::Skill,
        ToolKind::Other,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolKind::Read => "read",
            ToolKind::List => "list",
            ToolKind::Search => "search",
            ToolKind::Edit => "edit",
            ToolKind::Create => "create",
            ToolKind::Delete => "delete",
            ToolKind::Move => "move",
            ToolKind::Run => "run",
            ToolKind::Think => "think",
            ToolKind::Fetch => "fetch",
            ToolKind::Mcp => "mcp",
            ToolKind::Agent => "agent",
            ToolKind::PullRequest => "pr",
            ToolKind::Comment => "comment",
            ToolKind::Push => "push",
            ToolKind::Skill => "skill",
            ToolKind::Other => "other",
        }
    }
}

/// A tool call's progress. ACP's pending and in progress are both Running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ToolState {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "done")]
    Done,
    /// It ran and did not succeed. The only state drawn in red.
    #[serde(rename = "failed")]
    Failed,
    /// It never ran: you, a rule or the lead said no.
    #[serde(rename = "declined")]
    Declined,
    /// It was stopped part way, with the turn.
    #[serde(rename = "cancelled")]
    Cancelled,
}

impl ToolState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ToolState; 5] = [
        ToolState::Running,
        ToolState::Done,
        ToolState::Failed,
        ToolState::Declined,
        ToolState::Cancelled,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolState::Running => "running",
            ToolState::Done => "done",
            ToolState::Failed => "failed",
            ToolState::Declined => "declined",
            ToolState::Cancelled => "cancelled",
        }
    }
}

/// What you told a task that couldn't finish to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum StuckAnswer {
    /// Told the lead what to do instead.
    #[serde(rename = "told")]
    Told,
    /// Handed the step to another agent.
    #[serde(rename = "retried")]
    Retried,
    /// Ran the step again as it was: one Althar does itself, such as opening the pull request.
    #[serde(rename = "again")]
    Again,
    #[serde(rename = "abandoned")]
    Abandoned,
}

impl StuckAnswer {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [StuckAnswer; 4] = [
        StuckAnswer::Told,
        StuckAnswer::Retried,
        StuckAnswer::Again,
        StuckAnswer::Abandoned,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            StuckAnswer::Told => "told",
            StuckAnswer::Retried => "retried",
            StuckAnswer::Again => "again",
            StuckAnswer::Abandoned => "abandoned",
        }
    }
}

/// What you told work a usage limit paused to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum LimitAnswer {
    /// Moved it to another model now.
    #[serde(rename = "moved")]
    Moved,
    /// Kept its place until the reset.
    #[serde(rename = "waiting")]
    Waiting,
    /// Tried the same agent again, as one that didn't say when it resets may be back.
    #[serde(rename = "again")]
    Again,
    /// Went on without the step: a review, skipped.
    #[serde(rename = "skipped")]
    Skipped,
}

impl LimitAnswer {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [LimitAnswer; 4] = [
        LimitAnswer::Moved,
        LimitAnswer::Waiting,
        LimitAnswer::Again,
        LimitAnswer::Skipped,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            LimitAnswer::Moved => "moved",
            LimitAnswer::Waiting => "waiting",
            LimitAnswer::Again => "again",
            LimitAnswer::Skipped => "skipped",
        }
    }
}

/// A step of a task's graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum StepState {
    #[serde(rename = "started")]
    Started,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "stopped")]
    Stopped,
}

impl StepState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [StepState; 4] = [
        StepState::Started,
        StepState::Running,
        StepState::Done,
        StepState::Stopped,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            StepState::Started => "started",
            StepState::Running => "running",
            StepState::Done => "done",
            StepState::Stopped => "stopped",
        }
    }
}

/// How much a review finding matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Severity {
    #[serde(rename = "high")]
    High,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "low")]
    Low,
}

impl Severity {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Severity; 3] = [
        Severity::High,
        Severity::Medium,
        Severity::Low,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }
}

/// What a review step concluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Verdict {
    #[serde(rename = "pass")]
    Pass,
    #[serde(rename = "changes")]
    Changes,
    #[serde(rename = "blocked")]
    Blocked,
}

impl Verdict {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Verdict; 3] = [
        Verdict::Pass,
        Verdict::Changes,
        Verdict::Blocked,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Changes => "changes",
            Verdict::Blocked => "blocked",
        }
    }
}

/// What a piece of evidence is: what a lead shows to say its change does what it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum EvidenceKind {
    #[serde(rename = "screenshot")]
    Screenshot,
    #[serde(rename = "recording")]
    Recording,
    #[serde(rename = "command")]
    Command,
    #[serde(rename = "test_run")]
    TestRun,
    #[serde(rename = "response")]
    Response,
    #[serde(rename = "log")]
    Log,
    #[serde(rename = "note")]
    Note,
}

impl EvidenceKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [EvidenceKind; 7] = [
        EvidenceKind::Screenshot,
        EvidenceKind::Recording,
        EvidenceKind::Command,
        EvidenceKind::TestRun,
        EvidenceKind::Response,
        EvidenceKind::Log,
        EvidenceKind::Note,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::Screenshot => "screenshot",
            EvidenceKind::Recording => "recording",
            EvidenceKind::Command => "command",
            EvidenceKind::TestRun => "test_run",
            EvidenceKind::Response => "response",
            EvidenceKind::Log => "log",
            EvidenceKind::Note => "note",
        }
    }
}

/// Where a review finding stands. The lead settles findings by default: it
/// fixes what holds and sets aside what does not. A finding reaches you when
/// the lead cannot settle it, or when the project says every one should.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum FindingState {
    /// Raised and not settled.
    #[serde(rename = "open")]
    Open,
    /// The lead cannot settle it: it waits on you.
    #[serde(rename = "yours")]
    Yours,
    /// You asked the lead to fix it.
    #[serde(rename = "tofix")]
    ToFix,
    /// You told the lead what to do instead.
    #[serde(rename = "told")]
    Told,
    /// You left it to the lead.
    #[serde(rename = "lead")]
    Lead,
    #[serde(rename = "fixed")]
    Fixed,
    /// The lead set it aside, with a reason.
    #[serde(rename = "aside")]
    Aside,
    /// You dismissed it.
    #[serde(rename = "dismissed")]
    Dismissed,
}

impl FindingState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [FindingState; 8] = [
        FindingState::Open,
        FindingState::Yours,
        FindingState::ToFix,
        FindingState::Told,
        FindingState::Lead,
        FindingState::Fixed,
        FindingState::Aside,
        FindingState::Dismissed,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            FindingState::Open => "open",
            FindingState::Yours => "yours",
            FindingState::ToFix => "tofix",
            FindingState::Told => "told",
            FindingState::Lead => "lead",
            FindingState::Fixed => "fixed",
            FindingState::Aside => "aside",
            FindingState::Dismissed => "dismissed",
        }
    }
}

/// How review findings reach you: a project setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum FindingsReach {
    /// Only when the lead cannot settle one.
    #[serde(rename = "stuck")]
    Stuck,
    /// Every finding, before the lead acts.
    #[serde(rename = "all")]
    All,
    /// Every finding at first, then fewer as you agree with the lead.
    #[serde(rename = "learn")]
    Learn,
}

impl FindingsReach {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [FindingsReach; 3] = [
        FindingsReach::Stuck,
        FindingsReach::All,
        FindingsReach::Learn,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            FindingsReach::Stuck => "stuck",
            FindingsReach::All => "all",
            FindingsReach::Learn => "learn",
        }
    }
}

/// A node of a task's graph, as a graph change shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum GraphNodeState {
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "now")]
    Now,
    #[serde(rename = "next")]
    Next,
    /// Added by the change; dashed until it runs.
    #[serde(rename = "added")]
    Added,
    /// A stopped attempt, which stays, hollow.
    #[serde(rename = "stopped")]
    Stopped,
    /// It waits on you: a permission, a question, or a step that needs you.
    #[serde(rename = "waiting")]
    Waiting,
    /// It waits for an agent: a free place on this machine, or one back from its usage limit.
    #[serde(rename = "held")]
    Held,
    /// A change to the steps that waits for your say; dashed, in your colour, until you answer it.
    #[serde(rename = "proposed")]
    Proposed,
}

impl GraphNodeState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [GraphNodeState; 8] = [
        GraphNodeState::Done,
        GraphNodeState::Now,
        GraphNodeState::Next,
        GraphNodeState::Added,
        GraphNodeState::Stopped,
        GraphNodeState::Waiting,
        GraphNodeState::Held,
        GraphNodeState::Proposed,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            GraphNodeState::Done => "done",
            GraphNodeState::Now => "now",
            GraphNodeState::Next => "next",
            GraphNodeState::Added => "added",
            GraphNodeState::Stopped => "stopped",
            GraphNodeState::Waiting => "waiting",
            GraphNodeState::Held => "held",
            GraphNodeState::Proposed => "proposed",
        }
    }
}

/// Your answer to a graph change that needs more than the run was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum GraphAnswer {
    #[serde(rename = "apply")]
    Apply,
    #[serde(rename = "keep")]
    Keep,
}

impl GraphAnswer {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [GraphAnswer; 2] = [
        GraphAnswer::Apply,
        GraphAnswer::Keep,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            GraphAnswer::Apply => "apply",
            GraphAnswer::Keep => "keep",
        }
    }
}

/// Where a running task stands, on its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum TaskStatus {
    #[serde(rename = "running")]
    Running,
    /// Something in it waits on you.
    #[serde(rename = "you")]
    Yours,
    #[serde(rename = "done")]
    Done,
    /// Held for a usage limit.
    #[serde(rename = "paused")]
    Paused,
    /// Waits for a free agent: every one this machine runs at once is busy. It starts on its own.
    #[serde(rename = "queued")]
    Queued,
    /// Stopped by you.
    #[serde(rename = "stopped")]
    Stopped,
}

impl TaskStatus {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [TaskStatus; 6] = [
        TaskStatus::Running,
        TaskStatus::Yours,
        TaskStatus::Done,
        TaskStatus::Paused,
        TaskStatus::Queued,
        TaskStatus::Stopped,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Running => "running",
            TaskStatus::Yours => "you",
            TaskStatus::Done => "done",
            TaskStatus::Paused => "paused",
            TaskStatus::Queued => "queued",
            TaskStatus::Stopped => "stopped",
        }
    }
}

/// How a task another waits for stands (tasks wait for their blockers): not
/// started yet, at work, stuck on you or stopped, in review, merged (its work
/// in, so it holds nothing up), or abandoned, when what waits for it waits on
/// you instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum BlockerStands {
    #[serde(rename = "planned")]
    Planned,
    #[serde(rename = "working")]
    Working,
    #[serde(rename = "stuck")]
    Stuck,
    #[serde(rename = "review")]
    Review,
    #[serde(rename = "merged")]
    Merged,
    #[serde(rename = "abandoned")]
    Abandoned,
}

impl BlockerStands {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [BlockerStands; 6] = [
        BlockerStands::Planned,
        BlockerStands::Working,
        BlockerStands::Stuck,
        BlockerStands::Review,
        BlockerStands::Merged,
        BlockerStands::Abandoned,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            BlockerStands::Planned => "planned",
            BlockerStands::Working => "working",
            BlockerStands::Stuck => "stuck",
            BlockerStands::Review => "review",
            BlockerStands::Merged => "merged",
            BlockerStands::Abandoned => "abandoned",
        }
    }
}

/// What a task makes, read from what it has (DEV-96): a change ends in a pull
/// request of its own, or has commits; a review reads someone else's; any
/// other task is plain, and has no word on its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum TaskKind {
    #[serde(rename = "change")]
    Change,
    #[serde(rename = "review")]
    Review,
    #[serde(rename = "plain")]
    Plain,
}

impl TaskKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [TaskKind; 3] = [
        TaskKind::Change,
        TaskKind::Review,
        TaskKind::Plain,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            TaskKind::Change => "change",
            TaskKind::Review => "review",
            TaskKind::Plain => "plain",
        }
    }
}

/// Where a task works (ADR-091): Local, in each of its repositories' own
/// checkouts, where the person works, one task at a time; or a worktree of
/// its own, side by side with other tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum WorksIn {
    #[serde(rename = "checkout")]
    Local,
    #[serde(rename = "worktree")]
    Worktree,
}

impl WorksIn {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [WorksIn; 2] = [
        WorksIn::Local,
        WorksIn::Worktree,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            WorksIn::Local => "checkout",
            WorksIn::Worktree => "worktree",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum TaskEnd {
    #[serde(rename = "draft")]
    DraftPr,
    #[serde(rename = "ready")]
    ReadyPr,
    /// Push the branch; no PR.
    #[serde(rename = "none")]
    PushOnly,
    /// Keep it on this computer: nothing pushed until the person ships it.
    #[serde(rename = "here")]
    KeepHere,
}

impl TaskEnd {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [TaskEnd; 4] = [
        TaskEnd::DraftPr,
        TaskEnd::ReadyPr,
        TaskEnd::PushOnly,
        TaskEnd::KeepHere,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            TaskEnd::DraftPr => "draft",
            TaskEnd::ReadyPr => "ready",
            TaskEnd::PushOnly => "none",
            TaskEnd::KeepHere => "here",
        }
    }
}

/// Who answers a step's permission requests in a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum PermissionPolicy {
    /// What no rule keeps is allowed: the always-ask list waits for you, the never list is refused.
    #[serde(rename = "rules")]
    Rules,
    /// The coordinator decides within the project’s rules and asks you when unsure.
    #[serde(rename = "coordinator")]
    Coordinator,
    /// Nothing asks; every request is still recorded.
    #[serde(rename = "all")]
    AllowAll,
    /// Anything no rule covers waits for you.
    #[serde(rename = "ask")]
    Ask,
}

impl PermissionPolicy {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [PermissionPolicy; 4] = [
        PermissionPolicy::Rules,
        PermissionPolicy::Coordinator,
        PermissionPolicy::AllowAll,
        PermissionPolicy::Ask,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionPolicy::Rules => "rules",
            PermissionPolicy::Coordinator => "coordinator",
            PermissionPolicy::AllowAll => "all",
            PermissionPolicy::Ask => "ask",
        }
    }
}

/// What happens to a task when its runtime's account runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum LimitPolicy {
    /// Move to the strongest model with usage left.
    #[serde(rename = "move")]
    Move,
    /// Keep its place and resume after the reset.
    #[serde(rename = "wait")]
    Wait,
    #[serde(rename = "ask")]
    Ask,
}

impl LimitPolicy {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [LimitPolicy; 3] = [
        LimitPolicy::Move,
        LimitPolicy::Wait,
        LimitPolicy::Ask,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            LimitPolicy::Move => "move",
            LimitPolicy::Wait => "wait",
            LimitPolicy::Ask => "ask",
        }
    }
}

/// A kind of request a project's rules know by what it does, whatever the command (ADR-013).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum RuleKind {
    #[serde(rename = "default-branch")]
    DefaultBranch,
    #[serde(rename = "force-push")]
    ForcePush,
    /// Every branch, tags, or a pattern of branches.
    #[serde(rename = "many-branches")]
    ManyBranches,
    /// A branch that isn't the task's own.
    #[serde(rename = "delete-branch")]
    DeleteBranch,
    #[serde(rename = "deploy")]
    Deploy,
    /// Writing outside the task's worktree.
    #[serde(rename = "outside")]
    Outside,
    /// Posting for the person on a pull request, an issue or another service (ADR-097).
    #[serde(rename = "speak")]
    Speak,
}

impl RuleKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [RuleKind; 7] = [
        RuleKind::DefaultBranch,
        RuleKind::ForcePush,
        RuleKind::ManyBranches,
        RuleKind::DeleteBranch,
        RuleKind::Deploy,
        RuleKind::Outside,
        RuleKind::Speak,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            RuleKind::DefaultBranch => "default-branch",
            RuleKind::ForcePush => "force-push",
            RuleKind::ManyBranches => "many-branches",
            RuleKind::DeleteBranch => "delete-branch",
            RuleKind::Deploy => "deploy",
            RuleKind::Outside => "outside",
            RuleKind::Speak => "speak",
        }
    }
}

/// Where a project's rules put a kind of request or a command, in the order a request meets them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum RulePlace {
    /// Refused outright, whoever would answer.
    #[serde(rename = "never")]
    Never,
    /// Held for the person, whoever would answer.
    #[serde(rename = "ask")]
    Ask,
    /// Let through without asking, short of the two before it.
    #[serde(rename = "allow")]
    Allow,
    /// Left to what the project says of everything else. A command is never here.
    #[serde(rename = "rest")]
    Rest,
}

impl RulePlace {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [RulePlace; 4] = [
        RulePlace::Never,
        RulePlace::Ask,
        RulePlace::Allow,
        RulePlace::Rest,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            RulePlace::Never => "never",
            RulePlace::Ask => "ask",
            RulePlace::Allow => "allow",
            RulePlace::Rest => "rest",
        }
    }
}

/// How a command rule meets a command: by how it starts, or as the whole line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum CommandMatch {
    #[serde(rename = "prefix")]
    Prefix,
    #[serde(rename = "exact")]
    Exact,
}

impl CommandMatch {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [CommandMatch; 2] = [
        CommandMatch::Prefix,
        CommandMatch::Exact,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            CommandMatch::Prefix => "prefix",
            CommandMatch::Exact => "exact",
        }
    }
}

/// An issue's workflow state, as issue trackers name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum IssueStatus {
    #[serde(rename = "backlog")]
    Backlog,
    #[serde(rename = "todo")]
    Todo,
    #[serde(rename = "in_progress")]
    InProgress,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "cancelled")]
    Cancelled,
}

impl IssueStatus {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [IssueStatus; 5] = [
        IssueStatus::Backlog,
        IssueStatus::Todo,
        IssueStatus::InProgress,
        IssueStatus::Done,
        IssueStatus::Cancelled,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            IssueStatus::Backlog => "backlog",
            IssueStatus::Todo => "todo",
            IssueStatus::InProgress => "in_progress",
            IssueStatus::Done => "done",
            IssueStatus::Cancelled => "cancelled",
        }
    }
}

/// An issue's priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum IssuePriority {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "urgent")]
    Urgent,
    #[serde(rename = "high")]
    High,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "low")]
    Low,
}

impl IssuePriority {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [IssuePriority; 5] = [
        IssuePriority::None,
        IssuePriority::Urgent,
        IssuePriority::High,
        IssuePriority::Medium,
        IssuePriority::Low,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            IssuePriority::None => "none",
            IssuePriority::Urgent => "urgent",
            IssuePriority::High => "high",
            IssuePriority::Medium => "medium",
            IssuePriority::Low => "low",
        }
    }
}

/// Where an issue the coordinator drafted stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum IssueDraftState {
    #[serde(rename = "pending")]
    Pending,
    /// Filed by the person, waiting before its tracker is asked: its turn on the account, or the time the tracker said.
    #[serde(rename = "waiting")]
    Waiting,
    #[serde(rename = "filing")]
    Filing,
    #[serde(rename = "filed")]
    Filed,
    #[serde(rename = "failed")]
    Failed,
    /// Perhaps filed: the tracker's answer was lost, so it is looked at before filing it again.
    #[serde(rename = "uncertain")]
    Uncertain,
    #[serde(rename = "discarded")]
    Discarded,
}

impl IssueDraftState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [IssueDraftState; 7] = [
        IssueDraftState::Pending,
        IssueDraftState::Waiting,
        IssueDraftState::Filing,
        IssueDraftState::Filed,
        IssueDraftState::Failed,
        IssueDraftState::Uncertain,
        IssueDraftState::Discarded,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            IssueDraftState::Pending => "pending",
            IssueDraftState::Waiting => "waiting",
            IssueDraftState::Filing => "filing",
            IssueDraftState::Filed => "filed",
            IssueDraftState::Failed => "failed",
            IssueDraftState::Uncertain => "uncertain",
            IssueDraftState::Discarded => "discarded",
        }
    }
}

/// Where changes to issues stand: waiting on you, being applied, applied, not all applied, or discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum IssueChangesState {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "applying")]
    Applying,
    #[serde(rename = "applied")]
    Applied,
    /// Not all of it applied: each issue says why, and applying it again tries what didn't.
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "discarded")]
    Discarded,
}

impl IssueChangesState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [IssueChangesState; 5] = [
        IssueChangesState::Pending,
        IssueChangesState::Applying,
        IssueChangesState::Applied,
        IssueChangesState::Failed,
        IssueChangesState::Discarded,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            IssueChangesState::Pending => "pending",
            IssueChangesState::Applying => "applying",
            IssueChangesState::Applied => "applied",
            IssueChangesState::Failed => "failed",
            IssueChangesState::Discarded => "discarded",
        }
    }
}

/// Where a review a lead drafted of someone else's pull request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ReviewDraftState {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "posting")]
    Posting,
    #[serde(rename = "posted")]
    Posted,
    #[serde(rename = "failed")]
    Failed,
    /// Perhaps posted: the host's answer was lost, so the pull request is looked at before posting it again.
    #[serde(rename = "uncertain")]
    Uncertain,
    #[serde(rename = "discarded")]
    Discarded,
}

impl ReviewDraftState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ReviewDraftState; 6] = [
        ReviewDraftState::Pending,
        ReviewDraftState::Posting,
        ReviewDraftState::Posted,
        ReviewDraftState::Failed,
        ReviewDraftState::Uncertain,
        ReviewDraftState::Discarded,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ReviewDraftState::Pending => "pending",
            ReviewDraftState::Posting => "posting",
            ReviewDraftState::Posted => "posted",
            ReviewDraftState::Failed => "failed",
            ReviewDraftState::Uncertain => "uncertain",
            ReviewDraftState::Discarded => "discarded",
        }
    }
}

/// What a review says of a pull request as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ReviewVerdict {
    #[serde(rename = "comment")]
    Comment,
    #[serde(rename = "approve")]
    Approve,
    #[serde(rename = "changes")]
    Changes,
}

impl ReviewVerdict {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ReviewVerdict; 3] = [
        ReviewVerdict::Comment,
        ReviewVerdict::Approve,
        ReviewVerdict::Changes,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ReviewVerdict::Comment => "comment",
            ReviewVerdict::Approve => "approve",
            ReviewVerdict::Changes => "changes",
        }
    }
}

/// Why a pull request counts as from outside the team: its branch is on a fork, or its author isn't one of the repository's people.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Outside {
    #[serde(rename = "fork")]
    Fork,
    #[serde(rename = "author")]
    Author,
}

impl Outside {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Outside; 2] = [
        Outside::Fork,
        Outside::Author,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Outside::Fork => "fork",
            Outside::Author => "author",
        }
    }
}

/// An entry of the agent's plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum PlanState {
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "queued")]
    Queued,
}

impl PlanState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [PlanState; 3] = [
        PlanState::Done,
        PlanState::Running,
        PlanState::Queued,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            PlanState::Done => "done",
            PlanState::Running => "running",
            PlanState::Queued => "queued",
        }
    }
}

/// What you attached to a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum AttachmentKind {
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "file")]
    File,
    #[serde(rename = "folder")]
    Folder,
    #[serde(rename = "paste")]
    Paste,
}

impl AttachmentKind {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [AttachmentKind; 4] = [
        AttachmentKind::Image,
        AttachmentKind::File,
        AttachmentKind::Folder,
        AttachmentKind::Paste,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            AttachmentKind::Image => "image",
            AttachmentKind::File => "file",
            AttachmentKind::Folder => "folder",
            AttachmentKind::Paste => "paste",
        }
    }
}

/// Where a message you sent stands with the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Delivery {
    /// Read, or the agent was free when it arrived.
    #[serde(rename = "delivered")]
    Delivered,
    /// Sent while the agent works: it waits until the agent is done with what it is doing.
    #[serde(rename = "queued")]
    Queued,
    /// Sent now, while the agent works: it is stopping at a safe point to read it.
    #[serde(rename = "interrupting")]
    Interrupting,
    /// No agent is on its way to read it: the one started for it couldn't start. It waits for you to send it again.
    #[serde(rename = "not-sent")]
    NotSent,
    /// Its turn failed with the agent's service out of reach: it goes only when you try again, or say something more.
    #[serde(rename = "held")]
    Held,
}

impl Delivery {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Delivery; 5] = [
        Delivery::Delivered,
        Delivery::Queued,
        Delivery::Interrupting,
        Delivery::NotSent,
        Delivery::Held,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Delivery::Delivered => "delivered",
            Delivery::Queued => "queued",
            Delivery::Interrupting => "interrupting",
            Delivery::NotSent => "not-sent",
            Delivery::Held => "held",
        }
    }
}

/// How far a permission reaches when you allow it always.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum PermissionScope {
    /// Commands that start the same way: `bun test *`.
    #[serde(rename = "prefix")]
    Prefix,
    /// This exact command.
    #[serde(rename = "exact")]
    Exact,
    /// Everything of the request's kind, as the request describes it: anything that reaches staging.
    #[serde(rename = "kind")]
    Kind,
}

impl PermissionScope {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [PermissionScope; 3] = [
        PermissionScope::Prefix,
        PermissionScope::Exact,
        PermissionScope::Kind,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionScope::Prefix => "prefix",
            PermissionScope::Exact => "exact",
            PermissionScope::Kind => "kind",
        }
    }
}

/// An answer to a permission: ACP's four option kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Decision {
    #[serde(rename = "allow_once")]
    AllowOnce,
    #[serde(rename = "allow_always")]
    AllowAlways,
    /// ACP's reject once.
    #[serde(rename = "deny")]
    Deny,
    /// ACP's reject always: saved as a rule, like an always-allow.
    #[serde(rename = "deny_always")]
    DenyAlways,
}

impl Decision {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Decision; 4] = [
        Decision::AllowOnce,
        Decision::AllowAlways,
        Decision::Deny,
        Decision::DenyAlways,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::AllowOnce => "allow_once",
            Decision::AllowAlways => "allow_always",
            Decision::Deny => "deny",
            Decision::DenyAlways => "deny_always",
        }
    }
}

/// Who allowed a request without asking you.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum AllowedBy {
    #[serde(rename = "rule")]
    Rule,
    #[serde(rename = "lead")]
    Lead,
}

impl AllowedBy {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [AllowedBy; 2] = [
        AllowedBy::Rule,
        AllowedBy::Lead,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            AllowedBy::Rule => "rule",
            AllowedBy::Lead => "lead",
        }
    }
}

/// One step on a task's track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum TrackStep {
    #[serde(rename = "done")]
    Done,
    /// The step it is on.
    #[serde(rename = "now")]
    Now,
    /// Reached before, then sent back.
    #[serde(rename = "seen")]
    Seen,
    #[serde(rename = "next")]
    Next,
}

impl TrackStep {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [TrackStep; 4] = [
        TrackStep::Done,
        TrackStep::Now,
        TrackStep::Seen,
        TrackStep::Next,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            TrackStep::Done => "done",
            TrackStep::Now => "now",
            TrackStep::Seen => "seen",
            TrackStep::Next => "next",
        }
    }
}

/// The board's lanes, in the order work moves through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum BoardLane {
    /// Handed out, not started.
    #[serde(rename = "next")]
    Next,
    #[serde(rename = "running")]
    Running,
    /// A call only you can make.
    #[serde(rename = "you")]
    Yours,
    #[serde(rename = "settled")]
    Settled,
}

impl BoardLane {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [BoardLane; 4] = [
        BoardLane::Next,
        BoardLane::Running,
        BoardLane::Yours,
        BoardLane::Settled,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            BoardLane::Next => "next",
            BoardLane::Running => "running",
            BoardLane::Yours => "you",
            BoardLane::Settled => "settled",
        }
    }
}

/// Why a planned task has not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Wait {
    /// It starts after another task.
    #[serde(rename = "after")]
    After,
    /// The project's workers are all busy.
    #[serde(rename = "workers")]
    Workers,
    /// It is held on a call of yours.
    #[serde(rename = "you")]
    You,
}

impl Wait {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Wait; 3] = [
        Wait::After,
        Wait::Workers,
        Wait::You,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Wait::After => "after",
            Wait::Workers => "workers",
            Wait::You => "you",
        }
    }
}

/// Where a task a search found stands, in a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum FoundState {
    /// Its plan waits to start.
    #[serde(rename = "planned")]
    Planned,
    #[serde(rename = "running")]
    Running,
    /// A call in it waits on you.
    #[serde(rename = "you")]
    Yours,
    /// Done, waiting for you to accept it.
    #[serde(rename = "ready")]
    Ready,
    /// Finished, not a change, and kept for later: out of Needs you as it is.
    #[serde(rename = "kept")]
    Kept,
    #[serde(rename = "stopped")]
    Stopped,
    #[serde(rename = "merged")]
    Merged,
    /// Settled without a merge to show for it.
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "abandoned")]
    Abandoned,
}

impl FoundState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [FoundState; 9] = [
        FoundState::Planned,
        FoundState::Running,
        FoundState::Yours,
        FoundState::Ready,
        FoundState::Kept,
        FoundState::Stopped,
        FoundState::Merged,
        FoundState::Done,
        FoundState::Abandoned,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            FoundState::Planned => "planned",
            FoundState::Running => "running",
            FoundState::Yours => "you",
            FoundState::Ready => "ready",
            FoundState::Kept => "kept",
            FoundState::Stopped => "stopped",
            FoundState::Merged => "merged",
            FoundState::Done => "done",
            FoundState::Abandoned => "abandoned",
        }
    }
}

/// What a piece of settled work came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Outcome {
    #[serde(rename = "merged")]
    Merged,
    /// Finished, without a merge to show for it: a conversation that ended, a change taken some other way.
    #[serde(rename = "done")]
    Done,
    /// A question, answered; nothing built.
    #[serde(rename = "answered")]
    Answered,
    /// A document, no code.
    #[serde(rename = "artifact")]
    Artifact,
    /// Something the project now knows.
    #[serde(rename = "knowledge")]
    Knowledge,
    /// Given up on; the reasoning kept.
    #[serde(rename = "abandoned")]
    Abandoned,
}

impl Outcome {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Outcome; 6] = [
        Outcome::Merged,
        Outcome::Done,
        Outcome::Answered,
        Outcome::Artifact,
        Outcome::Knowledge,
        Outcome::Abandoned,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Merged => "merged",
            Outcome::Done => "done",
            Outcome::Answered => "answered",
            Outcome::Artifact => "artifact",
            Outcome::Knowledge => "knowledge",
            Outcome::Abandoned => "abandoned",
        }
    }
}

/// Where a push the lead asked the person for stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum PushState {
    /// Waiting for the person to push.
    #[serde(rename = "open")]
    Open,
    #[serde(rename = "pushed")]
    Pushed,
    /// The lead asked again, with more, further down.
    #[serde(rename = "replaced")]
    Replaced,
    /// Its pull request was merged or closed first.
    #[serde(rename = "closed")]
    Closed,
}

impl PushState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [PushState; 4] = [
        PushState::Open,
        PushState::Pushed,
        PushState::Replaced,
        PushState::Closed,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            PushState::Open => "open",
            PushState::Pushed => "pushed",
            PushState::Replaced => "replaced",
            PushState::Closed => "closed",
        }
    }
}

/// Why what is on the branch now can't go up, where it changed since the lead asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum PushBlocked {
    /// The branch no longer has what the pull request has: a push would need forcing.
    #[serde(rename = "rewritten")]
    Rewritten,
    /// The pull request has commits the branch doesn't, pushed from elsewhere.
    #[serde(rename = "behind")]
    Behind,
    /// Althar can't tell what the pull request has.
    #[serde(rename = "unknown")]
    Unknown,
}

impl PushBlocked {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [PushBlocked; 3] = [
        PushBlocked::Rewritten,
        PushBlocked::Behind,
        PushBlocked::Unknown,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            PushBlocked::Rewritten => "rewritten",
            PushBlocked::Behind => "behind",
            PushBlocked::Unknown => "unknown",
        }
    }
}

/// Where a task's change stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ChangeState {
    /// A draft pull request: still being checked.
    #[serde(rename = "draft")]
    Draft,
    /// Every check passed; waiting for you to accept it.
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "merged")]
    Merged,
    /// Accepted, and in its branch's merge queue: its host merges it once the queue's checks pass.
    #[serde(rename = "queued")]
    Queued,
    /// Ended on its branch, with no pull request: it merges on this Mac when you accept it.
    #[serde(rename = "branch")]
    Branch,
}

impl ChangeState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ChangeState; 5] = [
        ChangeState::Draft,
        ChangeState::Ready,
        ChangeState::Merged,
        ChangeState::Queued,
        ChangeState::Branch,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeState::Draft => "draft",
            ChangeState::Ready => "ready",
            ChangeState::Merged => "merged",
            ChangeState::Queued => "queued",
            ChangeState::Branch => "branch",
        }
    }
}

/// One check on a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum CheckState {
    #[serde(rename = "passed")]
    Passed,
    #[serde(rename = "running")]
    Running,
    /// Held on a call of yours.
    #[serde(rename = "held")]
    Held,
    #[serde(rename = "queued")]
    Queued,
    #[serde(rename = "failed")]
    Failed,
    /// Never ran; the host counts it as met.
    #[serde(rename = "skipped")]
    Skipped,
}

impl CheckState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [CheckState; 6] = [
        CheckState::Passed,
        CheckState::Running,
        CheckState::Held,
        CheckState::Queued,
        CheckState::Failed,
        CheckState::Skipped,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            CheckState::Passed => "passed",
            CheckState::Running => "running",
            CheckState::Held => "held",
            CheckState::Queued => "queued",
            CheckState::Failed => "failed",
            CheckState::Skipped => "skipped",
        }
    }
}

/// The project window's views of its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Room {
    /// The conversation with the coordinator.
    #[serde(rename = "talk")]
    Talk,
    #[serde(rename = "board")]
    Board,
    /// The conversation and the board side by side.
    #[serde(rename = "both")]
    Both,
    /// The work that starts by itself, on a schedule: the project's automations, each opening as its own page.
    #[serde(rename = "automations")]
    Automations,
    /// What the project's agents made to keep (ADR-104), every lead's and the coordinator's: its canvases today, more kinds later.
    #[serde(rename = "artifacts")]
    Artifacts,
    /// The project's settings, in place of its work.
    #[serde(rename = "settings")]
    Settings,
}

impl Room {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [Room; 6] = [
        Room::Talk,
        Room::Board,
        Room::Both,
        Room::Automations,
        Room::Artifacts,
        Room::Settings,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Room::Talk => "talk",
            Room::Board => "board",
            Room::Both => "both",
            Room::Automations => "automations",
            Room::Artifacts => "artifacts",
            Room::Settings => "settings",
        }
    }
}

/// One time an automation ran, or didn't, as its mark says it: starting (its
/// task being made), running, made something, nothing to do, failed, missed
/// (the Mac slept past its window), or skipped (paused, busy, its last run
/// still going, too many of its pull requests open).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum AutomationRunState {
    #[serde(rename = "starting")]
    Starting,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "needs-you")]
    NeedsYou,
    #[serde(rename = "made")]
    Made,
    #[serde(rename = "nothing")]
    Nothing,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "missed")]
    Missed,
    #[serde(rename = "skipped")]
    Skipped,
}

impl AutomationRunState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [AutomationRunState; 8] = [
        AutomationRunState::Starting,
        AutomationRunState::Running,
        AutomationRunState::NeedsYou,
        AutomationRunState::Made,
        AutomationRunState::Nothing,
        AutomationRunState::Failed,
        AutomationRunState::Missed,
        AutomationRunState::Skipped,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            AutomationRunState::Starting => "starting",
            AutomationRunState::Running => "running",
            AutomationRunState::NeedsYou => "needs-you",
            AutomationRunState::Made => "made",
            AutomationRunState::Nothing => "nothing",
            AutomationRunState::Failed => "failed",
            AutomationRunState::Missed => "missed",
            AutomationRunState::Skipped => "skipped",
        }
    }
}

/// Where an agent runtime on this machine stands, as Althar last found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum RuntimeState {
    #[serde(rename = "ready")]
    Ready,
    /// Asking the runtime who it is signed in as, and what version it is.
    #[serde(rename = "checking")]
    Checking,
    /// Its own login is open, in the browser or a terminal.
    #[serde(rename = "signing-in")]
    SigningIn,
    #[serde(rename = "signed-out")]
    SignedOut,
    /// Its account has used its allowance until a reset.
    #[serde(rename = "out-of-usage")]
    OutOfUsage,
    /// Not installed here.
    #[serde(rename = "missing")]
    Missing,
    /// Althar is downloading it, at the person's asking, and checking it before it runs.
    #[serde(rename = "installing")]
    Installing,
    /// Older than the versions Althar works with.
    #[serde(rename = "outdated")]
    Outdated,
    /// Althar couldn't check it this time; the others are checked all the same.
    #[serde(rename = "unchecked")]
    Unchecked,
}

impl RuntimeState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [RuntimeState; 9] = [
        RuntimeState::Ready,
        RuntimeState::Checking,
        RuntimeState::SigningIn,
        RuntimeState::SignedOut,
        RuntimeState::OutOfUsage,
        RuntimeState::Missing,
        RuntimeState::Installing,
        RuntimeState::Outdated,
        RuntimeState::Unchecked,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeState::Ready => "ready",
            RuntimeState::Checking => "checking",
            RuntimeState::SigningIn => "signing-in",
            RuntimeState::SignedOut => "signed-out",
            RuntimeState::OutOfUsage => "out-of-usage",
            RuntimeState::Missing => "missing",
            RuntimeState::Installing => "installing",
            RuntimeState::Outdated => "outdated",
            RuntimeState::Unchecked => "unchecked",
        }
    }
}

/// What a repository is to its project. Tasks and the coordinator are told it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum RepositoryRole {
    #[serde(rename = "service")]
    Service,
    #[serde(rename = "frontend")]
    Frontend,
    #[serde(rename = "infrastructure")]
    Infrastructure,
    #[serde(rename = "library")]
    Library,
    #[serde(rename = "docs")]
    Docs,
    #[serde(rename = "other")]
    Other,
}

impl RepositoryRole {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [RepositoryRole; 6] = [
        RepositoryRole::Service,
        RepositoryRole::Frontend,
        RepositoryRole::Infrastructure,
        RepositoryRole::Library,
        RepositoryRole::Docs,
        RepositoryRole::Other,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            RepositoryRole::Service => "service",
            RepositoryRole::Frontend => "frontend",
            RepositoryRole::Infrastructure => "infrastructure",
            RepositoryRole::Library => "library",
            RepositoryRole::Docs => "docs",
            RepositoryRole::Other => "other",
        }
    }
}

/// Where a fork's tasks' work goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ChangeTarget {
    /// Pull requests on the repository it was forked from, from the fork's branches.
    #[serde(rename = "upstream")]
    Upstream,
    /// Branches and pull requests on the fork itself.
    #[serde(rename = "fork")]
    Fork,
    /// Branches and pull requests on the repository it was forked from, where the person can push there.
    #[serde(rename = "upstream_branch")]
    UpstreamBranch,
}

impl ChangeTarget {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ChangeTarget; 3] = [
        ChangeTarget::Upstream,
        ChangeTarget::Fork,
        ChangeTarget::UpstreamBranch,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeTarget::Upstream => "upstream",
            ChangeTarget::Fork => "fork",
            ChangeTarget::UpstreamBranch => "upstream_branch",
        }
    }
}

/// Whether Althar reaches the code host a repository's work goes to, as the person's sign-in there stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum HostReach {
    /// Signed in: Althar opens the pull requests there, and brings their checks and reviews back.
    #[serde(rename = "connected")]
    Connected,
    /// A host Althar connects to, not connected: branches push with the person's own git.
    #[serde(rename = "not-connected")]
    NotConnected,
    /// Connected once; its sign-in stopped working, and it needs signing in again.
    #[serde(rename = "sign-in-again")]
    SignInAgain,
    /// A host Althar doesn't know, so it can't be connected: branches push with the person's own git.
    #[serde(rename = "unknown")]
    Unknown,
}

impl HostReach {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [HostReach; 4] = [
        HostReach::Connected,
        HostReach::NotConnected,
        HostReach::SignInAgain,
        HostReach::Unknown,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            HostReach::Connected => "connected",
            HostReach::NotConnected => "not-connected",
            HostReach::SignInAgain => "sign-in-again",
            HostReach::Unknown => "unknown",
        }
    }
}

/// A way an agent's account signs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum SignInWay {
    /// The agent's own sign-in, opened in the browser on this machine, which comes back to it by itself.
    #[serde(rename = "browser")]
    Browser,
    /// The agent's own sign-in command, run in a terminal, which may open the browser itself.
    #[serde(rename = "terminal")]
    Terminal,
    /// A one-time code, approved in any browser, profile or device.
    #[serde(rename = "code")]
    Code,
    /// An API key, billed per use to the key's account.
    #[serde(rename = "key")]
    Key,
    /// The provider's console account, signed in through the browser and billed per use.
    #[serde(rename = "console")]
    Console,
    /// A folder the agent already signed in with: one an account switcher made, or one the person chooses.
    #[serde(rename = "folder")]
    Folder,
}

impl SignInWay {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [SignInWay; 6] = [
        SignInWay::Browser,
        SignInWay::Terminal,
        SignInWay::Code,
        SignInWay::Key,
        SignInWay::Console,
        SignInWay::Folder,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            SignInWay::Browser => "browser",
            SignInWay::Terminal => "terminal",
            SignInWay::Code => "code",
            SignInWay::Key => "key",
            SignInWay::Console => "console",
            SignInWay::Folder => "folder",
        }
    }
}

/// Whether a connection can do something Althar needs of it, as its check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum CanState {
    #[serde(rename = "can")]
    Can,
    #[serde(rename = "cannot")]
    Cannot,
    /// The service doesn't say, and only writing would tell.
    #[serde(rename = "unknown")]
    Unknown,
    /// Being asked now.
    #[serde(rename = "checking")]
    Checking,
    /// Not asked yet.
    #[serde(rename = "waiting")]
    Waiting,
}

impl CanState {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [CanState; 5] = [
        CanState::Can,
        CanState::Cannot,
        CanState::Unknown,
        CanState::Checking,
        CanState::Waiting,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            CanState::Can => "can",
            CanState::Cannot => "cannot",
            CanState::Unknown => "unknown",
            CanState::Checking => "checking",
            CanState::Waiting => "waiting",
        }
    }
}

/// What stands between pressing the microphone and dictating, the first time or when something is in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum DictationSetup {
    /// No speech model on this machine yet: it offers to download one.
    #[serde(rename = "offer")]
    Offer,
    /// The system is asking whether Althar may use the microphone.
    #[serde(rename = "asking")]
    Asking,
    /// The speech model is coming down.
    #[serde(rename = "downloading")]
    Downloading,
    /// It has come down and is being checked and loaded.
    #[serde(rename = "preparing")]
    Preparing,
    /// The download stopped partway; it carries on from there.
    #[serde(rename = "stopped")]
    Stopped,
    /// There isn't room on the disk for the speech model.
    #[serde(rename = "noRoom")]
    NoRoom,
    /// The microphone was refused; only the system's settings can change that.
    #[serde(rename = "denied")]
    Denied,
    /// There is no microphone to listen with.
    #[serde(rename = "noMicrophone")]
    NoMicrophone,
    /// What was said couldn't be written down; the recording is kept to try again.
    #[serde(rename = "failed")]
    Failed,
}

impl DictationSetup {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [DictationSetup; 9] = [
        DictationSetup::Offer,
        DictationSetup::Asking,
        DictationSetup::Downloading,
        DictationSetup::Preparing,
        DictationSetup::Stopped,
        DictationSetup::NoRoom,
        DictationSetup::Denied,
        DictationSetup::NoMicrophone,
        DictationSetup::Failed,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            DictationSetup::Offer => "offer",
            DictationSetup::Asking => "asking",
            DictationSetup::Downloading => "downloading",
            DictationSetup::Preparing => "preparing",
            DictationSetup::Stopped => "stopped",
            DictationSetup::NoRoom => "noRoom",
            DictationSetup::Denied => "denied",
            DictationSetup::NoMicrophone => "noMicrophone",
            DictationSetup::Failed => "failed",
        }
    }
}

/// Where Althar shows while the person works in another app, as the system it runs on has room for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum EdgeSpot {
    /// Round a Mac's notch, as an island.
    #[serde(rename = "island")]
    Island,
    /// Its mark in the menu bar of a Mac with a notch, which it leaves alone.
    #[serde(rename = "menuBesideNotch")]
    MenuBesideNotch,
    /// Its mark in the menu bar of a Mac without a notch.
    #[serde(rename = "menuBar")]
    MenuBar,
    /// Its mark in Windows' system tray, beside the clock.
    #[serde(rename = "windowsTray")]
    WindowsTray,
    /// Its mark in the tray at the end of a Linux desktop's top bar.
    #[serde(rename = "linuxTray")]
    LinuxTray,
    /// Nowhere but its own window: a desktop with no tray.
    #[serde(rename = "windowOnly")]
    WindowOnly,
}

impl EdgeSpot {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [EdgeSpot; 6] = [
        EdgeSpot::Island,
        EdgeSpot::MenuBesideNotch,
        EdgeSpot::MenuBar,
        EdgeSpot::WindowsTray,
        EdgeSpot::LinuxTray,
        EdgeSpot::WindowOnly,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            EdgeSpot::Island => "island",
            EdgeSpot::MenuBesideNotch => "menuBesideNotch",
            EdgeSpot::MenuBar => "menuBar",
            EdgeSpot::WindowsTray => "windowsTray",
            EdgeSpot::LinuxTray => "linuxTray",
            EdgeSpot::WindowOnly => "windowOnly",
        }
    }
}

/// How hard the system works to find memory, as macOS says it: the honest sign memory is short, since a Mac keeps it full of cache on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum MemoryPressure {
    #[serde(rename = "normal")]
    Normal,
    /// It compresses memory to make room.
    #[serde(rename = "warning")]
    Warning,
    /// It moves memory to disk, and everything runs slower.
    #[serde(rename = "critical")]
    Critical,
}

impl MemoryPressure {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [MemoryPressure; 3] = [
        MemoryPressure::Normal,
        MemoryPressure::Warning,
        MemoryPressure::Critical,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryPressure::Normal => "normal",
            MemoryPressure::Warning => "warning",
            MemoryPressure::Critical => "critical",
        }
    }
}

/// A stop on a Ship's route, in the order it takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ShipStop {
    /// Its reviewer reads what waits, and the lead settles what it finds.
    #[serde(rename = "review")]
    Review,
    /// What waits goes up to its pull request, or opens one.
    #[serde(rename = "push")]
    Push,
    /// Its pull request is marked ready for review.
    #[serde(rename = "ready")]
    Ready,
    /// Its pull request merges, once the checks main requires pass.
    #[serde(rename = "merge")]
    Merge,
}

impl ShipStop {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ShipStop; 4] = [
        ShipStop::Review,
        ShipStop::Push,
        ShipStop::Ready,
        ShipStop::Merge,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ShipStop::Review => "review",
            ShipStop::Push => "push",
            ShipStop::Ready => "ready",
            ShipStop::Merge => "merge",
        }
    }
}

/// How far a Ship goes: the last stop it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ShipFar {
    /// As far as a push: a draft stays one.
    #[serde(rename = "push")]
    Push,
    /// Ready for review.
    #[serde(rename = "ready")]
    Ready,
    /// Merged.
    #[serde(rename = "merge")]
    Merge,
}

impl ShipFar {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ShipFar; 3] = [
        ShipFar::Push,
        ShipFar::Ready,
        ShipFar::Merge,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ShipFar::Push => "push",
            ShipFar::Ready => "ready",
            ShipFar::Merge => "merge",
        }
    }
}

/// Where a task's use of this computer stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum ComputerPhase {
    /// It asks the person for apps, windows or the desktop, and waits.
    #[serde(rename = "asking")]
    Asking,
    /// It uses what it was allowed.
    #[serde(rename = "active")]
    Active,
    /// The person took over: it waits until they hand it back.
    #[serde(rename = "paused")]
    Paused,
    /// It ended: released, stopped, declined or expired.
    #[serde(rename = "stopped")]
    Stopped,
}

impl ComputerPhase {
    /// Every member, in its order (`Object.values`).
    pub const ALL: [ComputerPhase; 4] = [
        ComputerPhase::Asking,
        ComputerPhase::Active,
        ComputerPhase::Paused,
        ComputerPhase::Stopped,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ComputerPhase::Asking => "asking",
            ComputerPhase::Active => "active",
            ComputerPhase::Paused => "paused",
            ComputerPhase::Stopped => "stopped",
        }
    }
}
