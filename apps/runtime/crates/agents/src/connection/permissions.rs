//! What an agent asks leave for, Althar's decision, and the option that carries it out (ADR-007).

use agent_client_protocol_schema::v1::{PermissionOptionKind, RequestPermissionRequest, ToolKind};
use serde::{Deserialize, Serialize};

use super::events::{Decided, PermissionScope};
use crate::json::Fields;
use crate::registry::{AllowScope, PermissionMeanings};
use crate::servers::{McpCall, althar_tool_of, mcp_call_in_input, mcp_call_of};
use serde_json::Value;

/// An answer the agent offers to its request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    /// What it is answered by.
    pub option_id: String,
    /// What the agent calls it.
    pub name: String,
    /// What it does.
    pub kind: PermissionOptionKind,
}

/// What an agent asks leave for.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    /// The session it is asked in.
    pub session_id: String,
    /// The tool call it is about.
    pub tool_call_id: String,
    /// What the call says it does.
    pub title: String,
    /// What kind of tool it calls.
    pub kind: ToolKind,
    /// What the tool is called with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    /// The files the action touches, as the agent reported them.
    pub paths: Vec<String>,
    /// How it may be answered.
    pub options: Vec<PermissionOption>,
    /// The person's MCP server and tool it calls, where it is a call to one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpCall>,
    /// The tool of Althar's own server it calls, by its name there (`draft_review`), where it is one: from the name the
    /// agent gives the tool, never from a title a command could have. Claude Code's bridge titles such a call
    /// `althar: draft_review` and names it only in `_meta` (claude-agent-acp 0.113.0), so a title alone doesn't say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub althar: Option<String>,
}

impl PermissionRequest {
    /// A command Althar would run for a session's agent, asked for as the agent's own would be (`askPermission`,
    /// packages/runtime/src/sessions/sessions.ts): the rules, or the person on a card, allow it this once or don't.
    pub fn for_command(session_id: &str, tool_call_id: String, command: &str) -> Self {
        let option = |id: &str, name: &str, kind| PermissionOption {
            option_id: id.to_owned(),
            name: name.to_owned(),
            kind,
        };
        Self {
            session_id: session_id.to_owned(),
            tool_call_id,
            title: command.to_owned(),
            kind: ToolKind::Execute,
            raw_input: Some(serde_json::json!({ "command": command })),
            paths: Vec::new(),
            options: vec![
                option("allow", "Allow", PermissionOptionKind::AllowOnce),
                option("reject", "Reject", PermissionOptionKind::RejectOnce),
            ],
            mcp: None,
            althar: None,
        }
    }
}

/// Who decided, where it wasn't the person on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecidedBy {
    /// The coordinator.
    Coordinator,
    /// The project's rules.
    Rules,
}

/// Althar's decision. A refusal by the project's rules or the coordinator is explained in the refused call's own result
/// where the agent reads it there (`PermissionMeanings::reason_in_band`), else at the next turn boundary, even when the
/// provider's rejection carries on: the agent's own message says only that the person refused.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDecision {
    /// What it is.
    pub decision: Decided,
    /// Why.
    #[serde(default)]
    pub reason: Option<String>,
    /// Who by; none is the person's answer on a card.
    #[serde(default)]
    pub decided_by: Option<DecidedBy>,
}

/// A refusal, who by and why, as it is said: `refusal_said` to the agent, alone where the person reads why a turn
/// stopped.
pub fn refusal_line(title: &str, decided: &PermissionDecision) -> String {
    let why = match decided.reason.as_deref() {
        None | Some("") => String::new(),
        Some(reason) => format!(": {}", reason.strip_suffix('.').unwrap_or(reason)),
    };
    match decided.decided_by {
        Some(DecidedBy::Rules) => format!("Althar's rules refused this ({title}){why}."),
        Some(DecidedBy::Coordinator) => format!("{title} was not allowed by the coordinator{why}."),
        None => format!("The person declined {title}{why}."),
    }
}

/// What an agent is told when a request was refused and its provider could not say who by or why.
pub fn refusal_said(title: &str, decided: &PermissionDecision) -> String {
    format!("{} Carry on without it.", refusal_line(title, decided))
}

/// What was sent back for a decision: an option (and how far it reaches), or a cancelled request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionAnswer {
    /// The option; none cancels the request.
    pub option_id: Option<String>,
    /// How far it reaches.
    pub scope: Option<PermissionScope>,
    /// The agent stops its turn on this answer.
    pub stops_turn: bool,
}

impl PermissionAnswer {
    fn cancels() -> Self {
        Self {
            option_id: None,
            scope: None,
            stops_turn: true,
        }
    }

    fn picks(option: &str, scope: PermissionScope, stops_turn: bool) -> Self {
        Self {
            option_id: Some(option.to_owned()),
            scope: Some(scope),
            stops_turn,
        }
    }
}

/// The option Althar sends for a decision (ADR-007). Never an "always" option: the agent could remember it, and later
/// requests would stop reaching Althar.
///
/// - Allow: an option for this action; failing that, one for the rest of the turn; failing that, the request is
///   cancelled.
/// - Reject: an option that skips the action and carries on, the one the agent's entry says it takes (`carry_on`) where
///   none is offered; failing that, one that stops the turn; failing that, the request is cancelled, which also stops
///   it.
pub fn answer_for(
    options: &[PermissionOption],
    decision: Decided,
    meanings: &PermissionMeanings,
) -> PermissionAnswer {
    if decision == Decided::Allow {
        let scope_of = |option: &PermissionOption| {
            let once =
                || (option.kind == PermissionOptionKind::AllowOnce).then_some(AllowScope::Once);
            let said = meanings.allow_scopes.get(&option.option_id).copied();
            said.or_else(once)
        };
        let reaching = |scope: AllowScope| options.iter().find(|one| scope_of(one) == Some(scope));
        let once = reaching(AllowScope::Once).map(|option| (option, PermissionScope::Once));
        let turn = || reaching(AllowScope::Turn).map(|option| (option, PermissionScope::Turn));
        return match once.or_else(turn) {
            Some((option, scope)) => PermissionAnswer::picks(&option.option_id, scope, false),
            None => PermissionAnswer::cancels(),
        };
    }
    let rejections = || {
        let once = |option: &&PermissionOption| option.kind == PermissionOptionKind::RejectOnce;
        let ids = options.iter().filter(once);
        ids.map(|option| &option.option_id)
    };
    let stops = |id: &String| meanings.reject_and_stop.contains(id);
    let carries_on = rejections()
        .find(|id| meanings.reject_and_continue.contains(id))
        .or_else(|| rejections().find(|id| !stops(id)))
        // The one it takes, offered or not, before one that would end its turn.
        .or(meanings.carry_on.as_ref());
    if let Some(id) = carries_on {
        return PermissionAnswer::picks(id, PermissionScope::Once, false);
    }
    match rejections().find(|id| stops(id)) {
        Some(id) => PermissionAnswer::picks(id, PermissionScope::Once, true),
        None => PermissionAnswer::cancels(),
    }
}

/// Whether a tool call's `_meta` names its tool, as Claude Code's bridge does for an MCP tool (`claudeCode.toolName`).
fn has_tool_name(meta: Option<&Fields>) -> bool {
    let named = meta.and_then(|meta| meta.get("claudeCode")?.get("toolName"));
    named.is_some_and(Value::is_string)
}

/// What an agent asks leave for, out of its request.
pub fn permission_request(params: RequestPermissionRequest) -> PermissionRequest {
    let call = params.tool_call;
    let (meta, said) = (call.meta.as_ref(), call.fields);
    let title = said.title.unwrap_or_default();
    let input = said.raw_input;
    let kind = said.kind.unwrap_or(ToolKind::Other);
    // A command's title is its text, which could read as a tool's name: only a call that isn't one is named by its title.
    // Codex's bridge asks for an MCP call as `execute` too, and says it in the input it shapes (`mcp_call_in_input`).
    let command = kind == ToolKind::Execute
        && !has_tool_name(meta)
        && mcp_call_in_input(input.as_ref()).is_none();
    let althar = (!command)
        .then(|| althar_tool_of(&title, meta, input.as_ref()))
        .flatten();
    let paths = said.locations.unwrap_or_default();
    PermissionRequest {
        session_id: params.session_id.to_string(),
        tool_call_id: call.tool_call_id.to_string(),
        kind,
        paths: paths
            .into_iter()
            .map(|location| location.path.to_string_lossy().into_owned())
            .collect(),
        options: params
            .options
            .into_iter()
            .map(|option| PermissionOption {
                option_id: option.option_id.to_string(),
                name: option.name,
                kind: option.kind,
            })
            .collect(),
        mcp: mcp_call_of(&title, meta, input.as_ref()),
        althar,
        title,
        raw_input: input,
    }
}
