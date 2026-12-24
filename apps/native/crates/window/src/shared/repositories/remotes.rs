//! Where a repository's code is hosted, read from its remote without asking anyone (the renderer's
//! `shared/repositories/remotes.ts`): the host's name and the repository's path there, and whether Althar is connected to
//! that host, as whom. A host is known because the person connected an instance on it, or because it is a hosted
//! service's own (github.com, gitlab.com, bitbucket.org).

use althar_contract::{
    ConnectionList, ConnectionSummaryState, HeardConnectionSummary, HeardProductOption, Product,
};
use althar_words::words;

use crate::shared::words::product_name;

/// A remote, read: its host's name and the repository's path there, as `owner/repo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRef {
    pub host: String,
    pub path: String,
}

/// An address read as a URL is: its scheme, its host (lower case, no port), its port where it has one and its path.
pub(crate) struct Url {
    pub scheme: String,
    pub host: String,
    pub port: Option<String>,
    pub path: String,
}

impl Url {
    /// Where it is on the web: its scheme, host and port, the port left out where it is the scheme's own.
    pub fn origin(&self) -> String {
        let own = match self.scheme.as_str() {
            "https" => Some("443"),
            "http" => Some("80"),
            _ => None,
        };
        match self.port.as_deref().filter(|port| Some(*port) != own) {
            Some(port) => format!("{}://{}:{}", self.scheme, self.host, port),
            None => format!("{}://{}", self.scheme, self.host),
        }
    }
}

/// Reads an address of the `scheme://host/path` form (`new URL`, for the addresses a remote or a connection has); none for
/// anything else.
pub(crate) fn parse_url(text: &str) -> Option<Url> {
    let (scheme, rest) = text.split_once("://")?;
    if scheme.is_empty()
        || !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || host.starts_with('[') => {
            (host, Some(port.to_owned()).filter(|port| !port.is_empty()))
        }
        _ => (host_port, None),
    };
    let path = after.split(['?', '#']).next().unwrap_or("");
    let special = matches!(
        scheme.to_lowercase().as_str(),
        "http" | "https" | "ssh" | "git" | "ftp" | "ws" | "wss"
    );
    Some(Url {
        scheme: scheme.to_lowercase(),
        host: host.to_lowercase(),
        port,
        path: if path.is_empty() && special {
            "/".to_owned()
        } else {
            path.to_owned()
        },
    })
}

/// What `decodeURIComponent` makes of a path; none where an escape doesn't read.
fn decode(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = path.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Reads a git remote: `git@host:owner/repo.git`, `ssh://git@host:22/owner/repo`, `https://host/owner/repo.git`, and
/// GitLab's nested groups. None for a local path or anything else without a host.
pub fn remote_of(remote: &str) -> Option<RemoteRef> {
    let text = remote.trim();
    let (host, path) = if !text.contains("://") {
        // scp-like: [user@]host:path
        let rest = match text.split_once('@') {
            Some((user, rest)) if !user.is_empty() && !user.contains(char::is_whitespace) => rest,
            _ => text,
        };
        let (host, path) = rest.split_once(':')?;
        if host.is_empty()
            || host.contains(['/', '@'])
            || host.contains(char::is_whitespace)
            || path.is_empty()
        {
            return None;
        }
        (host.to_owned(), path.to_owned())
    } else {
        let url = parse_url(text)?;
        if !["https", "http", "ssh", "git"].contains(&url.scheme.as_str()) || url.host.is_empty() {
            return None;
        }
        let path = decode(&url.path).unwrap_or(url.path);
        (url.host, path)
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    (segments.len() >= 2).then(|| RemoteRef {
        host: host.to_lowercase(),
        path: segments.join("/"),
    })
}

/// The hosted services' own hosts, for when the connections aren't read.
fn hosted(host: &str) -> Option<Product> {
    Some(match host {
        "github.com" => Product::Github,
        "gitlab.com" => Product::Gitlab,
        "bitbucket.org" => Product::BitbucketCloud,
        _ => return None,
    })
}

/// A host's name, from an address, lower case, as a remote names it; empty where it has none.
pub fn hostname_of(url: &str) -> String {
    parse_url(url).map(|url| url.host).unwrap_or_default()
}

/// Where a remote's code is: the product, its name, and the account Althar is connected as there, or none where it isn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHostOf {
    pub product: Option<Product>,
    pub name: String,
    pub account: Option<String>,
}

/// The code host a remote is on: one Althar is connected to, with whom; a hosted service it knows, not connected; or the
/// host's own name, where it knows none.
pub fn code_host_of(remote: &RemoteRef, list: Option<&ConnectionList>) -> CodeHostOf {
    let products: Vec<_> = list
        .into_iter()
        .flat_map(|list| &list.products)
        .filter_map(|option| match option {
            HeardProductOption::ProductOption(option) => Some(option),
            _ => None,
        })
        .collect();
    let hosts: Vec<Product> = products
        .iter()
        .filter(|product| product.host)
        .map(|product| product.product)
        .collect();
    let connected = list
        .into_iter()
        .flat_map(|list| &list.connections)
        .filter_map(|connection| match connection {
            HeardConnectionSummary::ConnectionSummary(connection) => Some(connection),
            _ => None,
        })
        .find(|connection| {
            hosts.contains(&connection.product)
                && connection.state == ConnectionSummaryState::Ready
                && hostname_of(&connection.web_url) == remote.host
        });
    if let Some(connected) = connected {
        return CodeHostOf {
            product: Some(connected.product),
            name: connected.name.clone(),
            account: Some(connected.account.login.clone()),
        };
    }
    let known = products
        .iter()
        .find(|product| {
            product.host
                && product
                    .hosted_url
                    .as_ref()
                    .is_some_and(|url| hostname_of(url) == remote.host)
        })
        .map(|product| product.product)
        .or_else(|| hosted(&remote.host));
    match known {
        None => CodeHostOf {
            product: None,
            name: remote.host.clone(),
            account: None,
        },
        Some(product) => CodeHostOf {
            name: product_name(product).to_owned(),
            product: Some(product),
            account: None,
        },
    }
}

/// What a code host calls a change its tasks open: GitLab's merge requests, everyone else's pull requests.
pub fn changes_on(product: Option<&Product>) -> &'static str {
    let remotes = &words().app.shared.remotes;
    if product == Some(&Product::Gitlab) {
        remotes.merge_requests
    } else {
        remotes.pull_requests
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(remote: &str) -> Option<(String, String)> {
        remote_of(remote).map(|one| (one.host, one.path))
    }

    #[test]
    fn reads_the_forms_a_remote_is_written_in() {
        let github = Some(("github.com".to_owned(), "acme/site".to_owned()));
        assert_eq!(read("git@github.com:acme/site.git"), github);
        assert_eq!(read("ssh://git@github.com:22/acme/site"), github);
        assert_eq!(read("https://GitHub.com/acme/site.git"), github);
        assert_eq!(read("https://github.com/acme/site/"), github);
        assert_eq!(
            read("https://gitlab.com/a/b/c.git"),
            Some(("gitlab.com".to_owned(), "a/b/c".to_owned()))
        );
    }

    #[test]
    fn leaves_out_what_has_no_host_or_no_repository() {
        assert_eq!(read("/Users/me/code/site"), None);
        assert_eq!(read("https://github.com/acme"), None);
        assert_eq!(read("file:///Users/me/site"), None);
        assert_eq!(read("not a remote"), None);
    }

    #[test]
    fn a_hosts_name_is_lower_case_or_empty() {
        assert_eq!(hostname_of("https://Git.Acme.com:8443/x"), "git.acme.com");
        assert_eq!(hostname_of("nothing"), "");
    }

    #[test]
    fn names_the_hosted_services_where_the_connections_arent_read() {
        let remote = RemoteRef {
            host: "gitlab.com".into(),
            path: "a/b".into(),
        };
        let host = code_host_of(&remote, None);
        assert_eq!(
            (host.product, host.name.as_str(), host.account),
            (Some(Product::Gitlab), "GitLab", None)
        );
        let other = code_host_of(
            &RemoteRef {
                host: "git.acme.com".into(),
                path: "a/b".into(),
            },
            None,
        );
        assert_eq!((other.product, other.name.as_str()), (None, "git.acme.com"));
        assert_eq!(
            changes_on(Some(&Product::Gitlab)),
            words().app.shared.remotes.merge_requests
        );
        assert_eq!(changes_on(None), words().app.shared.remotes.pull_requests);
    }
}
