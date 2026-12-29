//! The account a connection to GitHub signs in as, the repositories it reaches, and those it makes.

use althar_kit::js::trim;
use serde_json::json;

use super::answers::{NamedRepository, RepositoryAnswer, User, path_of};
use super::{GitHub, failed};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Page, paged};
use crate::json::{Num, fields};
use crate::model::{
    Account, ForkSource, ForkedFrom, Limited, LimitedBy, ListedRepository, MergeMethod,
    NewHostRepository, OwnerKind, Repository, RepositoryOwner, RepositoryReach,
};
use crate::products::escapes::encode_component;
use crate::shape::{Shape, shape};

shape! {
    /// A repository the account can reach, as a list of them says it, for choosing one to clone.
    struct ReachedRepository {
        full_name: String,
        description?: Option<String>,
        private: bool,
        pushed_at?: Option<String>,
        html_url: String,
        archived?: bool,
        // Disabled by GitHub's staff, as for a billing or legal hold: not listed to clone, as it can't be.
        disabled?: bool,
    }

    /// How many repositories the account has of its own, as GitHub says to it: private ones only where the token may know.
    struct OwnCounts {
        public_repos: Num,
        owned_private_repos?: Option<Num>,
    }

    /// One of the account's own, as a list of them says: whether it is private is all that is counted.
    struct OwnRepository { private: bool }

    struct Login { login: String }

    /// A repository a token reaches, by its owner: a fine-grained token's are all one owner's.
    struct OwnedRepository { owner: Login }
}

/// A fork's parent or source: its path, and the addresses to clone it by.
fn source_of(named: &NamedRepository) -> ForkSource {
    let addresses = [&named.clone_url, &named.ssh_url].into_iter().flatten();
    let addresses: Vec<String> = addresses.cloned().collect();
    ForkSource {
        path: path_of(&named.full_name),
        addresses: (!addresses.is_empty()).then_some(addresses),
    }
}

impl RepositoryAnswer {
    /// A repository as GitHub answers for one: read, or just made. Its merge settings are said only to someone who can push.
    fn repository(&self) -> Repository {
        let ways = [
            (MergeMethod::Squash, self.allow_squash_merge == Some(true)),
            (MergeMethod::Merge, self.allow_merge_commit != Some(false)),
            (MergeMethod::Rebase, self.allow_rebase_merge == Some(true)),
        ];
        let forked = self.parent.as_ref().map(|parent| {
            let ForkSource { path, addresses } = source_of(parent);
            ForkedFrom {
                path,
                addresses,
                // GitHub gives the root of a fork's forks as its source: its parent, for a fork of a repository that is
                // none.
                source: Some(source_of(self.source.as_ref().unwrap_or(parent))),
            }
        });
        let no_fork = self.fork == Some(false);
        Repository {
            id: self.id.to_string(),
            path: path_of(&self.full_name),
            default_branch: self.default_branch.clone(),
            web_url: self.html_url.clone(),
            can_push: self.permissions.as_ref().and_then(|can| can.push) == Some(true),
            merges: ways
                .into_iter()
                .filter_map(|(way, allowed)| allowed.then_some(way))
                .collect(),
            parent: forked.map(Some).or(no_fork.then_some(None)),
        }
    }
}

impl GitHub {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let user: User = self.http.get(&format!("{}/user", self.api)).await?;
        Ok(Account {
            id: user.id.to_string(),
            login: user.login,
            name: user.name.flatten(),
            workspace: None,
        })
    }

    pub(super) async fn repository(&self, path: &[String]) -> Result<Repository, ConnectorFailed> {
        let answer: RepositoryAnswer = self.http.get(&self.repo(path)).await?;
        Ok(answer.repository())
    }

    /// Every page of a list, from its address up to the page's number: a page short of a hundred is the last.
    pub(super) async fn pages<T: Shape>(&self, upto: &str) -> Result<Vec<T>, ConnectorFailed> {
        paged(1, |page: u32| async move {
            let items: Vec<T> = self.http.get(&format!("{upto}{page}")).await?;
            let next = (items.len() >= 100).then_some(page + 1);
            Ok(Page { items, next })
        })
        .await
    }

    /// Its own, its collaborations and its organizations', last pushed to first. One disabled by GitHub's staff, as for a
    /// billing or legal hold, can't be cloned, and isn't listed; one archived can, and is.
    pub(super) async fn repositories(&self) -> Result<Vec<ListedRepository>, ConnectorFailed> {
        let at = format!(
            "{}/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member&page=",
            self.api
        );
        let found: Vec<ReachedRepository> = self.pages(&at).await?;
        let found = found.into_iter().filter(|one| one.disabled != Some(true));
        let listed = |one: ReachedRepository| ListedRepository {
            path: path_of(&one.full_name),
            description: one.description.flatten().filter(|said| !said.is_empty()),
            private: one.private,
            pushed_at: one.pushed_at.flatten(),
            web_url: one.html_url,
            archived: one.archived == Some(true),
        };
        Ok(found.map(listed).collect())
    }

    /// Whether it lists all the account reaches. A classic token, or an OAuth app's, says its scopes, and without `repo`
    /// reaches the public ones alone. A fine-grained token reaches one owner's repositories, those it was given, and
    /// Althar's app those it is installed on: never all an account in organizations or on others' repositories has, so they
    /// say so, the token with the owner it is for. Any other says nothing of what it was given: the account's own it lists
    /// are counted against those GitHub says it has, public ones always, private ones where it says.
    pub(super) async fn reach(&self) -> Result<RepositoryReach, ConnectorFailed> {
        let credential = self.credentials.credential().await?;
        let limited = |by: LimitedBy, page: &str, owner: Option<String>| RepositoryReach {
            limited: Some(Limited {
                by,
                url: Some(format!("{}/settings/{page}", self.web)),
                owner,
            }),
        };
        if credential.token().told().starts_with("ghu_") {
            return Ok(limited(LimitedBy::App, "installations", None));
        }
        if credential.token().told().starts_with("github_pat_") {
            // Whose it is says more, where it can be read; limited all the same where it can't.
            let at = format!("{}/user/repos?per_page=1", self.api);
            let first = self.http.get::<Vec<OwnedRepository>>(&at).await;
            let first = first.unwrap_or_default().into_iter().next();
            let owner = first.map(|first| first.owner.login);
            return Ok(limited(LimitedBy::Token, "personal-access-tokens", owner));
        }
        let fewer = |fewer: bool| {
            if fewer {
                limited(LimitedBy::Token, "tokens", None)
            } else {
                RepositoryReach { limited: None }
            }
        };
        let at = format!("{}/user", self.api);
        let me = self.http.request("GET", &at, None).await?;
        if let Some(said) = me.headers.get("x-oauth-scopes") {
            return Ok(fewer(!said.split(',').any(|scope| trim(scope) == "repo")));
        }
        let Some(counts) = OwnCounts::fits(&me.body) else {
            return Ok(fewer(false));
        };
        let at = format!(
            "{}/user/repos?per_page=100&affiliation=owner&page=",
            self.api
        );
        let own: Vec<OwnRepository> = self.pages(&at).await?;
        let private = own.iter().filter(|one| one.private).count();
        let public = Num::from(own.len() - private);
        let hidden = counts.owned_private_repos.flatten();
        let more_private = hidden.is_some_and(|all| Num::from(private) < all);
        Ok(fewer(public < counts.public_repos || more_private))
    }

    /// The account, then each organization it is a member of. Whether a member may make repositories is the organization's
    /// setting, which GitHub says only to its owners, one organization a call: one that doesn't let it is listed, and refuses
    /// the repository as forbidden.
    pub(super) async fn owners(&self) -> Result<Vec<RepositoryOwner>, ConnectorFailed> {
        let organizations = format!("{}/user/orgs?per_page=100&page=", self.api);
        let (me, organizations) =
            tokio::try_join!(self.account(), self.pages::<Login>(&organizations))?;
        let owner = |login: String, kind: OwnerKind| RepositoryOwner {
            id: login.clone(),
            name: login,
            kind,
        };
        let organizations = organizations.into_iter();
        let organizations = organizations.map(|one| owner(one.login, OwnerKind::Organization));
        Ok(std::iter::once(owner(me.login, OwnerKind::User))
            .chain(organizations)
            .collect())
    }

    /// Empty: no README, licence or .gitignore, so the project's own first commit is pushed as it is.
    pub(super) async fn create_repository(
        &self,
        made: &NewHostRepository,
    ) -> Result<Repository, ConnectorFailed> {
        let own = made.owner.kind == OwnerKind::User;
        let at = if own {
            format!("{}/user/repos", self.api)
        } else {
            format!(
                "{}/orgs/{}/repos",
                self.api,
                encode_component(&made.owner.id)
            )
        };
        let description = made.description.as_ref().filter(|said| !said.is_empty());
        let body = fields([
            ("name", Some(json!(made.name))),
            ("private", Some(json!(made.private))),
            ("description", description.map(|said| json!(said))),
            ("auto_init", Some(json!(false))),
        ]);
        let answer = self.http.json::<RepositoryAnswer>("POST", &at, Some(&body));
        let answer = answer.await.map_err(|refused| match refused.reason {
            // An organization GitHub hides from the account is one it may not make a repository in.
            Reason::NotFound if !own => ConnectorFailed {
                status: refused.status,
                ..failed(
                    Reason::Forbidden,
                    format!(
                        "The account may not make a repository in {}",
                        made.owner.name
                    ),
                )
            },
            _ => refused,
        })?;
        // The account made it, so it may push to it, whatever the answer says.
        Ok(Repository {
            can_push: true,
            ..answer.repository()
        })
    }
}
