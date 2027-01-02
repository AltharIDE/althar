//! Where a project's pull requests are (`placesOf`, packages/runtime/src/connections/codeHosts/pullRequestList.ts).

use std::path::PathBuf;
use std::sync::Arc;

use althar_connectors::model::CodeHost;
use althar_git::Git;
use althar_git::remotes::Which;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError, Reads};

use crate::connections::{Connections, HostOf};

/// A repository of a project to read pull requests from, and the connection that reaches it.
#[derive(Clone)]
pub struct Place {
    pub host: Arc<dyn CodeHost>,
    pub connection_id: String,
    pub path: Vec<String>,
    pub name: String,
}

impl Place {
    /// Its path on its host: `meridian/api`.
    pub fn repository(&self) -> String {
        self.path.join("/")
    }
}

/// Where a project's pull requests are, and how many repositories it has.
pub struct Places {
    pub bindings: usize,
    /// Each to read, in the order its repositories were added; for one that can't be, why, in words for the person.
    pub places: Vec<Result<Place, String>>,
}

struct Binding {
    name: String,
    remotes: String,
    path: Option<PathBuf>,
    change_target: Option<String>,
}

/// Each repository bound to a project that is on a code host Althar is connected to, and before it the one a fork sends its
/// pull requests to.
pub async fn places_of(
    reads: &Reads,
    connections: &Connections,
    git: &Git,
    device_id: &str,
    project_id: &str,
) -> Result<Places, ReadError> {
    let (device, project) = (device_id.to_owned(), project_id.to_owned());
    let read = move |connection: &rusqlite::Connection| {
        rows(
            connection,
            "SELECT b.display_name AS name, b.remote_fingerprints AS remotes, l.path, b.change_target FROM repository_bindings b
      LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
      WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
            [&device, &project],
            |row| {
                Ok(Binding {
                    name: row.get(0)?,
                    remotes: row.get(1)?,
                    path: row.get::<_, Option<String>>(2)?.map(PathBuf::from),
                    change_target: row.get(3)?,
                })
            },
        )
    };
    let bindings = reads.run(Lane::Background, read).await?;
    let mut places = Vec::new();
    for binding in &bindings {
        let remotes: Vec<String> = serde_json::from_str(&binding.remotes).unwrap_or_default();
        let name = &binding.name;
        let Some(found) = connections.host_of(&remotes, HostOf::default()).await? else {
            places.push(Err(format!(
                "{name}: it isn’t on a code host Althar is connected to, so its pull requests can’t be listed. The person connects its host in Settings."
            )));
            continue;
        };
        let goes_up = matches!(
            binding.change_target.as_deref(),
            Some("upstream" | "upstream_branch")
        );
        let fork = match binding.path.as_deref().filter(|_| goes_up) {
            Some(path) => {
                let remotes = git.named_remotes(path, Which::Fetch).await;
                remotes.ok().and_then(|all| git.forks().fork_of(&all))
            }
            None => None,
        };
        let above = fork.map(|fork| fork.upstream.path);
        places.extend(above.into_iter().chain([found.path]).map(|path| {
            Ok(Place {
                host: found.host.clone(),
                connection_id: found.connection_id.clone(),
                path,
                name: name.clone(),
            })
        }));
    }
    Ok(Places {
        bindings: bindings.len(),
        places,
    })
}
