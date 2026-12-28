//! A code host's page for a new pull request from a branch (`newPullRequestLink`,
//! packages/connectors/src/products/links.ts).

use althar_git::address::RemoteRef;
use althar_kit::js::patterns;

patterns! {
    WEB = any_case(r"^(https?):\/\/(?:[^/@]*@)?([^/?#]+)");
    GITLAB = new(r"(^|\.)gitlab\.");
    GITEA = new(r"(^|\.)(gitea|forgejo)\.|^codeberg\.org$");
}

/// The code hosts everyone shares, and the product each runs.
const HOSTED: [(&str, &str); 3] = [
    ("github.com", "github"),
    ("gitlab.com", "gitlab"),
    ("bitbucket.org", "bitbucket_cloud"),
];

/// The product a shared code host runs.
pub fn hosted(host: &str) -> Option<&'static str> {
    HOSTED
        .iter()
        .find_map(|(name, product)| (*name == host).then_some(*product))
}

/// Whether a host is one every Althar knows, a tracker's among them.
pub fn is_hosted(host: &str) -> bool {
    hosted(host).is_some() || ["linear.app", "trello.com", "app.clickup.com"].contains(&host)
}

/// `encodeURIComponent`.
fn encoded(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            said.push(char::from(byte));
        } else {
            said.push_str(&format!("%{byte:02X}"));
        }
    }
    said
}

/// The page, or none for a host whose pages aren't known. `at` is `remote`, read.
pub fn new_pull_request_link(
    remote: &str,
    at: &RemoteRef,
    branch: &str,
    base: &str,
) -> Option<String> {
    // A web remote's page is on its own scheme and port; one reached over SSH is on the host's https site.
    let site = match WEB.exec::<3>(remote.trim()) {
        Some([_, Some(scheme), Some(host)]) => {
            let (scheme, host) = (scheme.to_lowercase(), host.to_lowercase());
            let usual = if scheme == "https" { ":443" } else { ":80" };
            format!("{scheme}://{}", host.strip_suffix(usual).unwrap_or(&host))
        }
        _ => format!("https://{}", at.host),
    };
    let path: Vec<String> = at.path.iter().map(|part| encoded(part)).collect();
    let site = format!("{site}/{}", path.join("/"));
    // In a path, a branch keeps its slashes, as the host's own links write it.
    let in_path = |name: &str| name.split('/').map(encoded).collect::<Vec<_>>().join("/");
    let (from, into) = (encoded(branch), encoded(base));
    match hosted(&at.host) {
        Some("github") => Some(format!(
            "{site}/compare/{}...{}?expand=1",
            in_path(base),
            in_path(branch)
        )),
        Some("bitbucket_cloud") => Some(format!(
            "{site}/pull-requests/new?source={from}&dest={into}"
        )),
        product if product == Some("gitlab") || GITLAB.test(&at.host) => Some(format!(
            "{site}/-/merge_requests/new?merge_request%5Bsource_branch%5D={from}&merge_request%5Btarget_branch%5D={into}"
        )),
        _ if GITEA.test(&at.host) => Some(format!(
            "{site}/compare/{}...{}",
            in_path(base),
            in_path(branch)
        )),
        _ => None,
    }
}
