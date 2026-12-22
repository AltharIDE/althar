//! A permission call as the kit asks it, and its answer as the runtime takes it (`shared/calls/permissions.ts`,
//! ADR-018). The runtime says what an "always" would keep and the scopes each always holds for; the card offers those
//! and nothing else, so an Allow always that the always-ask list would override is never offered. The answer names only
//! the scope: the runtime keeps the rule it offered.

use althar_contract::{
    AllowedBy, AllowedByPatternMatch, AlwaysScope, AttentionRequest, AttentionRequestAlways,
    BoardCall, Irreversible, IrreversibleThrough as Through, RuleKind,
};
use althar_words::words;

use super::call_command::{Glance, title_of};
use super::mcp_servers::server_brand;
use crate::shared::words::Brand;

/// Each kind of request, as the scope of an always: "Yes, and always allow ___ in kestrel".
pub fn rule_kind_words(kind: RuleKind) -> &'static str {
    let kinds = words().errors.work.rule_kinds;
    match kind {
        RuleKind::DefaultBranch => kinds.default_branch,
        RuleKind::ForcePush => kinds.force_push,
        RuleKind::ManyBranches => kinds.many_branches,
        RuleKind::DeleteBranch => kinds.delete_branch,
        RuleKind::Deploy => kinds.deploy,
        RuleKind::Outside => kinds.outside,
        RuleKind::Speak => kinds.speak,
    }
}

/// `toolPhrase(server, tool)`: what an MCP call to a server's tool did, in plain words, from the tool's own name.
///
/// Althar's own tools read from the words' table in the renderer (`errors.tool.althar`); here they read from their
/// names, as any other server's do, until that table is a lookup.
pub fn tool_phrase(_server: &str, tool: &str) -> String {
    // A tool's own name as a phrase: `create_pull_request_review` is "Create pull request review".
    let mut spaced = String::new();
    let mut previous: Option<char> = None;
    for one in tool.chars() {
        if one.is_ascii_uppercase()
            && previous.is_some_and(|before| before.is_ascii_lowercase() || before.is_ascii_digit())
        {
            spaced.push(' ');
        }
        spaced.push(one);
        previous = Some(one);
    }
    let lowered = spaced.to_lowercase();
    let parts: Vec<&str> = lowered
        .split(|one: char| !one.is_ascii_lowercase() && !one.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .collect();
    let phrase = parts.join(" ");
    let mut chars = phrase.chars();
    match chars.next() {
        None => words().errors.tool.use_a_tool.to_string(),
        Some(first) => first.to_uppercase().chain(chars).collect(),
    }
}

/// What the person decides.
// kit: foundations/Decision once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decision {
    AllowOnce,
    AllowAlways,
    Deny,
    DenyAlways,
}

/// How far an always reaches.
// kit: foundations/PermissionScope once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionScope {
    Exact,
    Prefix,
    Kind,
}

fn to_scope(scope: AlwaysScope) -> PermissionScope {
    match scope {
        AlwaysScope::Exact => PermissionScope::Exact,
        AlwaysScope::Prefix => PermissionScope::Prefix,
        AlwaysScope::Kind => PermissionScope::Kind,
    }
}

fn from_scope(scope: PermissionScope) -> AlwaysScope {
    match scope {
        PermissionScope::Exact => AlwaysScope::Exact,
        PermissionScope::Prefix => AlwaysScope::Prefix,
        PermissionScope::Kind => AlwaysScope::Kind,
    }
}

/// The scopes each always holds for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scopes {
    pub allow_always: Vec<PermissionScope>,
    pub deny_always: Vec<PermissionScope>,
}

/// Where what can't be undone goes through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrreversibleThrough {
    Command {
        command: String,
    },
    Server {
        server: String,
        tool: String,
        brand: Option<Brand>,
    },
}

/// What can't be undone has its own card: the action, what stays, the words, where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrreversibleCard {
    pub verb: String,
    pub done: String,
    pub stays: String,
    pub words: Option<String>,
    pub through: IrreversibleThrough,
}

/// A permission call as the kit's card takes it (`PermissionRequest`): what it asks, why it waits, and the always answers
/// the runtime offers, by scope.
// kit: thread/PermissionRequest once ported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionRequest {
    pub id: String,
    pub what: String,
    pub cmd: String,
    pub why: Option<String>,
    pub prefix: Option<String>,
    pub kind: Option<String>,
    pub offers: Option<Vec<Decision>>,
    pub scopes: Option<Scopes>,
    pub irreversible: Option<IrreversibleCard>,
}

/// A call as its answers are made of it: a task's own, or one a board or the home lists.
#[derive(Clone, Copy)]
pub struct Asks<'a> {
    id: &'a str,
    title: &'a str,
    command: Option<&'a str>,
    reason: &'a str,
    always: Option<&'a AttentionRequestAlways>,
    irreversible: Option<&'a Irreversible>,
}

impl<'a> From<&'a AttentionRequest> for Asks<'a> {
    fn from(call: &'a AttentionRequest) -> Asks<'a> {
        Asks {
            id: &call.id,
            title: &call.title,
            command: call.command.as_deref(),
            reason: &call.reason,
            always: call.always.as_ref(),
            irreversible: call.irreversible.as_ref(),
        }
    }
}

impl<'a> From<&'a BoardCall> for Asks<'a> {
    fn from(call: &'a BoardCall) -> Asks<'a> {
        Asks {
            id: &call.id,
            title: &call.title,
            command: call.command.as_deref(),
            reason: &call.reason,
            always: call.always.as_ref(),
            irreversible: call.irreversible.as_ref(),
        }
    }
}

pub fn permission_of<'a>(
    call: impl Into<Asks<'a>>,
    glance: &dyn Fn(&str) -> Glance,
) -> PermissionRequest {
    let call = call.into();
    let always = call.always;
    let allow: Vec<AlwaysScope> = always.map(|one| one.allow.clone()).unwrap_or_default();
    let deny: Vec<AlwaysScope> = always.map(|one| one.deny.clone()).unwrap_or_default();
    let prefix = always.and_then(|one| one.prefix.clone());
    let kind = always.and_then(|one| one.kind);
    let what = title_of(call.title, call.command, glance).to_string();
    let cmd = call.command.unwrap_or(call.title).to_owned();
    // What can't be undone has its own card: the action, what stays, the words, where it goes; Not now or the action.
    if let Some(lasting) = call.irreversible {
        let through = match &lasting.through {
            Through::Command(through) => IrreversibleThrough::Command {
                command: through.command.clone(),
            },
            Through::Server(through) => IrreversibleThrough::Server {
                server: through.server.clone(),
                tool: tool_phrase(&through.server, &through.tool),
                brand: server_brand(&through.server),
            },
        };
        return PermissionRequest {
            id: call.id.to_owned(),
            what,
            cmd,
            why: None,
            prefix: None,
            kind: None,
            offers: None,
            scopes: None,
            irreversible: Some(IrreversibleCard {
                verb: lasting.verb.clone(),
                done: lasting.done.clone(),
                stays: lasting.stays.clone(),
                words: lasting.words.clone(),
                through,
            }),
        };
    }
    let mut offers = vec![Decision::AllowOnce];
    if !allow.is_empty() {
        offers.push(Decision::AllowAlways);
    }
    offers.push(Decision::Deny);
    if !deny.is_empty() {
        offers.push(Decision::DenyAlways);
    }
    PermissionRequest {
        id: call.id.to_owned(),
        what,
        cmd,
        why: Some(call.reason.to_owned()),
        prefix,
        kind: kind.map(|kind| rule_kind_words(kind).to_string()),
        offers: Some(offers),
        scopes: Some(Scopes {
            allow_always: allow.into_iter().map(to_scope).collect(),
            deny_always: deny.into_iter().map(to_scope).collect(),
        }),
        irreversible: None,
    }
}

/// What the person answered in the kit's card (`PermissionAnswer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionAnswer {
    AllowOnce,
    AllowAlways { scope: PermissionScope },
    Deny { note: String },
    DenyAlways { scope: PermissionScope },
}

/// An answer as the runtime takes it: allowed or refused, with what to do instead, and the scope of an always.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub allow: bool,
    pub reason: Option<String>,
    pub always: Option<AlwaysScope>,
}

pub fn reply_of(answer: &PermissionAnswer) -> Reply {
    match answer {
        PermissionAnswer::AllowOnce => Reply {
            allow: true,
            reason: None,
            always: None,
        },
        PermissionAnswer::AllowAlways { scope } => Reply {
            allow: true,
            reason: None,
            always: Some(from_scope(*scope)),
        },
        PermissionAnswer::Deny { note } => Reply {
            allow: false,
            reason: (!note.is_empty()).then(|| note.clone()),
            always: None,
        },
        PermissionAnswer::DenyAlways { scope } => Reply {
            allow: false,
            reason: None,
            always: Some(from_scope(*scope)),
        },
    }
}

/// The rule that let a request through, in words.
pub fn rule_words_of(rule: &AllowedBy) -> String {
    let text = words().app.conversation.permissions;
    match rule {
        AllowedBy::Kind(rule) => rule_kind_words(rule.kind).to_string(),
        AllowedBy::Pattern(rule) if rule.r#match == AllowedByPatternMatch::Exact => {
            text.exact.to_string()
        }
        AllowedBy::Pattern(rule) => text.prefix(&rule.pattern),
    }
}

/// How long a call has waited, in the words a person uses: "40 min", "2 h 5 min". `now` is a time in milliseconds since
/// the epoch.
pub fn waited_for(since: &str, now: i64) -> String {
    let text = words().app.conversation.permissions;
    let since = since
        .parse::<jiff::Timestamp>()
        .map_or(now, |at| at.as_millisecond());
    let minutes = ((now - since).div_euclid(60_000)).max(1);
    let hours = minutes / 60;
    if hours == 0 {
        text.minutes(minutes as f64)
    } else if minutes % 60 == 0 {
        text.hours(hours as f64)
    } else {
        text.hours_minutes(hours as f64, (minutes % 60) as f64)
    }
}

/// What a call that waits while the person is away says: how long, and where else it reached them. Nothing for one that
/// reached no other device, which waits where the person is looking.
pub fn waited_words(
    created_at: &str,
    reached: Option<&althar_contract::AttentionRequestReached>,
    now: i64,
) -> Option<String> {
    let reached = reached?;
    let at = reached
        .at
        .parse::<jiff::Timestamp>()
        .map(|at| {
            at.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%H:%M")
                .to_string()
        })
        .unwrap_or_default();
    Some(words().app.conversation.permissions.waiting(
        &waited_for(created_at, now),
        &reached.device,
        &at,
    ))
}
