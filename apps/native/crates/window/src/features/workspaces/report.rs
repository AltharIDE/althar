//! What this window tells the app of its workspace's projects (the renderer's `WorkspaceReport.tsx`), so Manage
//! workspaces in every window draws each workspace by what's on it. This computer's own window says where each
//! project's code is on its code host too, so a window on another computer's workspace can clone it there.

use std::collections::BTreeMap;

use althar_client::elsewhere::model::WorkspaceProjectRemote;
use althar_client::reads::cache::{Reads, Watch};
use althar_client::reads::keys;
use althar_contract::{ProjectRepository, ProjectSummary};

/// Where the code of each project of this computer's is, read while the window has them, and told of as one is read or
/// moves: whoever is told of the projects is told again then, whether or not anything of the window is drawn.
#[derive(Default)]
pub struct Places {
    read: BTreeMap<String, Watch<Vec<ProjectRepository>>>,
}

impl Places {
    /// Reads those of `projects`, and of no other.
    pub fn follow(
        &mut self,
        projects: &[ProjectSummary],
        reads: &Reads,
        told: impl Fn() + Clone + 'static,
    ) {
        (self.read).retain(|id, _| projects.iter().any(|project| project.id == *id));
        for project in projects {
            (self.read.entry(project.id.clone())).or_insert_with(|| {
                reads.watch(&keys::repositories(&project.id), true, told.clone())
            });
        }
    }

    /// Where a project's code is, as last read.
    pub fn of(&self, project_id: &str) -> Vec<WorkspaceProjectRemote> {
        (self.read.get(project_id).and_then(Watch::data))
            .map(|repositories| remotes_of(&repositories))
            .unwrap_or_default()
    }
}

/// Where a project's code is on its code hosts, from its repositories as read: each reached over HTTPS, by its page.
pub fn remotes_of(repositories: &[ProjectRepository]) -> Vec<WorkspaceProjectRemote> {
    repositories
        .iter()
        .filter_map(|one| {
            let host = one.host.as_ref()?;
            let url = host
                .url
                .as_ref()
                .filter(|url| url.starts_with("https://"))?;
            Some(WorkspaceProjectRemote {
                url: url.clone(),
                product: host
                    .product
                    .as_ref()
                    .and_then(|product| serde_json::to_value(product).ok())
                    .and_then(|product| product.as_str().map(str::to_owned)),
                host: hostname_of(url).to_owned(),
                path: host.path.clone(),
            })
        })
        .collect()
}

/// The host a page's address names (`hostnameOf`): past its scheme, before its port or path.
fn hostname_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    host.split(':').next().unwrap_or(host)
}
