//! Trello, a tracker, over its REST API. A card goes by its short link (the `c/<shortLink>` of its address), which the API takes
//! as well as its id, and which is its key: a card's number is only its board's, and `#12` names a repository's issue
//! everywhere else. A card's status is its list; it has no priority. Its description is Markdown already. Its credential, an
//! OAuth token of Althar's app or the person's API key with the token made for it, goes in a header, never in a URL. A due date
//! is a moment on Trello, shown in each reader's own zone, and a day here: a day set goes as noon UTC, the same day from UTC−12
//! to UTC+11, and one read is its day in UTC.

mod access;
mod answers;
mod changes;
mod choices;
mod find;

use std::collections::BTreeMap;
use std::sync::LazyLock;

pub use access::{TRELLO_SCOPES, access_trello};
pub use answers::{category_of, made_at};
pub use find::{Archive, search_query};

use serde_json::Value;

use crate::code_hosts::boxed::tracker_calls;
use crate::credentials::AdapterOptions;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Http, without_trailing_slashes};
use crate::model::{
    Assignees, FindBy, IssueField, IssueFilter, Product, TrackerCapabilities, cant_change,
};
use crate::shape::Shape;

const PRODUCT: Product = Product::Trello;

fn failed(reason: Reason, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, reason, message)
}

althar_kit::js::patterns! {
    /// A credential Trello didn't take, as it says so.
    NOT_TAKEN = any_case(r"^(invalid|expired) (token|key)$");
    /// What an account may not see or change, as it says so.
    NOT_ALLOWED = any_case(r"permission|read-only");
    /// Trello's ids and short links.
    ID = new(r"^[A-Za-z0-9]+$");
}

/// Trello says why it refused in plain words, and its statuses don't always match them: a token it won't take can come as a
/// 400, and a 401 can mean only that this account may not see or change the card. Only the first is a sign-in to do again.
pub fn classified(refused: ConnectorFailed) -> ConnectorFailed {
    let reason = if NOT_TAKEN.test(&refused.message) {
        Reason::Unauthorized
    } else if refused.reason == Reason::Unauthorized && NOT_ALLOWED.test(&refused.message) {
        Reason::Forbidden
    } else {
        refused.reason
    };
    if reason == refused.reason {
        return refused;
    }
    ConnectorFailed {
        status: refused.status,
        ..failed(reason, refused.message)
    }
}

/// An id, checked: anything but letters and digits isn't one of Trello's, and isn't put in a URL.
fn named<'a>(id: &'a str, what: &str) -> Result<&'a str, ConnectorFailed> {
    let strange = || failed(Reason::NotFound, format!("Not a Trello {what}: {id}"));
    ID.test(id).then_some(id).ok_or_else(strange)
}

/// Why a card hasn't each field Trello can't change, in words an agent can pass on.
fn hasnt(field: IssueField) -> Option<&'static str> {
    Some(match field {
        IssueField::Priority => "a Trello card has no priority",
        IssueField::Project => "a card’s project is its board",
        IssueField::Milestone => "a Trello card has no milestone",
        IssueField::Cycle => "a Trello card has no cycle",
        IssueField::Parent => "a Trello card isn’t part of another card",
        IssueField::Estimate => "a Trello card has no estimate",
        IssueField::Type => "a Trello card has no type",
        IssueField::Components => "a Trello card has no components",
        _ => return None,
    })
}

/// The refusal of a field a card hasn't.
fn unchanged(field: IssueField) -> Option<ConnectorFailed> {
    hasnt(field).map(|why| cant_change(PRODUCT, field, why))
}

/// What Trello does as a tracker: several people to a card, and what of a card it has.
pub static TRELLO_TRACKING: LazyLock<TrackerCapabilities> = LazyLock::new(|| {
    use IssueField::{Assignee, Close, Description, Due, Labels, Status, Title};
    let why = |field, why: &str| (field, why.to_owned());
    TrackerCapabilities {
        links: true,
        starts: true,
        // Its list, its archive, its people, labels, due day, name and description.
        changes: vec![Status, Close, Assignee, Labels, Due, Title, Description],
        // Trello files a card with its people and due date as well as its name, description and labels.
        creates: vec![Assignee, Due],
        assignees: Assignees::Many,
        // Its search takes words, labels and a list's name; what it can't narrow by, Althar does with the cards it gives; cards
        // by key are read one by one. A card has no priority, project, milestone, cycle or parent.
        finds: BTreeMap::from([
            (IssueFilter::Text, FindBy::Search),
            (IssueFilter::Labels, FindBy::Search),
            (IssueFilter::Status, FindBy::After),
            (IssueFilter::Assignee, FindBy::After),
            (IssueFilter::UpdatedSince, FindBy::After),
            (IssueFilter::Keys, FindBy::Search),
        ]),
        repositories: false,
        gaps: BTreeMap::from([
            why(IssueField::Project, "a Trello card’s project is its board"),
            why(IssueField::Milestone, "a Trello card has no milestone"),
            why(IssueField::Parent, "a Trello card has no parent"),
            why(IssueField::Estimate, "a Trello card has no estimate"),
            why(IssueField::Type, "a Trello card has no type"),
        ]),
    }
});

/// A connection to Trello.
pub struct Trello {
    http: Http,
    api: String,
}

impl Trello {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        Self {
            http: Http::new(PRODUCT, options),
            api: without_trailing_slashes(&options.api_url).to_owned(),
        }
    }

    /// A call, its refusal read by Trello's own words.
    async fn call<S: Shape>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<S, ConnectorFailed> {
        let url = format!("{}{path}", self.api);
        let asked = self.http.json(method, &url, body).await;
        asked.map_err(classified)
    }

    async fn get<S: Shape>(&self, path: &str) -> Result<S, ConnectorFailed> {
        self.call("GET", path, None).await
    }
}

tracker_calls!(Trello, &TRELLO_TRACKING);
