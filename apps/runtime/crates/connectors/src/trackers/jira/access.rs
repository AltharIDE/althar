//! What a Jira connection can do: its site answers, who it signs in as, and whether the account may browse projects, transition
//! issues and comment on them, in any project, as Jira's own permissions say. On Cloud, a token the site refuses is asked
//! through Atlassian's gateway, as the adapter asks.

use futures_util::future::BoxFuture;
use serde_json::Value;

use super::answers::{User, account_of};
use super::{Tenant, gateway_of, tenant_of};
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::checks::probe::{Answer, Asking, probe, server_line, stopped, unreadable};
use crate::http::without_trailing_slashes;
use crate::json::Num;
use crate::products::escapes::encode_component;
use crate::products::site_of;
use crate::shape::{Each, Either, shape};

shape! {
    struct Permission { have("havePermission"): bool }
    struct Permitted { permissions: Each<Permission> }

    /// An account's email, which Data Center says too, and Cloud where the person's privacy allows.
    struct Email { email("emailAddress")?: Option<String> }

    struct Counted { total: Num }
}

althar_kit::js::patterns! {
    /// Cloud's API: Data Center's is version 2.
    CLOUD = new(r"/rest/api/3/?$");
}

/// What a Jira connection can do, Cloud and Data Center alike, told apart by their API.
pub fn access_jira(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(check(input))
}

async fn ask(input: &AccessInput, url: &str) -> Answer {
    probe(input, url, Asking::default()).await
}

/// Atlassian's gateway, and who it says the account is, where it takes a token the site didn't. A token with scopes works only
/// through it, which the site's id names.
async fn through_gateway(input: &AccessInput, site: &str) -> Option<(String, Answer)> {
    let tenant = ask(input, &tenant_of(site)).await;
    let tenant: Tenant = tenant.answered().then(|| tenant.read()).flatten()?;
    let root = gateway_of(&encode_component(&tenant.cloud_id));
    let me = ask(input, &format!("{root}/myself")).await;
    me.answered().then_some((root, me))
}

async fn check(input: &AccessInput) -> AccessReport {
    let cloud = CLOUD.test(&input.api_url);
    let api = without_trailing_slashes(&input.api_url);
    let site = if cloud {
        site_of(&input.web_url)
    } else {
        without_trailing_slashes(&input.web_url).to_owned()
    };
    let at_site = ask(input, &format!("{api}/myself")).await;
    let site_line = server_line(AccessNeed::Site, &site, &at_site);
    if at_site.status == 0 {
        return stopped(vec![site_line]);
    }
    let there = if cloud && at_site.status == 401 {
        through_gateway(input, &site_of(api)).await
    } else {
        None
    };
    let (root, me) = there.unwrap_or_else(|| (api.to_owned(), at_site));
    let user = if me.answered() {
        me.read::<User>().ok_or_else(unreadable)
    } else {
        Err(me.refusal())
    };
    let user = match user {
        Ok(user) => user,
        Err(reason) => {
            let refused = AccessLine {
                reason: Some(reason),
                ..AccessLine::new(AccessNeed::Account, AccessState::No)
            };
            return stopped(vec![site_line, refused]);
        }
    };
    let account = account_of(&user);

    let permitted = ask(
        input,
        &format!("{root}/mypermissions?permissions=BROWSE_PROJECTS,TRANSITION_ISSUES,ADD_COMMENTS"),
    )
    .await;
    let said: Option<Permitted> = permitted.answered().then(|| permitted.read()).flatten();
    let path = if cloud {
        "/project/search?maxResults=1"
    } else {
        "/project"
    };
    let projects = ask(input, &format!("{root}{path}")).await;
    // How many projects it sees, where that is cheap to ask: Cloud counts them, Data Center lists them.
    let count = if !projects.answered() {
        None
    } else if cloud {
        projects.read::<Counted>().map(|counted| counted.total)
    } else {
        let listed = projects.read::<Vec<Value>>();
        listed.map(|listed| Num::from(listed.len()))
    };
    let allowed = |need: AccessNeed, permission: &str| {
        let reason = match &said {
            None if permitted.answered() => unreadable(),
            None => permitted.failed(),
            Some(said) => {
                let one = said.permissions.get(permission);
                if one.is_some_and(|one| one.have) {
                    return AccessLine::new(need, AccessState::Ok);
                }
                AccessReason::Role {
                    role: None,
                    names: None,
                }
            }
        };
        AccessLine {
            reason: Some(reason),
            ..AccessLine::new(need, AccessState::No)
        }
    };
    let mut read = allowed(AccessNeed::Read, "BROWSE_PROJECTS");
    if read.state == AccessState::Ok {
        read.count = count;
    }
    let email = me.read::<Email>().and_then(|said| said.email.flatten());
    let name = match &user {
        Either::A(user) => user.name.clone(),
        Either::B(user) => user.name.clone(),
    };
    let known = email.or(name).unwrap_or_else(|| account.login.clone());
    AccessReport {
        lines: vec![
            site_line,
            AccessLine {
                fact: Some(known),
                ..AccessLine::new(AccessNeed::Account, AccessState::Ok)
            },
            read,
            allowed(AccessNeed::Comment, "ADD_COMMENTS"),
            allowed(AccessNeed::Move, "TRANSITION_ISSUES"),
        ],
        account: Some(account),
        expires_at: None,
        scopes: None,
        reached: None,
    }
}
