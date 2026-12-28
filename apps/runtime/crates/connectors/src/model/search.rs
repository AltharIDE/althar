//! Finding issues: what a search is narrowed to, and whether an issue is one it finds (docs/architecture/06, "Finding
//! issues").

use std::cmp::Ordering;

use althar_kit::js::{is_space, trim};
use serde::{Deserialize, Serialize};

use super::issues::{Issue, Named, Priority, StatusCategory};
use super::kinds::words;
use crate::dates::date_parse;
use crate::json::{Num, number_in, said};

words! {
    /// Which issues a search finds by where their work stands.
    IssueState {
        /// Not done or cancelled.
        Open = "open",
        /// Done or cancelled.
        Closed = "closed",
        /// All.
        All = "all",
    }

    /// What a search can be narrowed by beyond where issues live, whether they are open, and whether they are the
    /// account's.
    IssueFilter {
        /// Words in its title or description.
        Text = "text",
        /// Its labels.
        Labels = "labels",
        /// Its status, by name or category.
        Status = "status",
        /// The project it is in.
        Project = "project",
        /// Its milestone.
        Milestone = "milestone",
        /// Its cycle.
        Cycle = "cycle",
        /// Who it is assigned to.
        Assignee = "assignee",
        /// Its priority.
        Priority = "priority",
        /// The issue it is part of.
        Parent = "parent",
        /// When it last changed.
        UpdatedSince = "updatedSince",
        /// Its key.
        Keys = "keys",
    }

    /// How a tracker narrows a search by a filter.
    FindBy {
        /// By its own search.
        Search = "search",
        /// By Althar, reading what its search gives: a page can then hold fewer than its limit, and the search reaches only
        /// as far as the tracker's own does.
        After = "after",
    }
}

/// The statuses a search finds issues in: by the tracker's own name (In Review), or in one of these categories.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusWanted {
    /// Names.
    pub names: Vec<String>,
    /// Categories.
    pub categories: Vec<StatusCategory>,
}

/// What a search for issues is narrowed to. Each left out narrows nothing; each given narrows further (and). Every filter
/// means the same on every tracker, as `matches` reads it against an issue; each tracker says in `capabilities.finds` which
/// it can narrow by, and how. A filter it can't is never sent to it: whoever asks says so instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueQuery {
    /// Every word of it in its title or description, in any case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Where it lives, by its `Container.id`. Without one, a code host (GitHub, GitLab), which has no bound of its own,
    /// finds only those that involve the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// Where its work stands.
    pub state: IssueState,
    /// Only those assigned to the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mine: Option<bool>,
    /// Only those with every one of these labels, by name in any case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    /// Only those in one of these statuses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<StatusWanted>,
    /// Only those in the project of this name: Linear's project, a GitHub project board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Only those in the milestone of this name: Linear's project milestone, GitHub's and GitLab's milestone, Jira's fix
    /// version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    /// Only those in this cycle, by its name or number, or `current` for the one under way: Linear's cycle, Jira's sprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle: Option<String>,
    /// Only those assigned to someone, by their name, login or email; null for those assigned to no one.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub assignee: Option<Option<String>>,
    /// Only those of one of these priorities; `none` is those without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Vec<Priority>>,
    /// Only those part of this issue, by its key or ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Only those changed at or after this moment or day, ISO 8601 (2026-11-01, or with a time).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_since: Option<String>,
    /// Only these, by key or ref as typed: DEV-12, `#12` (in the container) or `owner/repo#12`, a Trello card's short link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    /// Where the page before stopped, as its `next` said: the same query, read on from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// How many at most, newest change first.
    #[serde(default)]
    pub limit: usize,
}

impl IssueQuery {
    /// Every issue in a state, narrowed by nothing more.
    pub fn of(state: IssueState, limit: usize) -> Self {
        Self {
            text: None,
            container: None,
            state,
            mine: None,
            labels: None,
            status: None,
            project: None,
            milestone: None,
            cycle: None,
            assignee: None,
            priority: None,
            parent: None,
            updated_since: None,
            keys: None,
            cursor: None,
            limit,
        }
    }

    /// Whether it narrows by a filter.
    pub fn narrows(&self, filter: IssueFilter) -> bool {
        fn some<T>(list: Option<&Vec<T>>) -> bool {
            list.is_some_and(|list| !list.is_empty())
        }
        match filter {
            IssueFilter::Text => self
                .text
                .as_deref()
                .is_some_and(|text| !trim(text).is_empty()),
            IssueFilter::Labels => some(self.labels.as_ref()),
            IssueFilter::Status => self.wants_status().is_some(),
            IssueFilter::Project => self.project.is_some(),
            IssueFilter::Milestone => self.milestone.is_some(),
            IssueFilter::Cycle => self.cycle.is_some(),
            IssueFilter::Assignee => self.assignee.is_some(),
            IssueFilter::Priority => some(self.priority.as_ref()),
            IssueFilter::Parent => self.parent.is_some(),
            IssueFilter::UpdatedSince => self.updated_since.is_some(),
            IssueFilter::Keys => some(self.keys.as_ref()),
        }
    }

    /// The filters it narrows by, in the model's order.
    pub fn filters(&self) -> Vec<IssueFilter> {
        let given = |filter: &IssueFilter| self.narrows(*filter);
        IssueFilter::ALL.iter().copied().filter(given).collect()
    }

    fn wants_status(&self) -> Option<&StatusWanted> {
        let some = |wanted: &&StatusWanted| wanted.names.len() + wanted.categories.len() > 0;
        self.status.as_ref().filter(some)
    }

    /// Whether an issue is one it finds, as every tracker's search means it: what a tracker narrows by after its search, and
    /// what a fake narrows by. `account` is who `mine` is, by their id. A cycle of `current` can't be told here, and passes;
    /// a filter on a field the issue wasn't read with doesn't. Where it lives is the search's own to narrow.
    pub fn matches(&self, issue: &Issue, account: Option<&str>) -> bool {
        in_issue_state(self.state, issue.status.category)
            && self.is_mine(issue, account)
            && self.says_words(issue)
            && self.has_labels(issue)
            && self.in_status(issue)
            && self.in_places(issue)
            && self.assigned(issue)
            && self.of_priority(issue)
            && self.under_parent(issue)
            && self.changed_since(issue)
            && self.is_named(issue)
    }

    fn is_mine(&self, issue: &Issue, account: Option<&str>) -> bool {
        let Some(account) = account.filter(|_| self.mine == Some(true)) else {
            return true;
        };
        issue.assignees.iter().any(|person| person.id == account)
    }

    fn says_words(&self, issue: &Issue) -> bool {
        let said = format!("{}\n{}", issue.title, issue.body).to_lowercase();
        let words = self.text.as_deref().unwrap_or_default().to_lowercase();
        words.split(is_space).all(|word| said.contains(word))
    }

    fn has_labels(&self, issue: &Issue) -> bool {
        let had = |label: &String| issue.labels.iter().any(|had| alike(had, label));
        self.labels.iter().flatten().all(had)
    }

    fn in_status(&self, issue: &Issue) -> bool {
        self.wants_status().is_none_or(|wanted| {
            let status = &issue.status;
            wanted.names.iter().any(|name| alike(&status.name, name))
                || wanted.categories.contains(&status.category)
        })
    }

    /// A field the issue wasn't read with can't be said to match.
    fn in_places(&self, issue: &Issue) -> bool {
        let named = |had: &Option<Option<Named>>, wanted: Option<&String>| {
            let had = had.iter().flatten().next();
            wanted.is_none_or(|wanted| had.is_some_and(|had| alike(&had.name, wanted)))
        };
        let cycle = issue.cycle.iter().flatten().next();
        let in_cycle = self.cycle.as_ref().is_none_or(|wanted| {
            alike(wanted, "current")
                || cycle
                    .is_some_and(|had| alike(had, wanted) || alike(had, &format!("Cycle {wanted}")))
        });
        in_cycle
            && named(&issue.project, self.project.as_ref())
            && named(&issue.milestone, self.milestone.as_ref())
    }

    fn assigned(&self, issue: &Issue) -> bool {
        match &self.assignee {
            None => true,
            Some(None) => issue.assignees.is_empty(),
            Some(Some(wanted)) => {
                let typed = trim(wanted);
                let typed = typed.strip_prefix('@').unwrap_or(typed).to_lowercase();
                issue.assignees.iter().any(|person| {
                    let name = person.name.as_deref().unwrap_or_default();
                    alike(&person.login, &typed)
                        || alike(&person.id, &typed)
                        || name.to_lowercase().contains(&typed)
                })
            }
        }
    }

    fn of_priority(&self, issue: &Issue) -> bool {
        let level = issue.priority.as_ref().map(|said| said.level);
        let wanted = self.priority.as_ref().filter(|wanted| !wanted.is_empty());
        wanted.is_none_or(|wanted| wanted.contains(&level.unwrap_or(Priority::None)))
    }

    fn under_parent(&self, issue: &Issue) -> bool {
        self.parent.as_ref().is_none_or(|wanted| {
            issue.parent.iter().flatten().any(|parent| {
                alike(&parent.key, wanted)
                    || wanted.to_lowercase().ends_with(&parent.key.to_lowercase())
            })
        })
    }

    fn changed_since(&self, issue: &Issue) -> bool {
        let since = self.updated_since.as_deref().and_then(date_parse);
        // A time that can't be read is before none.
        let before = |since: i64| date_parse(&issue.updated_at).is_some_and(|at| at < since);
        !since.is_some_and(before)
    }

    fn is_named(&self, issue: &Issue) -> bool {
        let keys = self.keys.as_ref().filter(|keys| !keys.is_empty());
        keys.is_none_or(|keys| keys.iter().any(|key| names_issue(key, issue)))
    }
}

/// Two names alike, in any case, their spaces trimmed.
pub(crate) fn alike(a: &str, b: &str) -> bool {
    trim(a).to_lowercase() == trim(b).to_lowercase()
}

/// Whether an issue is in the state a search asks for: open is neither done nor cancelled.
pub fn in_issue_state(state: IssueState, category: StatusCategory) -> bool {
    let over = matches!(category, StatusCategory::Done | StatusCategory::Cancelled);
    match state {
        IssueState::All => true,
        IssueState::Closed => over,
        IssueState::Open => !over,
    }
}

/// Whether a key or ref names an issue: its key or ref, in any case; `#12` an `owner/repo#12`.
pub fn names_issue(typed: &str, issue: &Issue) -> bool {
    let reference = issue.reference.to_lowercase();
    alike(&issue.key, typed)
        || alike(&issue.reference, typed)
        || (typed.starts_with('#') && reference.ends_with(&typed.to_lowercase()))
}

/// A page of a search: its issues, newest change first, and the cursor to read on from, while there are more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssuePage {
    /// Each.
    pub issues: Vec<Issue>,
    /// Where the next starts.
    pub next: Option<String>,
}

/// A page of issues a tracker found and narrowed itself, all at once: newest change first, from the cursor's offset, to the
/// limit. The cursor is the offset of the next page.
pub fn page_at(issues: &[Issue], cursor: Option<&str>, limit: usize) -> IssuePage {
    let from = cursor.map_or(0, whole_at);
    let to = from.saturating_add(limit.max(1));
    let mut sorted: Vec<&Issue> = issues.iter().collect();
    let newest = |a: &&Issue, b: &&Issue| -> Ordering { b.updated_at.cmp(&a.updated_at) };
    sorted.sort_by(newest);
    let next = (sorted.len() > to).then(|| to.to_string());
    let page = sorted.into_iter().skip(from).take(to - from).cloned();
    IssuePage {
        issues: page.collect(),
        next,
    }
}

/// `Math.max(0, Number.parseInt(text, 10) || 0)`: the whole number a text starts with, or none.
pub(crate) fn whole_at(text: &str) -> usize {
    let text = trim(text);
    let text = text.strip_prefix('+').unwrap_or(text);
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.get(..end)
        .and_then(|digits| digits.parse().ok())
        .unwrap_or_default()
}

/// The page a cursor says, from the first.
pub(crate) fn page_of_cursor(cursor: Option<&str>) -> Num {
    let page = cursor.and_then(number_in).map(Num);
    page.filter(|page| page.is_whole() && page.0 >= 1.0)
        .unwrap_or(Num(1.0))
}
