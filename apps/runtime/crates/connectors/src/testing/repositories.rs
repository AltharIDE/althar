//! The fake's repositories: finding, listing and making them, where a push to one goes, and what a test says of them.

use super::FakeService;
use super::state::State;
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{
    Account, ForkSource, ForkedFrom, Limited, ListedRepository, MergeMethod, NewHostRepository,
    OwnerKind, Product, PushTarget, Repository, RepositoryOwner, RepositoryReach,
};

/// How `repositories` lists a repository: public, with no description, never pushed to and not archived, unless a test says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FakeListing {
    /// Its description.
    pub description: Option<String>,
    /// Whether only some can see it.
    pub private: bool,
    /// When it was last pushed to, as an ISO time.
    pub pushed_at: Option<String>,
    /// Whether it is archived.
    pub archived: bool,
}

struct Kept {
    /// Its path in lower case, which it is found by, as GitHub and GitLab find one.
    key: String,
    repository: Repository,
    listing: FakeListing,
}

/// The repositories a fake has, as they were added, and where the account can make more.
pub(super) struct Repositories {
    kept: Vec<Kept>,
    /// Where their pages are.
    web_url: String,
    reach: RepositoryReach,
    owners: Vec<RepositoryOwner>,
    made: Vec<NewHostRepository>,
}

/// A path as a repository is found by it, whatever the case.
pub(super) fn key_of(path: &[impl AsRef<str>]) -> String {
    let path: Vec<&str> = path.iter().map(AsRef::as_ref).collect();
    path.join("/").to_lowercase()
}

impl Repositories {
    pub fn new(product: Product, account: &Account, web_url: Option<String>) -> Self {
        let login = &account.login;
        let (id, kind) = match product {
            Product::BitbucketCloud => (login.clone(), OwnerKind::Workspace),
            Product::BitbucketDataCenter => (format!("~{}", login.to_uppercase()), OwnerKind::User),
            _ => (login.clone(), OwnerKind::User),
        };
        let name = account.name.clone().unwrap_or_else(|| login.clone());
        let site = if product == Product::GitLab {
            "https://gitlab.com"
        } else {
            "https://github.com"
        };
        Self {
            kept: Vec::new(),
            web_url: web_url.unwrap_or_else(|| site.to_owned()),
            reach: RepositoryReach { limited: None },
            owners: vec![RepositoryOwner { id, name, kind }],
            made: Vec::new(),
        }
    }

    /// One by its path, in any case.
    pub fn at(&self, path: &[impl AsRef<str>]) -> Option<&Repository> {
        self.keyed(&key_of(path))
    }

    pub fn keyed(&self, key: &str) -> Option<&Repository> {
        let kept = self.kept.iter().find(|kept| kept.key == key);
        kept.map(|kept| &kept.repository)
    }

    pub fn all(&self) -> impl Iterator<Item = &Repository> {
        self.kept.iter().map(|kept| &kept.repository)
    }

    /// The path of the one of an id.
    pub fn path_of(&self, id: &str) -> Option<Vec<String>> {
        let found = self.all().find(|repository| repository.id == id);
        found.map(|repository| repository.path.clone())
    }

    fn keyed_mut(&mut self, path: &[impl AsRef<str>]) -> Option<&mut Repository> {
        let key = key_of(path);
        let kept = self.kept.iter_mut().find(|kept| kept.key == key);
        kept.map(|kept| &mut kept.repository)
    }

    /// One more, or another in place of one of its path.
    fn add(
        &mut self,
        path: &[impl AsRef<str>],
        default_branch: &str,
        listing: FakeListing,
    ) -> Repository {
        let key = key_of(path);
        let path: Vec<String> = path.iter().map(|part| part.as_ref().to_owned()).collect();
        let repository = Repository {
            id: format!("repo-{}", self.kept.len() + 1),
            default_branch: default_branch.to_owned(),
            web_url: format!("{}/{}", self.web_url, path.join("/")),
            path,
            can_push: true,
            merges: vec![MergeMethod::Squash, MergeMethod::Merge],
            parent: None,
        };
        let kept = Kept {
            key,
            repository: repository.clone(),
            listing,
        };
        match self.kept.iter_mut().find(|had| had.key == kept.key) {
            Some(had) => *had = kept,
            None => self.kept.push(kept),
        }
        repository
    }
}

impl State {
    /// The repository a test names, or the first.
    #[track_caller]
    pub fn repository(&self, path: Option<&[&str]>) -> Repository {
        let found = match path {
            Some(path) => self.repositories.at(path),
            None => self.repositories.all().next(),
        };
        match found {
            Some(repository) => repository.clone(),
            None => panic!("No repository {}", path.unwrap_or_default().join("/")),
        }
    }
}

impl FakeService {
    pub(super) async fn repository(&self, path: &[String]) -> Result<Repository, ConnectorFailed> {
        self.called("repository").await?;
        let found = self.lock().repositories.at(path).cloned();
        found.ok_or_else(|| self.missing(format!("repository {}", path.join("/"))))
    }

    /// Every one it has, last pushed to first, then those never pushed to, as they were added.
    pub(super) async fn repositories(&self) -> Result<Vec<ListedRepository>, ConnectorFailed> {
        self.called("repositories").await?;
        let state = self.lock();
        let kept = state.repositories.kept.iter();
        let mut listed: Vec<ListedRepository> = kept
            .map(|kept| ListedRepository {
                path: kept.repository.path.clone(),
                description: kept.listing.description.clone(),
                private: kept.listing.private,
                pushed_at: kept.listing.pushed_at.clone(),
                web_url: kept.repository.web_url.clone(),
                archived: kept.listing.archived,
            })
            .collect();
        listed.sort_by(|a, b| b.pushed_at.cmp(&a.pushed_at));
        Ok(listed)
    }

    pub(super) async fn reach(&self) -> Result<RepositoryReach, ConnectorFailed> {
        self.called("reach").await?;
        Ok(self.lock().repositories.reach.clone())
    }

    pub(super) async fn owners(&self) -> Result<Vec<RepositoryOwner>, ConnectorFailed> {
        self.called("owners").await?;
        Ok(self.lock().repositories.owners.clone())
    }

    /// As a host: in one of its owners alone, and never over one of that path already, whatever the case.
    pub(super) async fn create_repository(
        &self,
        asked: &NewHostRepository,
    ) -> Result<Repository, ConnectorFailed> {
        self.called("createRepository").await?;
        let mut state = self.lock();
        let repositories = &mut state.repositories;
        let owner = &asked.owner;
        let mut owners = repositories.owners.iter();
        if !owners.any(|one| one.id == owner.id && one.kind == owner.kind) {
            let message = format!(
                "The account may not make a repository in {}",
                asked.owner.name
            );
            return Err(self.failed(Reason::Forbidden, message).with_status(403));
        }
        let path = [&asked.owner.id, &asked.name];
        if repositories.at(&path).is_some() {
            let failed = self.rejected("name already exists on this account");
            return Err(failed.with_status(422));
        }
        repositories.made.push(asked.clone());
        let description = asked.description.clone();
        let listing = FakeListing {
            private: asked.private,
            description: description.filter(|said| !said.is_empty()),
            ..FakeListing::default()
        };
        Ok(repositories.add(&path, "main", listing))
    }

    pub(super) async fn push_target(
        &self,
        repository: &Repository,
    ) -> Result<PushTarget, ConnectorFailed> {
        self.called("pushTarget").await?;
        let Some(push_url) = &self.options.push_url else {
            return Err(self.failed(Reason::Forbidden, "The fake takes no pushes"));
        };
        Ok(PushTarget {
            url: push_url(&repository.path),
            header: self.options.push_header.clone(),
        })
    }

    /// A repository the account can reach, its default branch `main`, as `repositories` lists it.
    pub fn add_repository(&self, path: &[&str]) -> Repository {
        self.add_repository_as(path, "main", FakeListing::default())
    }

    /// The same, with its default branch, and how it is listed.
    pub fn add_repository_as(
        &self,
        path: &[&str],
        default_branch: &str,
        listing: FakeListing,
    ) -> Repository {
        let mut state = self.lock();
        state.repositories.add(path, default_branch, listing)
    }

    /// Where the account can make a repository, in place of itself alone, as `owners` says.
    pub fn set_owners(&self, owners: Vec<RepositoryOwner>) {
        self.lock().repositories.owners = owners;
    }

    /// Lists fewer than the account has, as a token made for some of them does, or all again with none.
    pub fn limit_reach(&self, limited: Option<Limited>) {
        self.lock().repositories.reach = RepositoryReach { limited };
    }

    /// Every repository `create_repository` made, in order, as it was asked for.
    pub fn repositories_made(&self) -> Vec<NewHostRepository> {
        self.lock().repositories.made.clone()
    }

    /// Lets the account push to a repository, or no longer, as its owners would: it can until it is told otherwise.
    pub fn let_push(&self, path: &[&str], can: bool) {
        if let Some(repository) = self.lock().repositories.keyed_mut(path) {
            repository.can_push = can;
        }
    }

    /// Says a repository was forked from another, with the addresses to clone it by and the root of its forks where given; or,
    /// with none, that it is no fork. Until then the fake doesn't say.
    pub fn fork_from(&self, path: &[&str], parent: Option<ForkedFrom>) {
        if let Some(repository) = self.lock().repositories.keyed_mut(path) {
            repository.parent = Some(parent);
        }
    }
}

impl ForkedFrom {
    /// The repository of a path, with nothing more said of it.
    pub fn at(path: &[&str]) -> Self {
        Self {
            path: path.iter().map(|part| (*part).to_owned()).collect(),
            addresses: None,
            source: None,
        }
    }

    /// The same, with the root of its forks.
    pub fn rooted_in(mut self, path: &[&str]) -> Self {
        self.source = Some(ForkSource {
            path: path.iter().map(|part| (*part).to_owned()).collect(),
            addresses: None,
        });
        self
    }
}
