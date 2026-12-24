//! The services Althar reaches: what each is called and drawn as, and the products that are editions of it.

use althar_contract::{Product, Service};

use super::Brand;

/// The services, in the order they are offered.
pub const SERVICES: [Service; 7] = [
    Service::Github,
    Service::Gitlab,
    Service::Bitbucket,
    Service::Linear,
    Service::Jira,
    Service::Trello,
    Service::Clickup,
];

pub fn service_name(service: Service) -> &'static str {
    match service {
        Service::Github => "GitHub",
        Service::Gitlab => "GitLab",
        Service::Bitbucket => "Bitbucket",
        Service::Linear => "Linear",
        Service::Jira => "Jira",
        Service::Trello => "Trello",
        Service::Clickup => "ClickUp",
    }
}

pub fn service_brand(service: Service) -> Brand {
    match service {
        Service::Github => Brand::GitHub,
        Service::Gitlab => Brand::GitLab,
        Service::Bitbucket => Brand::Bitbucket,
        Service::Linear => Brand::Linear,
        Service::Jira => Brand::Jira,
        Service::Trello => Brand::Trello,
        Service::Clickup => Brand::ClickUp,
    }
}

/// A service as the wire names it: what the kit's list knows it by.
pub fn service_id(service: Service) -> &'static str {
    match service {
        Service::Github => "github",
        Service::Gitlab => "gitlab",
        Service::Bitbucket => "bitbucket",
        Service::Linear => "linear",
        Service::Jira => "jira",
        Service::Trello => "trello",
        Service::Clickup => "clickup",
    }
}

pub fn service_named(id: &str) -> Option<Service> {
    SERVICES.into_iter().find(|one| service_id(*one) == id)
}

/// It hosts code, rather than tracking issues.
pub fn hosts_code(service: Service) -> bool {
    matches!(
        service,
        Service::Github | Service::Gitlab | Service::Bitbucket
    )
}

/// The service a product is an edition of: Bitbucket for Bitbucket Cloud and Data Center alike.
pub fn service_of_product(product: Product) -> Service {
    match product {
        Product::Github => Service::Github,
        Product::Gitlab => Service::Gitlab,
        Product::BitbucketCloud | Product::BitbucketDc => Service::Bitbucket,
        Product::Linear => Service::Linear,
        Product::JiraCloud | Product::JiraDc => Service::Jira,
        Product::Trello => Service::Trello,
        Product::Clickup => Service::Clickup,
    }
}
