//! Repositories on a code host, and where one can be made.

use serde::{Deserialize, Serialize};

use super::kinds::words;
use crate::json::said;

words! {
    /// How a change can be merged.
    MergeMethod {
        /// Squashed to one commit.
        Squash = "squash",
        /// With a merge commit.
        Merge = "merge",
        /// Rebased.
        Rebase = "rebase",
    }

    /// What a repository's owner is.
    OwnerKind {
        /// The account itself, or another's.
        User = "user",
        /// GitHub's.
        Organization = "organization",
        /// GitLab's.
        Group = "group",
        /// Bitbucket Cloud's.
        Workspace = "workspace",
        /// Bitbucket Data Center's.
        Project = "project",
    }

    /// What limits which repositories a connection lists.
    LimitedBy {
        /// A token made for some of them, or one without the scope for private ones.
        Token = "token",
        /// An app installed on some.
        App = "app",
    }
}

/// A repository on a code host: its path (owner and name, or GitLab's nested groups), and the host's own id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository {
    /// The host's own id.
    pub id: String,
    /// Its path.
    pub path: Vec<String>,
    /// The branch changes go to unless they say another.
    pub default_branch: String,
    /// Its page.
    pub web_url: String,
    /// Whether the account may push to it.
    pub can_push: bool,
    /// How the repository lets changes be merged, as its settings say, in the order Althar prefers them.
    pub merges: Vec<MergeMethod>,
    /// The repository it was forked from. Null where the host says it is no fork; absent where the host doesn't say, or the
    /// read didn't ask.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<ForkedFrom>>,
}

/// The repository another was forked from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkedFrom {
    /// Its path on the same host.
    pub path: Vec<String>,
    /// The addresses the host gives to clone it by, where it gives them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addresses: Option<Vec<String>>,
    /// The repository at the root of its forks, where the host says it (GitHub's `source`, the parent itself where that is
    /// no fork).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ForkSource>,
}

/// The repository at the root of a fork's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkSource {
    /// Its path on the same host.
    pub path: Vec<String>,
    /// The addresses the host gives to clone it by, where it gives them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addresses: Option<Vec<String>>,
}

/// A repository the account can reach on a host, as a list of them says it: for choosing one to clone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedRepository {
    /// Its path, as `repository` takes it.
    pub path: Vec<String>,
    /// Its description on the host; null where it has none.
    pub description: Option<String>,
    /// Whether only some can see it.
    pub private: bool,
    /// When it was last pushed to, as an ISO time; null where the host doesn't say.
    pub pushed_at: Option<String>,
    /// Its page.
    pub web_url: String,
    /// Archived, or read-only otherwise: listed, to clone, never to push to.
    pub archived: bool,
}

/// Whether a connection lists every repository its account has, or fewer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryReach {
    /// What keeps some out; null where nothing does.
    pub limited: Option<Limited>,
}

/// What keeps some of an account's repositories out of its list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limited {
    /// Its token, or the app it signed in with.
    pub by: LimitedBy,
    /// Where it is let reach more.
    pub url: Option<String>,
    /// The one owner a token is for, whose repositories it was given some or all of; null where it isn't one owner's, or
    /// unknown.
    pub owner: Option<String>,
}

/// Where the account can make a repository: itself, an organization, a group (GitLab's, nested ones by their full path), a
/// workspace (Bitbucket Cloud's) or a project (Bitbucket Data Center's, by its key).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryOwner {
    /// What `create_repository` takes.
    pub id: String,
    /// How the host names it to people.
    pub name: String,
    /// What it is.
    pub kind: OwnerKind,
}

/// A new repository, made empty: no README, no licence, no first commit, so the project's own can be pushed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewHostRepository {
    /// Where it goes.
    pub owner: RepositoryOwner,
    /// Its name; the host makes its path from it as it does (GitLab and Bitbucket slug it).
    pub name: String,
    /// Whether only some can see it.
    pub private: bool,
    /// What it says it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// How git pushes to a repository: its URL, and the header that signs the push in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushTarget {
    /// Its address, with no credential in it.
    pub url: String,
    /// An `http.extraHeader` value, or none when the URL needs none (a local remote, in tests).
    pub header: Option<crate::secret::Secret>,
}
