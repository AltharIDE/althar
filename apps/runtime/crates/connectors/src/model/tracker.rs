//! What a tracker offers Althar (docs/architecture/06), and what it can do beyond the model's floor.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Asked;
use super::issues::{
    Choice, ChosenField, Container, Issue, IssueChange, IssueComment, IssueField, NewIssue, Started,
};
use super::kinds::{Account, Product, words};
use super::search::{FindBy, IssueFilter, IssuePage, IssueQuery};

words! {
    /// How many people an issue is assigned to.
    Assignees {
        /// One: Linear's and Jira's.
        One = "one",
        /// Several: GitHub's, GitLab's, Trello's.
        Many = "many",
    }
}

/// What a tracker can do beyond the model's floor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerCapabilities {
    /// A link can be attached to an issue, as a pull request's is.
    pub links: bool,
    /// An issue can be moved to the tracker's own "in progress": a Linear team's started state, a Jira transition into In
    /// Progress.
    pub starts: bool,
    /// What of an issue `update` can change here; what isn't listed, the tracker has no field for, or Althar can't reach it
    /// yet.
    pub changes: Vec<IssueField>,
    /// What of `changes` `create` sets as it files an issue, beside its title, body, labels and priority; the rest of what
    /// an issue is filed with is set by `update` right after, as a Jira status by its workflow.
    pub creates: Vec<IssueField>,
    /// How many people an issue is assigned to.
    pub assignees: Assignees,
    /// What `find` can narrow a search by, and how; a filter left out it can't, and is never asked to.
    pub finds: BTreeMap<IssueFilter, FindBy>,
    /// Its issues are a repository's, on the code host it is: each `owner/repo#12`, filed, listed and searched in a
    /// repository, their files linked in comments. GitHub's and GitLab's.
    pub repositories: bool,
    /// Why it can't set a field, in its own terms, where it says more than that its issues have none: a Trello card's
    /// project is its board.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gaps: BTreeMap<IssueField, String>,
}

impl TrackerCapabilities {
    /// A change's first field the tracker can't change, if any.
    pub fn unchangeable(&self, change: &IssueChange) -> Option<IssueField> {
        let cant = |field: &IssueField| !self.changes.contains(field);
        change.fields().into_iter().find(cant)
    }

    /// The filters a query narrows by that a tracker can't: never sent to it.
    pub fn unfindable(&self, query: &IssueQuery) -> Vec<IssueFilter> {
        let cant = |filter: &IssueFilter| !self.finds.contains_key(filter);
        query.filters().into_iter().filter(cant).collect()
    }
}

/// Which of the account's open issues to list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    /// Within a container (a repository).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// How many at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// A link to attach to an issue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLink {
    /// Where it leads.
    pub url: String,
    /// What it says.
    pub title: String,
}

/// What a tracker offers Althar.
pub trait Tracker: Send + Sync {
    /// The product it is.
    fn product(&self) -> Product;

    /// What it can do.
    fn capabilities(&self) -> &TrackerCapabilities;

    /// Who the connection signs in as.
    fn account(&self) -> Asked<'_, Account>;

    /// An issue by its ref, as a link to it or `Issue.reference` gives it.
    fn issue<'a>(&'a self, reference: &'a str) -> Asked<'a, Issue>;

    /// Open issues assigned to the account, newest change first.
    fn mine<'a>(&'a self, which: &'a Mine) -> Asked<'a, Vec<Issue>>;

    /// A page of the issues a query finds, whoever they are assigned to unless it says, newest change first, to its limit;
    /// and the cursor to read on from, while there are more. Only filters in `capabilities.finds` are asked of it: one it
    /// can't take is refused, as `rejected`.
    fn find<'a>(&'a self, query: &'a IssueQuery) -> Asked<'a, IssuePage>;

    /// An issue's comments, oldest first: its latest, to a limit.
    fn comments<'a>(&'a self, issue: &'a Issue, limit: usize) -> Asked<'a, Vec<IssueComment>>;

    /// Comments on an issue.
    fn comment<'a>(&'a self, issue: &'a Issue, body: &'a str) -> Asked<'a, ()>;

    /// Attaches a link to an issue, where the tracker has links.
    fn link<'a>(&'a self, issue: &'a Issue, link: &'a NewLink) -> Asked<'a, ()>;

    /// Moves an issue to the tracker's "in progress", where the tracker has one (`capabilities.starts`), as its task starts.
    /// Only from triage, the backlog or to do: one started, done or cancelled is left as it is, never moved back. A tracker
    /// without one leaves every issue as it is.
    fn start<'a>(&'a self, issue: &'a Issue) -> Asked<'a, Started>;

    /// Where the account can file issues, most recently active first where the tracker says; page after page, to a bound.
    fn containers(&self) -> Asked<'_, Vec<Container>>;

    /// Files an issue in a container, by its `Container.id`, because the person approved it: never on an agent's word.
    /// Labels the tracker can't take as they are are left off. Once the tracker has taken the issue, create succeeds: a
    /// failed read afterwards falls back to what is known. A failure before it, nothing was filed.
    fn create<'a>(&'a self, container: &'a str, issue: &'a NewIssue) -> Asked<'a, Issue>;

    /// What an issue's field can be set to, as the tracker lists them for it. `wanted` narrows people to those a name finds,
    /// where the tracker searches rather than lists them (Jira); a tracker that makes any label it is given (Jira) offers
    /// the one wanted, and the issue's own. Refused, as `rejected`, for a field not in `capabilities.changes`.
    fn choices<'a>(
        &'a self,
        issue: &'a Issue,
        field: ChosenField,
        wanted: Option<&'a str>,
    ) -> Asked<'a, Vec<Choice>>;

    /// What a field of an issue filed in a container can be set to, by its `Container.id`, as `choices` lists them for an
    /// issue there: before the issue is filed.
    fn choices_in<'a>(
        &'a self,
        container: &'a str,
        field: ChosenField,
        wanted: Option<&'a str>,
    ) -> Asked<'a, Vec<Choice>>;

    /// Changes an issue as the person approved, or their own setting lets through: never on an agent's word alone. The issue
    /// as the tracker has it after. Doing it again changes nothing more, so a change whose answer was lost can be made
    /// again. A field not in `capabilities.changes` is refused before anything changes, as `rejected`.
    fn update<'a>(&'a self, issue: &'a Issue, change: &'a IssueChange) -> Asked<'a, Issue>;
}
