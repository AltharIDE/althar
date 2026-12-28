//! The account a connection to GitLab signs in as, the projects it reaches, and those it makes.

use serde_json::json;

use super::answers::{ProjectAnswer, Roles, User, said};
use super::{DEVELOPER, GitLab, failed};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Page, paged};
use crate::json::{Num, fields};
use crate::model::{
    Account, ForkedFrom, ListedRepository, MergeMethod, NewHostRepository, OwnerKind, PushTarget,
    Repository, RepositoryOwner,
};
use crate::products::escapes::encode_component;
use crate::secret::Secret;
use crate::shape::{Shape, shape};

shape! {
    /// A project the account is a member of, as a list of them says it, for choosing one to clone.
    struct ReachedProject {
        path_with_namespace: String,
        description?: Option<String>,
        // Internal is seen by everyone signed in to the server, not the world: private, as far as cloning it goes.
        visibility?: String,
        last_activity_at?: Option<String>,
        web_url: String,
        archived?: bool,
        // A project can turn its repository off, keeping only its issues or wiki: nothing to clone.
        repository_access_level?: Option<String>,
    }

    /// Whether the account may make projects of its own, as GitLab says of the one signed in.
    struct Creator {
        username: String,
        name?: Option<String>,
        can_create_project?: bool,
    }

    struct Group { path("fullPath"): String, name("fullName"): String }
    struct PageInfo { more("hasNextPage"): bool, end("endCursor")?: Option<String> }
    struct Groups { nodes: Vec<Option<Group>>, info("pageInfo"): PageInfo }
    struct CurrentUser { groups: Option<Groups> }
    struct CreatableAnswer { user("currentUser"): Option<CurrentUser> }

    struct Namespace { id: Num }
}

/// The groups the account may make a project in, as GitLab itself decides it: by the account's role there, the group's own
/// setting for who makes projects, and an administrator's reach.
const CREATABLE: &str = "query($after: String) {
  currentUser {
    groups(permissionScope: CREATE_PROJECTS, first: 100, after: $after) {
      nodes { fullPath fullName }
      pageInfo { hasNextPage endCursor }
    }
  }
}";

/// How the project merges, its own choice first: squashed where its squash setting requires it or squashes by default, its own
/// method otherwise, and the other where a merge request may choose.
fn merges_of(method: Option<&str>, squash: Option<&str>) -> Vec<MergeMethod> {
    // Fast-forward only rebases the branch onto its target; a semi-linear merge still makes a merge commit.
    let own = if method == Some("ff") {
        MergeMethod::Rebase
    } else {
        MergeMethod::Merge
    };
    match squash {
        Some("always") => vec![MergeMethod::Squash],
        Some("default_on") => vec![MergeMethod::Squash, own],
        Some("default_off") => vec![own, MergeMethod::Squash],
        // Never, or not said to this account.
        _ => vec![own],
    }
}

/// A project's path, its groups then its own name.
pub(super) fn path_of(path: &str) -> Vec<String> {
    path.split('/').map(str::to_owned).collect()
}

impl ProjectAnswer {
    /// The account's role in it, its own or its group's; none is 0.
    pub(super) fn level(&self) -> Num {
        let of = |roles: &Roles| {
            let roles = [&roles.project_access, &roles.group_access];
            let levels = roles.into_iter().flatten().flatten();
            levels.fold(0.0, |most: f64, role| most.max(role.access_level.0))
        };
        Num(self.permissions.iter().flatten().next().map_or(0.0, of))
    }

    /// It as Althar has a repository: read, or just made. An empty one has no default branch yet: `main`, as GitLab's own is.
    pub(super) fn repository(&self) -> Repository {
        let forked = self.forked_from_project.iter().flatten().next();
        let parent = forked.map(|from| {
            // Its addresses, as the server writes them, under its own path where it is under one.
            let addresses = [&from.http_url_to_repo, &from.ssh_url_to_repo];
            let addresses: Vec<String> = addresses.into_iter().flatten().cloned().collect();
            ForkedFrom {
                path: path_of(&from.path_with_namespace),
                addresses: (!addresses.is_empty()).then_some(addresses),
                source: None,
            }
        });
        Repository {
            id: self.id.to_string(),
            path: path_of(&self.path_with_namespace),
            default_branch: said(&self.default_branch).unwrap_or_else(|| "main".to_owned()),
            web_url: self.web_url.clone(),
            can_push: self.level() >= DEVELOPER,
            merges: merges_of(
                said(&self.merge_method).as_deref(),
                said(&self.squash_option).as_deref(),
            ),
            parent: Some(parent),
        }
    }
}

impl GitLab {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let user: User = self.http.get(&format!("{}/user", self.api)).await?;
        Ok(Account {
            id: user.id.to_string(),
            login: user.username,
            name: user.name.flatten(),
            workspace: None,
        })
    }

    pub(super) async fn repository(&self, path: &[String]) -> Result<Repository, ConnectorFailed> {
        let at = self.project_at(&path.join("/"));
        let answer: ProjectAnswer = self.http.get(&at).await?;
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

    /// `pages`, each by ETag.
    pub(super) async fn cached_pages<T: Shape>(
        &self,
        upto: &str,
    ) -> Result<Vec<T>, ConnectorFailed> {
        paged(1, |page: u32| async move {
            let items: Vec<T> = self.http.cached(&format!("{upto}{page}")).await?;
            let next = (items.len() >= 100).then_some(page + 1);
            Ok(Page { items, next })
        })
        .await
    }

    /// The projects the account is a member of, archived ones too, last active first: GitLab keeps no time of the last push,
    /// and its last activity is the nearest it says. One whose repository is turned off has nothing to clone.
    pub(super) async fn repositories(&self) -> Result<Vec<ListedRepository>, ConnectorFailed> {
        let at = format!(
            "{}/projects?membership=true&order_by=last_activity_at&sort=desc&per_page=100&page=",
            self.api
        );
        let found: Vec<ReachedProject> = self.pages(&at).await?;
        let off = |one: &ReachedProject| {
            said(&one.repository_access_level).as_deref() == Some("disabled")
        };
        let listed = |one: ReachedProject| ListedRepository {
            path: path_of(&one.path_with_namespace),
            description: one.description.flatten().filter(|said| !said.is_empty()),
            private: one.visibility.as_deref() != Some("public"),
            pushed_at: one.last_activity_at.flatten(),
            web_url: one.web_url,
            archived: one.archived == Some(true),
        };
        let found = found.into_iter().filter(|one| !off(one));
        Ok(found.map(listed).collect())
    }

    /// The account, where it may make projects of its own, then each group it may make one in, by its full path: a subgroup by
    /// its parents' too.
    pub(super) async fn owners(&self) -> Result<Vec<RepositoryOwner>, ConnectorFailed> {
        let me = format!("{}/user", self.api);
        let groups = paged(None, |after: Option<String>| async move {
            let after = json!({ "after": after });
            let asked = self.http.graphql(&self.graphql, CREATABLE, after);
            let answer: CreatableAnswer = asked.await?;
            let found = answer.user.and_then(|user| user.groups);
            let (items, next) = match found {
                None => (Vec::new(), None),
                Some(Groups { nodes, info }) => {
                    let next = info.end.flatten().filter(|_| info.more);
                    (nodes.into_iter().flatten().collect(), next)
                }
            };
            Ok(Page {
                items,
                next: next.map(Some),
            })
        });
        let (me, groups): (Creator, Vec<Group>) = tokio::try_join!(self.http.get(&me), groups)?;
        let own = (me.can_create_project != Some(false)).then(|| RepositoryOwner {
            name: me.name.flatten().unwrap_or_else(|| me.username.clone()),
            id: me.username,
            kind: OwnerKind::User,
        });
        let groups = groups.into_iter().map(|group| RepositoryOwner {
            id: group.path,
            name: group.name,
            kind: OwnerKind::Group,
        });
        Ok(own.into_iter().chain(groups).collect())
    }

    /// Empty: no README, so the project's own first commit is pushed as it is. GitLab makes its path from its name.
    pub(super) async fn create_repository(
        &self,
        made: &NewHostRepository,
    ) -> Result<Repository, ConnectorFailed> {
        // A group goes by its id here, found by its full path; a project of the account's own needs none.
        let namespace = if made.owner.kind == OwnerKind::User {
            None
        } else {
            let at = format!(
                "{}/namespaces/{}",
                self.api,
                encode_component(&made.owner.id)
            );
            let found = self.http.get::<Namespace>(&at).await;
            Some(found.map_err(|refused| match refused.reason {
                Reason::NotFound => ConnectorFailed {
                    status: refused.status,
                    ..failed(
                        Reason::Forbidden,
                        format!("The account may not make a project in {}", made.owner.name),
                    )
                },
                _ => refused,
            })?)
        };
        let visibility = if made.private { "private" } else { "public" };
        let description = made.description.as_ref().filter(|said| !said.is_empty());
        let body = fields([
            ("name", Some(json!(made.name))),
            ("namespace_id", namespace.map(|found| json!(found.id))),
            ("visibility", Some(json!(visibility))),
            ("description", description.map(|said| json!(said))),
            ("initialize_with_readme", Some(json!(false))),
        ]);
        let at = format!("{}/projects", self.api);
        let asked = self
            .http
            .json::<ProjectAnswer>("POST", &at, Some(&body))
            .await;
        let answer = self.may_not(asked).await?;
        // The account made it, so it may push to it, whatever the answer says.
        Ok(Repository {
            can_push: true,
            ..answer.repository()
        })
    }

    pub(super) async fn push_target(
        &self,
        repository: &Repository,
    ) -> Result<PushTarget, ConnectorFailed> {
        let credential = self.credentials.credential().await?;
        // GitLab takes an OAuth token, or a personal one, as the password of the user `oauth2`.
        let basic = credential.as_git_user("oauth2");
        Ok(PushTarget {
            url: format!("{}/{}.git", self.web, repository.path.join("/")),
            header: Some(Secret::new(format!("Authorization: {}", basic.told()))),
        })
    }
}
