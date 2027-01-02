//! What GitHub requires before a pull request merges (DEV-204), read in one GraphQL call: how GitHub sums it up
//! (`mergeStateStatus`, `reviewDecision`), the branch protection anyone who can read the repository sees (`refUpdateRule`),
//! who is asked to review and who approved, its review threads, its commits' signatures, and which of its head's checks are
//! required. The branch's rulesets come from REST (`/rules/branches/…`), asked by ETag, so an unchanged answer costs
//! nothing. Whether the branch must be up to date is said by its rulesets, by GitHub's own BEHIND, or, for classic
//! protection, by its required checks' `strict`, which only an admin may read: for anyone else it is unknown, until GitHub
//! says BEHIND.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::{Fields, Num};
use crate::model::{HostNeed, HostNeedKind, MergeMethod, MergeRules, NeedState, RequiredChecks};
use crate::shape::{Misread, Shape, needed, shape};

/// The pull request's merge requirements. `full` false leaves out what an older Enterprise Server may not know: its branch
/// protection (`refUpdateRule`), its merge queue, and which checks are required.
pub(super) fn merge_rules_query(full: bool) -> String {
    let when = |said: &'static str| if full { said } else { "" };
    let queue = when("isMergeQueueEnabled isInMergeQueue viewerCanMergeAsAdmin");
    let protection = when(
        "baseRef { refUpdateRule { requiredApprovingReviewCount requiredStatusCheckContexts requiresCodeOwnerReviews
        requiresConversationResolution requiresLinearHistory requiresSignatures } }",
    );
    let required = when("isRequired(pullRequestNumber: $number)");
    format!(
        "query($owner: String!, $name: String!, $number: Int!) {{
  repository(owner: $owner, name: $name) {{
    pullRequest(number: $number) {{
      isDraft mergeStateStatus reviewDecision {queue}
      {protection}
      reviewRequests(first: 50) {{
        nodes {{ asCodeOwner requestedReviewer {{ __typename ... on User {{ login }} ... on Bot {{ login }} ... on Mannequin {{ login }} ... on Team {{ combinedSlug }} }} }}
      }}
      latestOpinionatedReviews(first: 50, writersOnly: true) {{ nodes {{ state author {{ login }} }} }}
      reviewThreads(first: 100) {{ totalCount nodes {{ isResolved }} }}
      commits(first: 100) {{ totalCount nodes {{ commit {{ signature {{ isValid }} }} }} }}
      head: commits(last: 1) {{
        nodes {{ commit {{ statusCheckRollup {{ contexts(first: 100) {{ nodes {{
          __typename
          ... on CheckRun {{ name status conclusion {required} }}
          ... on StatusContext {{ context state {required} }}
        }} }} }} }} }}
      }}
    }}
  }}
}}"
    )
}

/// A GraphQL list: each one it could give, null for one it couldn't.
#[derive(Clone, Debug, PartialEq)]
pub struct Nodes<T>(Vec<Option<T>>);

impl<T> Nodes<T> {
    fn each(&self) -> impl Iterator<Item = &T> {
        self.0.iter().flatten()
    }
}

impl<T: Shape> Shape for Nodes<T> {
    fn named() -> String {
        "object".to_owned()
    }

    fn is(value: &Value) -> bool {
        value.is_object()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let none = Fields::new();
        needed(value.as_object().unwrap_or(&none), "nodes").map(Self)
    }
}

shape! {
    pub struct Login { login: String }

    pub struct Reviewer {
        login?: String,
        combined_slug("combinedSlug")?: String,
    }

    pub struct RefUpdateRule {
        approving("requiredApprovingReviewCount")?: Option<Num>,
        contexts("requiredStatusCheckContexts")?: Option<Vec<Option<String>>>,
        code_owners("requiresCodeOwnerReviews")?: bool,
        conversations("requiresConversationResolution")?: bool,
        linear("requiresLinearHistory")?: bool,
        signatures("requiresSignatures")?: bool,
    }

    /// A check of a commit's rollup: a check run, or a status.
    pub struct Context {
        typename("__typename")?: String,
        name?: String,
        status?: Option<String>,
        conclusion?: Option<String>,
        context?: String,
        state?: Option<String>,
        is_required("isRequired")?: bool,
    }

    pub struct BaseRef {
        rule("refUpdateRule")?: Option<RefUpdateRule>,
    }

    pub struct ReviewRequest {
        as_code_owner("asCodeOwner"): bool,
        reviewer("requestedReviewer"): Option<Reviewer>,
    }

    pub struct Opinion {
        state: String,
        author: Option<Login>,
    }

    pub struct Thread { is_resolved("isResolved"): bool }

    pub struct Threads {
        total("totalCount"): Num,
        nodes: Vec<Option<Thread>>,
    }

    pub struct Signature { is_valid("isValid"): bool }
    pub struct SignedCommit { signature: Option<Signature> }
    pub struct CommitNode { commit: SignedCommit }
    pub struct Commits {
        total("totalCount"): Num,
        nodes: Vec<Option<CommitNode>>,
    }

    pub struct Rollup { contexts: Nodes<Context> }
    pub struct HeadCommit { rollup("statusCheckRollup"): Option<Rollup> }
    pub struct HeadNode { commit: HeadCommit }

    /// What GitHub says of a pull request's merge requirements.
    pub struct PullRules {
        is_draft("isDraft"): bool,
        merge_state("mergeStateStatus"): String,
        decision("reviewDecision")?: Option<String>,
        queue_enabled("isMergeQueueEnabled")?: bool,
        in_queue("isInMergeQueue")?: bool,
        as_admin("viewerCanMergeAsAdmin")?: bool,
        base("baseRef")?: Option<BaseRef>,
        requests("reviewRequests")?: Option<Nodes<ReviewRequest>>,
        opinions("latestOpinionatedReviews")?: Option<Nodes<Opinion>>,
        threads("reviewThreads"): Threads,
        commits: Commits,
        head: Nodes<HeadNode>,
    }

    pub(super) struct PullRulesIn { pull("pullRequest"): Option<PullRules> }
    pub(super) struct PullRulesAnswer { repository: Option<PullRulesIn> }

    /// One of the rules of the rulesets that apply to a branch, as `/rules/branches/{branch}` lists them.
    pub struct RulesetRule {
        kind("type"): String,
        parameters?: Option<Fields>,
    }
}

impl PullRules {
    fn rule(&self) -> Option<&RefUpdateRule> {
        self.base.as_ref()?.as_ref()?.rule.as_ref()?.as_ref()
    }

    /// Whether its branch's protection names checks that must pass.
    pub(super) fn has_required_checks(&self) -> bool {
        let contexts = self.rule().and_then(|rule| rule.contexts.as_ref());
        contexts.is_some_and(|contexts| contexts.iter().flatten().next().is_some())
    }
}

/// What a branch's rulesets require of a pull request into it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rulesets {
    /// How many approvals.
    pub approvals: Num,
    /// A code owner's review.
    pub code_owners: bool,
    /// Every conversation resolved.
    pub conversations: bool,
    /// The checks that must pass.
    pub checks: Vec<String>,
    /// The branch up to date.
    pub strict: bool,
    /// Every commit signed.
    pub signatures: bool,
    /// No merge commit.
    pub linear: bool,
    /// A merge queue.
    pub queue: bool,
}

/// What the rules of a branch's rulesets require, together: the most approvals any asks, every check any names.
pub fn rulesets_of(rules: &[RulesetRule]) -> Rulesets {
    let of =
        |kind: &str| -> Vec<&RulesetRule> { rules.iter().filter(|r| r.kind == kind).collect() };
    let parameters = |rule: &RulesetRule| rule.parameters.clone().flatten().unwrap_or_default();
    let pulls: Vec<Fields> = of("pull_request").into_iter().map(parameters).collect();
    let checks: Vec<Fields> = of("required_status_checks")
        .into_iter()
        .map(parameters)
        .collect();
    let says =
        |all: &[Fields], name: &str| all.iter().any(|one| one.get(name) == Some(&true.into()));
    let approvals = pulls
        .iter()
        .filter_map(|one| one.get("required_approving_review_count")?.as_f64())
        .fold(0.0, f64::max);
    let named = |one: &Fields| -> Vec<String> {
        let listed = one.get("required_status_checks").and_then(Value::as_array);
        let context = |check: &Value| Some(check.get("context")?.as_str()?.to_owned());
        listed.into_iter().flatten().filter_map(context).collect()
    };
    Rulesets {
        approvals: Num(approvals),
        code_owners: says(&pulls, "require_code_owner_review"),
        conversations: says(&pulls, "required_review_thread_resolution"),
        checks: checks.iter().flat_map(named).collect(),
        strict: says(&checks, "strict_required_status_checks_policy"),
        signatures: !of("required_signatures").is_empty(),
        linear: !of("required_linear_history").is_empty(),
        queue: !of("merge_queue").is_empty(),
    }
}

althar_kit::js::patterns! {
    /// The fields of `merge_rules_query` an older Enterprise Server may not know: one it rejects for is asked without them.
    NEWER_FIELDS = new(r"refUpdateRule|isMergeQueueEnabled|isInMergeQueue|isRequired");
}

/// Whether a server's refusal names a field it is too old to know.
pub(super) fn names_newer_fields(message: &str) -> bool {
    NEWER_FIELDS.test(message)
}

impl Context {
    /// Whether it passed, as GitHub counts it toward a merge: skipped and neutral do.
    fn passed(&self) -> bool {
        let said = |field: &Option<Option<String>>| field.clone().flatten().unwrap_or_default();
        if self.typename.as_deref() == Some("StatusContext") {
            return said(&self.state) == "SUCCESS";
        }
        let conclusion = said(&self.conclusion);
        said(&self.status) == "COMPLETED"
            && matches!(conclusion.as_str(), "SUCCESS" | "SKIPPED" | "NEUTRAL")
    }

    fn name(&self) -> &str {
        let name = self.name.as_deref().or(self.context.as_deref());
        name.unwrap_or_default()
    }
}

/// The same names, each once, in the order they first came.
pub(super) fn unique(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut once = Vec::new();
    for name in names {
        if !once.contains(&name) {
            once.push(name);
        }
    }
    once
}

/// Who reviews of a verdict are by, each once.
fn by_verdict(opinions: &[&Opinion], state: &str) -> Vec<String> {
    let said = opinions.iter().filter(|one| one.state == state);
    unique(said.filter_map(|one| Some(one.author.as_ref()?.login.clone())))
}

/// Who a review is asked of, by the name GitHub shows: a person's or app's login, a team as org/team.
fn reviewers<'a>(requests: impl Iterator<Item = &'a ReviewRequest>) -> Vec<String> {
    let named = |one: &ReviewRequest| {
        let reviewer = one.reviewer.as_ref()?;
        let name = reviewer.combined_slug.as_ref().or(reviewer.login.as_ref());
        name.cloned()
    };
    unique(requests.filter_map(named))
}

/// What is known of a pull request and its branch, for what merging it needs.
pub struct Known<'a> {
    /// What GitHub said of the pull request.
    pub pull: &'a PullRules,
    /// Its branch's rulesets.
    pub rulesets: &'a Rulesets,
    /// How far it is behind its target; none where it wasn't asked, or couldn't be.
    pub behind: Option<Num>,
    /// Whether its branch must be up to date, where GitHub's classic protection says.
    pub strict: Option<bool>,
    /// How the repository lets it merge.
    pub merges: &'a [MergeMethod],
}

/// A count of what is in hand.
fn many(count: usize) -> Option<Num> {
    Some(Num::from(count))
}

/// The needs its reviews come to: who approved and who asked for changes, by their latest say; who is asked still, a code
/// owner or not.
fn review_needs(known: &Known<'_>, rule: Option<&RefUpdateRule>) -> Vec<HostNeed> {
    let Known { pull, rulesets, .. } = known;
    let mut needs = Vec::new();
    let opinions = pull.opinions.iter().flatten().flat_map(Nodes::each);
    let opinions: Vec<&Opinion> = opinions.collect();
    let approved_by = by_verdict(&opinions, "APPROVED");
    let changes_by = by_verdict(&opinions, "CHANGES_REQUESTED");
    let requests = || pull.requests.iter().flatten().flat_map(Nodes::each);
    let asked = reviewers(requests());
    let owners = reviewers(requests().filter(|one| one.as_code_owner));
    let decision = pull.decision.iter().flatten().next().map(String::as_str);
    let approving = rule.and_then(|rule| rule.approving.flatten());
    let counted = approving.unwrap_or_default().0.max(rulesets.approvals.0);
    let have = Num::from(approved_by.len());
    let still_required = decision == Some("REVIEW_REQUIRED");
    let enough = decision == Some("APPROVED")
        || if counted > 0.0 {
            have.0 >= counted
        } else {
            !still_required
        };
    if counted > 0.0 || still_required {
        let state = if enough {
            NeedState::Met
        } else if asked.is_empty() {
            NeedState::Unmet
        } else {
            NeedState::Waiting
        };
        needs.push(HostNeed {
            have: Some(have),
            need: (counted > 0.0).then_some(Num(counted)),
            who: Some(if enough || asked.is_empty() {
                approved_by
            } else {
                asked
            }),
            ..HostNeed::new(HostNeedKind::Approvals, state)
        });
    }
    let kind = HostNeedKind::CodeOwners;
    if rule.is_some_and(|rule| rule.code_owners == Some(true)) || rulesets.code_owners {
        needs.push(if !owners.is_empty() {
            HostNeed {
                who: Some(owners),
                ..HostNeed::new(kind, NeedState::Waiting)
            }
        } else if still_required && counted > 0.0 && have.0 >= counted {
            // Approved by enough, and still a review short: the code owners' it is.
            HostNeed::new(kind, NeedState::Unmet)
        } else {
            HostNeed::new(kind, NeedState::Met)
        });
    }
    // GitHub sums the reviews up only where the branch requires them: then, and only then, changes asked for hold it back.
    if counted > 0.0 || decision.is_some() {
        let kind = HostNeedKind::ChangesRequested;
        needs.push(if changes_by.is_empty() {
            HostNeed::new(kind, NeedState::Met)
        } else {
            HostNeed {
                who: Some(changes_by),
                ..HostNeed::new(kind, NeedState::Unmet)
            }
        });
    }
    needs
}

/// Every conversation resolved, as far as those read say: past them, one not read may be open.
fn conversations(threads: &Threads) -> HostNeed {
    let read = threads.nodes.iter().flatten().count();
    let open = threads.nodes.iter().flatten();
    let open = open.filter(|one| !one.is_resolved).count();
    let state = if open > 0 {
        NeedState::Unmet
    } else if Num::from(read) < threads.total {
        NeedState::Unknown
    } else {
        NeedState::Met
    };
    HostNeed {
        have: many(read - open),
        need: Some(threads.total),
        ..HostNeed::new(HostNeedKind::Conversations, state)
    }
}

/// Up to date: required where its rulesets say, or GitHub says BEHIND; unknown where only an admin may read it.
fn up_to_date(known: &Known<'_>) -> Option<HostNeed> {
    let is_behind = known.pull.merge_state == "BEHIND";
    let strict = if known.rulesets.strict || is_behind {
        Some(true)
    } else {
        known.strict
    };
    if strict == Some(false) {
        return None;
    }
    let one = Num(1.0);
    let behind = if is_behind {
        Some(Num(known.behind.unwrap_or(one).0.max(1.0)))
    } else {
        known.behind
    };
    let state = match behind {
        Some(Num(0.0)) => return Some(HostNeed::new(HostNeedKind::UpToDate, NeedState::Met)),
        Some(_) if strict == Some(true) => NeedState::Unmet,
        _ => NeedState::Unknown,
    };
    Some(HostNeed {
        have: behind,
        ..HostNeed::new(HostNeedKind::UpToDate, state)
    })
}

fn signatures(commits: &Commits) -> HostNeed {
    let read = commits.nodes.iter().flatten().count();
    let signed = |one: &&CommitNode| one.commit.signature.as_ref().is_some_and(|s| s.is_valid);
    let unsigned = read - commits.nodes.iter().flatten().filter(signed).count();
    let state = if unsigned > 0 {
        NeedState::Unmet
    } else if Num::from(read) < commits.total {
        NeedState::Unknown
    } else {
        NeedState::Met
    };
    HostNeed {
        have: many(unsigned),
        ..HostNeed::new(HostNeedKind::Signatures, state)
    }
}

/// What a pull request needs to merge on GitHub, from what is known of it.
pub fn merge_rules_of(known: &Known<'_>) -> MergeRules {
    let Known { pull, rulesets, .. } = known;
    let rule = pull.rule();
    let says = |of: fn(&RefUpdateRule) -> Option<bool>| rule.and_then(of) == Some(true);
    let rollup = pull.head.0.last().and_then(Option::as_ref);
    let rollup = rollup.and_then(|head| head.commit.rollup.as_ref());
    let contexts: Vec<&Context> = rollup.iter().flat_map(|all| all.contexts.each()).collect();
    let marked = contexts.iter().filter(|one| one.is_required == Some(true));
    let protected = rule.iter().flat_map(|rule| rule.contexts.iter().flatten());
    let required = unique(
        marked
            .map(|one| one.name().to_owned())
            .chain(protected.flatten().flatten().cloned())
            .chain(rulesets.checks.iter().cloned())
            .filter(|name| !name.is_empty()),
    );

    let mut needs = review_needs(known, rule);
    if says(|rule| rule.conversations) || rulesets.conversations {
        needs.push(conversations(&pull.threads));
    }
    needs.extend(up_to_date(known));
    if says(|rule| rule.signatures) || rulesets.signatures {
        needs.push(signatures(&pull.commits));
    }
    // Met where it may merge as a squash or rebase; where Althar sees only merge commits, GitHub may not have said the
    // others (it tells only some who may), so it is unknown rather than crossed.
    if says(|rule| rule.linear) || rulesets.linear {
        let other = known.merges.iter().any(|way| *way != MergeMethod::Merge);
        let state = if other {
            NeedState::Met
        } else {
            NeedState::Unknown
        };
        needs.push(HostNeed::new(HostNeedKind::LinearHistory, state));
    }
    let queue = pull.queue_enabled == Some(true) || rulesets.queue;
    if queue {
        let state = if pull.in_queue == Some(true) {
            NeedState::Waiting
        } else {
            NeedState::Met
        };
        needs.push(HostNeed::new(HostNeedKind::MergeQueue, state));
    }

    // GitHub blocks it, and nothing Althar read says why (one not known doesn't): a rule it can't read, such as one only an
    // admin sees.
    let held = |one: &HostNeed| matches!(one.state, NeedState::Unmet | NeedState::Waiting);
    let fails = |name: &String| {
        let ran = contexts.iter().find(|one| one.name() == name);
        !ran.is_some_and(|ran| ran.passed())
    };
    let explained = queue || pull.is_draft || needs.iter().any(held) || required.iter().any(fails);
    if pull.merge_state == "BLOCKED" && !explained {
        needs.push(HostNeed::new(HostNeedKind::Other, NeedState::Unmet));
    }

    // Protected, or with checks GitHub calls required, it names the required ones; with neither, none is.
    MergeRules {
        required_checks: RequiredChecks::Named(required),
        needs,
        can_bypass_queue: pull.as_admin.filter(|_| queue),
    }
}
