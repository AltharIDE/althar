//! What a Trello connection can do. Signed in through the browser, it is an OAuth 2.0 token of Althar's app, which Trello has no
//! call to ask about: what it may do is the scopes it was given, as Atlassian said them when it handed the token over, and it
//! renews itself. Otherwise a token is made for the person's own Power-Up key, named Althar, and Trello lists a member's tokens
//! with what each may do: whether Althar's may write, and when it runs out, is read there. Which of several named Althar is this
//! one isn't said, so they are read together.

use althar_kit::js::{length, slice_to};
use futures_util::future::BoxFuture;

use super::answers::{Board, Member};
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::checks::probe::{Answer, Asking, probe, stopped, unreadable};
use crate::credentials::Credential;
use crate::http::without_trailing_slashes;
use crate::json::Num;
use crate::shape::shape;

/// What Althar's app asks of Trello as the person signs in: their boards and the cards on them, read and written; who they are;
/// and a refresh token. Each but the last is ticked on the app's OAuth 2.0 page too, or Atlassian refuses the sign-in.
pub const TRELLO_SCOPES: [&str; 4] = [
    "read:board:trello",
    WRITES,
    "read:member:trello",
    "offline_access",
];

/// The scope a card is commented on and moved with.
const WRITES: &str = "write:board:trello";

/// The name Althar's tokens are made with.
const NAMED: &str = "Althar";

shape! {
    struct Permission { model("idModel"): String, write?: bool }

    struct Token {
        identifier?: Option<String>,
        created("dateCreated")?: Option<String>,
        expires("dateExpires")?: Option<String>,
        permissions?: Vec<Permission>,
    }
}

althar_kit::js::patterns! {
    WRONG_KEY = any_case(r"^invalid key$");
    WRONG_TOKEN = any_case(r"^(invalid|expired) token$");
}

/// What a Trello connection can do.
pub fn access_trello(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(async move {
        match &input.credential {
            Credential::Bearer { .. } => by_oauth(input).await,
            Credential::App { key, .. } => by_key(input, key.told()).await,
            Credential::Key { .. } | Credential::Basic { .. } => {
                let message = "No API key".to_owned();
                let reason = AccessReason::Failed { message };
                stopped(vec![because(AccessNeed::Key, AccessState::No, reason)])
            }
        }
    })
}

fn because(need: AccessNeed, state: AccessState, reason: AccessReason) -> AccessLine {
    AccessLine {
        reason: Some(reason),
        ..AccessLine::new(need, state)
    }
}

fn found(need: AccessNeed, fact: String) -> AccessLine {
    AccessLine {
        fact: Some(fact),
        ..AccessLine::new(need, AccessState::Ok)
    }
}

/// A line for what only a scope lets it do.
fn unscoped(need: AccessNeed, scope: &str) -> AccessLine {
    let scope = scope.to_owned();
    because(
        need,
        AccessState::No,
        AccessReason::Scope { scope, url: None },
    )
}

async fn ask(input: &AccessInput, path: &str) -> Answer {
    let url = format!("{}{path}", without_trailing_slashes(&input.api_url));
    probe(input, &url, Asking::default()).await
}

/// The boards it reads.
async fn boards(input: &AccessInput) -> AccessLine {
    let boards = ask(input, "/members/me/boards?fields=name&filter=open").await;
    if !boards.answered() {
        return because(AccessNeed::Read, AccessState::No, boards.failed());
    }
    match boards.read::<Vec<Board>>() {
        None => because(AccessNeed::Read, AccessState::No, unreadable()),
        Some(open) => AccessLine {
            count: Some(Num::from(open.len())),
            ..AccessLine::new(AccessNeed::Read, AccessState::Ok)
        },
    }
}

const ME: &str = "/members/me?fields=id,username,fullName";

/// What an OAuth token can do: who it is, the boards it reads, and whether its scopes let it write to them.
async fn by_oauth(input: &AccessInput) -> AccessReport {
    let me = ask(input, ME).await;
    let refused = |reason| stopped(vec![because(AccessNeed::Account, AccessState::No, reason)]);
    // Atlassian's edge refuses a token it doesn't take before Trello sees it, in a page of its own.
    if !me.answered() {
        return refused(me.refusal());
    }
    let Some(member) = me.read::<Member>() else {
        return refused(unreadable());
    };
    let read = boards(input).await;
    let write = |need: AccessNeed| match &input.scopes {
        None => because(need, AccessState::Unknown, AccessReason::Unreadable),
        Some(scopes) if scopes.iter().any(|scope| scope == WRITES) => {
            AccessLine::new(need, AccessState::Ok)
        }
        Some(_) => unscoped(need, WRITES),
    };
    AccessReport {
        lines: vec![
            found(AccessNeed::Account, member.username.clone()),
            read,
            write(AccessNeed::Comment),
            write(AccessNeed::Move),
        ],
        account: Some(member.account()),
        // It renews itself: when this one runs out says nothing of the connection's.
        expires_at: None,
        scopes: input.scopes.clone(),
        reached: None,
    }
}

/// A key's last characters, which tell which it is.
fn end_of(key: &str) -> String {
    let before = slice_to(key, length(key).saturating_sub(4));
    format!("····{}", key.get(before.len()..).unwrap_or_default())
}

/// What a token made for the person's own key can do.
async fn by_key(input: &AccessInput, key: &str) -> AccessReport {
    let key = found(AccessNeed::Key, end_of(key));
    let me = ask(input, ME).await;
    if !me.answered() {
        // Trello says what it didn't take in plain words, and a token it won't take can come as a 400.
        if WRONG_KEY.test(&me.message) {
            return stopped(vec![AccessLine {
                fact: key.fact,
                ..because(AccessNeed::Key, AccessState::No, me.failed())
            }]);
        }
        let reason = if WRONG_TOKEN.test(&me.message) {
            AccessReason::Refused
        } else {
            me.refusal()
        };
        return stopped(vec![
            key,
            because(AccessNeed::Account, AccessState::No, reason),
        ]);
    }
    let Some(member) = me.read::<Member>() else {
        let account = because(AccessNeed::Account, AccessState::No, unreadable());
        return stopped(vec![key, account]);
    };
    let read = boards(input).await;
    let tokens = ask(
        input,
        "/members/me/tokens?fields=identifier,dateCreated,dateExpires,permissions",
    )
    .await;
    let listed = tokens.answered().then(|| tokens.read::<Vec<Token>>());
    let listed = listed.flatten();
    let named = |token: &&Token| token.identifier.iter().flatten().any(|name| name == NAMED);
    let ours: Vec<&Token> = listed.iter().flatten().filter(named).collect();
    let writes: Vec<bool> = ours.iter().map(|token| token.writes()).collect();
    let write = |need: AccessNeed| {
        if tokens.answered() && listed.is_none() {
            return because(need, AccessState::No, unreadable());
        }
        // Refused, the list says nothing of what the token may write; anything else that went wrong is said.
        if !tokens.answered() && !matches!(tokens.status, 401 | 403) {
            return because(need, AccessState::No, tokens.failed());
        }
        match writes.first() {
            Some(first) if writes.iter().all(|one| one == first) => {
                if *first {
                    AccessLine::new(need, AccessState::Ok)
                } else {
                    unscoped(need, "write")
                }
            }
            _ => because(need, AccessState::Unknown, AccessReason::Unreadable),
        }
    };
    let newest = ours.iter().max_by_key(|token| token.made());
    AccessReport {
        lines: vec![
            key,
            found(AccessNeed::Account, member.username.clone()),
            read,
            write(AccessNeed::Comment),
            write(AccessNeed::Move),
        ],
        account: Some(member.account()),
        expires_at: newest.and_then(|token| token.expires.clone().flatten()),
        scopes: None,
        reached: None,
    }
}

impl Token {
    /// Whether it may write everywhere.
    fn writes(&self) -> bool {
        let mut permissions = self.permissions.iter().flatten();
        permissions.any(|one| one.model == "*" && one.write == Some(true))
    }

    /// When it was made, before all where that isn't said.
    fn made(&self) -> &str {
        let made = self.created.as_ref().and_then(Option::as_deref);
        made.unwrap_or_default()
    }
}
