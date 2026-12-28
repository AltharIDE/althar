//! Linear, a tracker, over its GraphQL API. An issue goes by its identifier (MER-231), which `issue(id:)` takes as well as its
//! UUID. A personal API key is sent as it is; an OAuth token as a bearer.

mod access;
mod answers;
mod changes;
mod choices;
mod filter;
mod issues;
pub mod resources;
pub mod upload;

use std::collections::BTreeMap;
use std::sync::LazyLock;

pub use access::access_linear;
pub use answers::category_of;
pub use changes::{change_input, create_input};
pub use filter::filter_of;

use crate::code_hosts::boxed::tracker_calls;
use crate::credentials::AdapterOptions;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Http, without_trailing_slashes};
use crate::model::{Assignees, FindBy, IssueField, IssueFilter, Product, TrackerCapabilities};

const PRODUCT: Product = Product::Linear;

/// The most Linear gives to a page: a search asking for more is held to it.
const MOST: usize = 250;

fn rejected(message: &str) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, Reason::Rejected, message)
}

/// Where Linear's API takes a query.
fn graphql_at(api_url: &str) -> String {
    format!("{}/graphql", without_trailing_slashes(api_url))
}

/// What Linear does as a tracker: one person to an issue, and a search its `IssueFilter` narrows by every filter.
pub static LINEAR_TRACKING: LazyLock<TrackerCapabilities> = LazyLock::new(|| {
    use IssueField::{
        Assignee, Close, Cycle, Description, Due, Estimate, Labels, Milestone, Parent, Priority,
        Project, Status, Title, Type,
    };
    let every = IssueFilter::ALL.iter();
    TrackerCapabilities {
        links: true,
        starts: true,
        // Every field it has. It has no issue type or components.
        changes: vec![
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
        // What of them Linear's `IssueCreateInput` sets as it files one.
        creates: vec![
            Status, Assignee, Project, Milestone, Cycle, Parent, Estimate, Due,
        ],
        assignees: Assignees::One,
        finds: every.map(|filter| (*filter, FindBy::Search)).collect(),
        repositories: false,
        gaps: BTreeMap::from([(
            Type,
            "Linear has no issue types: a label says what kind it is".to_owned(),
        )]),
    }
});

/// A connection to Linear.
pub struct Linear {
    http: Http,
    url: String,
}

impl Linear {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        Self {
            http: Http::new(PRODUCT, options),
            url: graphql_at(&options.api_url),
        }
    }
}

tracker_calls!(Linear, &LINEAR_TRACKING);
