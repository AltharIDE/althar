//! What a Bitbucket Cloud connection can do. An Atlassian API token is made with scopes, and Bitbucket says which it was given only
//! as it refuses a call for one: so the scopes are learnt from refusals, and where nothing Althar needs was refused, from a
//! read Althar's token isn't made for. The account's own permission on a repository is its workspace's to say.

use std::sync::{Mutex, PoisonError};

use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, stream};

use super::answers::{Permission, RepositoryAnswer, User, Values};
use super::escaped;
use super::repositories::{permission_on, permissions_at};
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::checks::probe::{Answer, Asking, Reached, probe, reach_line, stopped, unreadable};
use crate::http::without_trailing_slashes;
use crate::model::Account;
use crate::products::ATLASSIAN_TOKENS;
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many repositories are asked about at once.
const AT_ONCE: usize = 4;

/// Bitbucket's permissions on a repository, the least first.
const PERMISSIONS: [&str; 3] = ["read", "write", "admin"];

shape! {
    /// The scopes a token was given, and those a call needs.
    struct Scopes {
        granted?: Vec<String>,
        required?: Vec<String>,
    }
    struct ScopesIn { detail: Scopes }

    /// Bitbucket's refusal of a token without a scope.
    struct ScopesRefused { error: ScopesIn }
}

/// A repository it sees, and the account's own permission there, where Bitbucket says.
struct Found {
    path: Vec<String>,
    permission: Option<String>,
}

fn scope(name: &str) -> AccessReason {
    AccessReason::Scope {
        scope: name.to_owned(),
        url: Some(ATLASSIAN_TOKENS.to_owned()),
    }
}

/// The scope a refused call needs and the token wasn't given, or else the one Althar knows it needs.
fn missing(answer: &Answer, needed: &str) -> AccessReason {
    let refused = answer.read::<ScopesRefused>();
    let detail = refused.map(|refused| refused.error.detail);
    let (granted, required) = detail.map_or_else(Default::default, |detail| {
        let granted = detail.granted.unwrap_or_default();
        (granted, detail.required.unwrap_or_default())
    });
    let lacked = required.iter().find(|name| !granted.contains(name));
    scope(lacked.or(required.first()).map_or(needed, String::as_str))
}

fn because(need: AccessNeed, state: AccessState, reason: AccessReason) -> AccessLine {
    AccessLine {
        reason: Some(reason),
        ..AccessLine::new(need, state)
    }
}

fn no(need: AccessNeed, reason: AccessReason) -> AccessLine {
    because(need, AccessState::No, reason)
}

/// What a connection to Bitbucket Cloud can do.
pub fn access_bitbucket_cloud(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    let checking = Checking {
        api: without_trailing_slashes(&input.api_url),
        input,
        granted: Mutex::default(),
    };
    Box::pin(checking.check())
}

/// A check under way.
struct Checking<'a> {
    input: &'a AccessInput,
    api: &'a str,
    /// The scopes the token was given, once a refusal says.
    granted: Mutex<Option<Vec<String>>>,
}

impl Checking<'_> {
    async fn ask(&self, url: &str) -> Answer {
        probe(self.input, url, Asking::default()).await
    }

    fn repo(&self, path: &[String]) -> String {
        format!("{}/repositories/{}", self.api, escaped(path))
    }

    fn granted(&self) -> Option<Vec<String>> {
        let granted = self.granted.lock();
        granted.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether Bitbucket refused for a scope, as opposed to a rate limit; what it says it gave the token is kept.
    fn refused_for_scope(&self, answer: &Answer) -> bool {
        if answer.status != 403 || answer.limited() {
            return false;
        }
        let refused = answer.read::<ScopesRefused>();
        if let Some(granted) = refused.and_then(|refused| refused.error.detail.granted) {
            let kept = self.granted.lock();
            *kept.unwrap_or_else(PoisonError::into_inner) = Some(granted);
        }
        true
    }

    async fn find(&self, path: &[String]) -> Result<Found, AccessReason> {
        let at = path.get(..2).unwrap_or(path);
        let answer = self.ask(&self.repo(at)).await;
        if !answer.answered() {
            return Err(if answer.status == 404 {
                AccessReason::Unseen {
                    names: vec![path.join("/")],
                    url: None,
                }
            } else if self.refused_for_scope(&answer) {
                missing(&answer, "read:repository:bitbucket")
            } else {
                answer.failed()
            });
        }
        let found: RepositoryAnswer = answer.read().ok_or_else(unreadable)?;
        // The account's own permission, asked as the adapter asks it.
        let permissions = self.ask(&permissions_at(self.api, &found)).await;
        self.refused_for_scope(&permissions);
        let permissions = permissions
            .answered()
            .then(|| permissions.read::<Values<Permission>>())
            .flatten();
        Ok(Found {
            path: at.to_vec(),
            permission: permissions.and_then(|permissions| permission_on(permissions, &found)),
        })
    }

    async fn check(self) -> AccessReport {
        let me = self.ask(&format!("{}/user", self.api)).await;
        if !me.answered() {
            let reason = if self.refused_for_scope(&me) {
                missing(&me, "read:user:bitbucket")
            } else {
                me.refusal()
            };
            return AccessReport {
                scopes: self.granted(),
                ..stopped(vec![no(AccessNeed::Account, reason)])
            };
        }
        let Some(user) = me.read::<User>() else {
            return stopped(vec![no(AccessNeed::Account, unreadable())]);
        };
        let user = user.person();
        let mut lines = vec![AccessLine {
            fact: Some(user.login.clone()),
            ..AccessLine::new(AccessNeed::Account, AccessState::Ok)
        }];
        let mut asking: Vec<BoxFuture<'_, Reached<Found>>> = Vec::new();
        for path in &self.input.repositories {
            asking.push(Box::pin(async {
                Reached {
                    path: path.clone(),
                    seen: self.find(path).await,
                }
            }));
        }
        let reached: Vec<Reached<Found>> = stream::iter(asking).buffered(AT_ONCE).collect().await;
        let seen = || reached.iter().filter_map(|one| one.seen.as_ref().ok());
        // The least permission among the repositories it sees, of those Bitbucket said.
        let permission = PERMISSIONS.into_iter().find(|least| {
            let mut said = seen().filter_map(|found| found.permission.as_deref());
            said.any(|said| said == *least)
        });
        if !reached.is_empty() {
            lines.push(reach_line(&reached, permission.map(str::to_owned)));
        }
        lines.extend(self.lines(seen().next(), permission).await);
        AccessReport {
            account: Some(Account {
                id: user.id,
                login: user.login,
                name: user.name,
                workspace: None,
            }),
            lines,
            expires_at: None,
            scopes: self.granted(),
            reached: None,
        }
    }

    /// What it may push, change and check, by what the first repository it sees answers.
    async fn lines(&self, first: Option<&Found>, permission: Option<&str>) -> [AccessLine; 3] {
        let (pulls, pipelines) = match first {
            None => (None, None),
            Some(first) => {
                let repo = self.repo(&first.path);
                let pulls = self.ask(&format!("{repo}/pullrequests?pagelen=1")).await;
                let pipelines = self.ask(&format!("{repo}/pipelines/?pagelen=1")).await;
                (Some(pulls), Some(pipelines))
            }
        };
        let refused = |answer: &Option<Answer>, needed: &str| {
            let answer = answer.as_ref();
            let refused = answer.filter(|answer| self.refused_for_scope(answer));
            refused.map(|answer| missing(answer, needed))
        };
        let pulls_refused = refused(&pulls, "read:pullrequest:bitbucket");
        let pipelines_refused = refused(&pipelines, "read:pipeline:bitbucket");
        // Nothing refused has said which scopes it was given: a read of the workspace's webhooks, which Althar's token isn't made
        // for, does.
        let named = self.input.repositories.first();
        let workspace = first.map(|first| &first.path).or(named);
        if self.granted().is_none()
            && let Some(workspace) = workspace.and_then(|path| path.first())
        {
            let workspace = encode_component(workspace);
            let hooks = format!("{}/workspaces/{workspace}/hooks", self.api);
            self.refused_for_scope(&self.ask(&hooks).await);
        }
        let granted = self.granted();
        let given = |name: &str| {
            let granted = granted.as_ref();
            granted.map(|granted| granted.iter().any(|one| one == name))
        };
        // Its line where nothing but the token's scopes says.
        let by_scope = |need: AccessNeed, name: &str| match given(name) {
            None => because(need, AccessState::Unknown, AccessReason::Unreadable),
            Some(true) => AccessLine::new(need, AccessState::Ok),
            Some(false) => no(need, scope(name)),
        };
        // Pushing and merging need write, whatever the token was given.
        let role = (permission == Some("read")).then(|| AccessReason::Role {
            role: Some("read".to_owned()),
            names: None,
        });
        let writes = matches!(permission, Some("write" | "admin"));

        let push = if let Some(role) = &role {
            no(AccessNeed::Push, role.clone())
        } else if given("write:repository:bitbucket") == Some(false) {
            no(AccessNeed::Push, scope("write:repository:bitbucket"))
        } else if writes {
            AccessLine::new(AccessNeed::Push, AccessState::Ok)
        } else {
            because(
                AccessNeed::Push,
                AccessState::Unknown,
                AccessReason::Unreadable,
            )
        };
        let changes = match (pulls_refused, pulls.filter(Answer::troubled), role) {
            (Some(refused), ..) => no(AccessNeed::Changes, refused),
            (None, Some(troubled), _) => no(AccessNeed::Changes, troubled.failed()),
            (None, None, Some(role)) => no(AccessNeed::Changes, role),
            (None, None, None) => by_scope(AccessNeed::Changes, "write:pullrequest:bitbucket"),
        };
        let checks = match (pipelines_refused, pipelines) {
            (Some(refused), _) => no(AccessNeed::Checks, refused),
            // Answered, or not found where a repository has Pipelines off.
            (None, Some(answer)) if answer.answered() || answer.status == 404 => {
                AccessLine::new(AccessNeed::Checks, AccessState::Ok)
            }
            (None, Some(answer)) => no(AccessNeed::Checks, answer.failed()),
            (None, None) => by_scope(AccessNeed::Checks, "read:pipeline:bitbucket"),
        };
        [push, changes, checks]
    }
}
