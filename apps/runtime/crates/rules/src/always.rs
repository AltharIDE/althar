//! What an "always" answer to a request would keep in the project's rules (ADR-018), and what an ask is counted as.

use serde::{Deserialize, Serialize, Serializer};

use crate::context::{
    CommandRule, Decision, Kept, Match, ProjectRuleSet, RuleContext, RuleId, Verdict,
};
use crate::decide::{credentials_reason, decide};
use crate::js::{self, pattern::patterns};
use crate::kinds::Line;
use crate::named::{command_rule, starts_as};
use crate::places::secret_of;
use crate::reader::{Trust, reader_words_reason};
use crate::request::{COMMAND_KEPT, PermissionRequest};
use crate::shell::{INTERPRETERS, name_of, only_redirects};
use crate::system::{Asked, Machine};

patterns! {
    /// A subcommand's name.
    SUBCOMMAND = new(r"^[a-z][a-z-]{0,22}[a-z0-9]?$");
}

/// How far an "always" answer reaches (ADR-018).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlwaysScope {
    /// This exact command.
    Exact,
    /// Commands that start the same way.
    Prefix,
    /// The kind it is.
    Kind,
}

impl AlwaysScope {
    /// Every scope, the narrowest first.
    pub const ALL: [AlwaysScope; 3] = [AlwaysScope::Exact, AlwaysScope::Prefix, AlwaysScope::Kind];
}

/// What an "always" answer says of what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlwaysDecision {
    /// Let through.
    Allow,
    /// Never allowed.
    Never,
}

/// A rule an "always" answer keeps: a kind, or a command by how it starts or exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AlwaysRule {
    /// A kind.
    Kind {
        /// What it says.
        decision: AlwaysDecision,
        /// Which.
        kind: RuleId,
    },
    /// A command.
    Command {
        /// What it says.
        decision: AlwaysDecision,
        /// How it starts, or the line.
        pattern: String,
        /// How it is met.
        #[serde(rename = "match")]
        matches: Match,
    },
}

/// The project's rules with an always rule among them.
fn with_always(mut project: ProjectRuleSet, rule: &AlwaysRule) -> ProjectRuleSet {
    match rule {
        AlwaysRule::Kind { decision, kind } => match decision {
            AlwaysDecision::Allow => project.allow.push(*kind),
            AlwaysDecision::Never => project.never.push(*kind),
        },
        AlwaysRule::Command {
            decision,
            pattern,
            matches,
        } => project.commands.push(CommandRule {
            pattern: pattern.clone(),
            decision: match decision {
                AlwaysDecision::Allow => Decision::Allow,
                AlwaysDecision::Never => Decision::Never,
            },
            matches: *matches,
        }),
    }
    project
}

/// Whether an always rule would hold for a request under the rules as the context has them: an allow rule only where it
/// would let it through, a never rule where it would refuse it.
pub fn holds(
    request: &PermissionRequest,
    context: &RuleContext,
    rule: &AlwaysRule,
    machine: &Machine,
) -> bool {
    let project = context.project.clone().unwrap_or_else(ProjectRuleSet::mvp);
    let context = RuleContext {
        project: Some(with_always(project, rule)),
        ..context.clone()
    };
    let verdict = decide(request, &context, machine);
    let (AlwaysRule::Kind { decision, .. } | AlwaysRule::Command { decision, .. }) = rule;
    match decision {
        AlwaysDecision::Allow => matches!(verdict, Verdict::Allow { rules: Some(_) }),
        AlwaysDecision::Never => matches!(verdict, Verdict::Deny { .. }),
    }
}

/// What an "always" answer to a request would keep in the project's rules, and the scopes each answer holds for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Always {
    /// The command, as an exact rule keeps it; none where it runs none, or is too long to keep.
    pub command: Option<String>,
    /// How its command starts, as a rule by its start keeps it; none where nothing reads as one.
    pub prefix: Option<String>,
    /// The kind it is, the first the rules found.
    pub kind: Option<RuleId>,
    /// The scopes an allow rule would let it through by next time; none where something else keeps it for the person.
    pub allow: Vec<AlwaysScope>,
    /// The scopes a never rule would refuse it by.
    pub deny: Vec<AlwaysScope>,
}

/// Programs whose first word is a subcommand: without one, how a command starts says too little to keep.
const SUBCOMMANDED: [&str; 17] = [
    "git", "npm", "pnpm", "yarn", "bun", "npx", "bunx", "pnpx", "uvx", "docker", "kubectl",
    "cargo", "go", "uv", "deno", "make", "just",
];

/// How a command starts, as a rule would keep it: its program by name, and its subcommand where it has one (`git status`,
/// `bun test`), or the script an interpreter runs (`node scripts/build.js`). None where only the program would be left of
/// a tool with subcommands, which says too little: `git -C sub status`.
fn prefix_of(words: &[String]) -> Option<String> {
    let name = name_of(js::word(words, 0));
    let next = words.get(1);
    if name.is_empty() {
        return None;
    }
    if INTERPRETERS.contains(&name) {
        return next
            .filter(|next| !next.starts_with('-'))
            .map(|next| format!("{name} {next}"));
    }
    match next.filter(|next| SUBCOMMAND.test(next)) {
        Some(next) => Some(format!("{name} {next}")),
        None => (!SUBCOMMANDED.contains(&name)).then(|| name.to_owned()),
    }
}

/// What Allow always and Deny always would keep for a request that waits (ADR-018), and the scopes each would hold for: an
/// allow rule only where it would let this request through next time, and a never rule where it would refuse it. The
/// command an always is about is the first that keeps the line for the person, else the first that runs something.
/// Nothing for a request that would take too much to read.
pub fn always_of(request: &PermissionRequest, context: &RuleContext, machine: &Machine) -> Always {
    let asked = Asked::of(machine);
    let mut always = offered(request, context, &asked);
    if asked.effort.is_over() {
        return Always::default();
    }
    let scopes = |decision| {
        AlwaysScope::ALL
            .into_iter()
            .filter(|scope| {
                always_rule_of(&always, decision, *scope)
                    .is_some_and(|rule| holds(request, context, &rule, machine))
            })
            .collect()
    };
    (always.allow, always.deny) = (scopes(AlwaysDecision::Allow), scopes(AlwaysDecision::Never));
    always
}

/// What there is to keep of a request, whatever would hold.
fn offered(request: &PermissionRequest, context: &RuleContext, asked: &Asked<'_>) -> Always {
    let effort = &asked.effort;
    let line = Line::of(context, asked);
    let text = request.network_host().unwrap_or_else(|| {
        if request.runs() {
            js::trim(&request.command()).to_owned()
        } else {
            String::new()
        }
    });
    let kind = line.kept_of(request).iter().find_map(|each| each.rule);
    let commands = if request.runs() {
        line.each_command(&text).commands
    } else {
        Vec::new()
    };
    let commands: Vec<_> = commands
        .iter()
        .filter(|each| js::word(&each.words, 0) != "cd" && !only_redirects(&each.words))
        .collect();
    let named = |words: &[String]| {
        let rules = context
            .project
            .as_ref()
            .map_or(&[][..], |project| &project.commands);
        rules.iter().any(|rule| {
            rule.decision != Decision::Allow
                && !rule.is_exact()
                && starts_as(&rule.pattern, words, effort)
        })
    };
    let subject = commands
        .iter()
        .find(|each| !each.kinds.is_empty() || named(&each.words))
        .or_else(|| {
            commands
                .iter()
                .find(|each| reader_words_reason(&each.words, Trust::None).is_some())
        })
        .or(commands.first());
    Always {
        prefix: subject.and_then(|each| prefix_of(&each.words)),
        kind,
        command: (!text.is_empty() && js::len(&text) <= COMMAND_KEPT).then_some(text),
        ..Always::default()
    }
}

/// The rule an "always" by a scope would keep, by the words a call was offered: none where it has none for that scope.
pub fn always_rule_of(
    always: &Always,
    decision: AlwaysDecision,
    scope: AlwaysScope,
) -> Option<AlwaysRule> {
    let command = |pattern: &Option<String>, matches| {
        pattern.clone().map(|pattern| AlwaysRule::Command {
            decision,
            pattern,
            matches,
        })
    };
    match scope {
        AlwaysScope::Exact => command(&always.command, Match::Exact),
        AlwaysScope::Prefix => command(&always.prefix, Match::Prefix),
        AlwaysScope::Kind => always.kind.map(|kind| AlwaysRule::Kind { decision, kind }),
    }
}

/// The rule an "always" answer keeps, of those its card offered: none for a scope it didn't offer, whatever words it has.
pub fn remembered_of(
    always: &Always,
    decision: AlwaysDecision,
    scope: AlwaysScope,
) -> Option<AlwaysRule> {
    let offered = match decision {
        AlwaysDecision::Allow => &always.allow,
        AlwaysDecision::Never => &always.deny,
    };
    let offered = offered.contains(&scope);
    offered.then(|| always_rule_of(always, decision, scope))?
}

/// What an ask or a refusal is counted as (ADR-071), so the person sees which mostly get worked around.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TallyKind {
    /// One of the project's kinds.
    Rule(RuleId),
    /// What the rules can't read.
    Unclear,
    /// A command the project named.
    Command,
    /// Credentials and keys, which no project can change.
    Credentials,
    /// The code host's, which none can change either.
    CodeHost,
    /// What a role that only reads may not do.
    Reader,
    /// The rest: a project that asks about everything.
    Other,
}

impl Serialize for TallyKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let name = match self {
            TallyKind::Rule(rule) => return rule.serialize(serializer),
            TallyKind::Unclear => "unclear",
            TallyKind::Command => "command",
            TallyKind::Credentials => "credentials",
            TallyKind::CodeHost => "code-host",
            TallyKind::Reader => "reader",
            TallyKind::Other => "other",
        };
        serializer.serialize_str(name)
    }
}

impl TallyKind {
    /// Every kind, in the order the TypeScript lists them.
    pub fn all() -> impl Iterator<Item = TallyKind> {
        RuleId::ALL.into_iter().map(TallyKind::Rule).chain([
            TallyKind::Unclear,
            TallyKind::Command,
            TallyKind::Credentials,
            TallyKind::CodeHost,
            TallyKind::Reader,
            TallyKind::Other,
        ])
    }
}

/// What an ask or a refusal of a task's request is counted as: what decided it, in the order [`decide`] meets them, the
/// firmest of the kinds it is; [`TallyKind::Other`] for one that would take too much to read.
pub fn tally_kind_of(
    request: &PermissionRequest,
    context: &RuleContext,
    machine: &Machine,
) -> TallyKind {
    let asked = Asked::of(machine);
    let kind = tallied(request, context, &asked);
    if asked.effort.is_over() {
        return TallyKind::Other;
    }
    kind
}

fn tallied(request: &PermissionRequest, context: &RuleContext, asked: &Asked<'_>) -> TallyKind {
    let effort = &asked.effort;
    let line = Line::of(context, asked);
    let system = &line.places().system;
    let network = request.network_host();
    let text = network
        .clone()
        .or_else(|| request.runs().then(|| request.command()));
    let credentials = network.is_none()
        && text
            .as_deref()
            .is_some_and(|text| credentials_reason(text, system, effort).is_some());
    if credentials || secret_of(request, context, system, asked).is_some() {
        return TallyKind::Credentials;
    }
    let commands = context
        .project
        .as_ref()
        .map_or(&[][..], |project| &project.commands);
    if text.is_some_and(|text| command_rule(&text, commands, system, effort).is_some()) {
        return TallyKind::Command;
    }
    let found = line.kept_of(request);
    let firmest: Option<&Kept> = found
        .iter()
        .find(|each| each.irreversible)
        .or(found.first());
    match firmest {
        None => TallyKind::Other,
        Some(kept) => kept.rule.map_or(TallyKind::Unclear, TallyKind::Rule),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// packages/runtime/tests/policy/permissions/allowAlways.test.ts, "the rule an always answer keeps".
    #[test]
    fn keeps_the_rule_offered_and_none_that_wasnt() {
        use AlwaysDecision::{Allow, Never};
        use AlwaysScope::{Exact, Kind, Prefix};
        let always = Always {
            command: Some("make deploy".to_owned()),
            prefix: Some("make deploy".to_owned()),
            kind: Some(RuleId::Deploy),
            allow: vec![Exact, Prefix],
            deny: vec![Exact, Prefix, Kind],
        };
        let command = |matches| AlwaysRule::Command {
            decision: Allow,
            pattern: "make deploy".to_owned(),
            matches,
        };
        assert_eq!(
            remembered_of(&always, Allow, Exact),
            Some(command(Match::Exact))
        );
        assert_eq!(
            remembered_of(&always, Allow, Prefix),
            Some(command(Match::Prefix))
        );
        let never = AlwaysRule::Kind {
            decision: Never,
            kind: RuleId::Deploy,
        };
        assert_eq!(remembered_of(&always, Never, Kind), Some(never));
        assert_eq!(remembered_of(&always, Allow, Kind), None);
        // Nor one whose words it hasn't, whatever it says it offers.
        let bare = Always {
            command: None,
            prefix: None,
            kind: None,
            allow: AlwaysScope::ALL.to_vec(),
            deny: Vec::new(),
        };
        for scope in AlwaysScope::ALL {
            assert_eq!(remembered_of(&bare, Allow, scope), None);
        }
    }
}
