//! What a GraphQL service says went wrong.

use serde_json::Value;

use super::failures::plain_error;
use crate::errors::{ConnectorFailed, Reason};
use crate::model::Product;
use crate::shape::shape;

shape! {
    /// A GraphQL `errors` entry: GitHub names a `type`, Linear an extension code.
    pub struct GraphqlError {
        message: String,
        kind("type")?: String,
        extensions?: GraphqlExtensions,
    }

    /// What an entry adds of its own.
    pub struct GraphqlExtensions {
        code?: String,
        kind("type")?: String,
    }

    /// A GraphQL answer.
    pub struct Envelope {
        data?: Option<Value>,
        errors?: Vec<GraphqlError>,
    }
}

althar_kit::js::patterns! {
    /// A query that writes.
    MUTATION = new(r"\bmutation\b");
}

/// Classifies a GraphQL `errors` entry.
pub fn graphql_failure(product: Product, error: &GraphqlError, status: u16) -> ConnectorFailed {
    let extensions = error.extensions.as_ref();
    let code = error
        .kind
        .as_ref()
        .or_else(|| extensions?.code.as_ref())
        .or_else(|| extensions?.kind.as_ref());
    let code = code.map(|code| code.to_uppercase()).unwrap_or_default();
    let says = |words: &[&str]| words.iter().any(|word| code.contains(word));
    // The service failing as it worked on it (a 5xx, an internal error) is no refusal: a mutation may have gone through.
    let reason = if status >= 500 || says(&["INTERNAL"]) {
        Reason::Unreachable
    } else if says(&["AUTHENTICATION", "UNAUTHENTICATED"]) {
        Reason::Unauthorized
    } else if says(&["RATELIMIT", "RATE_LIMIT"]) {
        Reason::RateLimited
    } else if says(&["FORBIDDEN", "INSUFFICIENT_SCOPES"]) {
        Reason::Forbidden
    } else if says(&["NOT_FOUND"]) {
        Reason::NotFound
    } else {
        Reason::Rejected
    };
    let said = plain_error(&error.message);
    let said = if said.is_empty() {
        "The service refused the request".to_owned()
    } else {
        said
    };
    ConnectorFailed::new(product, reason, said)
}

/// Whether a query writes.
pub(super) fn is_mutation(query: &str) -> bool {
    MUTATION.test(query)
}

/// Whether an answer's `data` has any field that isn't null: what a mutation that failed part-way still answers.
pub(super) fn answered_any(data: &Value) -> bool {
    match data {
        Value::Null => false,
        Value::Object(fields) => fields.values().any(|field| !field.is_null()),
        Value::Array(all) => all.iter().any(|one| !one.is_null()),
        _ => true,
    }
}
