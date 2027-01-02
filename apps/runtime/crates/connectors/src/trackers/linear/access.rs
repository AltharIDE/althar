//! What a Linear connection can do. Its sign-in asks to read and write, so a token from it may comment on issues, move them and
//! file them (Linear's `write` covers `issues:create`); what a personal API key may do isn't said, as keys can be limited where
//! they are made.

use althar_kit::js::slice_to;
use futures_util::future::BoxFuture;
use serde_json::Value;

use super::answers::{Nodes, Teams, VIEWER, Viewer};
use super::graphql_at;
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState, SignedInBy,
};
use crate::checks::probe::{Answer, Asking, probe, stopped, unreadable};
use crate::json::Num;
use crate::shape::{Shape, shape};

shape! {
    struct Extensions { code?: String, kind("type")?: String }
    struct Wrong { message: String, extensions?: Extensions }
    struct Envelope { data?: Option<Value>, errors?: Vec<Wrong> }
    struct TeamKey { key: String }
}

/// What a Linear connection can do.
pub fn access_linear(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(check(input))
}

/// A query's data, or why there is none: Linear says a credential it didn't take in a 400 as often as a 401.
fn data_of<T: Shape>(answer: &Answer) -> Result<T, AccessReason> {
    let envelope = answer.read::<Envelope>();
    let errors = envelope.as_ref().and_then(|said| said.errors.as_ref());
    if let Some(error) = errors.and_then(|errors| errors.first()) {
        let more = error.extensions.as_ref();
        let said = [
            more.and_then(|more| more.code.as_ref()),
            more.and_then(|more| more.kind.as_ref()),
        ];
        let said = said.into_iter().flatten().map(|said| said.to_uppercase());
        // UNAUTHENTICATED says it too.
        let unknown =
            |said: String| said.contains("AUTHENTICATION") || said.contains("UNAUTHENTICATED");
        return Err(if said.into_iter().any(unknown) {
            AccessReason::Refused
        } else {
            AccessReason::Failed {
                message: slice_to(&error.message, 300),
            }
        });
    }
    if !answer.answered() {
        return Err(answer.refusal());
    }
    let data = envelope.and_then(|said| said.data.flatten());
    let data = data.and_then(|data| T::fits(&data));
    data.ok_or_else(unreadable)
}

async fn ask<T: Shape>(input: &AccessInput, query: &str) -> Result<T, AccessReason> {
    let asking = Asking {
        query: Some(query),
        ..Asking::default()
    };
    data_of(&probe(input, &graphql_at(&input.api_url), asking).await)
}

async fn check(input: &AccessInput) -> AccessReport {
    let because = |need: AccessNeed, state: AccessState, reason: AccessReason| AccessLine {
        reason: Some(reason),
        ..AccessLine::new(need, state)
    };
    let me = match ask::<Viewer>(input, &format!("query {{ {VIEWER} }}")).await {
        Ok(me) => me,
        Err(reason) => {
            return stopped(vec![because(AccessNeed::Account, AccessState::No, reason)]);
        }
    };
    let query = "query { teams(first: 100) { nodes { key } } }";
    let teams = match ask::<Teams<Nodes<Vec<TeamKey>>>>(input, query).await {
        Ok(Teams(Nodes(teams))) => AccessLine {
            count: Some(Num::from(teams.len())),
            ..AccessLine::new(AccessNeed::Read, AccessState::Ok)
        },
        Err(reason) => because(AccessNeed::Read, AccessState::No, reason),
    };
    let write = |need: AccessNeed| match input.auth {
        SignedInBy::Pkce => AccessLine::new(need, AccessState::Ok),
        _ => because(need, AccessState::Unknown, AccessReason::Unreadable),
    };
    let account = AccessLine {
        fact: Some(format!("{} · {}", me.viewer.name, me.organization.name)),
        ..AccessLine::new(AccessNeed::Account, AccessState::Ok)
    };
    AccessReport {
        account: Some(me.account()),
        lines: vec![
            account,
            teams,
            write(AccessNeed::Comment),
            write(AccessNeed::Move),
        ],
        expires_at: None,
        scopes: None,
        reached: None,
    }
}
