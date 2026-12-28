//! What GitLab requires before a merge request merges (DEV-204): the project's settings (a pipeline that must succeed, threads
//! that must be resolved, a merge method that needs the branch up to date, merge trains), the merge request's approvals and, on
//! Premium, its approval rules (a code owner's among them), its reviewers' states, and its own merge status, which names only
//! the first thing in its way: whatever else it names is said in GitLab's words.

use crate::json::Num;
use crate::model::{HostNeed, HostNeedKind, MergeRules, NeedState, RequiredChecks};
use crate::shape::shape;

shape! {
    /// A project's settings.
    pub struct ProjectRules {
        pipeline("only_allow_merge_if_pipeline_succeeds")?: Option<bool>,
        resolved("only_allow_merge_if_all_discussions_are_resolved")?: Option<bool>,
        merge_method?: Option<String>,
        merge_trains_enabled?: Option<bool>,
    }

    /// The merge request itself.
    pub struct RequestRules {
        detailed_merge_status?: String,
        resolved("blocking_discussions_resolved")?: Option<bool>,
        // Asked for with `include_diverged_commits_count`.
        diverged("diverged_commits_count")?: Option<Num>,
        merge_when_pipeline_succeeds?: Option<bool>,
    }

    /// Someone, by the name they go by.
    pub struct Username { username: String }

    /// Someone who approved.
    pub struct Approver { user: Username }

    /// Its approvals.
    pub struct ApprovalsAnswer {
        approvals_required?: Option<Num>,
        approvals_left?: Option<Num>,
        approved_by?: Option<Vec<Approver>>,
    }

    /// One of Premium's approval rules; a code owner's, by its type.
    pub struct ApprovalRule {
        rule_type?: String,
        name?: String,
        approved?: bool,
        approvals_required?: Option<Num>,
        eligible_approvers?: Option<Vec<Username>>,
    }

    /// Premium's approval rules.
    pub struct ApprovalStateAnswer { rules: Vec<ApprovalRule> }

    /// A reviewer, and where their review stands.
    pub struct ReviewerAnswer {
        user: Username,
        state?: String,
    }
}

/// All that is read of a merge request for its rules.
pub struct GitLabKnown {
    /// Its project's settings.
    pub project: ProjectRules,
    /// Itself.
    pub request: RequestRules,
    /// Its approvals; none where they couldn't be read.
    pub approvals: Option<ApprovalsAnswer>,
    /// Its approval rules; none where the tier has none, or they couldn't be read.
    pub state: Option<ApprovalStateAnswer>,
    /// Its reviewers; none where they couldn't be read.
    pub reviewers: Option<Vec<ReviewerAnswer>>,
}

/// Merge statuses another line says, or that hold nothing back: whatever else a status names is said in GitLab's words.
const SAID_ELSEWHERE: [&str; 14] = [
    "mergeable",
    "checking",
    "unchecked",
    "preparing",
    "approvals_syncing",
    "ci_must_pass",
    "ci_still_running",
    "conflict",
    "draft_status",
    "not_open",
    "not_approved",
    "requested_changes",
    "discussions_not_resolved",
    "need_rebase",
];

/// What GitLab says of a merge status no line says, in its own words where its documentation has them.
fn other(status: &str) -> &str {
    match status {
        "merge_request_blocked" => "Blocked by another merge request",
        "jira_association_missing" => "The title or description must name a Jira issue",
        "external_status_checks" => "External status checks must pass",
        "locked_paths" => "Paths locked by others must be unlocked",
        "locked_lfs_files" => "LFS files locked by others must be unlocked",
        "security_policy_violations" => "Security policies must be satisfied",
        "merge_time" => "Can’t merge before its set time",
        "commits_status" => "Its source branch must exist and have commits",
        "broken_status" => "Can’t merge because of a potential conflict",
        status => status,
    }
}

/// A count GitLab gave, or none as 0.
fn count(said: Option<Option<Num>>) -> f64 {
    said.flatten().map_or(0.0, |Num(count)| count)
}

fn approvals_of(known: &GitLabKnown, status: &str, pending: &[String]) -> Option<HostNeed> {
    let not_approved = status == "not_approved";
    let Some(approvals) = &known.approvals else {
        return not_approved.then(|| HostNeed::new(HostNeedKind::Approvals, NeedState::Unmet));
    };
    let (required, left) = (
        count(approvals.approvals_required),
        count(approvals.approvals_left),
    );
    if required <= 0.0 && left <= 0.0 && !not_approved {
        return None;
    }
    let met = left == 0.0 && !not_approved;
    let by = approvals.approved_by.iter().flatten().flatten();
    let by: Vec<String> = by.map(|one| one.user.username.clone()).collect();
    let state = match (met, pending.is_empty()) {
        (true, _) => NeedState::Met,
        (false, false) => NeedState::Waiting,
        (false, true) => NeedState::Unmet,
    };
    Some(HostNeed {
        have: Some(Num::from(by.len())),
        need: (required > 0.0).then_some(Num(required)),
        who: Some(if met || pending.is_empty() {
            by
        } else {
            pending.to_vec()
        }),
        ..HostNeed::new(HostNeedKind::Approvals, state)
    })
}

fn owners_of(known: &GitLabKnown) -> Option<HostNeed> {
    let rules = known.state.iter().flat_map(|state| &state.rules);
    let owned = |rule: &&ApprovalRule| {
        rule.rule_type.as_deref() == Some("code_owner") && count(rule.approvals_required) > 0.0
    };
    let owners: Vec<&ApprovalRule> = rules.filter(owned).collect();
    if owners.is_empty() {
        return None;
    }
    let waiting = owners.iter().filter(|rule| rule.approved != Some(true));
    let waiting: Vec<_> = waiting.collect();
    if waiting.is_empty() {
        return Some(HostNeed::new(HostNeedKind::CodeOwners, NeedState::Met));
    }
    let mut who: Vec<String> = Vec::new();
    for one in waiting
        .iter()
        .flat_map(|rule| rule.eligible_approvers.iter().flatten().flatten())
    {
        if !who.contains(&one.username) {
            who.push(one.username.clone());
        }
    }
    Some(HostNeed {
        who: Some(who),
        ..HostNeed::new(HostNeedKind::CodeOwners, NeedState::Waiting)
    })
}

/// Changes asked for hold it back where GitLab says so; mergeable, they don't; held back for another reason, GitLab, which says
/// one at a time, doesn't say whether they do too.
fn changes_asked(known: &GitLabKnown, status: &str, needs_more: bool) -> Option<HostNeed> {
    let reviewers = known.reviewers.iter().flatten();
    let asked = reviewers.filter(|one| one.state.as_deref() == Some("requested_changes"));
    let by: Vec<String> = asked.map(|one| one.user.username.clone()).collect();
    let need = |state| HostNeed::new(HostNeedKind::ChangesRequested, state);
    if status == "requested_changes" {
        return Some(HostNeed {
            who: (!by.is_empty()).then_some(by),
            ..need(NeedState::Unmet)
        });
    }
    if !by.is_empty() {
        return (status != "mergeable").then(|| HostNeed {
            who: Some(by),
            ..need(NeedState::Unknown)
        });
    }
    let read = known.reviewers.as_ref();
    let said = read.is_some_and(|reviewers| !reviewers.is_empty() || needs_more);
    said.then(|| need(NeedState::Met))
}

/// Fast-forward and semi-linear merges need the branch on its target's head: GitLab says how far it has gone apart.
fn up_to_date(known: &GitLabKnown, status: &str) -> Option<HostNeed> {
    let method = known.project.merge_method.iter().flatten().next();
    let strict = matches!(method.map(String::as_str), Some("ff" | "rebase_merge"));
    if !strict && status != "need_rebase" {
        return None;
    }
    let diverged = known.request.diverged.flatten();
    let apart = diverged.is_some_and(|Num(commits)| commits > 0.0);
    let need = |state| HostNeed::new(HostNeedKind::UpToDate, state);
    Some(if status == "need_rebase" || apart {
        HostNeed {
            have: diverged.filter(|commits| *commits != Num(0.0)),
            ..need(NeedState::Unmet)
        }
    } else if diverged == Some(Num(0.0)) {
        need(NeedState::Met)
    } else {
        need(NeedState::Unknown)
    })
}

/// What a merge request needs to merge on GitLab, from all that is read of it.
pub fn gitlab_rules_of(known: &GitLabKnown) -> MergeRules {
    let GitLabKnown {
        project, request, ..
    } = known;
    let status = request.detailed_merge_status.as_deref().unwrap_or_default();
    let reviewers = known.reviewers.iter().flatten();
    let pending = reviewers.filter(|one| matches!(one.state.as_deref(), None | Some("unreviewed")));
    let pending: Vec<String> = pending.map(|one| one.user.username.clone()).collect();

    let mut needs: Vec<HostNeed> = Vec::new();
    needs.extend(approvals_of(known, status, &pending));
    needs.extend(owners_of(known));
    needs.extend(changes_asked(known, status, !needs.is_empty()));
    let unresolved = status == "discussions_not_resolved";
    if project.resolved.flatten() == Some(true) || unresolved {
        let state = match request.resolved.flatten() {
            _ if unresolved => NeedState::Unmet,
            Some(false) => NeedState::Unmet,
            Some(true) => NeedState::Met,
            None => NeedState::Unknown,
        };
        needs.push(HostNeed::new(HostNeedKind::Conversations, state));
    }
    needs.extend(up_to_date(known, status));
    if project.merge_trains_enabled.flatten() == Some(true) {
        let state = if request.merge_when_pipeline_succeeds.flatten() == Some(true) {
            NeedState::Waiting
        } else {
            NeedState::Met
        };
        needs.push(HostNeed::new(HostNeedKind::MergeQueue, state));
    }
    if !status.is_empty() && !SAID_ELSEWHERE.contains(&status) {
        needs.push(HostNeed {
            said: Some(other(status).to_owned()),
            ..HostNeed::new(HostNeedKind::Other, NeedState::Unmet)
        });
    }
    MergeRules {
        // A pipeline that must succeed holds every job to it, less those allowed to fail; without, none is required.
        required_checks: match project.pipeline.flatten() {
            Some(true) => RequiredChecks::All,
            Some(false) => RequiredChecks::Named(Vec::new()),
            None => RequiredChecks::Unknown,
        },
        needs,
        can_bypass_queue: None,
    }
}
