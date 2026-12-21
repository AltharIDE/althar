//! What this window tells the app of its workspace's projects (the renderer's `WorkspaceReport.tsx`), so Manage
//! workspaces in every window draws each workspace by what's on it. This computer's own window says where each
//! project's code is on its code host too, so a window on another computer's workspace can clone it there.

use althar_client::elsewhere::model::WorkspaceProjectRemote;
use althar_contract::ProjectRepository;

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
