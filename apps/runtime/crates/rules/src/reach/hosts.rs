//! The hosts a repository's remote and a tracker's connection reach.

use althar_domain::ConnectionProduct;
use url::Url;

use crate::js::{self, pattern::patterns};

patterns! {
    /// A remote as scp writes it, `[user@]host:path`: its host and its path.
    SCP = new(r"^(?:[^@\s]+@)?([^:/\s]+):(.+)$");
    /// The same, for what doesn't read as a remote: a host of several labels, whatever follows it.
    SCP_HOST = new(r"^(?:[^@/\s]+@)?([^:/\s]+\.[^:/\s]+):");
    ADDRESS = any_case(r"^[a-z+]+:\/\/");
}

/// The host of an address, in lower case; none where it doesn't read as one. Empty for one that names none (`file:`).
fn host_name_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    Some(url.host_str().unwrap_or("").to_lowercase())
}

/// `decodeURIComponent`: none where an escape doesn't read.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let mut digit = || char::from(rest.next()?).to_digit(16);
        let (high, low) = (digit()?, digit()?);
        bytes.push(u8::try_from(high * 16 + low).ok()?);
    }
    String::from_utf8(bytes).ok()
}

/// The host a git remote is on, where the remote names a repository there too (`parseRemote`, of @althar/connectors):
/// `git@host:owner/repo.git`, `https://host/owner/repo`, `ssh://git@host/group/sub/repo`.
fn repository_host_of(remote: &str) -> Option<String> {
    let text = js::trim(remote);
    let (host, path) = if text.contains("://") {
        let url = Url::parse(text).ok()?;
        let host = url.host_str().filter(|host| !host.is_empty())?;
        if !["https", "http", "ssh", "git"].contains(&url.scheme()) {
            return None;
        }
        // A path whose escapes don't read is kept as it was written.
        let path = decoded(url.path()).unwrap_or_else(|| url.path().to_owned());
        (host.to_owned(), path)
    } else {
        let [_, host, path] = SCP.exec::<3>(text)?;
        (host?.to_owned(), path?.to_owned())
    };
    let bare = path.strip_suffix('/').filter(|bare| bare.ends_with(".git"));
    let path = bare.unwrap_or(&path);
    let path = path.strip_suffix(".git").unwrap_or(path);
    let named = path.split('/').filter(|segment| !segment.is_empty());
    (named.count() >= 2).then(|| host.to_lowercase())
}

/// The host a remote names, by address (`https://host/…`, `ssh://git@host/…`) or as scp writes it (`git@host:…`).
fn remote_host_of(remote: &str) -> Option<String> {
    repository_host_of(remote).or_else(|| {
        if ADDRESS.test(remote) {
            return host_name_of(remote);
        }
        let [_, host] = SCP_HOST.exec::<2>(remote)?;
        Some(host?.to_lowercase())
    })
}

/// The hosts a repository's remote reaches: its code host's, their APIs and where they serve archives, files and releases
/// from among them, or the one it names. None for a remote that names no host.
pub fn hosts_of_remote(remote: &str) -> Vec<String> {
    let Some(host) = remote_host_of(remote).filter(|host| !host.is_empty()) else {
        return Vec::new();
    };
    let own: &[&str] = match host.as_str() {
        "github.com" => &[
            "github.com",
            "api.github.com",
            "codeload.github.com",
            "raw.githubusercontent.com",
            "objects.githubusercontent.com",
            "release-assets.githubusercontent.com",
        ],
        "bitbucket.org" => &["bitbucket.org", "api.bitbucket.org"],
        _ => return vec![host],
    };
    own.iter().map(|&host| host.to_owned()).collect()
}

/// The hosts a connection to a tracker reaches, where it is one and not a code host, whose hosts its repositories' remotes
/// give: its address's, its API's, and where it keeps what is attached to issues.
pub fn hosts_of_tracker(product: ConnectionProduct, web_url: &str, api_url: &str) -> Vec<String> {
    let attached = match product {
        ConnectionProduct::Github
        | ConnectionProduct::Gitlab
        | ConnectionProduct::BitbucketCloud
        | ConnectionProduct::BitbucketDc => return Vec::new(),
        ConnectionProduct::Linear => Some("uploads.linear.app".to_owned()),
        ConnectionProduct::JiraCloud
        | ConnectionProduct::JiraDc
        | ConnectionProduct::Trello
        | ConnectionProduct::Clickup => None,
    };
    let named = [host_name_of(web_url), host_name_of(api_url), attached];
    js::once(named.into_iter().flatten())
}
