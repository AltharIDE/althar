//! A project's repositories as the kit's map draws them (the renderer's `Repositories.tsx`: `entryOf`, `hostsOf`,
//! `reachOf`), and what connecting one of their hosts opens.

use althar_contract::{
    ChangeTarget, ConnectionList, ConnectionSummaryState, ProjectRepository, RepositoryHost,
};
use althar_kit::foundations::{ChangeTarget as KitTarget, HostReach};
use althar_kit_setup::repository_map::{MapFork, MapHost, MapRemote, MapRepository};

use crate::features::connections::dialog_view::{Opening, opening_for};
use crate::shared::words::{product_brand, short_folder};
use crate::views::brands::service_mark;

/// A host by what its repositories share: the code host and its instance, or, for one Althar doesn't know, its address.
pub fn host_id(host: &RepositoryHost) -> String {
    format!(
        "{}:{}",
        host.product.map_or("elsewhere", |product| product.as_str()),
        host.instance.as_ref().unwrap_or(&host.name)
    )
}

/// Whether Althar reaches the host, as the person's sign-in there stands.
pub fn reach_of(host: &RepositoryHost) -> HostReach {
    match (&host.product, &host.account) {
        (None, _) => HostReach::Unknown,
        (_, None) => HostReach::NotConnected,
        (_, Some(account)) if account.state == ConnectionSummaryState::Ready => {
            HostReach::Connected
        }
        _ => HostReach::SignInAgain,
    }
}

/// Where it is here, by its folder in the repository where it is one.
pub fn place_in(repository: &ProjectRepository) -> Option<String> {
    let path = repository.path.as_ref()?;
    Some(short_folder(&match &repository.folder {
        None => path.clone(),
        Some(folder) => format!("{path}/{folder}"),
    }))
}

/// A repository as the kit's map draws it: where it is here, and where its work goes.
pub fn entry_of(repository: &ProjectRepository) -> MapRepository {
    MapRepository {
        id: repository.id.clone().into(),
        name: repository.name.clone().into(),
        place: place_in(repository).map(Into::into),
        remote: repository.host.as_ref().map(|host| MapRemote {
            host: host_id(host).into(),
            path: host.path.clone().into(),
        }),
        fork: repository
            .fork
            .as_ref()
            .filter(|_| repository.host.is_some())
            .map(|fork| MapFork {
                upstream: fork.upstream.clone().into(),
                target: match fork.target {
                    ChangeTarget::Upstream => KitTarget::Upstream,
                    ChangeTarget::Fork => KitTarget::Fork,
                    ChangeTarget::UpstreamBranch => KitTarget::UpstreamBranch,
                },
                can_push: fork.can_push,
            }),
    }
}

/// The hosts the repositories' work goes to, each once, in the order their repositories come.
pub fn hosts_of(repositories: &[ProjectRepository]) -> Vec<MapHost> {
    let mut hosts: Vec<MapHost> = Vec::new();
    for host in repositories.iter().filter_map(|one| one.host.as_ref()) {
        let id = host_id(host);
        if hosts.iter().any(|one| one.id.as_ref() == id) {
            continue;
        }
        hosts.push(MapHost {
            id: id.into(),
            name: host.name.clone().into(),
            brand: host.product.map(|one| service_mark(product_brand(one))),
            instance: host.instance.clone().map(Into::into),
            reach: reach_of(host),
            account: host
                .account
                .as_ref()
                .map(|account| account.login.clone().into()),
        });
    }
    hosts
}

/// What connecting a host opens: its own walk in, or its sign-in again, where Althar knows it; else every connection.
pub fn opening_of_host(list: Option<&ConnectionList>, host: Option<&RepositoryHost>) -> Opening {
    match host.and_then(|host| Some((host.product?, host.instance.as_deref()))) {
        Some((product, instance)) => opening_for(list, product, instance),
        None => Opening::All,
    }
}
