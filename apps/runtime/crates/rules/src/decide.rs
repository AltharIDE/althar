//! What the rules answer a permission request (ADR-013), and one a session's sandbox holds (ADR-071).

use serde::{Deserialize, Serialize};

use crate::code_host::host_refused_reason;
use crate::context::{
    CommandRule, Decision, Kept, Mode, ProjectRuleSet, RuleContext, RuleId, Verdict,
};
use crate::effort::Effort;
use crate::js;
use crate::json::Json;
use crate::kinds::Line;
use crate::named::{allowed_by, command_rule, firmest, host_rule};
use crate::places::{credential_reason, secret_of};
use crate::request::{PermissionRequest, ToolKind};
use crate::shell::{commands_in, line_readings, readings, reads_web, unwrap};
use crate::system::{Asked, Machine, System};

/// The rule of the project's a command line, or a host, meets by how a command starts or by a host it names.
pub(crate) fn named_rule<'a>(
    text: &str,
    project: &'a ProjectRuleSet,
    system: &System,
    effort: &Effort,
) -> Option<&'a CommandRule> {
    let met = [
        command_rule(text, &project.commands, system, effort),
        host_rule(text, &project.commands, system, effort),
    ];
    firmest(met.into_iter().flatten().collect())
}

/// Why a command line reads credentials.
pub(crate) fn credentials_reason(
    text: &str,
    system: &System,
    effort: &Effort,
) -> Option<&'static str> {
    line_readings(text, system, effort)
        .iter()
        .flat_map(|line| &line.commands)
        .flat_map(|words| readings(&unwrap(words)))
        .find_map(|words| credential_reason(&words, effort))
}

/// Why a command line is refused, whoever asks: it reads credentials, approves the agent's own work or widens its access.
fn refused_reason(text: &str, system: &System, effort: &Effort) -> Option<&'static str> {
    credentials_reason(text, system, effort).or_else(|| {
        line_readings(text, system, effort)
            .iter()
            .flat_map(|line| &line.commands)
            .find_map(|words| {
                let runs = || commands_in(words, effort);
                host_refused_reason(words, effort).or_else(|| {
                    runs()
                        .iter()
                        .find_map(|each| host_refused_reason(each, effort))
                })
            })
    })
}

/// Why what can't be undone asks with everything allowed, in the card's one line.
fn even_allowed(reason: &str) -> String {
    reason.replacen(" always asks", " asks even with everything allowed", 1)
}

fn never_allows(rule: &str) -> Verdict {
    Verdict::deny(format!("The project's rules never allow {rule}."))
}

fn asks_before(rule: &CommandRule) -> String {
    format!(
        "The project's rules ask before `{}`.",
        js::trim(&rule.pattern)
    )
}

/// The first kind of what was found that the project never allows, refused.
fn never_kind(found: &[Kept], project: &ProjectRuleSet) -> Option<Verdict> {
    found
        .iter()
        .find_map(|each| each.rule.filter(|kind| project.never.contains(kind)))
        .map(|kind| never_allows(kind.words()))
}

/// Refused where the project never allows a rule it names.
fn never_named(named: Option<&CommandRule>) -> Option<Verdict> {
    named
        .filter(|rule| rule.decision == Decision::Never)
        .map(|rule| never_allows(&format!("`{}`", js::trim(&rule.pattern))))
}

/// Decides a permission request from the rules and the project's (ADR-013). Secret protections come first: no one reads
/// credentials, in the keychain or in the files people keep them in. A request can be several kinds at once (`git push
/// --force origin main` is a force push and a push to the default branch), and every kind counts. Then, in order:
///
/// - what the project never allows is refused: any kind it is, or a command the project named;
/// - with everything allowed, opaque commands run; visible irreversible operations and the person's own Ask rules ask;
/// - a kind on the always-ask list, or a command the project asks about, is held for the person, whatever else would
///   answer;
/// - what could lose work or a secret asks the person where the project would otherwise have the coordinator judge it or
///   let a read through, unless its kind is always allowed;
/// - what would ask otherwise (what the rules can't tell, or, where the project asks about everything or has the
///   coordinator decide, anything but reads and changes to the task's own files, which every agent's sandbox keeps) is let
///   through where the project's allow rules cover it (ADR-018), saying which;
/// - where the coordinator decides, it judges the rest of that, but for what the rules can't tell (ADR-019);
/// - the rest of that waits for the person;
/// - anything else is allowed.
///
/// A request that would take too much to read is refused.
pub fn decide(request: &PermissionRequest, context: &RuleContext, machine: &Machine) -> Verdict {
    let asked = Asked::of(machine);
    let project = context.project.clone().unwrap_or_else(ProjectRuleSet::mvp);
    let verdict = decided(request, context, &project, &asked);
    if asked.effort.is_over() {
        return Verdict::too_much();
    }
    verdict
}

fn decided(
    request: &PermissionRequest,
    context: &RuleContext,
    project: &ProjectRuleSet,
    asked: &Asked<'_>,
) -> Verdict {
    let effort = &asked.effort;
    let line = Line::of(context, asked);
    let system = &line.places().system;
    let network = request.network_host();
    // A network request meets the person's named rules by its host, as a command meets them by its words.
    let named = if let Some(host) = &network {
        named_rule(host, project, system, effort)
    } else if request.runs() {
        let command = request.command();
        // Explicit credential reads are refused, wherever they appear in the command; approving the agent's own work or
        // widening access too, whoever asks.
        if let Some(refused) = refused_reason(&command, system, effort) {
            return Verdict::deny(refused);
        }
        named_rule(&command, project, system, effort)
    } else {
        None
    };
    // Nor the files people keep keys and sign-ins in, whatever the request does with them.
    if let Some(secret) = secret_of(request, context, system, asked) {
        return Verdict::deny(secret);
    }
    if let Some(never) = never_named(named) {
        return never;
    }
    let found = line.kept_of(request);
    if context.read_only && found.iter().any(|each| each.rule == Some(RuleId::Outside)) {
        return Verdict::deny("This command visibly writes outside the coordinator's folder.");
    }
    if let Some(never) = never_kind(&found, project) {
        return never;
    }
    if project.mode == Mode::Allow {
        return with_everything_allowed(request, named, &line);
    }
    let on_list = |each: &Kept| each.rule.is_some_and(|kind| project.ask.contains(&kind));
    let asks = found
        .iter()
        .find(|each| each.rule.is_none() || on_list(each))
        .map(|each| each.reason.as_str());
    // What always asks waits for the person, whatever the allow rules say.
    if let Some(reason) = asks
        && found.iter().any(on_list)
    {
        return Verdict::ask(reason, true);
    }
    if let Some(named) = named {
        return Verdict::ask(asks.map_or_else(|| asks_before(named), str::to_owned), true);
    }
    // What could lose work or a secret is the person's to answer, not the coordinator's, unless they always allow its kind;
    // where the project lets the rest through ("Allowed"), a kind taken off the always-ask list is the person's own choice.
    // Not for a kind that is more than that: allowing writes outside the worktree isn't allowing `rm -rf` of the person's
    // checkout, as writes outside are mostly harmless.
    let floor = found.iter().find(|each| {
        each.irreversible
            && match each.rule {
                None | Some(RuleId::Outside) => true,
                Some(kind) => project.mode != Mode::Rules && !project.allow.contains(&kind),
            }
    });
    if let Some(floor) = floor {
        return Verdict::ask(&floor.reason, false);
    }
    // Reads, and changes to the task's own files, go through, as they would in any agent's sandbox.
    let routine = request.kind.looks()
        || (request.kind.changes() && found.is_empty())
        || (network.is_none() && project.web && found.is_empty() && reads_web(&request.command()));
    let reason = match (asks, project.mode) {
        (Some(reason), _) => reason,
        (None, Mode::Coordinator) if !routine => {
            "The coordinator decides within the project rules."
        }
        (None, Mode::Ask) if !routine => {
            "This project asks you before anything an agent does beyond the task's own files."
        }
        _ => return Verdict::ALLOW,
    };
    // An allow rule answers before anyone is asked, the coordinator too: no judgment is spent on what a rule covers.
    if let Some(rules) = allowed_by(request, &line, project, &found) {
        return Verdict::Allow { rules: Some(rules) };
    }
    // What the rules can't tell waits for the person; the rest the coordinator judges, where the project has it decide.
    if asks.is_none() && project.mode == Mode::Coordinator {
        return Verdict::Judge {
            reason: reason.to_owned(),
        };
    }
    Verdict::ask(reason, false)
}

/// What can't be undone from the task still asks, where the rules read it as that: allowing everything is for what the
/// person could take back if it went wrong, and trusts the agent with what the rules can't read. The person's own Ask me
/// holds with everything allowed too: it is their answer given ahead (ADR-097).
fn with_everything_allowed(
    request: &PermissionRequest,
    named: Option<&CommandRule>,
    line: &Line<'_>,
) -> Verdict {
    if let Some(lasting) = line.lasting_of(request) {
        return Verdict::ask(even_allowed(&lasting.reason), false);
    }
    match named {
        Some(rule) if rule.decision == Decision::Ask => Verdict::ask(asks_before(rule), true),
        _ => Verdict::ALLOW,
    }
}

/// How a session's sandbox holds its shell commands: what runs outside it from the start, and whether a command may ask to.
///
/// Where one holds them (ADR-071), it is the boundary, not a line's words: a command it holds runs without the rules
/// reading what it does, whatever the line is, a loop, `$(…)`, a heredoc or a script. What it can't do there it can't do at
/// all: write outside the task's worktree or the coordinator's folder, read where the person keeps keys, read a secret
/// file. What crosses (a command that runs outside it, an edit outside, a host it asks for) still meets the rules as it did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    /// The commands that run outside it from the start, by how they start (Claude Code's `excludedCommands`).
    pub outside: Vec<String>,
    /// Whether a request may ask to run outside it (`dangerouslyDisableSandbox`); the coordinator's never may.
    pub unsandboxed: bool,
}

/// Whether a request is a shell command its session's sandbox holds: one that doesn't ask to run outside it, where it may,
/// and of whose commands none starts as one that runs outside from the start. A line runs outside only where every command
/// in it does, but one is enough to read it.
pub fn runs_inside(request: &PermissionRequest, hold: &Hold) -> bool {
    let command = request
        .given_command()
        .filter(|command| !js::trim(command).is_empty() && request.kind == ToolKind::Execute);
    let Some(command) = command else {
        return false;
    };
    if hold.unsandboxed && request.field("dangerouslyDisableSandbox") == Some(&Json::Bool(true)) {
        return false;
    }
    // `&&` and `||` part a line; a lone `&` doesn't.
    let runs_outside = command
        .replace("&&", "\n")
        .replace("||", "\n")
        .split([';', '|', '\n', '(', ')'])
        .map(|part| js::single_spaced(js::trim(part)))
        .any(|part| {
            hold.outside.iter().any(|start| {
                part.strip_prefix(start.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
            })
        });
    !runs_outside
}

/// Decides a shell command its session's sandbox holds (ADR-071). Nothing is read for what it does but what the person and
/// the irreversible list said: a command they never allow, or a kind they never allow that the line plainly is, is refused;
/// a command they ask about asks; and an operation that can't be undone still asks, sandbox or not (ADR-097). Approving
/// the agent's own work or widening access is refused. The rest runs, but a line that would take too much to read.
pub fn decide_inside(
    request: &PermissionRequest,
    context: Option<&RuleContext>,
    machine: &Machine,
) -> Verdict {
    let asked = Asked::of(machine);
    let verdict = inside(request, context, &asked);
    if asked.effort.is_over() {
        return Verdict::too_much();
    }
    verdict
}

fn inside(
    request: &PermissionRequest,
    context: Option<&RuleContext>,
    asked: &Asked<'_>,
) -> Verdict {
    let effort = &asked.effort;
    let system = asked.machine.system(
        context.and_then(|context| context.platform),
        context.and_then(|context| context.home.as_deref()),
    );
    let command = request.command();
    if let Some(refused) = refused_reason(&command, &system, effort) {
        return Verdict::deny(refused);
    }
    let Some(context) = context else {
        return Verdict::ALLOW;
    };
    if let Some(secret) = secret_of(request, context, &system, asked) {
        return Verdict::deny(secret);
    }
    let Some(project) = &context.project else {
        return Verdict::ALLOW;
    };
    let named = named_rule(&command, project, &system, effort);
    if let Some(never) = never_named(named) {
        return never;
    }
    let line = Line::of(context, asked);
    if let Some(never) = never_kind(&line.command_kinds(&command), project) {
        return never;
    }
    // The irreversible list asks in every role, sandbox or not (ADR-097).
    with_everything_allowed(request, named, &line)
}
