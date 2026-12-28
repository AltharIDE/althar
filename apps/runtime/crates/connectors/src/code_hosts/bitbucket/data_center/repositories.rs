//! The account a connection to Bitbucket Data Center signs in as, the repositories it reaches, and those it makes.

use serde_json::json;

use super::answers::{Listed, OwnLinks, ProjectKey, RepositoryAnswer, UserAnswer};
use super::merging::{Settings, merges_of};
use super::{BitbucketDataCenter, failed, place_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Page, paged};
use crate::json::{Num, fields};
use crate::model::{
    Account, ForkedFrom, ListedRepository, NewHostRepository, OwnerKind, Repository,
    RepositoryOwner,
};
use crate::products::escapes::encode_component;
use crate::shape::{Shape, shape};

shape! {
    /// A repository the account can read, as a list of them says it, for choosing one to clone.
    struct ReachedRepository {
        slug: String,
        project: ProjectKey,
        description?: Option<String>,
        public?: bool,
        // Absent from a server older than 8.0, which archived none.
        archived?: bool,
        links?: OwnLinks,
    }

    /// A project the account administers, which is what making a repository in it takes.
    struct ProjectAnswer { key: String, name: String }

    /// The account as its server lists it: its slug names its own project.
    struct Owner {
        name: String,
        slug?: String,
        display("displayName")?: Option<String>,
    }

    struct DefaultBranch { display("displayId"): String }

    pub(super) struct WithId { id: Num }
}

althar_kit::js::patterns! {
    /// What a repository's own link ends with.
    BROWSE = new(r"/browse/?$");
}

/// Where the users a name finds are.
pub(super) fn users_at(api: &str, name: &str) -> String {
    format!("{api}/users?filter={}&limit=100", encode_component(name))
}

/// Where the repositories of a repository's name, in its project, that the account may write to are.
pub(super) fn writable_at(api: &str, found: &RepositoryAnswer) -> String {
    format!(
        "{api}/repos?projectkey={}&name={}&permission=REPO_WRITE&limit=100",
        encode_component(&found.project.key),
        encode_component(&found.name)
    )
}

/// The repository a path names: its last two parts, as a remote's may say more.
pub(super) fn named_by(path: &[String]) -> (&str, &str) {
    let last = path.get(path.len().saturating_sub(2)..).unwrap_or(path);
    let part = |at: usize| last.get(at).map_or("", String::as_str);
    (part(0), part(1))
}

/// Who an account is, from its server's list of users where that has it, and else from what its sign-in says; a service account
/// may not be listed.
pub(super) fn account_of(users: Vec<UserAnswer>, name: String, id: Option<String>) -> Account {
    let named = name.to_lowercase();
    let user = users
        .into_iter()
        .find(|one| one.name.to_lowercase() == named);
    match user {
        None => Account {
            id: id.unwrap_or_else(|| name.clone()),
            login: name,
            name: None,
            workspace: None,
        },
        Some(user) => Account {
            id: user.id.to_string(),
            login: user.name,
            name: user.display.flatten(),
            workspace: None,
        },
    }
}

impl BitbucketDataCenter {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let me = self.whoami().await?;
        let users = users_at(&self.api, &me.name);
        let users = self.http.get::<Listed<UserAnswer>>(&users).await;
        let users = users.map(|users| users.values).unwrap_or_default();
        Ok(account_of(users, me.name, me.id))
    }

    /// A repository's page: its own link without `/browse`, or else under its project, a person's (`~user`) too.
    fn page_of(&self, links: Option<&OwnLinks>, project: &str, slug: &str) -> String {
        OwnLinks::page(links).map_or_else(
            || format!("{}/projects/{project}/repos/{slug}", self.web),
            |own| BROWSE.replace_all(own, ""),
        )
    }

    pub(super) async fn repository(&self, path: &[String]) -> Result<Repository, ConnectorFailed> {
        // A link's `PROJECT/repo`, an SSH remote's `project/repo`, an HTTPS remote's `scm/project/repo`, perhaps under the
        // server's own path.
        let (project, slug) = named_by(path);
        let at = format!("{}{}", self.api, place_of(project, slug));
        let answer: RepositoryAnswer = self.http.cached(&at).await?;
        let here = format!(
            "{}{}",
            self.api,
            place_of(&answer.project.key, &answer.slug)
        );
        let branch = format!("{here}/default-branch");
        let branch: DefaultBranch = self.http.cached(&branch).await?;
        // Whether the account can push: the repositories it may write to, by this one's name; no admin needed.
        let writable = writable_at(&self.api, &answer);
        let writable: Listed<WithId> = self.http.cached(&writable).await?;
        let settings = format!("{here}/settings/pull-requests");
        let settings: Settings = self.http.cached(&settings).await?;
        let (enabled, chosen) = settings.strategies();
        let parent = answer.origin.as_ref().and_then(Option::as_ref);
        let parent = parent.map(|origin| {
            let links = origin.links.as_ref().and_then(|links| links.clone.as_ref());
            let links = links.into_iter().flatten().map(|link| link.href.clone());
            let addresses: Vec<String> = links.collect();
            ForkedFrom {
                path: vec![origin.project.key.clone(), origin.slug.clone()],
                addresses: (!addresses.is_empty()).then_some(addresses),
                source: None,
            }
        });
        Ok(Repository {
            id: answer.id.to_string(),
            default_branch: branch.display,
            web_url: self.page_of(answer.links.as_ref(), &answer.project.key, &answer.slug),
            can_push: writable.values.iter().any(|found| found.id == answer.id),
            merges: merges_of(&enabled, chosen.as_deref()),
            parent: Some(parent),
            path: vec![answer.project.key, answer.slug],
        })
    }

    /// Every page of a list asked anew, from its address up to where the page starts.
    async fn pages<T: Shape>(&self, upto: &str) -> Result<Vec<T>, ConnectorFailed> {
        paged(Num(0.0), |start: Num| async move {
            let page: Listed<T> = self.http.get(&format!("{upto}{start}")).await?;
            Ok(Page {
                next: page.next(),
                items: page.values,
            })
        })
        .await
    }

    /// Every repository the account can read, as far as `paged` follows: Data Center keeps no time of the last push to list them
    /// by.
    pub(super) async fn repositories(&self) -> Result<Vec<ListedRepository>, ConnectorFailed> {
        let at = format!("{}/repos?permission=REPO_READ&limit=100&start=", self.api);
        let found: Vec<ReachedRepository> = self.pages(&at).await?;
        let listed = |one: ReachedRepository| ListedRepository {
            web_url: self.page_of(one.links.as_ref(), &one.project.key, &one.slug),
            path: vec![one.project.key, one.slug],
            description: one.description.flatten().filter(|said| !said.is_empty()),
            private: one.public != Some(true),
            pushed_at: None,
            archived: one.archived == Some(true),
        };
        Ok(found.into_iter().map(listed).collect())
    }

    /// The account's own project (`~user`), then each project it administers: Data Center makes a repository in a project only
    /// for its admins. One of the account's own may be turned off on the server: refused then.
    pub(super) async fn owners(&self) -> Result<Vec<RepositoryOwner>, ConnectorFailed> {
        let me = self.whoami().await?;
        let users = users_at(&self.api, &me.name);
        let users = async {
            let users = self.http.get::<Listed<Owner>>(&users).await;
            Ok(users.map(|users| users.values).unwrap_or_default())
        };
        let projects = format!(
            "{}/projects?permission=PROJECT_ADMIN&limit=100&start=",
            self.api
        );
        let projects = self.pages::<ProjectAnswer>(&projects);
        let (users, projects) = tokio::try_join!(users, projects)?;
        let named = me.name.to_lowercase();
        let user = users
            .into_iter()
            .find(|one| one.name.to_lowercase() == named);
        let (slug, display) = user.map_or((None, None), |user| (user.slug, user.display.flatten()));
        // Its own project's key is `~` and its slug, in upper case: the slug is its name, but for what an address can't hold.
        let own = format!("~{}", slug.as_ref().unwrap_or(&me.name).to_uppercase());
        let projects = projects.into_iter();
        let projects = projects.filter(|project| project.key.to_uppercase() != own);
        let projects = projects.map(|project| RepositoryOwner {
            id: project.key,
            name: project.name,
            kind: OwnerKind::Project,
        });
        let first = RepositoryOwner {
            id: own.clone(),
            name: display.unwrap_or(me.name),
            kind: OwnerKind::User,
        };
        Ok(std::iter::once(first).chain(projects).collect())
    }

    /// Empty: Data Center makes none other, and takes its first push as it is.
    pub(super) async fn create_repository(
        &self,
        made: &NewHostRepository,
    ) -> Result<Repository, ConnectorFailed> {
        let description = made.description.as_ref().filter(|said| !said.is_empty());
        let body = fields([
            ("name", Some(json!(made.name))),
            ("scmId", Some(json!("git"))),
            ("public", Some(json!(!made.private))),
            ("description", description.map(|said| json!(said))),
        ]);
        let owner = encode_component(&made.owner.id);
        let at = format!("{}/projects/{owner}/repos", self.api);
        let answer = self
            .http
            .json::<RepositoryAnswer>("POST", &at, Some(&body))
            .await;
        // A project Data Center hides from the account is one it may not make a repository in.
        let answer = answer.map_err(|refused| match refused.reason {
            Reason::NotFound => ConnectorFailed {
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
        let here = format!(
            "{}{}",
            self.api,
            place_of(&answer.project.key, &answer.slug)
        );
        // Made, it stays made: what is read after is read as `repository` reads it, and taken as a new one is where the server
        // won't say.
        let branch = format!("{here}/default-branch");
        let branch = self.http.cached::<DefaultBranch>(&branch).await;
        let settings = format!("{here}/settings/pull-requests");
        let settings: Settings = self.http.cached(&settings).await.unwrap_or_default();
        let (enabled, chosen) = settings.strategies();
        Ok(Repository {
            id: answer.id.to_string(),
            default_branch: branch.map_or_else(|_| "main".to_owned(), |branch| branch.display),
            web_url: self.page_of(answer.links.as_ref(), &answer.project.key, &answer.slug),
            // The account made it, so it may push to it.
            can_push: true,
            merges: merges_of(&enabled, chosen.as_deref()),
            parent: None,
            path: vec![answer.project.key, answer.slug],
        })
    }
}
