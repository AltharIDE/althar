//! What a ClickUp connection can do. A personal token acts as its person, with whatever they may do in each workspace, and
//! ClickUp doesn't say what that is: reading is asked, commenting and moving tasks are unsaid.

use futures_util::future::BoxFuture;

use super::answers::Workspaces;
use super::tasks::Me;
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::checks::probe::{Answer, Asking, probe, stopped, unreadable};
use crate::http::without_trailing_slashes;
use crate::json::Num;
use crate::shape::shape;

shape! {
    /// ClickUp's own error: its words, and a code such as OAUTH_017.
    struct ClickUpError { code("ECODE")?: String }
}

/// What a ClickUp connection can do.
pub fn access_clickup(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(check(input))
}

async fn ask(input: &AccessInput, path: &str) -> Answer {
    let url = format!("{}{path}", without_trailing_slashes(&input.api_url));
    probe(input, &url, Asking::default()).await
}

fn because(need: AccessNeed, state: AccessState, reason: AccessReason) -> AccessLine {
    AccessLine {
        reason: Some(reason),
        ..AccessLine::new(need, state)
    }
}

async fn check(input: &AccessInput) -> AccessReport {
    let me = ask(input, "/user").await;
    let refused = |reason| stopped(vec![because(AccessNeed::Account, AccessState::No, reason)]);
    if !me.answered() {
        let code = me.read::<ClickUpError>().and_then(|said| said.code);
        if code.is_some_and(|code| code.starts_with("OAUTH_")) {
            return refused(AccessReason::Refused);
        }
        return refused(me.refusal());
    }
    let Some(Me { user }) = me.read() else {
        return refused(unreadable());
    };
    let teams = ask(input, "/team").await;
    let read = if teams.answered() {
        match teams.read::<Workspaces>() {
            None => because(AccessNeed::Read, AccessState::No, unreadable()),
            Some(listed) => AccessLine {
                count: Some(Num::from(listed.teams.len())),
                ..AccessLine::new(AccessNeed::Read, AccessState::Ok)
            },
        }
    } else {
        because(AccessNeed::Read, AccessState::No, teams.refusal())
    };
    let unsaid = |need| because(need, AccessState::Unknown, AccessReason::Unreadable);
    AccessReport {
        lines: vec![
            AccessLine {
                fact: Some(user.login()),
                ..AccessLine::new(AccessNeed::Account, AccessState::Ok)
            },
            read,
            unsaid(AccessNeed::Comment),
            unsaid(AccessNeed::Move),
        ],
        account: Some(user.account()),
        expires_at: None,
        scopes: None,
        reached: None,
    }
}
