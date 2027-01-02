//! What a GitLab connection can do. A personal access token says its own scopes and when it runs out; an OAuth token says them
//! at the server's token info. The account's role in each project is the project's to say, and the least of them decides: a
//! Developer pushes, opens and merges.

use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, stream};

use super::DEVELOPER;
use super::answers::{ProjectAnswer, User};
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::checks::probe::{
    Answer, Asking, Reached, probe, reach_line, server_line, stopped, unreadable,
};
use crate::dates::{date_parse, iso};
use crate::http::without_trailing_slashes;
use crate::json::Num;
use crate::model::Account;
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many projects are asked about at once.
const AT_ONCE: usize = 4;

shape! {
    /// What a personal access token says of itself.
    struct TokenSelf {
        scopes: Vec<String>,
        expires_at?: Option<String>,
    }

    /// What the server says of an OAuth token.
    struct TokenInfo {
        scope: Vec<String>,
        expires_in?: Option<Num>,
    }

    struct Refused { error: String }
}

althar_kit::js::patterns! {
    /// A day.
    DAY = new(r"^\d{4}-\d{2}-\d{2}$");
}

/// A role's name, by its access level; a level GitLab adds later by its number.
pub fn role_of(level: Num) -> String {
    const ROLES: [(f64, &str); 8] = [
        (0.0, "No access"),
        (5.0, "Minimal Access"),
        (10.0, "Guest"),
        (15.0, "Planner"),
        (20.0, "Reporter"),
        (30.0, "Developer"),
        (40.0, "Maintainer"),
        (50.0, "Owner"),
    ];
    let known = ROLES.iter().find(|(known, _)| *known == level.0);
    known.map_or_else(|| format!("Level {level}"), |(_, name)| (*name).to_owned())
}

/// A personal access token's last day, as the moment it runs out: its start, in UTC.
fn day_of(day: &str) -> Option<String> {
    if DAY.test(day) {
        iso(date_parse(&format!("{day}T00:00:00Z"))?)
    } else {
        iso(date_parse(day)?)
    }
}

/// GitLab's refusal of a token without the scope a call needs.
fn lacks_scope(answer: &Answer) -> bool {
    let refused = answer.read::<Refused>();
    answer.status == 403 && refused.is_some_and(|refused| refused.error == "insufficient_scope")
}

/// What a token may do, as far as it could be read.
#[derive(Default)]
struct Token {
    scopes: Option<Vec<String>>,
    expires_at: Option<String>,
}

/// A line of what the account may do, where its role leaves that to its token's scopes. Without those, it isn't known.
struct Granting<'a> {
    web: &'a str,
    scopes: Option<&'a [String]>,
}

impl Granting<'_> {
    fn scope(&self, name: &str) -> AccessReason {
        AccessReason::Scope {
            scope: name.to_owned(),
            url: Some(format!(
                "{}/-/user_settings/personal_access_tokens",
                self.web
            )),
        }
    }

    /// Held by any of these; a missing scope is named as the one to make a token with: the least that does it.
    fn given(&self, need: AccessNeed, named: &str, any: &[&str]) -> AccessLine {
        match self.scopes {
            None => because(need, AccessState::Unknown, AccessReason::Unreadable),
            Some(scopes) if any.iter().any(|name| scopes.iter().any(|had| had == name)) => {
                AccessLine::new(need, AccessState::Ok)
            }
            Some(_) => because(need, AccessState::No, self.scope(named)),
        }
    }
}

fn because(need: AccessNeed, state: AccessState, reason: AccessReason) -> AccessLine {
    AccessLine {
        reason: Some(reason),
        ..AccessLine::new(need, state)
    }
}

/// What a connection to GitLab can do.
pub fn access_gitlab(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(check(input))
}

async fn ask(input: &AccessInput, url: &str) -> Answer {
    probe(input, url, Asking::default()).await
}

async fn token_of(input: &AccessInput, api: &str, web: &str) -> Token {
    let own = ask(input, &format!("{api}/personal_access_tokens/self")).await;
    if own.answered()
        && let Some(own) = own.read::<TokenSelf>()
    {
        return Token {
            expires_at: own.expires_at.flatten().and_then(|day| day_of(&day)),
            scopes: Some(own.scopes),
        };
    }
    // An OAuth token, or one an older server won't say.
    let info = ask(input, &format!("{web}/oauth/token/info")).await;
    let info = info.answered().then(|| info.read::<TokenInfo>()).flatten();
    info.map_or_else(Token::default, |info| {
        let now = Num(input.clock.now_millis() as f64).0;
        let ends = info
            .expires_in
            .flatten()
            .map(|Num(after)| now + after * 1000.0);
        Token {
            expires_at: ends.and_then(|at| iso(at as i64)),
            scopes: Some(info.scope),
        }
    })
}

/// A project's role for the account, or why it isn't seen.
async fn reached(
    input: &AccessInput,
    api: &str,
    path: &[String],
    granting: &Granting<'_>,
) -> Reached<Num> {
    let named = path.join("/");
    let answer = ask(
        input,
        &format!("{api}/projects/{}", encode_component(&named)),
    )
    .await;
    let seen = if answer.answered() {
        let project = answer.read::<ProjectAnswer>();
        project
            .map(|project| project.level())
            .ok_or_else(unreadable)
    } else if answer.status == 404 {
        Err(AccessReason::Unseen {
            names: vec![named],
            url: None,
        })
    } else if lacks_scope(&answer) {
        Err(granting.scope("read_api"))
    } else {
        Err(answer.failed())
    };
    Reached {
        path: path.to_vec(),
        seen,
    }
}

async fn check(input: &AccessInput) -> AccessReport {
    let api = without_trailing_slashes(&input.api_url);
    let web = without_trailing_slashes(&input.web_url);
    let mut lines = Vec::new();
    let me = ask(input, &format!("{api}/user")).await;
    // A company's own server: whether it answers at all comes first.
    if !input.hosted {
        lines.push(server_line(AccessNeed::Server, web, &me));
        if me.status == 0 {
            return stopped(lines);
        }
    }
    let unsaid = Granting { web, scopes: None };
    let refused = if !me.answered() {
        Err(if lacks_scope(&me) {
            unsaid.scope("read_user")
        } else {
            me.refusal()
        })
    } else {
        me.read::<User>().ok_or_else(unreadable)
    };
    let user = match refused {
        Ok(user) => user,
        Err(reason) => {
            lines.push(because(AccessNeed::Account, AccessState::No, reason));
            return stopped(lines);
        }
    };
    lines.push(AccessLine {
        fact: Some(user.username.clone()),
        ..AccessLine::new(AccessNeed::Account, AccessState::Ok)
    });

    let token = token_of(input, api, web).await;
    let granting = Granting {
        web,
        scopes: token.scopes.as_deref(),
    };
    let mut asking: Vec<BoxFuture<'_, Reached<Num>>> = Vec::new();
    for path in &input.repositories {
        asking.push(Box::pin(reached(input, api, path, &granting)));
    }
    let reached: Vec<Reached<Num>> = stream::iter(asking).buffered(AT_ONCE).collect().await;
    // The least role among the projects it sees decides for them all.
    let levels = reached.iter().filter_map(|one| one.seen.as_ref().ok());
    let level = levels
        .copied()
        .reduce(|least, level| Num(least.0.min(level.0)));
    if !reached.is_empty() {
        lines.push(reach_line(&reached, level.map(role_of)));
    }
    let below = level
        .filter(|level| *level < DEVELOPER)
        .map(|level| AccessReason::Role {
            role: Some(role_of(level)),
            names: None,
        });
    lines.extend(match below {
        Some(below) => [AccessNeed::Push, AccessNeed::Changes]
            .map(|need| because(need, AccessState::No, below.clone())),
        None => [
            granting.given(AccessNeed::Push, "api", &["api", "write_repository"]),
            granting.given(AccessNeed::Changes, "api", &["api"]),
        ],
    });
    lines.push(granting.given(AccessNeed::Checks, "read_api", &["api", "read_api"]));
    lines.push(granting.given(AccessNeed::Issues, "api", &["api"]));

    let seen = reached.iter().filter(|one| one.seen.is_ok());
    AccessReport {
        account: Some(Account {
            id: user.id.to_string(),
            login: user.username,
            name: user.name.flatten(),
            workspace: None,
        }),
        lines,
        reached: Some(seen.map(|one| one.path.join("/")).collect()),
        expires_at: token.expires_at,
        scopes: token.scopes,
    }
}
