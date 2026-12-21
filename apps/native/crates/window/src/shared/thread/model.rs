//! A thread's blocks, as the conversation draws them (the renderer's `shared/thread/thread.ts`).

use althar_contract::{ToolCallItemContent, ToolCallItemContentDeclinedBy};
use althar_words::words;

use super::tool_words::plain_title;

/// What a tool call did.
// kit: foundations/ToolKind once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    Read,
    List,
    Search,
    Edit,
    Create,
    Delete,
    Move,
    Run,
    Think,
    Fetch,
    Mcp,
    Agent,
    PullRequest,
    Comment,
    Push,
    Skill,
    Other,
}

/// A tool call's progress.
// kit: foundations/ToolState once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolState {
    Running,
    Done,
    /// It ran and did not succeed. The only state drawn in red.
    Failed,
    /// It never ran: you, a rule or the lead said no.
    Declined,
    /// It was stopped part way, with the turn.
    Cancelled,
}

impl ToolState {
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

/// Text an agent is still writing, by the item it will be.
#[derive(Clone, Debug, PartialEq)]
pub struct Streamed {
    pub kind: StreamedKind,
    pub agent_id: String,
    pub text: String,
    /// Where the thread places the item it will be.
    pub sequence: f64,
    /// When it was first heard.
    pub at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamedKind {
    AgentMessage,
    AgentThought,
}

/// A plan step's state.
// kit: foundations/PlanState once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlanState {
    Done,
    Running,
    Queued,
}

/// What Althar says as it carries a step on after a restart, under a new turn of its lead's; and what earlier versions
/// said.
const CARRIED_ON: [&str; 2] = [
    "Carried on after Althar restarted.",
    "Althar restarted; the step carried on from here.",
];

/// Whether a notice is Althar carrying a step on after a restart: the turn before it is over, whatever runs now.
pub fn carried_on(source: &str, title: &str) -> bool {
    source == "runtime" && CARRIED_ON.contains(&title)
}

/// What the coordinator passed on to a lead, before notices had roles: by its title.
const RELAYED_TITLE: &str = "From the coordinator";

/// What the coordinator passed on to a lead, which Althar says as the lead reads it: by its role, or before roles, its
/// title.
pub fn relayed(title: &str, role: Option<&str>) -> bool {
    role == Some("relayed") || (role.is_none() && title.starts_with(RELAYED_TITLE))
}

/// How many seconds an agent's first word is waited for before the thread says how long it has been, and then that it's
/// longer than usual.
pub const WAIT_COUNTED: f64 = 3.0;
pub const WAIT_SLOW: f64 = 30.0;

pub fn tool_kind_of(kind: &str) -> ToolKind {
    match kind {
        "read" => ToolKind::Read,
        "edit" => ToolKind::Edit,
        "delete" => ToolKind::Delete,
        "move" => ToolKind::Move,
        "search" => ToolKind::Search,
        "execute" => ToolKind::Run,
        "think" => ToolKind::Think,
        "fetch" => ToolKind::Fetch,
        _ => ToolKind::Other,
    }
}

/// What a tool call does, in a word, before what it does it to: as it runs ("Running"), once done ("Ran"), and
/// otherwise, when it was declined, failed or stopped, the plain verb ("Run").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verb {
    pub plain: &'static str,
    pub running: &'static str,
    pub done: &'static str,
}

/// The verbs of a kind of tool call.
pub fn verbs(kind: ToolKind) -> Verb {
    let verbs = &words().app.conversation.thread.verbs;
    macro_rules! of {
        ($each:expr) => {
            Verb {
                plain: $each.plain,
                running: $each.running,
                done: $each.done,
            }
        };
    }
    match kind {
        ToolKind::Read => of!(verbs.read),
        ToolKind::List => of!(verbs.list),
        ToolKind::Search => of!(verbs.search),
        ToolKind::Edit => of!(verbs.edit),
        ToolKind::Create => of!(verbs.create),
        ToolKind::Delete => of!(verbs.delete),
        ToolKind::Move => of!(verbs.r#move),
        ToolKind::Run => of!(verbs.run),
        ToolKind::Think => of!(verbs.think),
        ToolKind::Fetch => of!(verbs.fetch),
        ToolKind::Mcp => of!(verbs.mcp),
        ToolKind::Agent => of!(verbs.agent),
        ToolKind::PullRequest => of!(verbs.pr),
        ToolKind::Comment => of!(verbs.comment),
        ToolKind::Push => of!(verbs.push),
        ToolKind::Skill => of!(verbs.skill),
        ToolKind::Other => of!(verbs.other),
    }
}

/// The verb for a tool call as it stands. A command that failed still ran: it says so, and the kit's red cross says how
/// it went.
pub fn verb_for(tool_kind: ToolKind, state: ToolState) -> &'static str {
    let verb = verbs(tool_kind);
    let ran =
        state == ToolState::Done || (state == ToolState::Failed && tool_kind == ToolKind::Run);
    if state == ToolState::Running {
        verb.running
    } else if ran {
        verb.done
    } else {
        verb.plain
    }
}

/// A tool call's status, as the kit's. One declined says so; one left running when its turn has ended was stopped with
/// it.
pub fn tool_state_of(status: &str, turn_running: bool, declined: bool) -> ToolState {
    if declined {
        return ToolState::Declined;
    }
    match status {
        "completed" => ToolState::Done,
        "failed" => ToolState::Failed,
        _ if turn_running => ToolState::Running,
        _ => ToolState::Cancelled,
    }
}

/// Who refused a call and why, in a few words for its row. The person's own refusal needs none.
pub fn declined_words(
    by: Option<ToolCallItemContentDeclinedBy>,
    why: Option<&str>,
) -> Option<String> {
    let text = &words().app.conversation.thread;
    let who = match by? {
        ToolCallItemContentDeclinedBy::Rules => text.refused_by_rules,
        ToolCallItemContentDeclinedBy::Coordinator => text.refused_by_coordinator,
        _ => return None,
    };
    let reason = why.map(|why| {
        let without = why.replace('`', "");
        without
            .strip_suffix('.')
            .unwrap_or(&without)
            .trim()
            .to_owned()
    });
    Some(match reason.filter(|reason| !reason.is_empty()) {
        Some(reason) => text.refused_why(who, &reason),
        None => who.to_owned(),
    })
}

/// What the lead is told of a command the person's Never rule refused, which Althar says under the call.
const REFUSED: &str = "Refused by your rule";

/// The words of a refusal by the person's own rule, where the call was one.
pub fn rule_refusal(
    declined_by: Option<ToolCallItemContentDeclinedBy>,
    declined_why: Option<&str>,
) -> Option<String> {
    (declined_by == Some(ToolCallItemContentDeclinedBy::Rules))
        .then_some(declined_why)
        .flatten()
        .filter(|why| why.starts_with(REFUSED))
        .map(str::to_owned)
}

/// A plan step's status, as the kit's. A step still in progress when its turn has ended waits for the next.
pub fn plan_state_of(status: &str, turn_running: bool) -> PlanState {
    if status == "completed" {
        PlanState::Done
    } else if status == "in_progress" && turn_running {
        PlanState::Running
    } else {
        PlanState::Queued
    }
}

/// A path inside the worktree, from the worktree; any other, whole.
fn within<'a>(path: &'a str, worktree: Option<&str>) -> &'a str {
    match worktree {
        Some(worktree) if path.starts_with(&format!("{worktree}/")) => &path[worktree.len() + 1..],
        _ => path,
    }
}

/// Words an agent's title may start with that say what it does, which the row's own verb says already.
const TITLE_VERBS: [&str; 14] = [
    "read", "write", "edit", "create", "delete", "move", "list", "search", "find", "fetch", "run",
    "open", "call", "use",
];

/// What a tool call acts on: the file it touches or the command it runs when it says, and otherwise its title. A title
/// that starts with a verb of its own ("Write hello.txt", Codex's "Run command") gives the rest, since the row's verb
/// comes from the call's kind. Any other title, such as a command Claude gives as its title ("grep -n ..."), is kept
/// whole.
pub fn target_of(content: &ToolCallItemContent, worktree: Option<&str>) -> String {
    if let Some(location) = content.locations.first() {
        return within(&location.path, worktree).to_owned();
    }
    if let Some(command) = &content.command {
        return content.label.clone().unwrap_or_else(|| command.clone());
    }
    let title = &content.title;
    let first = title
        .find(' ')
        .filter(|space| *space > 0)
        .map(|space| (space, title[..space].to_lowercase()));
    match first {
        Some((space, first)) if TITLE_VERBS.contains(&first.as_str()) => {
            title[space + 1..].to_owned()
        }
        _ => plain_title(title),
    }
}
