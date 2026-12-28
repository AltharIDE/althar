//! What a Bitbucket Data Center connection can do. Its server answers first, and says who the token signs in as in a header. What
//! an HTTP access token itself may do can't be read: only an account that can't write to a repository, which no token of it
//! then can, is certain.

use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, stream};

use super::answers::{Listed, RepositoryAnswer, UserAnswer};
use super::repositories::{WithId, account_of, named_by, users_at, writable_at};
use super::{place_of, properties_at};
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::checks::probe::{
    Answer, Asking, Reached, probe, reach_line, server_line, stopped, unreadable,
};
use crate::http::without_trailing_slashes;
use crate::shape::Shape;

/// How many repositories are asked about at once.
const AT_ONCE: usize = 4;

/// What a connection to Bitbucket Data Center can do.
pub fn access_bitbucket_data_center(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(check(input))
}

async fn ask(input: &AccessInput, url: &str) -> Answer {
    probe(input, url, Asking::default()).await
}

/// A list, where it was answered with one.
async fn list<T: Shape>(input: &AccessInput, url: &str) -> Option<Vec<T>> {
    let answer = ask(input, url).await;
    let listed = answer.answered().then(|| answer.read::<Listed<T>>());
    listed.flatten().map(|listed| listed.values)
}

/// Whether the account may write to a repository, none where that isn't said, or why it isn't seen.
async fn writes(
    input: &AccessInput,
    api: &str,
    path: &[String],
) -> Result<Option<bool>, AccessReason> {
    // A remote's path may say more than `PROJECT/repo`: the last two are the repository.
    let (project, slug) = named_by(path);
    let answer = ask(input, &format!("{api}{}", place_of(project, slug))).await;
    if !answer.answered() {
        // Data Center's 401 is also its word for a repository the account may not see.
        return Err(match answer.status {
            401 | 403 | 404 => AccessReason::Unseen {
                names: vec![path.join("/")],
                url: None,
            },
            _ => answer.failed(),
        });
    }
    let found: RepositoryAnswer = answer.read().ok_or_else(unreadable)?;
    // As the adapter asks: the repositories it may write to, by this one's name.
    let writable = list::<WithId>(input, &writable_at(api, &found)).await;
    Ok(writable.map(|writable| writable.iter().any(|one| one.id == found.id)))
}

async fn check(input: &AccessInput) -> AccessReport {
    let api = without_trailing_slashes(&input.api_url);
    let properties = ask(input, &properties_at(api)).await;
    let server = server_line(AccessNeed::Server, &input.web_url, &properties);
    if properties.status == 0 {
        return stopped(vec![server]);
    }
    let because = |need: AccessNeed, state: AccessState, reason: AccessReason| AccessLine {
        reason: Some(reason),
        ..AccessLine::new(need, state)
    };
    // The properties answer anyone: no one named in the header is a token the server didn't take.
    let name = properties.headers.get("x-ausername");
    let Some(name) = name.filter(|_| properties.answered()) else {
        let reason = if properties.answered() {
            AccessReason::Refused
        } else {
            properties.refusal()
        };
        let account = because(AccessNeed::Account, AccessState::No, reason);
        return stopped(vec![server, account]);
    };
    let users = list::<UserAnswer>(input, &users_at(api, &name)).await;
    let id = properties.headers.get("x-auserid");
    let account = account_of(users.unwrap_or_default(), name, id);

    let mut asking: Vec<BoxFuture<'_, Reached<Option<bool>>>> = Vec::new();
    for path in &input.repositories {
        asking.push(Box::pin(async move {
            Reached {
                path: path.clone(),
                seen: writes(input, api, path).await,
            }
        }));
    }
    let asked = stream::iter(asking).buffered(AT_ONCE);
    let reached: Vec<Reached<Option<bool>>> = asked.collect().await;
    let mut lines = vec![
        server,
        AccessLine {
            fact: Some(account.login.clone()),
            ..AccessLine::new(AccessNeed::Account, AccessState::Ok)
        },
    ];
    if !reached.is_empty() {
        lines.push(reach_line(&reached, None));
    }
    // The account can't write to one: neither can its token. Where it can, the token's own permission isn't said.
    let cannot = reached.iter().any(|one| one.seen == Ok(Some(false)));
    let (state, reason) = if cannot {
        let role = AccessReason::Role {
            role: None,
            names: None,
        };
        (AccessState::No, role)
    } else {
        (AccessState::Unknown, AccessReason::Unreadable)
    };
    lines.push(because(AccessNeed::Push, state, reason.clone()));
    lines.push(because(AccessNeed::Changes, state, reason));
    AccessReport {
        account: Some(account),
        lines,
        expires_at: None,
        scopes: None,
        reached: None,
    }
}
