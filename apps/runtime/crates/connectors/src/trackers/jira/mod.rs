//! Jira, a tracker: Jira Cloud over version 3 of its REST API, and Jira Data Center over version 2. An issue goes by its key,
//! PROJ-123. The two editions differ in three ways: who someone is (Cloud's account id, Data Center's user name), how text is
//! written (Cloud's Atlassian Document Format, Data Center's wiki markup; see `text`), and where a search goes (Cloud removed
//! `/search` in 2025 for `/search/jql`; Data Center keeps it). Cloud signs in with the account's email and an API token, Data
//! Center with a personal access token as a bearer.

mod access;
mod answers;
mod changes;
mod choices;
mod filing;
mod find;
mod jql;
mod priorities;
pub mod text;

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, PoisonError};

pub use access::access_jira;
pub use answers::category_of;
pub use choices::jira_label_of;
pub use jql::{Found, jql_for};
pub use priorities::level_of;

use serde_json::Value;

use crate::code_hosts::boxed::tracker_calls;
use crate::credentials::AdapterOptions;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Http, without_trailing_slashes};
use crate::model::{
    Assignees, FindBy, IssueField, IssueFilter, Product, TrackerCapabilities, cant_change,
};
use crate::products::escapes::encode_component;
use crate::products::site_of;
use crate::shape::{Shape, shape};

/// What Jira changes of an issue, and what of it an issue is filed with: all but its project, sprint and story points; its status
/// only after, as its workflow moves it. An issue has one assignee.
pub static JIRA_TRACKING: LazyLock<TrackerCapabilities> = LazyLock::new(|| {
    use IssueField::{
        Assignee, Close, Components, Cycle, Description, Due, Estimate, Labels, Milestone, Parent,
        Priority, Project, Status, Title, Type,
    };
    let gap = |field| (field, cant(field).to_owned());
    // JQL narrows by all but a project, which is where a Jira issue lives (its container); a cycle is its sprint.
    let finds = [
        IssueFilter::Text,
        IssueFilter::Labels,
        IssueFilter::Status,
        IssueFilter::Milestone,
        IssueFilter::Cycle,
        IssueFilter::Assignee,
        IssueFilter::Priority,
        IssueFilter::Parent,
        IssueFilter::UpdatedSince,
        IssueFilter::Keys,
    ];
    TrackerCapabilities {
        links: true,
        starts: true,
        changes: vec![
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
        creates: vec![Assignee, Milestone, Parent, Type, Components, Due],
        assignees: Assignees::One,
        finds: BTreeMap::from(finds.map(|filter| (filter, FindBy::Search))),
        repositories: false,
        gaps: BTreeMap::from([gap(Project), gap(Cycle), gap(Estimate)]),
    }
});

/// Why Jira, or Althar on it, can't change a field it has no way to here, in words an agent can pass on.
fn cant(field: IssueField) -> &'static str {
    match field {
        IssueField::Project => "Jira moves an issue to another project only by its own Move",
        IssueField::Cycle => "Jira’s sprints belong to its boards: Althar can’t set one yet",
        IssueField::Estimate => {
            "Jira’s story points are a field each site names: Althar can’t set them yet"
        }
        _ => "Jira has no such field",
    }
}

shape! {
    /// Who a Cloud site is to Atlassian's gateway.
    struct Tenant { cloud_id("cloudId"): String }
}

/// Where Atlassian's gateway answers for a site, by its id.
fn gateway_of(cloud_id: &str) -> String {
    let cloud_id = encode_component(cloud_id);
    format!("https://api.atlassian.com/ex/jira/{cloud_id}/rest/api/3")
}

/// The address a site's id is asked at.
fn tenant_of(site: &str) -> String {
    format!("{site}/_edge/tenant_info")
}

fn issue_path(key: &str) -> String {
    format!("/issue/{}", encode_component(key))
}

/// A connection to Jira, Cloud or Data Center.
pub struct Jira {
    http: Http,
    cloud: bool,
    site: String,
    api: String,
    /// Atlassian's gateway to the site, once it has taken a token the site wouldn't.
    gateway: Mutex<Option<String>>,
}

impl Jira {
    /// Jira Cloud, at a site's address (`https://meridian.atlassian.net`, or its own domain, with its API at the atlassian.net
    /// one).
    pub fn cloud(options: &AdapterOptions) -> Self {
        Self::made(Product::JiraCloud, site_of(&options.web_url), options)
    }

    /// Jira Data Center, at an instance's address.
    pub fn data_center(options: &AdapterOptions) -> Self {
        let site = without_trailing_slashes(&options.web_url).to_owned();
        Self::made(Product::JiraDataCenter, site, options)
    }

    fn made(product: Product, site: String, options: &AdapterOptions) -> Self {
        Self {
            http: Http::new(product, options),
            cloud: product == Product::JiraCloud,
            site,
            api: without_trailing_slashes(&options.api_url).to_owned(),
            gateway: Mutex::default(),
        }
    }

    fn product(&self) -> Product {
        self.http.product()
    }

    fn failed(&self, reason: Reason, message: impl Into<String>) -> ConnectorFailed {
        ConnectorFailed::new(self.product(), reason, message)
    }

    /// The refusal of a field Jira can't change here.
    fn refusal_for(&self, field: IssueField) -> ConnectorFailed {
        cant_change(self.product(), field, cant(field))
    }

    /// A call. An API token with scopes works only through Atlassian's gateway, never at the site's own address, and nothing in the
    /// token says which kind it is. So a call the site refuses as unauthorized is asked there once. The gateway is kept when it
    /// takes the token: it answers, or judges the request (not found, or not allowed). A failure that says nothing of the token
    /// (unreachable, too many calls) leaves the site to be tried first again next time. Data Center has no gateway.
    async fn call<S: Shape>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<S, ConnectorFailed> {
        let kept = || self.gateway.lock().unwrap_or_else(PoisonError::into_inner);
        let had = kept().clone();
        let first = format!("{}{path}", had.as_ref().unwrap_or(&self.api));
        let refused = match self.http.json(method, &first, body).await {
            Err(refused)
                if self.cloud && had.is_none() && refused.reason == Reason::Unauthorized =>
            {
                refused
            }
            answer => return answer,
        };
        // The site, or, for one on its own domain, its atlassian.net address, where its API is.
        let tenant = tenant_of(&site_of(&self.api));
        let Ok(Tenant { cloud_id }) = self.http.json("GET", &tenant, None).await else {
            // No gateway to ask: the site's own answer stands.
            return Err(refused);
        };
        let gateway = gateway_of(&cloud_id);
        let there = format!("{gateway}{path}");
        let answer = self.http.json(method, &there, body).await;
        match answer
            .as_ref()
            .map_err(|failed: &ConnectorFailed| failed.reason)
        {
            // Refused there too: so does the site's.
            Err(Reason::Unauthorized) => return Err(refused),
            Ok(_) | Err(Reason::NotFound | Reason::Forbidden) => *kept() = Some(gateway),
            Err(_) => {}
        }
        answer
    }

    async fn get<S: Shape>(&self, path: &str) -> Result<S, ConnectorFailed> {
        self.call("GET", path, None).await
    }
}

tracker_calls!(Jira, &JIRA_TRACKING);
