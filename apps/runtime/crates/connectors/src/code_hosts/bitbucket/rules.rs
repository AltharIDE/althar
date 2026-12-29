//! What Bitbucket requires before a pull request merges (DEV-204), as far as each says. Cloud: its participants, who approved
//! and who asked for changes, and its branch restrictions, which only an admin may list: for anyone else, how many approvals
//! it needs and which builds are required stay unknown. Data Center: its reviewers, and its merge checks' vetoes, read from
//! whether it can merge; a veto no line says is said in its own words.

use crate::json::Num;
use crate::model::{HostNeed, HostNeedKind, MergeRules, NeedState, RequiredChecks};
use crate::shape::shape;

shape! {
    /// Someone, by what they are called.
    pub struct Called {
        nickname?: Option<String>,
        display_name?: Option<String>,
    }

    /// Who took part in a pull request, and how they left it.
    pub struct Participant {
        user?: Option<Called>,
        role?: String,
        approved?: bool,
        state?: Option<String>,
    }

    /// A pull request's participants.
    pub struct CloudParticipants { participants?: Vec<Participant> }

    /// Something a branch is held to.
    pub struct Restriction {
        kind: String,
        pattern?: Option<String>,
        branch_match_kind?: Option<String>,
        value?: Option<Num>,
    }

    /// Every branch restriction of a repository.
    pub struct CloudRestrictions { values: Vec<Restriction> }

    /// Why a merge check holds a pull request back.
    pub struct Veto {
        summary("summaryMessage")?: String,
        detail("detailedMessage")?: String,
    }

    /// Whether Data Center would merge a pull request.
    pub struct DataCenterMerge {
        can_merge("canMerge"): bool,
        vetoes?: Vec<Veto>,
    }

    /// Someone on Data Center, by the name they sign in with.
    pub struct SignedInAs { name: String }

    /// Each reviewer, and how they left it: APPROVED, NEEDS_WORK, or UNAPPROVED.
    pub struct DataCenterReviewer {
        user: SignedInAs,
        status?: String,
    }
}

althar_kit::js::patterns! {
    /// A veto about approvals.
    APPROVALS = any_case(r"approv");
    /// One about builds.
    BUILDS = any_case(r"build");
    /// One about work a reviewer asked for.
    WORK = any_case(r"needs? work");
}

/// Whether a glob of a branch restriction takes a branch: `*` for any run of characters on one line.
pub fn glob_takes(pattern: &str, branch: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else {
        return pattern == branch;
    };
    let Some(mut left) = branch.strip_prefix(first) else {
        return false;
    };
    // What a run may not cross: the end of a line.
    let run = |run: &str| !run.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    let mut parts = rest.split('*').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return left.strip_suffix(part).is_some_and(run);
        }
        match left.split_once(part) {
            Some((skipped, after)) if run(skipped) => left = after,
            _ => return false,
        }
    }
    false
}

/// What is known of a pull request on Cloud.
pub struct CloudKnown<'a> {
    /// The branch it goes into.
    pub target: &'a str,
    /// Who took part.
    pub pull: &'a CloudParticipants,
    /// What its branches are held to; none where that couldn't be read.
    pub restrictions: Option<&'a CloudRestrictions>,
}

impl Participant {
    fn named(&self) -> Option<String> {
        let user = self.user.iter().flatten().next()?;
        let named = user.nickname.clone().flatten();
        named.or_else(|| user.display_name.clone().flatten())
    }

    fn asked_for_changes(&self) -> bool {
        self.state
            .iter()
            .flatten()
            .any(|state| state == "changes_requested")
    }
}

fn need(kind: HostNeedKind, state: NeedState) -> HostNeed {
    HostNeed::new(kind, state)
}

/// What a pull request needs to merge on Bitbucket Cloud. Restrictions of a branching model's branch type aren't matched: only
/// a glob says which branches it takes.
pub fn cloud_rules_of(known: &CloudKnown<'_>) -> MergeRules {
    let people = || known.pull.participants.iter().flatten();
    let names = |of: &dyn Fn(&Participant) -> bool| -> Vec<String> {
        let found = people().filter(|one| of(one));
        found.filter_map(Participant::named).collect()
    };
    let approved_by = names(&|one| one.approved == Some(true));
    let changes_by = names(&Participant::asked_for_changes);
    let pending = names(&|one| {
        let reviewer = one.role.as_deref() == Some("REVIEWER");
        reviewer && one.approved != Some(true) && !one.asked_for_changes()
    });
    let have = Some(Num::from(approved_by.len()));
    let Some(restrictions) = known.restrictions else {
        // Whether changes asked for hold it back is unknown too, where Althar can't read what its branch says.
        let changes = if changes_by.is_empty() {
            need(HostNeedKind::ChangesRequested, NeedState::Met)
        } else {
            HostNeed {
                who: Some(changes_by),
                ..need(HostNeedKind::ChangesRequested, NeedState::Unknown)
            }
        };
        let approvals = HostNeed {
            have,
            who: Some(approved_by),
            ..need(HostNeedKind::Approvals, NeedState::Unknown)
        };
        return MergeRules {
            required_checks: RequiredChecks::Unknown,
            needs: vec![approvals, changes],
            can_bypass_queue: None,
        };
    };
    let applies = |one: &&Restriction| {
        let kind = one.branch_match_kind.iter().flatten().next();
        let pattern = one.pattern.iter().flatten().next();
        kind.is_none_or(|kind| kind != "branching_model")
            && pattern.is_some_and(|pattern| glob_takes(pattern, known.target))
    };
    let applying: Vec<&Restriction> = restrictions.values.iter().filter(applies).collect();
    let has = |kind: &str| applying.iter().any(|one| one.kind == kind);
    let values = applying
        .iter()
        .filter(|one| one.kind == "require_approvals_to_merge");
    let values = values.filter_map(|one| one.value.flatten());
    let required = values.fold(0.0, |most: f64, Num(value)| most.max(value));
    let mut needs = Vec::new();
    if required > 0.0 {
        let met = Num::from(approved_by.len()).0 >= required;
        let (state, who) = if met {
            (NeedState::Met, approved_by)
        } else if pending.is_empty() {
            (NeedState::Unmet, approved_by)
        } else {
            (NeedState::Waiting, pending)
        };
        needs.push(HostNeed {
            have,
            need: Some(Num(required)),
            who: Some(who),
            ..need(HostNeedKind::Approvals, state)
        });
    }
    // Changes asked for hold it back only where its branch says so.
    let changes_hold = has("require_no_changes_requested");
    if changes_by.is_empty() {
        if changes_hold || required > 0.0 {
            needs.push(need(HostNeedKind::ChangesRequested, NeedState::Met));
        }
    } else if changes_hold {
        needs.push(HostNeed {
            who: Some(changes_by),
            ..need(HostNeedKind::ChangesRequested, NeedState::Unmet)
        });
    }
    // How far behind it may be, Bitbucket says only as it refuses the merge.
    if has("require_commits_behind") {
        needs.push(need(HostNeedKind::UpToDate, NeedState::Unknown));
    }
    MergeRules {
        required_checks: if has("require_passing_builds_to_merge") {
            RequiredChecks::All
        } else {
            RequiredChecks::Named(Vec::new())
        },
        needs,
        can_bypass_queue: None,
    }
}

/// What a pull request needs to merge on Bitbucket Data Center. Its approvals' count it doesn't say but in a veto's words, so a
/// veto of approvals, builds or work needed is the line it is; any other veto is said as it is.
pub fn data_center_rules_of(
    reviewers: &[DataCenterReviewer],
    merge: &DataCenterMerge,
) -> MergeRules {
    let words = |veto: &Veto| veto.summary.clone().or_else(|| veto.detail.clone());
    let vetoes = merge.vetoes.iter().flatten().filter_map(words);
    let vetoes: Vec<String> = vetoes.filter(|said| !said.is_empty()).collect();
    let left = |of: &dyn Fn(Option<&str>) -> bool| -> Vec<String> {
        let found = reviewers.iter().filter(|one| of(one.status.as_deref()));
        found.map(|one| one.user.name.clone()).collect()
    };
    let approved_by = left(&|status| status == Some("APPROVED"));
    let changes_by = left(&|status| status == Some("NEEDS_WORK"));
    let pending = left(&|status| !matches!(status, Some("APPROVED" | "NEEDS_WORK")));
    let have = Some(Num::from(approved_by.len()));
    let vetoed = |about: fn(&str) -> bool| vetoes.iter().any(|said| about(said));
    let approvals = |said: &str| APPROVALS.test(said);
    let builds = |said: &str| BUILDS.test(said);
    let work = |said: &str| WORK.test(said);
    let mut needs = Vec::new();
    if vetoed(approvals) {
        let (state, who) = if pending.is_empty() {
            (NeedState::Unmet, approved_by)
        } else {
            (NeedState::Waiting, pending)
        };
        needs.push(HostNeed {
            have,
            who: Some(who),
            ..need(HostNeedKind::Approvals, state)
        });
    } else if !reviewers.is_empty() {
        let state = if merge.can_merge {
            NeedState::Met
        } else {
            NeedState::Unknown
        };
        needs.push(HostNeed {
            have,
            who: Some(approved_by),
            ..need(HostNeedKind::Approvals, state)
        });
    }
    // Work needed holds it back only where a merge check vetoes it, which then lists it; else it doesn't.
    if vetoed(work) {
        needs.push(HostNeed {
            who: (!changes_by.is_empty()).then_some(changes_by),
            ..need(HostNeedKind::ChangesRequested, NeedState::Unmet)
        });
    } else if changes_by.is_empty() && !reviewers.is_empty() {
        needs.push(need(HostNeedKind::ChangesRequested, NeedState::Met));
    }
    let required = vetoed(builds);
    let others = vetoes.into_iter();
    let others = others.filter(|said| !approvals(said) && !builds(said) && !work(said));
    needs.extend(others.map(|said| HostNeed {
        said: Some(said),
        ..need(HostNeedKind::Other, NeedState::Unmet)
    }));
    // Its builds are held to what its merge checks say: by a veto, all of them; with none, whether any are required it doesn't
    // say.
    MergeRules {
        required_checks: if required {
            RequiredChecks::All
        } else {
            RequiredChecks::Unknown
        },
        needs,
        can_bypass_queue: None,
    }
}
