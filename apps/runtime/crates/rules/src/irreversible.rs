//! What of a request can't be undone, as the rules read it (ADR-067), and what the ask card says of it (ADR-097): its kind
//! as Rules lists it, the action on its button, what can't be taken back in one line, the words it would post, and where
//! the call goes. Only for what the rules read as that; a request kept for the person for another reason (a command the
//! project asks about, what the rules can't tell) keeps the card it has.

use serde::Serialize;

use crate::context::{RuleContext, RuleId, any_lasting};
use crate::kinds::{AS_ROOT_REASON, Line};
use crate::mcp::{McpKind, mcp_act_of};
use crate::request::PermissionRequest;
use crate::system::{Asked, Machine};

/// The kind a request is, and why it asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LastingKept {
    /// The kind.
    pub rule: RuleId,
    /// Why it asks.
    pub reason: String,
}

/// What can't be undone in a request, as the rules read it: the kind it is and why it asks, for the card that says so; none
/// where nothing in it is that, or only what the rules can't tell.
pub fn lasting_kept(
    request: &PermissionRequest,
    context: &RuleContext,
    machine: &Machine,
) -> Option<LastingKept> {
    let asked = Asked::of(machine);
    let found = Line::of(context, &asked).kept_of(request);
    if asked.effort.is_over() {
        return None;
    }
    found.into_iter().find_map(|each| {
        each.plainly_lasting().map(|rule| LastingKept {
            rule,
            reason: each.reason,
        })
    })
}

/// Whether a request is, as the rules read it, one of what can't be undone from the task (ADR-067): what a lead's git guard
/// stops, and what the person's yes lets past it. Never one that would take too much to read, which gets no pass.
pub fn lasting(request: &PermissionRequest, context: &RuleContext, machine: &Machine) -> bool {
    let asked = Asked::of(machine);
    let found = Line::of(context, &asked).kept_of(request);
    any_lasting(&found) && !asked.effort.is_over()
}

/// Where a call that can't be undone goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Through {
    /// To a tool of one of the person's MCP servers.
    Mcp {
        /// The server.
        server: String,
        /// The tool.
        tool: String,
    },
    /// Through a command.
    Command {
        /// The command.
        command: String,
    },
}

/// What the ask card says of a request that can't be undone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Irreversible {
    /// Its kind, as Rules lists it.
    pub kind: McpKind,
    /// The action, on its button.
    pub verb: String,
    /// What it did, once done.
    pub done: String,
    /// What can't be taken back.
    pub stays: String,
    /// The words it would post.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Where it goes.
    pub through: Through,
}

/// What a command of each kind is, as its card says it: its kind, its action, what it did, and what stays.
fn command_card(rule: RuleId, branch: &str) -> (McpKind, String, String, String) {
    let (kind, verb, done, stays) = match rule {
        RuleId::DefaultBranch => {
            return (
                McpKind::History,
                format!("Push to {branch}"),
                format!("Pushed to {branch}."),
                format!("It’s in {branch}’s history at once; only a revert takes it out."),
            );
        }
        RuleId::ForcePush => (
            McpKind::History,
            "Force push",
            "Force pushed.",
            "What was on the remote branch is gone for everyone who shares it.",
        ),
        RuleId::ManyBranches => (
            McpKind::History,
            "Push them all",
            "Pushed.",
            "Every branch and tag it names changes on the remote at once.",
        ),
        RuleId::DeleteBranch => (
            McpKind::History,
            "Delete it",
            "Deleted.",
            "Commits that are on no other branch go with it.",
        ),
        RuleId::Outside => (
            McpKind::History,
            "Go ahead",
            "Done.",
            "It may be the only copy, and it doesn’t go to the Bin.",
        ),
        RuleId::Deploy => (
            McpKind::Publish,
            "Publish",
            "Published.",
            "It reaches everyone at once, and what went out stays out.",
        ),
        RuleId::Speak => (
            McpKind::Speak,
            "Post it",
            "Posted.",
            "Everyone watching it is told at once; it can’t be called back.",
        ),
    };
    (kind, verb.to_owned(), done.to_owned(), stays.to_owned())
}

/// The card's words for a request the rules read as what can't be undone; none for any other.
pub fn irreversible_of(
    request: &PermissionRequest,
    context: &RuleContext,
    machine: &Machine,
) -> Option<Irreversible> {
    let lasting = lasting_kept(request, context, machine)?;
    if let Some(call) = &request.mcp {
        let act = mcp_act_of(call, request.raw_input.as_ref());
        return Some(Irreversible {
            kind: act.kind?,
            stays: act.stays?,
            verb: act.verb,
            done: format!("{}.", act.done),
            words: act.words,
            through: Through::Mcp {
                server: act.server,
                tool: act.tool,
            },
        });
    }
    let through = Through::Command {
        command: request.command(),
    };
    // As root on a worker: it changes the machine itself.
    if lasting.reason == AS_ROOT_REASON {
        let worker = context.worker.as_deref().unwrap_or("the worker");
        return Some(Irreversible {
            kind: McpKind::History,
            verb: "Run it as root".to_owned(),
            done: "Ran as root.".to_owned(),
            stays: format!("It changes {worker} itself, for every task and user on it."),
            words: None,
            through,
        });
    }
    let (kind, verb, done, stays) = command_card(lasting.rule, &context.default_branch);
    Some(Irreversible {
        kind,
        verb,
        done,
        stays,
        words: None,
        through,
    })
}
