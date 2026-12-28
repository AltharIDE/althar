//! The trackers, each its own adapter; and what each can find and change, from the capabilities its adapter has, read without a
//! connection: for the table agents read in their tools' descriptions, and for a fake that finds as its product does. Jira's two
//! editions find and change alike.

pub mod clickup;
pub mod jira;
pub mod linear;
pub mod trello;

use clickup::CLICKUP_TRACKING;
use jira::JIRA_TRACKING;
use linear::LINEAR_TRACKING;
use trello::TRELLO_TRACKING;

use crate::code_hosts::github::GITHUB_TRACKING;
use crate::code_hosts::gitlab::GITLAB_TRACKING;
use crate::model::{Assignees, FindBy, IssueField, IssueFilter, Product, TrackerCapabilities};

/// A tracker, as a person calls it.
pub struct TrackerKind {
    /// Its name.
    pub name: &'static str,
    /// The products that are it.
    pub products: &'static [Product],
    /// What it can do.
    pub capabilities: &'static TrackerCapabilities,
}

/// The trackers, in the order the table shows them.
pub fn all() -> [TrackerKind; 6] {
    let kind = |name, products, capabilities| TrackerKind {
        name,
        products,
        capabilities,
    };
    let jira = &[Product::JiraCloud, Product::JiraDataCenter];
    [
        kind("Linear", &[Product::Linear], &LINEAR_TRACKING),
        kind("Jira", jira, &JIRA_TRACKING),
        kind("Trello", &[Product::Trello], &TRELLO_TRACKING),
        kind("ClickUp", &[Product::ClickUp], &CLICKUP_TRACKING),
        kind("GitHub", &[Product::GitHub], &GITHUB_TRACKING),
        kind("GitLab", &[Product::GitLab], &GITLAB_TRACKING),
    ]
}

/// A product's tracker capabilities; none for a code host that has no issues (Bitbucket's).
pub fn tracker_capabilities(product: Product) -> Option<&'static TrackerCapabilities> {
    let kind = all()
        .into_iter()
        .find(|kind| kind.products.contains(&product));
    kind.map(|kind| kind.capabilities)
}

/// What each filter is called in the table and in find_issues.
fn filter_words(filter: IssueFilter) -> &'static str {
    match filter {
        IssueFilter::Text => "words (text)",
        IssueFilter::Status => "status, by name or category",
        IssueFilter::Assignee => "assignee, anyone",
        IssueFilter::UpdatedSince => "updated since",
        IssueFilter::Keys => "keys, a run or a list",
        IssueFilter::Labels
        | IssueFilter::Project
        | IssueFilter::Milestone
        | IssueFilter::Cycle
        | IssueFilter::Priority
        | IssueFilter::Parent => filter.as_str(),
    }
}

/// What each field is called in the table and in change_issue.
fn field_words(field: IssueField) -> &'static str {
    match field {
        IssueField::Assignee => "assignees",
        IssueField::Due => "due date",
        _ => field.as_str(),
    }
}

/// A row of a table in Markdown: what it is of, and a cell per tracker.
fn row(title: &str, cell: impl Fn(&TrackerKind) -> &'static str) -> String {
    let cells = all().map(|kind| cell(&kind)).join(" | ");
    format!("| {title} | {cells} |")
}

/// A table's first two rows.
fn head(title: &str) -> [String; 2] {
    [row(title, |kind| kind.name), row("---", |_| "---")]
}

/// What each tracker's search narrows by: `yes` by its own search; `Althar` where Althar narrows what its search gives, so a page
/// can hold fewer; `no` where it has no such field, and a search by it isn't made there.
pub fn find_table() -> String {
    let filters = IssueFilter::ALL.iter().map(|filter| {
        row(filter_words(*filter), |kind| {
            match kind.capabilities.finds.get(filter) {
                Some(FindBy::Search) => "yes",
                Some(FindBy::After) => "Althar",
                None => "no",
            }
        })
    });
    let rows: Vec<String> = head("Find by").into_iter().chain(filters).collect();
    rows.join("\n")
}

/// What of an issue each tracker changes, and how many people an issue there has.
pub fn change_table() -> String {
    let fields = IssueField::ALL.iter().map(|field| {
        row(field_words(*field), |kind| {
            let can = kind.capabilities;
            match (can.changes.contains(field), field, can.assignees) {
                (false, _, _) => "no",
                (true, IssueField::Assignee, Assignees::One) => "one",
                (true, IssueField::Assignee, Assignees::Many) => "several",
                (true, _, _) => "yes",
            }
        })
    });
    let link = row("link a pull request", |kind| {
        if kind.capabilities.links {
            "yes"
        } else {
            "by its name"
        }
    });
    let rows = head("Change").into_iter().chain(fields).chain([link]);
    rows.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jiras_two_editions_are_one_and_a_host_without_issues_is_none() {
        let cloud = tracker_capabilities(Product::JiraCloud);
        assert!(cloud.is_some());
        assert_eq!(tracker_capabilities(Product::JiraDataCenter), cloud);
        for host in [Product::BitbucketCloud, Product::BitbucketDataCenter] {
            assert_eq!(tracker_capabilities(host), None);
        }
    }
}
