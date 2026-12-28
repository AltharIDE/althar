//! How a product's check (`access`) asks its service: one question at a time, with the connection's credential, bounded in
//! time, and its answer kept whatever its status, since a refusal is itself what a check learns. Nothing here fails: an
//! answer that never came is status 0, with why. Its lines come out of the answers by the helpers below, which every
//! product's check shares.

use std::time::Duration;

use althar_kit::js::slice_to;
use bytes::Bytes;
use serde_json::{Value, json};
use url::Url;

use super::access::{AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState};
use crate::http::{Headers, NoReply, Redirects, Request, Response, decoded, host_of, message_of};
use crate::json::{parse, stringify};
use crate::secret::Secret;
use crate::shape::Shape;

/// How long a service has to answer each question.
const ANSWERS_WITHIN: Duration = Duration::from_secs(15);

/// How big an answer to one may be.
const ANSWER_LIMIT: usize = 16 * 1024 * 1024;

/// What a service answered one of a check's questions.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// The HTTP status; 0 when nothing answered.
    pub status: u16,
    /// Its headers.
    pub headers: Headers,
    /// The body as JSON; null when it isn't.
    pub json: Value,
    /// What went wrong, in the service's own words, or why nothing answered; empty for a success.
    pub message: String,
}

/// What a question is asked with beside the credential.
#[derive(Clone, Copy, Default)]
pub struct Asking<'a> {
    /// The headers its adapter sends.
    pub headers: &'a [(&'a str, &'a str)],
    /// A GraphQL query, in place of a GET.
    pub query: Option<&'a str>,
}

/// A GET, or a GraphQL query where one is given, signed in with the connection's credential and sent with the headers its
/// adapter sends. The credential goes in a header, never in the address.
pub async fn probe(input: &AccessInput, url: &str, asking: Asking<'_>) -> Answer {
    let mut headers =
        Headers::from_iter([("user-agent", "Althar"), ("accept", "application/json")]);
    for (name, value) in asking.headers {
        headers.set(name, *value);
    }
    if asking.query.is_some() {
        headers.set("content-type", "application/json");
    }
    let method = if asking.query.is_some() {
        "POST"
    } else {
        "GET"
    };
    let body = |query: &str| Bytes::from(stringify(&json!({ "query": query })));
    let request = Request {
        method: method.to_owned(),
        url: url.to_owned(),
        authorization: Some(input.credential.authorization()),
        headers,
        body: asking.query.map(body),
        redirects: Redirects::Follow,
    };
    let unanswered = |message: String| Answer {
        message,
        ..Answer::default()
    };
    let asked = async {
        let response = input.fetch.fetch(request).await?;
        let (status, headers) = (response.status, response.headers.clone());
        let body = response.read(ANSWER_LIMIT).await?.unwrap_or_default();
        Ok((status, headers, decoded(&body)))
    };
    let answered: Result<_, NoReply> = tokio::select! {
        biased;
        answered = asked => answered,
        () = input.clock.sleep(ANSWERS_WITHIN) =>
            return unanswered("The service did not answer in time".to_owned()),
    };
    match answered {
        Err(why) => unanswered(slice_to(&why.to_string(), 300)),
        Ok((status, headers, text)) => Answer {
            status,
            headers,
            json: parse(&text).unwrap_or_default(),
            message: if (200..300).contains(&status) {
                String::new()
            } else {
                message_of(&text, &status.to_string())
            },
        },
    }
}

/// What a push would be answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushAnswer {
    /// The host would take it.
    Yes,
    /// It is refused.
    No,
    /// Nothing that says either: nothing answered, a server error, a rate limit, no such page.
    Unsaid,
}

/// Whether a sign-in may push to a repository, as git's first question of a push is answered: the receive-pack advertisement
/// (`info/refs?service=git-receive-pack`), which sends nothing and changes nothing, but which a host answers only for one
/// that may write there. Where it is unsaid, the check goes by what else it knows.
pub async fn push_answer(input: &AccessInput, git_url: &str, authorization: Secret) -> PushAnswer {
    let request = Request {
        method: "GET".to_owned(),
        url: format!("{git_url}/info/refs?service=git-receive-pack"),
        authorization: Some(authorization),
        headers: Headers::from_iter([
            ("user-agent", "git/2.47.0 (Althar)"),
            ("git-protocol", "version=2"),
        ]),
        body: None,
        redirects: Redirects::Follow,
    };
    // Nothing of the body is wanted: what the status says is the answer.
    let answered = tokio::select! {
        biased;
        answered = input.fetch.fetch(request) => answered,
        () = input.clock.sleep(ANSWERS_WITHIN) => return PushAnswer::Unsaid,
    };
    match answered {
        Ok(Response { status, .. }) if (200..300).contains(&status) => PushAnswer::Yes,
        Ok(Response { headers, .. }) if headers.has("retry-after") || spent(&headers) => {
            PushAnswer::Unsaid
        }
        Ok(Response {
            status: 401 | 403, ..
        }) => PushAnswer::No,
        _ => PushAnswer::Unsaid,
    }
}

fn spent(headers: &Headers) -> bool {
    headers.get("x-ratelimit-remaining").as_deref() == Some("0")
}

impl Answer {
    /// Whether it is a success.
    pub fn answered(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Its body read as a shape; none when it doesn't fit.
    pub fn read<S: Shape>(&self) -> Option<S> {
        S::fits(&self.json)
    }

    /// Whether it was held back by a rate limit, which says nothing of what the credential may do.
    pub fn limited(&self) -> bool {
        let held_back = || spent(&self.headers) || self.headers.has("retry-after");
        self.status == 429 || (self.status == 403 && held_back())
    }

    /// Whether something went wrong on the way, rather than the service judging the credential: nothing answered, it failed,
    /// or it limited the rate.
    pub fn troubled(&self) -> bool {
        self.status == 0 || self.status >= 500 || self.limited()
    }

    /// It couldn't be asked: the service's own words.
    pub fn failed(&self) -> AccessReason {
        AccessReason::Failed {
            message: self.message.clone(),
        }
    }

    /// Why a question about the account wasn't answered: a credential the service didn't take, or its own words.
    pub fn refusal(&self) -> AccessReason {
        if self.status == 401 {
            AccessReason::Refused
        } else {
            self.failed()
        }
    }
}

/// A success Althar couldn't read.
pub fn unreadable() -> AccessReason {
    AccessReason::Failed {
        message: "An answer Althar couldn’t read".to_owned(),
    }
}

/// A check that stopped at a line: who it signs in as wasn't learnt, and nothing after it could be asked.
pub fn stopped(lines: Vec<AccessLine>) -> AccessReport {
    AccessReport {
        account: None,
        lines,
        expires_at: None,
        scopes: None,
        reached: None,
    }
}

/// A server's line, or a site's, from the first answer it gave: it answered, or nothing did.
pub fn server_line(need: AccessNeed, web_url: &str, answer: &Answer) -> AccessLine {
    let silent = answer.status == 0;
    let host = Url::parse(web_url).map_or_else(|_| web_url.to_owned(), |url| host_of(&url));
    let state = if silent {
        AccessState::No
    } else {
        AccessState::Ok
    };
    AccessLine {
        fact: Some(host),
        reason: silent.then(|| answer.failed()),
        ..AccessLine::new(need, state)
    }
}

/// What a check learns of one repository: what it found there, or why it doesn't see it.
pub struct Reached<A> {
    /// The repository.
    pub path: Vec<String>,
    /// What was found, or why not.
    pub seen: Result<A, AccessReason>,
}

/// The reach line: ok when every repository is seen, or else the first one's reason, with every repository it doesn't see named
/// together. The fact is what the repositories it sees say.
pub fn reach_line<A>(reached: &[Reached<A>], fact: Option<String>) -> AccessLine {
    let mut missed = reached.iter().filter_map(|one| one.seen.as_ref().err());
    let Some(first) = missed.next() else {
        return AccessLine {
            fact,
            ..AccessLine::new(AccessNeed::Reach, AccessState::Ok)
        };
    };
    let reason = match first {
        AccessReason::Unseen { url, .. } => AccessReason::Unseen {
            names: reached
                .iter()
                .filter(|one| matches!(one.seen, Err(AccessReason::Unseen { .. })))
                .map(|one| one.path.join("/"))
                .collect(),
            url: url.clone(),
        },
        other => other.clone(),
    };
    AccessLine {
        fact,
        reason: Some(reason),
        ..AccessLine::new(AccessNeed::Reach, AccessState::No)
    }
}
