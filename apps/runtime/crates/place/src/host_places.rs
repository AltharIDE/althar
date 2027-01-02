//! Where a repository's remote is, as Althar reads it without asking the host (`placeOf`,
//! packages/runtime/src/connections/connections.ts): the code host known there, by its hosted service or an instance the
//! person connected, the repository's page, and the connection to it.

use althar_connectors::model::{Product, plain_page};
use althar_connectors::products::{
    KnownHosts, ProductInfo, hosted_of, info_of, parse_remote, product_info,
};
use althar_git::Git;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;
use url::Url;

/// A connection, as far as where a remote is goes by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Connected {
    pub product: String,
    pub web_url: String,
    pub api_url: String,
    pub login: String,
    /// Signed in: one that isn't needs signing in again.
    pub ready: bool,
}

impl Connected {
    fn info(&self) -> Option<&'static ProductInfo> {
        product_info(&self.product)
    }

    /// The hosts its links and remotes name it by.
    fn hosts(&self) -> impl Iterator<Item = String> {
        let api = (self.product == Product::JiraCloud.as_str()).then(|| host_name(&self.api_url));
        std::iter::once(host_name(&self.web_url))
            .chain(api)
            .filter(|host| !host.is_empty())
    }
}

/// The connections on this device, in the order they were made.
pub fn connections(connection: &Connection, device_id: &str) -> Result<Vec<Connected>, ReadError> {
    rows(
        connection,
        "SELECT product, web_url, api_url, account_login, state FROM connections
        WHERE device_id = ?1 AND state <> 'removed' ORDER BY created_at",
        [device_id],
        |row| {
            let state: String = row.get(4)?;
            Ok(Connected {
                product: row.get(0)?,
                web_url: row.get(1)?,
                api_url: row.get(2)?,
                login: row.get(3)?,
                ready: state == "ready",
            })
        },
    )
}

/// A code host Althar knows at a remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub product: Product,
    pub name: &'static str,
    /// Whether it is the hosted service, not a company's own.
    pub hosted: bool,
}

/// Where a remote is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePlace {
    /// The host's name: github.com.
    pub host: String,
    /// The repository's path there: under the instance's own path, where a code host is known.
    pub path: Vec<String>,
    pub code: Option<Code>,
    /// The repository's page there; none where no code host is known.
    pub url: Option<String>,
    /// The connection to it there: one signed in, else one that needs signing in again.
    pub connection: Option<Connected>,
}

fn host_name(url: &str) -> String {
    let url = Url::parse(url).ok();
    url.and_then(|url| url.host_str().map(str::to_lowercase))
        .unwrap_or_default()
}

/// A repository's path on its code host, and its page there. A remote repeats an instance's own path (a server at
/// example.org/git), which the path is read under; from there its page is as the host's adapter lays it out.
fn page_of(info: &ProductInfo, web: &str, path: &[String]) -> (Vec<String>, String) {
    let base = web.trim_end_matches('/');
    let url = Url::parse(base).ok();
    let under: Vec<&str> = url
        .as_ref()
        .and_then(Url::path_segments)
        .map(|parts| parts.filter(|part| !part.is_empty()).collect())
        .unwrap_or_default();
    let is_under = under.iter().enumerate().all(|(at, part)| {
        let own = path.get(at).map(|own| own.to_lowercase());
        own == Some(part.to_lowercase())
    });
    let own = if is_under { &path[under.len()..] } else { path };
    let page = info
        .hosting
        .map_or(plain_page as fn(&str, &[String]) -> _, |its| its.page);
    let page = page(base, own);
    (page.path, page.url)
}

/// The hosted services' hosts where the harness stands others in for them: what its connectors say they are, as what there
/// is to connect to is read from those in the TypeScript.
#[cfg(feature = "testing")]
pub static STOOD_IN: std::sync::OnceLock<KnownHosts> = std::sync::OnceLock::new();

/// The hosted services' hosts.
fn hosted() -> KnownHosts {
    #[cfg(feature = "testing")]
    if let Some(hosts) = STOOD_IN.get() {
        return hosts.clone();
    }
    hosted_of(althar_connectors::products::available())
}

/// Where a remote is, given the connections here; none for one with no host.
pub async fn place_of(git: &Git, here: &[Connected], remote: &str) -> Option<RemotePlace> {
    let hosted = hosted();
    let own: Vec<String> = here.iter().flat_map(Connected::hosts).collect();
    let knows = |host: &str| hosted.contains_key(host) || own.iter().any(|one| one == host);
    let named = parse_remote(&git.reached_remote(remote, knows).await)?;
    let mut there = here.iter().filter(|one| {
        host_name(&one.web_url) == named.host && one.info().is_some_and(|info| info.host)
    });
    let connection = there
        .clone()
        .find(|one| one.ready)
        .or_else(|| there.next())
        .cloned();
    let info = match &connection {
        Some(one) => one.info(),
        None => hosted.get(&named.host).map(|product| info_of(*product)),
    };
    let Some(info) = info.filter(|info| info.host) else {
        return Some(RemotePlace {
            host: named.host,
            path: named.path,
            code: None,
            url: None,
            connection,
        });
    };
    let its = info
        .hosted
        .filter(|its| host_name(its.web_url) == named.host);
    let web = match (&connection, &its) {
        (Some(one), _) => one.web_url.clone(),
        (None, Some(its)) => its.web_url.to_owned(),
        (None, None) => format!("https://{}", named.host),
    };
    let (path, url) = page_of(info, &web, &named.path);
    Some(RemotePlace {
        code: Some(Code {
            product: info.product,
            name: info.name,
            hosted: its.is_some(),
        }),
        host: named.host,
        path,
        url: Some(url),
        connection,
    })
}

/// The code host a repository's remotes are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub product: Product,
    pub name: &'static str,
    pub web_url: String,
    /// Whether Althar is connected to it, signed in.
    pub connected: bool,
}

/// The host a repository's remotes are on (`hostOfRemotes`, packages/runtime/src/workflow/changes/changes.ts), one that is
/// connected first; none where they name none Althar knows.
pub async fn host_of(git: &Git, here: &[Connected], remotes: &[String]) -> Option<Host> {
    let mut known = None;
    for remote in remotes {
        let Some(place) = place_of(git, here, remote).await else {
            continue;
        };
        let Some(code) = place.code else {
            continue;
        };
        let connection = place.connection.filter(|connection| connection.ready);
        let connected = connection.is_some();
        let host = Host {
            product: code.product,
            name: code.name,
            web_url: connection
                .map_or_else(|| format!("https://{}", place.host), |one| one.web_url),
            connected,
        };
        if connected {
            return Some(host);
        }
        known.get_or_insert(host);
    }
    known
}

/// Whether a connection that is signed in reaches a remote's host, which the host would be asked through.
pub async fn is_reached(git: &Git, here: &[Connected], remote: &str) -> bool {
    let place = place_of(git, here, remote).await;
    let connection = place.and_then(|place| place.connection);
    connection.is_some_and(|connection| connection.ready)
}
