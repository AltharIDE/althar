//! Links and remotes, read without asking anyone: which host a repository's remote is on and at what path, and what a pasted
//! link points at. A host is known by name (github.com, linear.app) or because the person connected an instance on it.

use std::collections::{HashMap, HashSet};

use althar_kit::js::trim;
use serde::{Deserialize, Serialize};
use url::Url;

use super::escapes::{decode_component, encode_component};
use crate::http::host_of;
use crate::json::{Num, number_in};
use crate::model::Product;

/// A repository's place: the host's name, and the path to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteRef {
    /// The host.
    pub host: String,
    /// The path.
    pub path: Vec<String>,
}

althar_kit::js::patterns! {
    /// `[user@]host:path`, as scp writes it.
    SCP = new(r"^(?:[^@\s]+@)?([^:/\s]+):(.+)$");
    /// What a repository's address may end in.
    DOT_GIT = new(r"\.git\/?$");
    /// A remote that is a web address.
    WEB = any_case(r"^https?:\/\/");
    /// Linear's key of an issue.
    LINEAR_KEY = any_case(r"^[A-Z][A-Z0-9]*-\d+$");
    /// Jira's.
    JIRA_KEY = any_case(r"^[A-Z][A-Z0-9_]*-\d+$");
    /// Trello's short link of a card, and ClickUp's id of a task.
    SHORT = new(r"^[A-Za-z0-9]+$");
    /// A ClickUp workspace's id.
    WORKSPACE = new(r"^\d+$");
    /// A ClickUp workspace's own id of a task.
    CUSTOM = new(r"^[A-Za-z][A-Za-z0-9]*-\d+$");
    /// A link in a text, to where a space or a mark that can't be in one stands.
    LINK = new(r#"https?:\/\/[^\s<>()"'`]+"#);
    /// A GitLab of a team's own, by its name.
    GITLAB = new(r"(^|\.)gitlab\.");
    /// A Gitea or a Forgejo.
    GITEA = new(r"(^|\.)(gitea|forgejo)\.|^codeberg\.org$");
}

/// A path's segments.
fn segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|part| !part.is_empty()).collect()
}

/// Reads a git remote: `git@host:owner/repo.git`, `ssh://git@host:22/owner/repo`, `https://host/owner/repo.git`, and
/// GitLab's nested groups. None for a local path or anything else without a host.
pub fn parse_remote(remote: &str) -> Option<RemoteRef> {
    let text = trim(remote);
    let (host, path) = if text.contains("://") {
        let url = Url::parse(text).ok()?;
        let host = url.host_str().filter(|host| !host.is_empty())?;
        if !matches!(url.scheme(), "https" | "http" | "ssh" | "git") {
            return None;
        }
        // A path whose escapes don't read is kept as it was written.
        let path = decode_component(url.path()).unwrap_or_else(|| url.path().to_owned());
        (host.to_owned(), path)
    } else {
        let [_, host, path] = SCP.exec::<3>(text)?;
        (host?.to_owned(), path?.to_owned())
    };
    let path = DOT_GIT.without_first(&path);
    let path: Vec<String> = segments(&path).into_iter().map(str::to_owned).collect();
    (path.len() >= 2).then(|| RemoteRef {
        host: host.to_lowercase(),
        path,
    })
}

/// What a pasted link points at: an issue, or a change, on a product at a host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkRef {
    /// An issue.
    Issue {
        /// The product.
        product: Product,
        /// The host.
        host: String,
        /// The issue, as `Tracker::issue` takes it.
        #[serde(rename = "ref")]
        reference: String,
        /// The workspace its link names, where a sign-in reaches only one (ADR-059): Linear's, in lower case.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
    },
    /// A change.
    Change {
        /// The product.
        product: Product,
        /// The host.
        host: String,
        /// The repository.
        path: Vec<String>,
        /// The change.
        number: Num,
    },
}

/// Hosts by name: the hosted products, plus each instance the person connected.
pub type KnownHosts = HashMap<String, Product>;

/// The hosted products' own hosts.
pub fn hosted() -> KnownHosts {
    let hosts = [
        ("github.com", Product::GitHub),
        ("gitlab.com", Product::GitLab),
        ("bitbucket.org", Product::BitbucketCloud),
        ("linear.app", Product::Linear),
        ("trello.com", Product::Trello),
        ("app.clickup.com", Product::ClickUp),
    ];
    hosts
        .map(|(host, product)| (host.to_owned(), product))
        .into()
}

/// `Number(segment)`, where it is a whole number above nothing.
fn numbered(segment: Option<&&str>) -> Option<Num> {
    let number = Num(number_in(segment?)?);
    (number.is_whole() && number.0 > 0.0).then_some(number)
}

fn web(link: &str) -> Option<Url> {
    let url = Url::parse(link).ok()?;
    matches!(url.scheme(), "https" | "http").then_some(url)
}

/// Reads a link to an issue or a change on a known host; none for anything else.
pub fn parse_link(link: &str, hosts: &KnownHosts) -> Option<LinkRef> {
    let url = web(link)?;
    let host = url.host_str()?.to_lowercase();
    let atlassian = || {
        host.ends_with(".atlassian.net")
            .then_some(Product::JiraCloud)
    };
    let product = hosts.get(&host).copied().or_else(atlassian)?;
    let segments = segments(url.path());
    let issue = |reference: String, workspace: Option<String>| LinkRef::Issue {
        product,
        host: host.clone(),
        reference,
        workspace,
    };
    let change = |path: Vec<String>, number: Num| LinkRef::Change {
        product,
        host: host.clone(),
        path,
        number,
    };
    let owned = |path: &[&str]| path.iter().map(|&part| part.to_owned()).collect();
    match product {
        Product::GitHub => {
            let [owner, repo, kind, ..] = segments[..] else {
                return None;
            };
            let number = numbered(segments.get(3))?;
            match kind {
                "issues" => Some(issue(format!("{owner}/{repo}#{number}"), None)),
                "pull" => Some(change(owned(&[owner, repo]), number)),
                _ => None,
            }
        }
        // https://gitlab.com/group/sub/project/-/issues/12, or /-/merge_requests/12
        Product::GitLab => {
            let dash = segments.iter().position(|part| *part == "-")?;
            let path = segments.get(..dash).filter(|path| path.len() >= 2)?;
            let number = numbered(segments.get(dash + 2))?;
            match *segments.get(dash + 1)? {
                "issues" | "work_items" => {
                    Some(issue(format!("{}#{number}", path.join("/")), None))
                }
                "merge_requests" => Some(change(owned(path), number)),
                _ => None,
            }
        }
        // https://linear.app/<workspace>/issue/MER-231/<slug>
        Product::Linear => {
            let at = segments.iter().position(|part| *part == "issue")?;
            let key = segments.get(at + 1).filter(|key| LINEAR_KEY.test(key))?;
            let workspace = segments.first().filter(|_| at == 1);
            Some(issue(
                key.to_uppercase(),
                workspace.map(|key| key.to_lowercase()),
            ))
        }
        // /browse/PROJ-123, or a board with ?selectedIssue=PROJ-123
        Product::JiraCloud | Product::JiraDataCenter => {
            let key = match segments.iter().position(|part| *part == "browse") {
                Some(at) => (*segments.get(at + 1)?).to_owned(),
                None => {
                    let mut asked = url.query_pairs();
                    asked.find_map(|(name, key)| {
                        (name == "selectedIssue").then(|| key.into_owned())
                    })?
                }
            };
            JIRA_KEY.test(&key).then(|| issue(key.to_uppercase(), None))
        }
        // https://trello.com/c/<shortLink>/<slug>
        Product::Trello => match segments[..] {
            ["c", card, ..] if SHORT.test(card) => Some(issue(card.to_owned(), None)),
            _ => None,
        },
        // https://app.clickup.com/t/<task id>, or /t/<workspace>/<custom id> where the workspace gives custom ids
        Product::ClickUp => match segments[..] {
            ["t", workspace, task, ..] => (WORKSPACE.test(workspace) && CUSTOM.test(task))
                .then(|| issue(format!("{workspace}/{}", task.to_uppercase()), None)),
            ["t", task] if SHORT.test(task) => Some(issue(task.to_owned(), None)),
            _ => None,
        },
        // bitbucket.org/<workspace>/<repo>/pull-requests/12; Data Center: /projects/P/repos/r/pull-requests/12, perhaps under
        // the server's own path, or a person's own repository at /users/name/repos/r, which goes by `~name`.
        Product::BitbucketCloud | Product::BitbucketDataCenter => {
            let at = segments.iter().position(|part| *part == "pull-requests")?;
            let number = numbered(segments.get(at + 1))?;
            let before = segments.get(..at).filter(|path| path.len() >= 2)?;
            let path = match (product, before) {
                (Product::BitbucketDataCenter, [.., "users", person, "repos", repo]) => {
                    vec![format!("~{person}"), (*repo).to_owned()]
                }
                (Product::BitbucketDataCenter, [.., "projects", project, "repos", repo]) => {
                    owned(&[project, repo])
                }
                _ => owned(before),
            };
            Some(change(path, number))
        }
    }
}

/// Whether a link on a host Althar doesn't know is shaped like a Jira issue's, `/browse/PAY-12`, as a Jira on a company's own
/// domain writes it. It says only which tracker to name for a link no connection reads; it reads no issue from it.
pub fn looks_like_jira(link: &str) -> bool {
    let Some(url) = web(link) else {
        return false;
    };
    let mut segments = segments(url.path()).into_iter();
    segments.any(|part| part == "browse") && segments.next().is_some_and(|key| JIRA_KEY.test(key))
}

/// Every http(s) link in a piece of text, in order, once each, without the punctuation that ends a sentence around it.
pub fn links_in(text: &str) -> Vec<String> {
    const TRAILING: [char; 8] = ['.', ',', ';', ':', '!', '?', ')', ']'];
    let mut seen = HashSet::new();
    let links = LINK.all(text).into_iter();
    let links = links.map(|link| link.trim_end_matches(TRAILING));
    links
        .filter(|link| seen.insert(*link))
        .map(str::to_owned)
        .collect()
}

/// Where a host opens a new pull request from a branch into its base, for pushing without a connection: GitHub, GitLab and
/// Bitbucket by the hosts they are known by (and a GitLab, Gitea or Forgejo of a team's own by its name), from the remote the
/// branch went to. None for a host whose page can't be told.
pub fn new_pull_request_link(
    remote: &str,
    branch: &str,
    base: &str,
    known: &KnownHosts,
) -> Option<String> {
    let remote = trim(remote);
    let to = parse_remote(remote)?;
    // A web remote's page is on its own scheme and port; one reached over SSH is on the host's https site.
    let site = if WEB.test(remote) {
        let url = Url::parse(remote).ok()?;
        format!("{}://{}", url.scheme(), host_of(&url).to_lowercase())
    } else {
        format!("https://{}", to.host)
    };
    let path = |parts: &mut dyn Iterator<Item = &str>| {
        parts.map(encode_component).collect::<Vec<_>>().join("/")
    };
    let at = format!("{site}/{}", path(&mut to.path.iter().map(String::as_str)));
    let (from, into) = (encode_component(branch), encode_component(base));
    // In a path, a branch keeps its slashes, as the host's own links write it.
    let (from_path, into_path) = (path(&mut branch.split('/')), path(&mut base.split('/')));
    match known.get(&to.host) {
        Some(Product::GitHub) => Some(format!("{at}/compare/{into_path}...{from_path}?expand=1")),
        Some(Product::BitbucketCloud) => {
            Some(format!("{at}/pull-requests/new?source={from}&dest={into}"))
        }
        known if known == Some(&Product::GitLab) || GITLAB.test(&to.host) => Some(format!(
            "{at}/-/merge_requests/new?merge_request%5Bsource_branch%5D={from}&merge_request%5Btarget_branch%5D={into}"
        )),
        _ if GITEA.test(&to.host) => Some(format!("{at}/compare/{into_path}...{from_path}")),
        _ => None,
    }
}
