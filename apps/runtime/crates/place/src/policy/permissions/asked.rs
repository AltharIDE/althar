//! A request as it is asked: read as the rules read it, digested, and the words its refusal or its allowing is said in.

use althar_agents::connection::{Decided, DecidedBy, PermissionDecision, PermissionRequest};
use althar_kit::js::patterns;
use althar_record::fields;
use althar_record::json::{Json, sha256_hex};
use althar_rules::context::{AllowRule, Verdict, say_allow_rule};
use althar_rules::json::Json as RulesJson;
use althar_rules::request::{McpCall, PermissionRequest as Read, ToolKind};
use serde::{Deserialize, Serialize};

use super::RequestContext;

patterns! {
    NAMED = new(r"^The project's rules never allow (`[^`]+`)\.$");
    KIND = new(r"^The project's rules never allow ([^`]+)\.$");
}

/// A request, and all that is worked out of it once.
pub(super) struct Asked {
    pub context: RequestContext,
    pub request: PermissionRequest,
    /// As the rules read it.
    pub read: Read,
    pub request_id: String,
    /// What it does, digested: a decision is tied to exactly this action.
    pub digest: String,
}

impl Asked {
    pub fn of(context: RequestContext, request: PermissionRequest, request_id: String) -> Self {
        let read = request_read(&request);
        let digest = action_digest(&request, &read);
        Self {
            context,
            request,
            read,
            request_id,
            digest,
        }
    }

    /// Whether it runs a command, or may: where its shell is and the branch checked out matter to it.
    pub fn runs(&self) -> bool {
        matches!(self.read.kind, ToolKind::Execute | ToolKind::Other)
    }
}

/// The name a value of one word is written by.
pub(super) fn word(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(word)) => word,
        _ => "other".to_owned(),
    }
}

/// A value as the record writes it.
pub(super) fn json(value: &impl Serialize) -> Json {
    serde_json::to_value(value).map_or(Json::Null, Json::from)
}

/// An agent's request as the rules read it. A kind of tool they don't know is read as any other, which may run something.
pub fn request_read(request: &PermissionRequest) -> Read {
    let input = request.raw_input.as_ref();
    Read {
        title: request.title.clone(),
        kind: ToolKind::deserialize(json_of(&request.kind)).unwrap_or(ToolKind::Other),
        raw_input: input.map(|input| RulesJson::deserialize(input).unwrap_or_default()),
        paths: request.paths.clone(),
        mcp: request.mcp.as_ref().map(|call| McpCall {
            server: call.server.clone(),
            tool: call.tool.clone(),
        }),
        althar: request.althar.clone(),
    }
}

fn json_of(value: &impl Serialize) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// A digest of what the action does (`actionDigest`).
pub fn action_digest(request: &PermissionRequest, read: &Read) -> String {
    let paths = read.every_path().into_iter().map(Json::from).collect();
    let input = request.raw_input.clone().map_or(Json::Null, Json::from);
    let does = fields! {
        "kind" => json(&request.kind),
        "title" => request.title.as_str(),
        "command" => read.command(),
        "paths" => Json::List(paths),
        "rawInput" => input,
    };
    sha256_hex(&does.text())
}

/// What the person's own Never rule refused says, in the words the lead is given as the tool's result and the thread shows
/// under the call: "Refused by your rule `rm -rf ~/Library`." Nothing asked and nothing waited: Never is the person's
/// answer given ahead. Any other refusal keeps the words it was given.
pub fn refused_words(reason: &str) -> String {
    if let Some([_, Some(named)]) = NAMED.exec(reason) {
        return format!("Refused by your rule {named}.");
    }
    match KIND.exec(reason) {
        Some([_, Some(kind)]) => format!("Refused by your rule against {kind}."),
        _ => reason.to_owned(),
    }
}

/// What the rules answered, as the decision sent, with the allow rules that did, where they did, and the revision they are
/// in.
#[derive(Clone, Debug)]
pub(super) struct Settled {
    pub decision: PermissionDecision,
    pub cited: Option<Cited>,
}

/// The project's allow rules that answered, and the revision of the rules they are in.
#[derive(Clone, Debug)]
pub(super) struct Cited {
    pub rules: Vec<AllowRule>,
    pub policy_id: String,
}

/// An allowing, and why.
pub(super) fn allowed(reason: impl Into<String>) -> PermissionDecision {
    PermissionDecision {
        decision: Decided::Allow,
        reason: Some(reason.into()),
        decided_by: None,
    }
}

/// A refusal by the rules, and why.
pub(super) fn refused(reason: impl Into<String>) -> PermissionDecision {
    PermissionDecision {
        decision: Decided::Reject,
        reason: Some(reason.into()),
        decided_by: Some(DecidedBy::Rules),
    }
}

/// What the rules answer where they settle a request themselves: refused with why, or allowed, by the allow rules that did
/// where they did. None for what they leave to the person or the coordinator.
pub(super) fn settled(verdict: &Verdict, policy_id: &str) -> Option<Settled> {
    let rules = match verdict {
        Verdict::Ask { .. } | Verdict::Judge { .. } => return None,
        Verdict::Deny { reason } => {
            return Some(Settled {
                decision: refused(refused_words(reason)),
                cited: None,
            });
        }
        Verdict::Allow { rules } => rules.clone().unwrap_or_default(),
    };
    Some(match rules.first() {
        None => Settled {
            decision: allowed("Allowed by the project rules."),
            cited: None,
        },
        Some(first) => Settled {
            decision: allowed(format!("Always allowed: {}.", say_allow_rule(first))),
            cited: Some(Cited {
                policy_id: policy_id.to_owned(),
                rules,
            }),
        },
    })
}
