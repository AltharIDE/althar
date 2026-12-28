//! A service's API past the model, for the tools that reach further: each call prepared and checked before it is signed in,
//! at the connection's own root, never at a place a caller names.

mod attachments;
mod client;
mod discussion;
mod graphql;
mod lexer;
mod prepare;

pub use client::Client;
pub use discussion::{
    DiscussedIssue, IssueDiscussion, comment_on_issue, issue_comment_request, read_issue_discussion,
};
pub use prepare::prepare_api;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Fields;
use crate::model::{Asked, words};

words! {
    /// Jira's separately rooted public APIs.
    Namespace {
        /// Its boards and sprints.
        Agile = "agile",
        /// Its service desks.
        ServiceDesk = "service_desk",
    }
}

/// A call as it is asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ApiRequest {
    /// One of Jira's other APIs; left out for the connection's core API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<Namespace>,
    /// GET where it isn't said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Its path under the API's root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// What it sends: nothing, or JSON, null included.
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    pub body: Option<Value>,
    /// A GraphQL query or mutation, in place of a path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// The query's variables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variables: Option<Fields>,
}

fn given<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

/// A call checked, and ready to be sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiPlan {
    /// GET, POST and the like.
    pub method: String,
    /// Its path.
    pub path: String,
    /// Its whole address.
    pub url: String,
    /// Whether it changes anything there.
    pub write: bool,
    /// What it sends.
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    pub body: Option<Value>,
    /// Whether it is GraphQL.
    pub graphql: bool,
}

/// What a call was answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiResponse {
    /// Its status.
    pub status: u16,
    /// Its body.
    pub body: Value,
    /// Where the next page is: a relative path on this connection, or null. GraphQL carries its own `pageInfo`.
    pub next: Option<String>,
}

/// A connection's API past the model.
pub trait ServiceApi: Send + Sync {
    /// Checks a call, and says what would be sent.
    fn prepare(&self, request: &ApiRequest) -> Result<ApiPlan, crate::errors::ConnectorFailed>;

    /// Makes a call.
    fn request<'a>(&'a self, request: &'a ApiRequest) -> Asked<'a, ApiResponse>;

    /// Attaches a file to an issue.
    fn upload_attachment<'a>(
        &'a self,
        issue: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
    ) -> Asked<'a, ApiResponse>;
}
