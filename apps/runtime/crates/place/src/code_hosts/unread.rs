//! Why a repository's pull requests couldn't be read, in words the coordinator can say to the person (`failureWords`,
//! packages/runtime/src/connections/codeHosts/pullRequestList.ts).

use althar_connectors::errors::{ConnectorFailed, Reason};

/// Why, where its host calls one a `noun`.
pub fn unread_words(failed: &ConnectorFailed, noun: &str) -> String {
    let said = &failed.message;
    match (failed.reason, &failed.scope) {
        (Reason::Forbidden, Some(scope)) => format!(
            "Althar’s connection can’t list its {noun}s: it lacks {scope}. The person gives the connection that in Settings, or connects again with a token that has it."
        ),
        (Reason::Forbidden, None) => format!("The host refused to list its {noun}s: {said}"),
        (Reason::NotFound, _) => "Althar’s sign-in can’t see this repository.".to_owned(),
        (Reason::Unauthorized, _) => {
            "Althar’s sign-in to its host needs renewing: the person signs in again in Settings."
                .to_owned()
        }
        (Reason::RateLimited, _) => {
            let until = failed.retry_at.as_ref().map(|at| format!(" until {at}"));
            let until = until.unwrap_or_default();
            format!("The host asks Althar to wait{until} before asking again.")
        }
        (Reason::Rejected, _) => said.clone(),
        (Reason::Unreachable | Reason::InvalidResponse, _) => {
            format!("The host didn’t answer as it should: {said}")
        }
    }
}
