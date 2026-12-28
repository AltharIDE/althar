//! ClickUp, a tracker, over its REST API (v2). A workspace (the API's "team") holds spaces, a space folders, and a folder lists; a
//! task lives on a list, and a list has its own statuses, each of a type: open, custom, done or closed. A task goes by its id,
//! and by its custom id (DEV-12) where its workspace gives them, which is then its key. A personal token reaches every workspace
//! its person is in, and goes in the Authorization header as it is. A description is read and written as Markdown; a comment is
//! plain text, so Markdown goes as it is written. A due date is a moment in milliseconds, and a day here: a day set goes as noon
//! UTC with no time of day, and one read is its day in UTC. A pull request is linked to a task by a comment, since ClickUp has
//! no link to attach to one.

mod access;
mod answers;
mod changes;
mod choices;
mod comments;
mod filing;
mod find;
mod lists;
mod tasks;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};

pub use access::access_clickup;
pub use answers::category_of;

use serde_json::Value;

use crate::code_hosts::boxed::tracker_calls;
use crate::credentials::AdapterOptions;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Http, without_trailing_slashes};
use crate::json::{Num, number_in};
use crate::model::{
    Assignees, FindBy, IssueField, IssueFilter, Product, TrackerCapabilities, cant_change,
};
use crate::shape::Shape;
use answers::Types;

const PRODUCT: Product = Product::ClickUp;

fn failed(reason: Reason, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(PRODUCT, reason, message)
}

fn not_found(what: &str, id: &str) -> ConnectorFailed {
    failed(Reason::NotFound, format!("Not a ClickUp {what}: {id}"))
}

althar_kit::js::patterns! {
    /// ClickUp's ids.
    ID = new(r"^[A-Za-z0-9]+$");
    /// Those that are numbers, as a person's.
    NUMBER = new(r"^\d+$");
}

/// An id, checked: anything but letters and digits isn't one of ClickUp's, and isn't put in a URL.
fn named<'a>(id: &'a str, what: &str) -> Result<&'a str, ConnectorFailed> {
    let strange = || not_found(what, id);
    ID.test(id).then_some(id).ok_or_else(strange)
}

/// An id that is a number, as ClickUp takes it.
fn numbered(id: &str, what: &str) -> Result<Num, ConnectorFailed> {
    let number = number_in(id).filter(|_| NUMBER.test(id));
    number.map(Num).ok_or_else(|| not_found(what, id))
}

const OF_SPRINTS: &str = "ClickUp’s sprints are lists of their own: Althar can’t set one yet";

/// Why a task hasn't each field ClickUp can't change here, in words an agent can pass on.
fn hasnt(field: IssueField) -> Option<&'static str> {
    Some(match field {
        IssueField::Project => "a ClickUp task’s project is its list",
        IssueField::Milestone => "a ClickUp task has no milestone",
        IssueField::Cycle => OF_SPRINTS,
        IssueField::Components => "a ClickUp task has no components",
        _ => return None,
    })
}

/// The refusal of a field a task hasn't.
fn unchanged(field: IssueField) -> Option<ConnectorFailed> {
    hasnt(field).map(|why| cant_change(PRODUCT, field, why))
}

/// What ClickUp does as a tracker: several people to a task, and what of a task it has.
pub static CLICKUP_TRACKING: LazyLock<TrackerCapabilities> = LazyLock::new(|| {
    use IssueField::{
        Assignee, Close, Description, Due, Estimate, Labels, Parent, Priority, Status, Title, Type,
    };
    TrackerCapabilities {
        // By a comment on the task: ClickUp has no link to attach.
        links: true,
        starts: true,
        // Its status, closing it, its priority, people, tags, due day, name and description, its parent, type and sprint points,
        // which are its estimate.
        changes: vec![
            Status,
            Close,
            Priority,
            Assignee,
            Labels,
            Due,
            Title,
            Description,
            Parent,
            Estimate,
            Type,
        ],
        // It files a task with these as well as its name, description, tags and priority; its type and sprint points are set right
        // after.
        creates: vec![Assignee, Due, Status, Parent],
        assignees: Assignees::Many,
        // Its task lists take tags, the account's own and a moment since; words, statuses, people and priorities Althar narrows by
        // after. Tasks by key are read one by one.
        finds: BTreeMap::from([
            (IssueFilter::Text, FindBy::After),
            (IssueFilter::Labels, FindBy::Search),
            (IssueFilter::Status, FindBy::After),
            (IssueFilter::Assignee, FindBy::After),
            (IssueFilter::Priority, FindBy::After),
            (IssueFilter::UpdatedSince, FindBy::Search),
            (IssueFilter::Keys, FindBy::Search),
        ]),
        repositories: false,
        gaps: BTreeMap::from([
            (
                IssueField::Project,
                "a ClickUp task’s project is its list".to_owned(),
            ),
            (IssueField::Cycle, OF_SPRINTS.to_owned()),
        ]),
    }
});

/// A workspace's task types, and when they were read.
#[derive(Clone)]
struct ReadTypes {
    at: i64,
    types: Option<Arc<Types>>,
}

/// A connection to ClickUp.
pub struct ClickUp {
    http: Http,
    api: String,
    /// Each workspace's task types, by its id.
    types: Mutex<HashMap<String, ReadTypes>>,
}

impl ClickUp {
    /// A connection, from what every adapter is made from.
    pub fn new(options: &AdapterOptions) -> Self {
        Self {
            http: Http::new(PRODUCT, options),
            api: without_trailing_slashes(&options.api_url).to_owned(),
            types: Mutex::default(),
        }
    }

    async fn call<S: Shape>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<S, ConnectorFailed> {
        let url = format!("{}{path}", self.api);
        self.http.json(method, &url, body).await
    }

    async fn get<S: Shape>(&self, path: &str) -> Result<S, ConnectorFailed> {
        self.call("GET", path, None).await
    }
}

tracker_calls!(ClickUp, &CLICKUP_TRACKING);
