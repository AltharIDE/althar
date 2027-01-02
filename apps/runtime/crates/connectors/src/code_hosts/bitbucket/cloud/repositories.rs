//! The account a connection to Bitbucket Cloud signs in as, the repositories it reaches, and those it makes.

use althar_kit::js::compare_plain;
use serde_json::json;

use super::answers::{Page, Permission, RepositoryAnswer, User, Values, path_of, quoted};
use super::merging::{Strategies, merges_of};
use super::{BitbucketCloud, failed};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::together;
use crate::json::fields;
use crate::model::{
    Account, Asked, ForkedFrom, ListedRepository, NewHostRepository, OwnerKind, Repository,
    RepositoryOwner,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many workspaces' repositories are listed at once.
const AT_ONCE: usize = 4;

shape! {
    /// A repository the account can reach, as a list of them says it, for choosing one to clone. Bitbucket archives none.
    struct ReachedRepository {
        full_name: String,
        description?: Option<String>,
        is_private: bool,
        updated_on?: Option<String>,
        links: Page,
    }

    struct Workspace { slug: String, name: String }

    /// A workspace the account is a member of: its own, or a team's.
    struct WorkspaceAccess { workspace: Workspace }
}

althar_kit::js::patterns! {
    /// What a slug holds a dash for.
    UNFIT = new(r"[^a-z0-9._-]+");
    DASHES = new(r"-{2,}");
}

/// The slug Bitbucket makes a repository's name into, as its own form does: lower case, each run of anything but letters,
/// digits, `.`, `_` and `-` one dash, and none at either end. Bitbucket takes the slug in the address it is made at, so it
/// is made here.
pub fn slug_of(name: &str) -> String {
    let dashed = UNFIT.replace_all(&name.to_lowercase(), "-");
    let dashed = DASHES.replace_all(&dashed, "-");
    dashed.trim_matches('-').to_owned()
}

/// Where the account's own permission on a repository is asked: by the repository's name, which Bitbucket can search by, and
/// matched by its full one.
pub(super) fn permissions_at(api: &str, found: &RepositoryAnswer) -> String {
    let workspace = found.full_name.split('/').next().unwrap_or_default();
    let named = format!("repository.name = {}", quoted(&found.name));
    format!(
        "{api}/user/workspaces/{}/permissions/repositories?q={}",
        encode_component(workspace),
        encode_component(&named)
    )
}

/// The one of these that is of a repository.
pub(super) fn permission_on(
    permissions: Values<Permission>,
    found: &RepositoryAnswer,
) -> Option<String> {
    let mut permissions = permissions.0.into_iter();
    let ours = permissions.find(|one| one.repository.full_name == found.full_name);
    ours.map(|one| one.permission)
}

impl BitbucketCloud {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let user: User = self.http.get(&format!("{}/user", self.api)).await?;
        let me = user.person();
        Ok(Account {
            id: me.id,
            login: me.login,
            name: me.name,
            workspace: None,
        })
    }

    pub(super) async fn repository(&self, path: &[String]) -> Result<Repository, ConnectorFailed> {
        let at = self.repo(path.get(..2).unwrap_or(path));
        let answer: RepositoryAnswer = self.http.cached(&at).await?;
        // Nothing waits on the account's permission, so a token that may not ask reads as one that can't push.
        let asked = self.http.cached(&permissions_at(&self.api, &answer)).await;
        let permission = asked
            .ok()
            .and_then(|permissions| permission_on(permissions, &answer));
        let path = path_of(&answer.full_name);
        let main = answer.mainbranch.flatten().map(|main| main.name);
        let branch = match &main {
            None => Strategies::default(),
            Some(main) => self.http.cached(&self.branch(&path, main)).await?,
        };
        let parent = answer.parent.flatten().map(|parent| ForkedFrom {
            path: path_of(&parent.full_name),
            addresses: None,
            source: None,
        });
        Ok(Repository {
            id: answer.uuid,
            path,
            default_branch: main.unwrap_or_else(|| "main".to_owned()),
            web_url: answer.links.html.href,
            can_push: matches!(permission.as_deref(), Some("write" | "admin")),
            merges: merges_of(branch.allowed(), branch.chosen()),
            parent: Some(parent),
        })
    }

    /// The workspaces the account is a member of: Bitbucket lists them for it alone, since the list of every workspace went.
    async fn workspaces(&self) -> Result<Vec<Workspace>, ConnectorFailed> {
        let at = format!("{}/user/workspaces?pagelen=100", self.api);
        let found: Vec<WorkspaceAccess> = self.pages(at).await?;
        Ok(found.into_iter().map(|access| access.workspace).collect())
    }

    /// Each workspace's repositories the account is a member of, all of them last updated first: Bitbucket keeps no time of the
    /// last push, and lists them a workspace at a time, since its list across workspaces went.
    pub(super) async fn repositories(&self) -> Result<Vec<ListedRepository>, ConnectorFailed> {
        let mut asking: Vec<Asked<'_, Vec<ReachedRepository>>> = Vec::new();
        for workspace in self.workspaces().await? {
            let slug = encode_component(&workspace.slug);
            let at = format!(
                "{}/repositories/{slug}?role=member&sort=-updated_on&pagelen=100",
                self.api
            );
            asking.push(Box::pin(self.pages(at)));
        }
        let found = together(AT_ONCE, asking).await?.into_iter().flatten();
        let listed = |one: ReachedRepository| ListedRepository {
            path: path_of(&one.full_name),
            description: one.description.flatten().filter(|said| !said.is_empty()),
            private: one.is_private,
            pushed_at: one.updated_on.flatten(),
            web_url: one.links.html.href,
            archived: false,
        };
        let mut listed: Vec<ListedRepository> = found.map(listed).collect();
        listed.sort_by(|a, b| {
            let at = |one: &ListedRepository| one.pushed_at.clone().unwrap_or_default();
            compare_plain(&at(b), &at(a))
        });
        Ok(listed)
    }

    /// Every workspace the account is a member of, its own among them: Bitbucket keeps no repository outside one.
    pub(super) async fn owners(&self) -> Result<Vec<RepositoryOwner>, ConnectorFailed> {
        let owner = |workspace: Workspace| RepositoryOwner {
            id: workspace.slug,
            name: workspace.name,
            kind: OwnerKind::Workspace,
        };
        Ok(self.workspaces().await?.into_iter().map(owner).collect())
    }

    /// Empty: no README, so the project's own first commit is pushed as it is. Bitbucket puts it in the workspace's oldest
    /// project, as none is named.
    pub(super) async fn create_repository(
        &self,
        made: &NewHostRepository,
    ) -> Result<Repository, ConnectorFailed> {
        let slug = slug_of(&made.name);
        if matches!(slug.as_str(), "" | "." | "..") {
            let message = format!(
                "“{}” has no letters or digits for Bitbucket to make the repository’s slug of",
                made.name
            );
            return Err(failed(Reason::Rejected, message));
        }
        let description = made.description.as_ref().filter(|said| !said.is_empty());
        let body = fields([
            ("scm", Some(json!("git"))),
            ("name", Some(json!(made.name))),
            ("is_private", Some(json!(made.private))),
            ("description", description.map(|said| json!(said))),
        ]);
        let at = self.repo(&[made.owner.id.clone(), slug]);
        let answer = self
            .http
            .json::<RepositoryAnswer>("POST", &at, Some(&body))
            .await;
        // A workspace Bitbucket hides from the account is one it may not make a repository in.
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
        // As `repository` reads an empty one: no main branch yet, so no branch's strategies either. The account made it, so may
        // push to it.
        let main = answer.mainbranch.flatten();
        Ok(Repository {
            id: answer.uuid,
            path: path_of(&answer.full_name),
            default_branch: main.map_or_else(|| "main".to_owned(), |main| main.name),
            web_url: answer.links.html.href,
            can_push: true,
            merges: Vec::new(),
            parent: None,
        })
    }
}
