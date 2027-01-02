//! What a connection can do, as far as its service says, asked as it is made and whenever the person asks again: who it signs
//! in as, whether it reaches the repositories of the person's projects on that instance, and each thing Althar does there.
//! Only reads are sent: what can only be known by writing is said to be unknown, never guessed. A line that can't be done
//! says why, as a reason the window puts in words, with where it is put right.

use std::sync::Arc;

use althar_kit::clock::SharedClock;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};

use crate::credentials::Credential;
use crate::http::Fetch;
use crate::json::Num;
use crate::model::{Account, words};

words! {
    /// What Althar needs of a connection, each a line of the check. Which a product has, and in what order, is its own.
    AccessNeed {
        /// A company's own server answers, by its address.
        Server = "server",
        /// A Jira site answers.
        Site = "site",
        /// Trello's Power-Up API key, which the token was made for.
        Key = "key",
        /// Who it signs in as.
        Account = "account",
        /// It sees the projects' repositories on the instance.
        Reach = "reach",
        /// It may push a task's branch.
        Push = "push",
        /// It may open, update and merge pull requests (merge requests).
        Changes = "changes",
        /// It may read checks, and a failed job's log.
        Checks = "checks",
        /// It may read issues and comment on them: a code host's issues.
        Issues = "issues",
        /// A tracker: it may read issues (cards).
        Read = "read",
        /// A tracker: it may comment on them.
        Comment = "comment",
        /// A tracker: it may move one through its states (lists).
        Move = "move",
    }

    /// Where a line stands.
    AccessState {
        /// It can.
        Ok = "ok",
        /// It can't.
        No = "no",
        /// The service doesn't say.
        Unknown = "unknown",
    }

    /// How a connection was signed in.
    SignedInBy {
        /// GitHub's App.
        DeviceFlow = "device_flow",
        /// Linear's OAuth.
        Pkce = "pkce",
        /// A token.
        Token = "token",
    }
}

/// Why a line isn't ok, with what it names and, where there is one, the page that puts it right.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccessReason {
    /// The service didn't take the credential: wrong, revoked, or run out.
    Refused,
    /// A scope the token wasn't given: a classic GitHub token's, GitLab's, Bitbucket's.
    Scope {
        /// The scope.
        scope: String,
        /// Where it is given.
        url: Option<String>,
    },
    /// A permission a fine-grained token wasn't given, by the name its page uses: Pull requests.
    Permission {
        /// The permission.
        permission: String,
        /// Where it is given.
        url: Option<String>,
    },
    /// The account's own role there doesn't allow it: GitLab's Reporter, Bitbucket's read.
    Role {
        /// The role; null where the service doesn't name it.
        role: Option<String>,
        /// The repositories it has it in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        names: Option<Vec<String>>,
    },
    /// Repositories it doesn't see, by their paths.
    Unseen {
        /// Their paths.
        names: Vec<String>,
        /// Where it is let see them.
        url: Option<String>,
    },
    /// Repositories it sees but may not push to, by their paths, as git's own first question of a push was answered: a token
    /// given read alone there, or one made for another owner.
    NoPush {
        /// Their paths.
        names: Vec<String>,
        /// Where the token's access is changed, where there is a page for it.
        url: Option<String>,
    },
    /// Althar's GitHub App isn't installed on the owner.
    NotInstalled {
        /// The owner.
        owner: String,
        /// Where it is installed.
        url: Option<String>,
    },
    /// The owner restricts OAuth apps, which keeps out an OAuth token such as gh's.
    Restricted {
        /// The owner.
        owner: String,
    },
    /// The owner signs in with SAML: the token needs authorizing for it, there.
    Sso {
        /// The owner.
        owner: String,
        /// Where it is authorized.
        url: String,
    },
    /// GitHub gives fine-grained tokens no check runs: a classic token's page, where one that reads them is made.
    NoCheckRuns {
        /// That page.
        url: String,
    },
    /// The service doesn't say: what a fine-grained token, or an API key, may change.
    Unreadable,
    /// It couldn't be asked: the service's own words.
    Failed {
        /// Those words.
        message: String,
    },
}

/// What a line found of one repository, where it asks each on its own: pushing, say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryAccess {
    /// Its path.
    pub path: String,
    /// Where it stands.
    pub state: AccessState,
    /// Why, where it isn't ok.
    pub reason: Option<AccessReason>,
    /// Whether the service said the account itself may push there; null where it didn't say. A refusal with true is the
    /// sign-in's, with false the account's role, and with null either.
    #[serde(
        default,
        with = "crate::json::said",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_push: Option<Option<bool>>,
}

/// One line of a check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccessLine {
    /// What it is of.
    pub need: AccessNeed,
    /// Where it stands.
    pub state: AccessState,
    /// What was found, in the service's own words: a login, an owner, a role (Developer, write), a host.
    pub fact: Option<String>,
    /// How many, where the fact is a count: boards, teams, projects.
    pub count: Option<Num>,
    /// Why, where it isn't ok.
    pub reason: Option<AccessReason>,
    /// Each repository it was asked of, where the line asks them one by one, with its own outcome and reason: a project's
    /// card says what its own repositories can do, not what another project's can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<RepositoryAccess>>,
}

impl AccessLine {
    /// A line with nothing to add.
    pub fn new(need: AccessNeed, state: AccessState) -> Self {
        Self {
            need,
            state,
            fact: None,
            count: None,
            reason: None,
            repositories: None,
        }
    }
}

/// A check's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessReport {
    /// Who it signs in as; null when the service didn't take the credential.
    pub account: Option<Account>,
    /// Each line.
    pub lines: Vec<AccessLine>,
    /// When the token runs out, where the service says.
    pub expires_at: Option<String>,
    /// The scopes it was given, where the service says (a classic or OAuth token's, GitLab's).
    pub scopes: Option<Vec<String>>,
    /// The repositories asked of it that it reaches, by their paths as asked, where the check says each (a code host's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<Vec<String>>,
}

/// What a check is asked with: where the instance is, how it signs in, and the repositories to look for there.
#[derive(Clone)]
pub struct AccessInput {
    /// The way to the network.
    pub fetch: Arc<dyn Fetch>,
    /// The time.
    pub clock: SharedClock,
    /// The API's root.
    pub api_url: String,
    /// The service's own pages.
    pub web_url: String,
    /// Whether the instance is the product's hosted service, not a company's own server.
    pub hosted: bool,
    /// What signs it in.
    pub credential: Credential,
    /// How it was signed in.
    pub auth: SignedInBy,
    /// The scopes an OAuth sign-in was given, as the service said them when it handed the token over, where it said; read by a
    /// service that has no call to ask a token what it may do (Trello's).
    pub scopes: Option<Vec<String>>,
    /// The projects' repositories on this instance, by their paths.
    pub repositories: Vec<Vec<String>>,
    /// Those a task's work is pushed to, where it is known: a fork's own, not the repository it came from, which is only read.
    /// Every repository where it isn't given.
    pub pushes: Option<Vec<Vec<String>>>,
    /// Althar's GitHub App, by its slug, for where it is installed.
    pub app_slug: Option<String>,
}

/// A product's check: never failing, since a line says what went wrong.
pub type Access = for<'a> fn(&'a AccessInput) -> BoxFuture<'a, AccessReport>;
