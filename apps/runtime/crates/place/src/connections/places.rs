//! Where the projects' code is, by project and instance: on a hosted service, a server already connected, or one connecting
//! found.

use std::cmp::Reverse;
use std::path::PathBuf;

use althar_connectors::model::{Product, RepositoryPage, Service, plain_page};
use althar_connectors::products::{RemoteRef, identify, parse_remote, product_info};
use althar_git::forks::Remote;
use althar_git::remotes::Which;
use althar_rt_store::ReadError;
use futures_util::StreamExt;
use futures_util::stream;
use url::Url;

use super::{ConnectionError, Connections, held, hostname_of};

/// How many repositories, or hosts, are asked at once.
const AT_ONCE: usize = 4;

/// Where a project's code is on an instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The product.
    pub product: Product,
    /// The instance.
    pub web_url: String,
    /// The project, by its name.
    pub project: String,
    /// The remote that names it, where git was asked: origin.
    pub remote: Option<String>,
    /// The repositories' paths there: northwind/meridian-api.
    pub repositories: Vec<String>,
}

/// A place, with where it is on this device and what a task's work is pushed to there.
#[derive(Clone, Debug)]
pub(super) struct Stands {
    pub place: Place,
    pub paths: Vec<PathBuf>,
    pub pushes: Vec<Vec<String>>,
}

/// An instance of a product.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct At {
    pub product: Product,
    pub web_url: String,
}

/// What answered on the servers asked, by service and host, in the order they did; none where nothing Althar connects to did.
pub(super) type Servers = Vec<((Service, String), Option<At>)>;

/// A repository of a project, with its stored remotes, and where it is on this device.
#[derive(Clone, Debug)]
pub(super) struct Binding {
    pub project: String,
    remotes: String,
    pub path: Option<PathBuf>,
    change_target: Option<String>,
}

/// One read: its remotes, each with its host as Althar knows it, and those its work is pushed to.
struct ReadBinding {
    of: Binding,
    remotes: Vec<(Option<String>, String)>,
    pushes: Vec<String>,
}

/// An instance's own path on its host: `gitlab` for a server at tools.example.org/gitlab.
fn base_path_of(web_url: &str) -> Vec<String> {
    let url = Url::parse(web_url).ok();
    let path = url.as_ref().map_or("", |url| url.path());
    let segments = path.split('/').filter(|segment| !segment.is_empty());
    segments.map(str::to_owned).collect()
}

/// Whether a path is under an instance's own, whatever its case.
fn under(base: &[String], path: &[String]) -> bool {
    let same =
        |(segment, there): (&String, &String)| segment.to_lowercase() == there.to_lowercase();
    base.len() <= path.len() && base.iter().zip(path).all(same)
}

/// The instance a remote is on, of those known on its host: the one whose own path the remote's starts with, the longest;
/// else the one at the host's root, as an SSH remote, which doesn't say the path, is read; else the only one there. None
/// where that leaves several.
fn instance_at<'a>(known: &'a [At], remote: &RemoteRef) -> Option<&'a At> {
    let here = known
        .iter()
        .filter(|at| hostname_of(&at.web_url) == remote.host);
    let here: Vec<(&At, Vec<String>)> = here.map(|at| (at, base_path_of(&at.web_url))).collect();
    let within = here
        .iter()
        .filter(|(_, base)| !base.is_empty() && under(base, &remote.path))
        .min_by_key(|(_, base)| Reverse(base.len()));
    let found = within
        .or_else(|| here.iter().find(|(_, base)| base.is_empty()))
        .or_else(|| here.first().filter(|_| here.len() == 1));
    found.map(|(at, _)| *at)
}

/// A repository's path on its code host, and its page there. A remote repeats an instance's own path (a server at
/// example.org/git), which the path is read under; from there its page is as the host's adapter lays it out: Bitbucket Data
/// Center's is a project's repository, whatever its remote says (`scm/prj/api` over HTTPS), or a person's own.
pub fn page_of(product: Product, web: &str, path: &[String]) -> RepositoryPage {
    let base = web.trim_end_matches('/');
    let own = base_path_of(base);
    let path = match under(&own, path) {
        true => &path[own.len()..],
        false => path,
    };
    let hosting = product_info(product.as_str()).and_then(|info| info.hosting);
    hosting.map_or(
        plain_page as fn(&str, &[String]) -> RepositoryPage,
        |hosting| hosting.page,
    )(base, path)
}

/// Adds what isn't there yet.
fn add<T: PartialEq>(to: &mut Vec<T>, one: T) {
    if !to.contains(&one) {
        to.push(one);
    }
}

/// Each once, where it was first.
pub(super) fn each_once<T: PartialEq>(all: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut kept = Vec::new();
    for one in all {
        add(&mut kept, one);
    }
    kept
}

impl Connections {
    /// Each repository of every project.
    pub(super) async fn bindings(&self) -> Result<Vec<Binding>, ReadError> {
        let device_id = self.0.parts.instance.device_id.clone();
        self.read(move |connection| {
            let mut statement = connection.prepare_cached(
                "SELECT p.name AS project, b.remote_fingerprints AS remotes, l.path, b.change_target
          FROM repository_bindings b JOIN projects p ON p.id = b.project_id
          LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
          WHERE b.detached_at IS NULL AND p.archived_at IS NULL
          ORDER BY p.created_at, b.created_at, b.rowid",
            )?;
            let rows = statement.query_map([device_id], |row| {
                Ok(Binding {
                    project: row.get(0)?,
                    remotes: row.get(1)?,
                    path: row.get::<_, Option<String>>(2)?.map(PathBuf::from),
                    change_target: row.get(3)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    /// Which of a service's servers a host is, asked once a launch.
    async fn server_at(&self, service: Service, host: String) -> Option<At> {
        let key = (service, host);
        let asked = |one: &((Service, String), Option<At>)| one.0 == key;
        if let Some((_, known)) = held(&self.0.servers).iter().find(|one| asked(one)) {
            return known.clone();
        }
        let connectors = self.connectors();
        let typed = format!("https://{}", key.1);
        let found = identify(connectors.fetch.as_ref(), service, &typed).await;
        let product = found
            .product
            .filter(|product| connectors.of(*product).is_some());
        let known = product.map(|product| At {
            product,
            web_url: found.web_url,
        });
        let mut servers = held(&self.0.servers);
        servers.retain(|one| !asked(one));
        servers.push((key.clone(), known.clone()));
        known
    }

    /// The servers that answered as one Althar connects to.
    pub(super) fn servers_found(&self) -> Vec<At> {
        let servers = held(&self.0.servers);
        servers
            .iter()
            .filter_map(|(_, found)| found.clone())
            .collect()
    }

    async fn read_binding(&self, of: Binding, named: bool, known: &[At]) -> ReadBinding {
        let git = &self.0.parts.git;
        let stored = || {
            let stored: Vec<String> = serde_json::from_str(&of.remotes).unwrap_or_default();
            stored.into_iter().map(|url| (None, url)).collect()
        };
        let there = match of.path.as_deref().filter(|_| named) {
            Some(path) => git.named_remotes(path, Which::Fetch).await.ok(),
            None => None,
        };
        let remotes: Vec<(Option<String>, String)> = match there {
            Some(remotes) => {
                let remotes = remotes.into_iter();
                remotes.map(|one| (Some(one.name), one.url)).collect()
            }
            None => stored(),
        };
        // Each with its host as Althar knows it: an SSH alias of a known host is that host.
        let knows = |host: &str| known.iter().any(|at| hostname_of(&at.web_url) == host);
        let mut reached = Vec::new();
        for (name, url) in &remotes {
            reached.push((name.clone(), git.reached_remote(url, knows).await));
        }
        // Where its work is pushed: origin (a fork's own), else its first remote; and where the project sends branches to the
        // repository it was forked from, that one too, as publishing does.
        let by_name = |name: &str| {
            let mut reached = reached.iter();
            reached.find(|(known, _)| known.as_deref() == Some(name))
        };
        let origin = by_name("origin").or_else(|| reached.first());
        let upstream = match of.change_target.as_deref() {
            Some("upstream_branch") => {
                let named = remotes.iter().filter_map(|(name, url)| {
                    Some(Remote {
                        name: name.clone()?,
                        url: url.clone(),
                    })
                });
                let fork = git.forks().fork_of(&named.collect::<Vec<_>>());
                fork.and_then(|fork| fork.upstream.remote)
            }
            _ => None,
        };
        let upstream = upstream.and_then(|name| by_name(&name));
        let pushes = [origin, upstream].into_iter().flatten();
        let pushes = pushes.map(|(_, url)| url.clone()).collect();
        ReadBinding {
            remotes: reached,
            pushes,
            of,
        }
    }

    /// Where the projects' code is. With `named`, each remote is read from the repository here, for its name; with a
    /// service, only its places, and each other host the remotes name is asked whether it is one of that service's servers. A
    /// remote is a code host's, whatever tracker shares its server; connecting a tracker, its server may be where the code
    /// is.
    pub(super) async fn places_of(
        &self,
        named: bool,
        service: Option<Service>,
    ) -> Result<Vec<Stands>, ReadError> {
        let connectors = self.connectors();
        let service_of = |product: Product| connectors.of(product).map(|one| one.info.service);
        let is_host = |product: Product| connectors.of(product).is_some_and(|one| one.info.host);
        let tracking =
            service.filter(|service| !connectors.of_service(*service).any(|one| one.info.host));
        let fits = |product: Product| match tracking {
            Some(_) => service_of(product) == service,
            None => is_host(product),
        };
        let mut known: Vec<At> = Vec::new();
        for one in &connectors.products {
            known.extend(one.info.hosted.map(|hosted| At {
                product: one.info.product,
                web_url: hosted.web_url.to_owned(),
            }));
        }
        for row in self.rows().await? {
            known.extend(row.known().map(|product| At {
                product,
                web_url: row.web_url.clone(),
            }));
        }
        known.extend(self.servers_found());
        let bindings = self.bindings().await?;
        let read = bindings.into_iter();
        let read = read.map(|binding| self.read_binding(binding, named, &known));
        let read: Vec<ReadBinding> = stream::iter(read).buffered(AT_ONCE).collect().await;
        // The hosts no product is known on, asked what they are, a few at a time.
        if let Some(service) = service {
            let mut unknown = Vec::new();
            for (_, url) in read.iter().flat_map(|binding| &binding.remotes) {
                let Some(remote) = parse_remote(url) else {
                    continue;
                };
                let coded =
                    |at: &At| is_host(at.product) && hostname_of(&at.web_url) == remote.host;
                if !known.iter().any(coded) && remote.host.contains('.') {
                    add(&mut unknown, remote.host);
                }
            }
            let asked = unknown.into_iter();
            let asked = asked.map(|host| self.server_at(service, host));
            let found: Vec<Option<At>> = stream::iter(asked).buffered(AT_ONCE).collect().await;
            known.extend(found.into_iter().flatten());
        }
        let candidates = each_once(known.into_iter().filter(|at| fits(at.product)));
        let mut places: Vec<Stands> = Vec::new();
        for binding in &read {
            for (name, url) in &binding.remotes {
                let Some(remote) = parse_remote(url) else {
                    continue;
                };
                let Some(at) = instance_at(&candidates, &remote) else {
                    continue;
                };
                if service.is_some() && service_of(at.product) != service {
                    continue;
                }
                let its = |one: &Stands| {
                    let place = &one.place;
                    place.project == binding.of.project
                        && place.product == at.product
                        && place.web_url == at.web_url
                };
                let index = places.iter().position(its).unwrap_or_else(|| {
                    places.push(Stands {
                        place: Place {
                            product: at.product,
                            web_url: at.web_url.clone(),
                            project: binding.of.project.clone(),
                            remote: name.clone(),
                            repositories: Vec::new(),
                        },
                        paths: Vec::new(),
                        pushes: Vec::new(),
                    });
                    places.len() - 1
                });
                let entry = &mut places[index];
                // The repository's path as its code host knows it: under the instance's own path, as its page reads it.
                let page = page_of(at.product, &at.web_url, &remote.path).path;
                add(&mut entry.place.repositories, page.join("/"));
                if binding.pushes.contains(url) {
                    add(&mut entry.pushes, page);
                }
                if let Some(path) = &binding.of.path {
                    add(&mut entry.paths, path.clone());
                }
            }
        }
        Ok(places)
    }

    /// Where the projects' code is, as their stored remotes say.
    pub async fn places(&self) -> Result<Vec<Place>, ReadError> {
        let found = self.places_of(false, None).await?;
        Ok(found.into_iter().map(|entry| entry.place).collect())
    }

    /// The projects' repositories on an instance, each once.
    pub(super) async fn repositories_at(
        &self,
        product: Product,
        web_url: &str,
    ) -> Result<Vec<Vec<String>>, ConnectionError> {
        let places = self.places().await?.into_iter();
        let here = places.filter(|place| place.product == product && place.web_url == web_url);
        let paths = here.flat_map(|place| place.repositories);
        Ok(each_once(paths).iter().map(|path| segments(path)).collect())
    }
}

/// A repository's path, taken apart.
pub(super) fn segments(path: &str) -> Vec<String> {
    path.split('/').map(str::to_owned).collect()
}
