//! What each product's adapter does, as the fake of it does, and what the fake has to set an issue to.

use super::options::FakeServiceOptions;
use crate::model::IssueField::{
    self, Assignee, Close, Components, Cycle, Description, Due, Estimate, Labels, Milestone,
    Parent, Priority, Project, Status, Title, Type,
};
use crate::model::{
    Assignees, HostCapabilities, Product, Status as StatusSaid, StatusCategory, TrackerCapabilities,
};
use crate::trackers::tracker_capabilities;

/// What each product's adapter changes of an issue, as the fake takes them.
fn changes_of(product: Product) -> &'static [IssueField] {
    match product {
        Product::Linear => &[
            Status,
            Close,
            Priority,
            Assignee,
            Labels,
            Project,
            Milestone,
            Cycle,
            Parent,
            Estimate,
            Due,
            Title,
            Description,
        ],
        Product::JiraCloud | Product::JiraDataCenter => &[
            Status,
            Close,
            Priority,
            Assignee,
            Labels,
            Milestone,
            Parent,
            Type,
            Components,
            Due,
            Title,
            Description,
        ],
        Product::Trello => &[Status, Close, Assignee, Labels, Due, Title, Description],
        Product::ClickUp => &[
            Status,
            Close,
            Priority,
            Assignee,
            Labels,
            Parent,
            Estimate,
            Type,
            Due,
            Title,
            Description,
        ],
        Product::GitLab => &[
            Status,
            Close,
            Assignee,
            Labels,
            Milestone,
            Estimate,
            Type,
            Due,
            Title,
            Description,
        ],
        Product::GitHub | Product::BitbucketCloud | Product::BitbucketDataCenter => &[
            Status,
            Close,
            Assignee,
            Labels,
            Project,
            Milestone,
            Parent,
            Type,
            Title,
            Description,
        ],
    }
}

/// What of those each product's adapter sets as it files an issue.
fn creates_of(product: Product) -> &'static [IssueField] {
    match product {
        Product::Linear => &[
            Status, Assignee, Project, Milestone, Cycle, Parent, Estimate, Due,
        ],
        Product::JiraCloud | Product::JiraDataCenter => {
            &[Assignee, Milestone, Parent, Type, Components, Due]
        }
        Product::Trello => &[Assignee, Due],
        Product::ClickUp => &[Assignee, Due, Status, Parent],
        Product::GitLab => &[Assignee, Milestone, Estimate, Type, Due],
        Product::GitHub | Product::BitbucketCloud | Product::BitbucketDataCenter => {
            &[Assignee, Milestone, Type]
        }
    }
}

/// Whether a product's adapter is a code host's.
pub(super) fn is_host(product: Product) -> bool {
    use Product::{BitbucketCloud, BitbucketDataCenter, GitHub, GitLab};
    matches!(
        product,
        GitHub | GitLab | BitbucketCloud | BitbucketDataCenter
    )
}

/// What the fake does as a code host. A declined Bitbucket Cloud pull request is final, and Data Center's builds are another
/// service's.
pub(super) fn host_capabilities(
    product: Product,
    options: &FakeServiceOptions,
) -> HostCapabilities {
    let pictures = matches!(product, Product::GitHub | Product::GitLab);
    HostCapabilities {
        drafts: true,
        check_logs: true,
        threads: true,
        reviews: options.reviews.unwrap_or_else(|| is_host(product)),
        pictures: options.pictures.unwrap_or(pictures),
        picture_limit: None,
        reopen: product != Product::BitbucketCloud,
        rerun: product != Product::BitbucketDataCenter,
    }
}

/// What the fake does as a tracker: what its product's adapter does, unless a test says; a code host without issues as GitHub.
pub(super) fn tracking(product: Product, options: &FakeServiceOptions) -> TrackerCapabilities {
    let own = tracker_capabilities(product);
    let finds = own.or_else(|| tracker_capabilities(Product::GitHub));
    let changes = options.changes.clone();
    let changes = changes.unwrap_or_else(|| changes_of(product).to_vec());
    let creates = options.creates.as_deref().unwrap_or(creates_of(product));
    let creates = creates.iter().copied();
    let one = matches!(
        product,
        Product::Linear | Product::JiraCloud | Product::JiraDataCenter
    );
    TrackerCapabilities {
        links: true,
        starts: true,
        creates: creates.filter(|field| changes.contains(field)).collect(),
        changes,
        assignees: if one { Assignees::One } else { Assignees::Many },
        finds: options.finds.clone().unwrap_or_else(|| {
            finds
                .map(|tracking| tracking.finds.clone())
                .unwrap_or_default()
        }),
        repositories: own.is_some_and(|tracking| tracking.repositories),
        gaps: own
            .map(|tracking| tracking.gaps.clone())
            .unwrap_or_default(),
    }
}

/// Statuses, each with its category, in their order on the board.
pub(super) type Statuses = &'static [(&'static str, StatusCategory)];

/// A team's statuses, as Linear's are.
pub(super) const TEAMS: Statuses = &[
    ("Backlog", StatusCategory::Backlog),
    ("Todo", StatusCategory::Todo),
    ("In Progress", StatusCategory::Started),
    ("In Review", StatusCategory::Started),
    ("Done", StatusCategory::Done),
    ("Canceled", StatusCategory::Cancelled),
];

/// A repository's, as GitHub's are.
pub(super) const OPEN_CLOSED: Statuses = &[
    ("Open", StatusCategory::Todo),
    ("Closed", StatusCategory::Done),
];

pub(super) fn status(&(name, category): &(&str, StatusCategory)) -> StatusSaid {
    StatusSaid {
        name: name.to_owned(),
        category,
    }
}

/// The labels an issue can be set to.
pub(super) const LABELS: [&str; 3] = ["bug", "docs", "payments"];

/// The people besides the account, by their ids, logins and names.
pub(super) const PEOPLE: [(&str, &str, &str); 1] = [("user-sam", "sam", "Sam Rivera")];

/// The projects, each with its milestones.
pub(super) const PROJECTS: [(&str, &[&str]); 2] =
    [("Q4 launch", &["Beta", "GA"]), ("Payments v2", &["Design"])];

/// The cycles, each with what else it answers to.
pub(super) const CYCLES: [(&str, [&str; 2]); 2] = [
    ("Cycle 12", ["12", "current"]),
    ("Cycle 13", ["13", "next"]),
];

/// The kinds of issue.
pub(super) const TYPES: [&str; 3] = ["Task", "Bug", "Story"];

/// The components.
pub(super) const COMPONENTS: [&str; 2] = ["API", "Web"];
