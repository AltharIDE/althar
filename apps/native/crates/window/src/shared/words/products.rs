//! How a code host or tracker is drawn (`shared/words/products.ts`): its name and its mark, whichever of its products it
//! is (Cloud or Data Center), and an issue's status and priority as the kit's.

use althar_contract::Product;

/// A brand's mark (`Brand`).
// kit: foundations/Brand once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brand {
    GitHub,
    GitLab,
    Bitbucket,
    Linear,
    Jira,
    Confluence,
    Atlassian,
    Trello,
    ClickUp,
}

pub fn product_name(product: Product) -> &'static str {
    match product {
        Product::Github => "GitHub",
        Product::Gitlab => "GitLab",
        Product::BitbucketCloud | Product::BitbucketDc => "Bitbucket",
        Product::Linear => "Linear",
        Product::JiraCloud | Product::JiraDc => "Jira",
        Product::Trello => "Trello",
        Product::Clickup => "ClickUp",
    }
}

pub fn product_brand(product: Product) -> Brand {
    match product {
        Product::Github => Brand::GitHub,
        Product::Gitlab => Brand::GitLab,
        Product::BitbucketCloud | Product::BitbucketDc => Brand::Bitbucket,
        Product::Linear => Brand::Linear,
        Product::JiraCloud | Product::JiraDc => Brand::Jira,
        Product::Trello => Brand::Trello,
        Product::Clickup => Brand::ClickUp,
    }
}

/// An issue's status, as the kit draws one.
// kit: foundations/IssueStatus once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueStatus {
    Backlog,
    Todo,
    InProgress,
    Done,
    Cancelled,
}

/// An issue's status category, as the kit draws one.
pub fn issue_status(category: &str) -> Option<IssueStatus> {
    match category {
        "triage" | "backlog" => Some(IssueStatus::Backlog),
        "todo" => Some(IssueStatus::Todo),
        "started" => Some(IssueStatus::InProgress),
        "done" => Some(IssueStatus::Done),
        "cancelled" => Some(IssueStatus::Cancelled),
        _ => None,
    }
}

/// An issue's priority, as the kit draws one.
// kit: foundations/IssuePriority once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssuePriority {
    None,
    Urgent,
    High,
    Medium,
    Low,
}

/// An issue's priority, as the kit draws one; a level the kit doesn't know is none.
pub fn issue_priority(level: &str) -> IssuePriority {
    match level {
        "urgent" => IssuePriority::Urgent,
        "high" => IssuePriority::High,
        "medium" => IssuePriority::Medium,
        "low" => IssuePriority::Low,
        _ => IssuePriority::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_marks_a_product_whichever_of_its_editions_it_is() {
        assert_eq!(product_name(Product::BitbucketDc), "Bitbucket");
        assert_eq!(product_brand(Product::JiraCloud), Brand::Jira);
        assert_eq!(issue_status("triage"), Some(IssueStatus::Backlog));
        assert_eq!(issue_priority("weird"), IssuePriority::None);
    }
}
