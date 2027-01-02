//! What GitLab answers, over REST, as far as Althar reads it, and what a person and a merge request in it are.

use althar_kit::js::trim;

use crate::json::{Num, number_in};
use crate::model::{
    ChangeRequest, ChangeState, ChecksOverall, ListedChange, Person, ReviewDecision,
};
use crate::shape::shape;

shape! {
    pub struct User {
        id: Num,
        username: String,
        name?: Option<String>,
        bot?: bool,
    }

    /// A role in a project, or in a group above it.
    pub(super) struct Role { access_level: Num }

    pub(super) struct Roles {
        project_access?: Option<Role>,
        group_access?: Option<Role>,
    }

    /// The project another was forked from.
    pub(super) struct ForkedProject {
        path_with_namespace: String,
        http_url_to_repo?: String,
        ssh_url_to_repo?: String,
    }

    pub(super) struct ProjectAnswer {
        id: Num,
        path_with_namespace: String,
        // An empty project has no default branch yet.
        default_branch?: Option<String>,
        web_url: String,
        // Said only to someone who can see the project's settings.
        merge_method?: Option<String>,
        squash_option?: Option<String>,
        // Premium's: whether merge requests merge through a merge train. Absent on a tier without them.
        merge_trains_enabled?: Option<bool>,
        permissions?: Option<Roles>,
        // Given only for a fork, and only where the account can see that project.
        forked_from_project?: Option<ForkedProject>,
    }

    pub(super) struct Pipeline {
        id: Num,
        // A merge request from a fork runs its pipeline in the fork.
        project_id?: Num,
        sha?: String,
        source?: String,
        reference("ref")?: String,
        status?: String,
    }

    pub(super) struct DiffRefs {
        base_sha: String,
        head_sha: String,
        start_sha: String,
    }

    pub(super) struct MergeAnswer {
        merge_commit_sha?: Option<String>,
        squash_commit_sha?: Option<String>,
        id: Num,
        iid: Num,
        title: String,
        description?: Option<String>,
        web_url: String,
        state: String,
        draft?: bool,
        work_in_progress?: bool,
        source_branch: String,
        target_branch: String,
        // The project the branch is on: a fork's, for a merge request from one.
        source_project_id?: Option<Num>,
        // The project it goes into.
        target_project_id?: Num,
        allow_collaboration?: Option<bool>,
        allow_maintainer_to_push?: Option<bool>,
        sha?: Option<String>,
        author?: Option<User>,
        // A string, and "1000+" past a thousand files; said only when one merge request is read.
        changes_count?: Option<String>,
        detailed_merge_status?: String,
        has_conflicts?: bool,
        // Auto-merge, a merge train's entry included: GitLab merges it once its pipeline passes.
        merge_when_pipeline_succeeds?: Option<bool>,
        head_pipeline?: Option<Pipeline>,
        updated_at: String,
        merged_at?: Option<String>,
        closed_at?: Option<String>,
        diff_refs?: Option<DiffRefs>,
    }

    /// Where on the diff a note is.
    pub struct Position {
        new_path?: Option<String>,
        old_path?: Option<String>,
        new_line?: Option<Num>,
        old_line?: Option<Num>,
    }

    /// What was said on a merge request or an issue, by someone or by GitLab itself.
    pub struct NoteAnswer {
        id: Num,
        body: String,
        author: User,
        created_at: String,
        updated_at: String,
        system: bool,
        position?: Option<Position>,
    }

    pub(super) struct Milestone {
        id: Num,
        title: String,
    }

    pub(super) struct References { full: String }

    pub(super) struct IssueAnswer {
        id: Num,
        iid: Num,
        title: String,
        description?: Option<String>,
        web_url: String,
        state: String,
        assignees?: Option<Vec<User>>,
        labels?: Vec<String>,
        references?: References,
        updated_at: String,
        created_at?: String,
        milestone?: Option<Milestone>,
        // GitLab's weight, on its paid tiers: null, or left out, on its free one.
        weight?: Option<Num>,
        due_date?: Option<String>,
        issue_type?: Option<String>,
    }
}

althar_kit::js::patterns! {
    /// The prefixes GitLab reads as a draft, at the start of a title.
    DRAFT = any_case(r"^\s*(?:\[draft\]|\(draft\)|draft:|draft\s+-)\s*");
    /// The number an issue's full reference ends with.
    NUMBER_AFTER = new(r"#\d+$");
}

/// A field left out, or null, as neither.
pub(super) fn said<T: Clone>(field: &Option<Option<T>>) -> Option<T> {
    field.clone().flatten()
}

impl User {
    pub(super) fn person(&self) -> Person {
        Person {
            id: self.id.to_string(),
            login: self.username.clone(),
            name: said(&self.name),
            bot: self.bot == Some(true),
        }
    }
}

/// A title without its draft prefixes, as marking it ready leaves it.
pub fn ready_title(title: &str) -> String {
    let mut rest = title;
    while let Some((_, end)) = DRAFT.find(rest) {
        rest = rest.get(end..).unwrap_or_default();
    }
    rest.to_owned()
}

/// How many files a merge request changes; "1000+" counts as a thousand.
fn files_of(count: Option<&str>) -> Option<Num> {
    let count = trim(count?);
    let end = count.find(|c: char| !c.is_ascii_digit());
    count
        .get(..end.unwrap_or(count.len()))
        .and_then(number_in)
        .map(Num)
}

/// Whether GitLab is still working out if a merge request can merge, by its merge status.
fn is_checking(status: &str) -> bool {
    matches!(
        status,
        "checking" | "unchecked" | "preparing" | "approvals_syncing"
    )
}

impl MergeAnswer {
    pub(super) fn is_draft(&self) -> bool {
        self.draft.or(self.work_in_progress).unwrap_or(false)
    }

    pub(super) fn is_open(&self) -> bool {
        self.state == "opened"
    }

    /// It as Althar has a change.
    pub(super) fn change(&self) -> ChangeRequest {
        let sha = said(&self.sha);
        let state = match self.state.as_str() {
            "merged" => ChangeState::Merged,
            "closed" => ChangeState::Closed,
            // Locked is a merge under way: still open until it lands.
            _ => ChangeState::Open,
        };
        let landed = || {
            let landed = said(&self.merge_commit_sha).or_else(|| said(&self.squash_commit_sha));
            landed.or_else(|| sha.clone())
        };
        // What its merge status says, once GitLab has worked it out; until then, `has_conflicts` may be from before the
        // target moved.
        let conflicts = match self.detailed_merge_status.as_deref() {
            Some("conflict") => Some(true),
            Some(status) if !is_checking(status) => Some(self.has_conflicts == Some(true)),
            _ => None,
        };
        // A branch of the project's own; one from a fork's, `change` reads where it is.
        let from = self.source_project_id;
        let own = from.is_some() && from.flatten() == self.target_project_id;
        ChangeRequest {
            id: self.id.to_string(),
            number: self.iid,
            // The prefix is how GitLab says draft; the model says it with `draft`.
            title: ready_title(&self.title),
            body: said(&self.description).unwrap_or_default(),
            url: self.web_url.clone(),
            state,
            draft: self.is_draft(),
            source: self.source_branch.clone(),
            target: self.target_branch.clone(),
            merge_commit: (state == ChangeState::Merged).then(landed),
            head_sha: sha,
            author: self.author.iter().flatten().next().map(User::person),
            // GitLab counts files, not lines, unless the whole diff is read.
            additions: None,
            deletions: None,
            changed_files: files_of(said(&self.changes_count).as_deref()),
            updated_at: self.updated_at.clone(),
            conflicts,
            head_repository: own.then_some(None),
            maintainer_edits: self
                .allow_collaboration
                .flatten()
                .or(self.allow_maintainer_to_push.flatten()),
            queued: None,
            left_queue: None,
            queue_sha: None,
            queue_error: None,
            queue_unconfirmed: None,
            auto_merge: self.merge_when_pipeline_succeeds.flatten(),
        }
    }

    /// It as a list gives it. Its merge status says what still holds it up, and so whether a reviewer asked for changes, an
    /// approval it needs is missing, or its pipeline is still running; not an approval given, nor a pipeline that failed,
    /// which a list doesn't say.
    pub(super) fn listed(&self) -> ListedChange {
        let status = self.detailed_merge_status.as_deref();
        let change = self.change();
        ListedChange {
            ended_at: match change.state {
                ChangeState::Merged => said(&self.merged_at),
                ChangeState::Closed => said(&self.closed_at),
                _ => None,
            },
            change: ChangeRequest {
                // Never read from a list: what it says is read with the merge request.
                body: String::new(),
                ..change
            },
            fork_owner: None,
            review_decision: match status {
                Some("requested_changes") => Some(ReviewDecision::ChangesRequested),
                Some("not_approved") => Some(ReviewDecision::ReviewRequired),
                _ => None,
            },
            checks: (status == Some("ci_still_running")).then_some(ChecksOverall::Running),
        }
    }
}

impl IssueAnswer {
    /// The project it is in: from its full reference, or else its address, under the server's own.
    pub(super) fn container(&self, web: &str) -> String {
        if let Some(references) = &self.references {
            return NUMBER_AFTER.without_first(&references.full);
        }
        let under = self.web_url.get(web.len() + 1..).unwrap_or_default();
        under.split("/-/").next().unwrap_or_default().to_owned()
    }
}
