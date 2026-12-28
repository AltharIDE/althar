//! What a lead's sandbox lets through from the start (`upFront`, packages/runtime/src/policy/permissions/permissions.ts).

use althar_rt_store::{ActError, Lane};
use althar_rules::context::{Decision, ProjectRuleSet, RuleContext, Verdict};
use althar_rules::decide::decide;
use althar_rules::hosts::host_of;
use althar_rules::json::Json;
use althar_rules::reach::with_edits;
use althar_rules::request::{PermissionRequest, ToolKind};
use althar_rules::system::Machine;

use super::Permissions;
use crate::policy::rules::{Edits, ProjectRules, SandboxEdits};

/// What a sandbox lets through from the start: the commands that run outside it, which still ask and meet the rules, the
/// hosts reached without asking, those never reached, and where it may write besides its worktree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub commands: Vec<String>,
    pub hosts: Vec<String>,
    pub denied_hosts: Vec<String>,
    pub writes: Vec<String>,
}

fn is_host(text: &str) -> bool {
    host_of(text).as_deref() == Some(text)
}

/// Whether the rules let a request for a host through without the person or the coordinator; never a wildcard, which would
/// let through hosts under it that the rules ask about or refuse.
fn reached(host: &str, rules: &RuleContext, machine: &Machine) -> bool {
    let named = ("host".to_owned(), Json::String(host.to_owned()));
    let request = PermissionRequest {
        title: host.to_owned(),
        kind: ToolKind::Other,
        raw_input: Some(Json::Object([named].into_iter().collect())),
        paths: Vec::new(),
        mcp: None,
        althar: None,
    };
    is_host(host) && matches!(decide(&request, rules, machine), Verdict::Allow { .. })
}

/// What a lead's sandbox lets through from the start under these rules: what `worked_out` found in its folders, with the
/// person's edits.
pub fn up_front(
    worked_out: &Reach,
    edits: Option<&SandboxEdits>,
    project: &ProjectRuleSet,
    rules: &RuleContext,
    machine: &Machine,
) -> Reach {
    let rules = RuleContext {
        project: Some(project.clone()),
        ..rules.clone()
    };
    let edited = |found: &[String], edits: Option<&Edits>| match edits {
        Some(edits) => with_edits(found, &edits.added, &edits.removed),
        None => with_edits(found, &[], &[]),
    };
    let commands = edits.and_then(|edits| edits.commands.as_ref());
    let hosts = edits.and_then(|edits| edits.hosts.as_ref());
    // The open network does not undo a host the person explicitly put in Never.
    let denied = project.commands.iter().filter_map(|rule| {
        let pattern = althar_kit::js::trim(&rule.pattern).to_lowercase();
        let host = pattern.strip_prefix("*.").unwrap_or(&pattern);
        (rule.decision == Decision::Never && is_host(host)).then_some(pattern)
    });
    Reach {
        commands: edited(&worked_out.commands, commands),
        hosts: (edited(&worked_out.hosts, hosts).into_iter())
            .filter(|host| reached(host, &rules, machine))
            .collect(),
        denied_hosts: denied.collect(),
        writes: worked_out.writes.clone(),
    }
}

impl Permissions {
    /// What a lead's sandbox lets through from the start, as its session starts, from what was worked out of its folders
    /// (`workedOutReach`). A change to the rules applies from the lead's next session.
    pub async fn up_front(
        &self,
        project_id: &str,
        task_id: Option<&str>,
        rules: RuleContext,
        worked_out: Reach,
    ) -> Result<Reach, ActError> {
        let shared = &self.shared;
        let edits: Option<SandboxEdits> = {
            let now: ProjectRules = shared.policies.current(project_id).await?.rules;
            now.sandbox
        };
        let project = shared.rules_now(project_id, task_id).await?.project;
        let machine = shared.parts.machine.clone();
        let work = move || up_front(&worked_out, edits.as_ref(), &project, &rules, &machine);
        Ok(shared.parts.cpu.run(Lane::Interactive, work).await)
    }
}
