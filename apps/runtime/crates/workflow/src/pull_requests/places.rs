//! Which pull request of a project's a link or a number names, whoever opened it, and which of its repositories a name does
//! (`pullRequestRemotes`, `hostedOf`, `placeOf`, `repositoryOf`, packages/runtime/src/workflow/pullRequests/
//! coordinatorPullRequests.ts; the same as a reader asks it, `placeOf`, workflow/reviews/reviews.ts).

use std::path::PathBuf;
use std::sync::Arc;

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::json::Num;
use althar_connectors::model::{CodeHost, Repository};
use althar_connectors::products::{LinkRef, parse_remote};
use althar_git::Git;
use althar_git::remotes::Which;
use althar_kit::errors::ReviewRefusedWhy as Why;
use althar_kit::js::{patterns, trim};
use althar_record::Ledger;
use althar_record::rusqlite::{Connection, Row};
use althar_rt_place::connections::{Connections, HostOf, Resolved};
use althar_rt_store::reads::rows;
use althar_rt_store::{Instance, Lane, ReadError, Reads};

use crate::failed::Failed;

patterns! {
    LINK = any_case(r"^https?://");
    NUMBER = new(r"^#?(\d+)$");
}

/// What finding one stands on. Cloning it shares it.
#[derive(Clone)]
pub(crate) struct Projects {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
}

/// A repository of a project's.
#[derive(Clone, Debug)]
pub(crate) struct Binding {
    pub id: String,
    /// As its folders are called, and its project's.
    pub slug: String,
    pub project_slug: String,
    /// As the project calls it.
    pub name: String,
    /// Its remotes as the project keeps them.
    remotes: Vec<String>,
    change_target: Option<String>,
    /// Where it is on this computer.
    pub path: Option<PathBuf>,
}

impl Binding {
    fn read(row: &Row<'_>) -> althar_record::rusqlite::Result<Self> {
        let remotes: String = row.get(1)?;
        Ok(Self {
            name: row.get(0)?,
            remotes: serde_json::from_str(&remotes).unwrap_or_default(),
            change_target: row.get(2)?,
            path: row.get::<_, Option<String>>(3)?.map(PathBuf::from),
            id: row.get(4)?,
            slug: row.get(5)?,
            project_slug: row.get(6)?,
        })
    }
}

/// Where one a link or a number names is.
pub(crate) struct Place {
    /// The connection that reaches it.
    pub connection_id: String,
    pub host: Arc<dyn CodeHost>,
    /// Its repository's path on the host.
    pub path: Vec<String>,
    pub number: Num,
    /// The project's repository it is of.
    pub binding: Binding,
}

/// Why none is meant by a name, or can't be reached.
#[derive(Debug)]
pub(crate) enum Unplaced {
    LinkUnconnected,
    NotAPullRequest,
    /// It is on this repository, which isn't the project's.
    OtherRepository(String),
    NoNumber,
    RepositoryUnconnected,
    /// The project has all of these on a connected host.
    Several(Vec<String>),
    Host(ConnectorFailed),
    Read(ReadError),
}

impl From<ReadError> for Unplaced {
    fn from(error: ReadError) -> Self {
        Self::Read(error)
    }
}

impl From<ConnectorFailed> for Unplaced {
    fn from(failed: ConnectorFailed) -> Self {
        Self::Host(failed)
    }
}

impl Unplaced {
    /// As who asked to read it is told.
    pub fn read(self) -> Failed {
        let refused = |why, path, repositories, said| {
            Failed::from(althar_kit::errors::ErrorCode::ReviewRefused {
                why,
                name: None,
                state: None,
                path,
                repositories,
                said,
            })
        };
        match self {
            Self::LinkUnconnected => refused(Why::LinkUnconnected, None, None, None),
            Self::NotAPullRequest => refused(Why::NotAPullRequest, None, None, None),
            Self::OtherRepository(path) => refused(Why::OtherRepository, Some(path), None, None),
            Self::NoNumber => refused(Why::NoNumber, None, None, None),
            Self::RepositoryUnconnected => refused(Why::RepositoryUnconnected, None, None, None),
            Self::Several(names) => refused(Why::Several, None, Some(names), None),
            Self::Host(failed) => match failed.reason {
                althar_connectors::errors::Reason::NotFound => {
                    refused(Why::NotThere, None, None, None)
                }
                _ => refused(Why::HostSaid, None, None, Some(failed.message)),
            },
            Self::Read(error) => error.into(),
        }
    }

    /// As who asked for something to be done there is told: a host's failure in the host's words.
    pub fn act(self) -> Failed {
        let words = match self {
            Self::LinkUnconnected => {
                "Althar isn’t connected to where that link points. The person connects its host in Settings."
                    .to_owned()
            }
            Self::NotAPullRequest => "That link isn’t a pull request.".to_owned(),
            Self::OtherRepository(path) => format!(
                "That pull request is on {path}, which isn’t one of the project’s repositories."
            ),
            Self::NoNumber => "Give the pull request’s link, or its number: #123.".to_owned(),
            Self::RepositoryUnconnected => NO_REPOSITORY.to_owned(),
            Self::Several(names) => format!(
                "Several of the project’s repositories are on a connected host ({}): give the pull request’s link.",
                names.join(", ")
            ),
            Self::Host(failed) => return says(failed),
            Self::Read(error) => return error.into(),
        };
        Failed::Refused(words.into())
    }
}

const NO_REPOSITORY: &str = "The project’s repository isn’t on a host Althar is connected to. The person connects it in Settings.";

/// A host's failure said to who asked, in the host's words (`hostSays`).
pub(super) fn says(failed: ConnectorFailed) -> Failed {
    Failed::Refused(Failed::Host(failed).says().into())
}

/// A repository of a project's on a connected host, where its pull requests are.
struct Hosted {
    at: usize,
    found: Resolved,
}

impl Projects {
    /// The project's repositories, in the order they were added; with `here`, those on this computer alone.
    async fn bindings(&self, project_id: &str, here: bool) -> Result<Vec<Binding>, ReadError> {
        let (device, project) = (self.instance.device_id.clone(), project_id.to_owned());
        let read = move |connection: &Connection| {
            let (join, archived) = match here {
                true => ("JOIN", "AND p.archived_at IS NULL"),
                false => ("LEFT JOIN", ""),
            };
            let all = format!(
                "SELECT b.display_name, b.remote_fingerprints, b.change_target, l.path, b.id, b.slug, p.slug FROM repository_bindings b
                {join} repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                JOIN projects p ON p.id = b.project_id {archived}
                WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid"
            );
            rows(connection, &all, [&device, &project], Binding::read)
        };
        self.reads.run(Lane::Background, read).await
    }

    /// A repository's remotes in the order its pull requests are looked for (DEV-169): where it is a fork whose work goes to
    /// the repository it came from, that one first, as its clone here says it, so its pull requests are read, merged and
    /// checked there rather than on the fork; else as it was added. The fork stays among them, so one still on it is found
    /// where the upstream isn't on a connected host.
    async fn remotes_of(&self, binding: &Binding) -> Vec<String> {
        let recorded = &binding.remotes;
        let upstream = matches!(
            binding.change_target.as_deref(),
            Some("upstream" | "upstream_branch")
        );
        let path = binding.path.as_deref();
        let Some(path) = path.filter(|path| upstream && path.exists()) else {
            return recorded.clone();
        };
        let named = self.git.named_remotes(path, Which::Fetch).await;
        let Some(fork) = self.git.forks().fork_of(&named.unwrap_or_default()) else {
            return recorded.clone();
        };
        let above = fork.upstream.url;
        let rest = recorded.iter().filter(|url| **url != above).cloned();
        let rest: Vec<String> = rest.collect();
        [vec![above], rest].concat()
    }

    /// Those of the repositories that are on a code host Althar is connected to, each where its pull requests are.
    async fn hosted(&self, bindings: &[Binding]) -> Result<Vec<Hosted>, ReadError> {
        let mut hosted = Vec::new();
        for (at, binding) in bindings.iter().enumerate() {
            let remotes = self.remotes_of(binding).await;
            let found = self.connections.host_of(&remotes, HostOf::default());
            hosted.extend(found.await?.map(|found| Hosted { at, found }));
        }
        Ok(hosted)
    }

    /// The repository among them whose remotes name a path on a host.
    async fn named_by(
        &self,
        bindings: &[Binding],
        (host, path): (&str, &str),
    ) -> Result<Option<usize>, ReadError> {
        for (at, binding) in bindings.iter().enumerate() {
            for remote in self.remotes_of(binding).await {
                // Each remote with its host as Althar knows it: an SSH alias of GitHub's is on github.com.
                let reached = self.connections.reached(&remote).await?;
                let is_it = parse_remote(&reached).is_some_and(|place| {
                    place.host == host && place.path.join("/").to_lowercase() == path
                });
                if is_it {
                    return Ok(Some(at));
                }
            }
        }
        Ok(None)
    }

    /// Which pull request a link or a number names. By its link, on the project's repository whose remotes name it; by its
    /// number, on the project's one repository on a connected host. With `here`, of those on this computer alone.
    pub async fn place_of(
        &self,
        project_id: &str,
        asked: &str,
        here: bool,
    ) -> Result<Place, Unplaced> {
        let mut bindings = self.bindings(project_id, here).await?;
        let wanted = trim(asked);
        if LINK.test(wanted) {
            let linked = self.connections.resolve(wanted).await?;
            let linked = linked.ok_or(Unplaced::LinkUnconnected)?;
            let LinkRef::Change {
                host, path, number, ..
            } = linked.reference
            else {
                return Err(Unplaced::NotAPullRequest);
            };
            let of = linked.adapters.host.ok_or(Unplaced::NotAPullRequest)?;
            let whole = path.join("/");
            let lower = whole.to_lowercase();
            let at = self.named_by(&bindings, (&host, &lower));
            let at = at.await?.ok_or(Unplaced::OtherRepository(whole))?;
            return Ok(Place {
                connection_id: linked.connection_id,
                host: of,
                path,
                number,
                binding: bindings.swap_remove(at),
            });
        }
        let digits = NUMBER.exec::<2>(wanted).and_then(|[_, digits]| digits);
        let number = digits.and_then(|digits| digits.parse().ok());
        let number = number.ok_or(Unplaced::NoNumber)?;
        let mut hosted = self.hosted(&bindings).await?;
        if hosted.len() > 1 {
            let names = hosted.iter().map(|one| bindings[one.at].name.clone());
            return Err(Unplaced::Several(names.collect()));
        }
        let Hosted { at, found } = hosted.pop().ok_or(Unplaced::RepositoryUnconnected)?;
        Ok(Place {
            connection_id: found.connection_id,
            host: found.host,
            path: found.path,
            number: Num(number),
            binding: bindings.swap_remove(at),
        })
    }

    /// The project's repository named, or its only one on a connected host.
    pub async fn repository_of(
        &self,
        project_id: &str,
        named: Option<&str>,
    ) -> Result<(Arc<dyn CodeHost>, Repository), Failed> {
        let bindings = self.bindings(project_id, false).await?;
        let hosted = self.hosted(&bindings).await?;
        let wanted = named.map(|named| trim(named).to_lowercase());
        let wanted = wanted.filter(|wanted| !wanted.is_empty());
        let is_wanted = |one: &&Hosted| {
            wanted.as_ref().is_none_or(|wanted| {
                bindings[one.at].name.to_lowercase() == *wanted
                    || one.found.path.join("/").to_lowercase() == *wanted
            })
        };
        let names: Vec<_> = hosted
            .iter()
            .map(|one| bindings[one.at].name.as_str())
            .collect();
        let names = names.join(", ");
        let refused = |words: String| Err(Failed::Refused(words.into()));
        let matching: Vec<_> = hosted.iter().filter(is_wanted).collect();
        let found = match matching[..] {
            [] if hosted.is_empty() => return refused(NO_REPOSITORY.to_owned()),
            [] => {
                return refused(format!(
                    "The project’s repositories are {names}. Name one of those."
                ));
            }
            [one] => &one.found,
            _ => {
                return refused(format!(
                    "The project has several repositories on a connected host ({names}): name one."
                ));
            }
        };
        let repository = found.host.repository(&found.path).await.map_err(says)?;
        Ok((found.host.clone(), repository))
    }
}
