//! A company's own server, by the address the person typed or a remote named: which of a service's products answers there,
//! asked without signing in. GitLab marks every API answer with its own header, a stranger's included; Bitbucket Data Center
//! names itself in its application's properties; GitHub Enterprise Server says its version in its meta; and Jira's server
//! info says whether it is Cloud or Data Center, and where it lives.

use std::time::Duration;

use althar_kit::js::trim;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::http::{Fetch, Headers, NoReply, Redirects, Request, decoded, without_trailing_slashes};
use crate::json::{Num, parse};
use crate::model::{Product, Service, words};
use crate::shape::{Shape as _, shape};

words! {
    /// Why no product answered at an address.
    NoneThere {
        /// It is no address.
        Invalid = "invalid",
        /// Nothing answered.
        Unreachable = "unreachable",
        /// Something else did.
        Other = "other",
    }
}

/// What was found at an address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identified {
    /// The product that answered there, if one did.
    pub product: Option<Product>,
    /// The address a connection keeps: the origin, with the path a server lives under where it has one.
    pub web_url: String,
    /// Why none did.
    pub reason: Option<NoneThere>,
}

/// How long a server has to answer.
const WAIT: Duration = Duration::from_secs(6);

/// How big what it answers may be.
const ANSWER_LIMIT: usize = 4 * 1024 * 1024;

althar_kit::js::patterns! {
    /// An address that says its scheme.
    SCHEME = any_case(r"^[a-z][a-z0-9+.-]*:\/\/");
}

/// The address typed, as an origin and the first segment of its path, which a server may live under (`/jira`).
fn candidates_of(typed: &str) -> Option<Vec<String>> {
    let text = trim(typed);
    if text.is_empty() {
        return None;
    }
    let url = if SCHEME.test(text) {
        Url::parse(text)
    } else {
        Url::parse(&format!("https://{text}"))
    };
    let url = url.ok()?;
    if !matches!(url.scheme(), "https" | "http") || !url.host_str()?.contains('.') {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    let first = url.path().split('/').find(|segment| !segment.is_empty());
    let under = first.map(|first| format!("{origin}/{first}"));
    Some([Some(origin), under].into_iter().flatten().collect())
}

struct Answer {
    status: u16,
    headers: Headers,
    json: Value,
}

/// A GET without a credential, and what came back; none when nothing did.
async fn ask(fetch: &dyn Fetch, url: &str) -> Option<Answer> {
    let request = Request {
        method: "GET".to_owned(),
        url: url.to_owned(),
        authorization: None,
        headers: Headers::from_iter([("accept", "application/json"), ("user-agent", "Althar")]),
        body: None,
        redirects: Redirects::Follow,
    };
    let asked = async {
        let response = fetch.fetch(request).await?;
        let (status, headers) = (response.status, response.headers.clone());
        let body = response.read(ANSWER_LIMIT).await?.unwrap_or_default();
        Ok::<_, NoReply>(Answer {
            status,
            headers,
            // A page, not JSON: what answered isn't the API asked for.
            json: parse(&decoded(&body)).unwrap_or_default(),
        })
    };
    tokio::time::timeout(WAIT, asked).await.ok()?.ok()
}

shape! {
    struct GitLabVersion { version: String, revision: String }
}
shape! {
    struct BitbucketProperties { display_name("displayName"): String, version: String }
}
shape! {
    struct GitHubMeta { installed_version: String }
}
shape! {
    // Jira's server info: always its address, its version and that version's numbers, which nothing else answers with
    // together.
    struct JiraInfo {
        base_url("baseUrl"): String,
        version: String,
        version_numbers("versionNumbers"): Vec<Num>,
        deployment_type("deploymentType")?: String,
    }
}

/// Whether an address Jira says it lives at is the server asked: the same origin, at or under its path.
fn same_server(said: &str, base: &str) -> bool {
    let (Ok(at), Ok(asked)) = (Url::parse(said), Url::parse(base)) else {
        return false;
    };
    let under = format!("{}/", without_trailing_slashes(asked.path()));
    at.origin().ascii_serialization() == asked.origin().ascii_serialization()
        && at.username().is_empty()
        && at.password().is_none_or(str::is_empty)
        && format!("{}/", at.path()).starts_with(&under)
}

/// What answered at an address.
enum Found {
    Nothing,
    Other,
    One(Product, String),
}

/// What answered at one address, for a service: its product and where it lives, if one did.
async fn answer_at(fetch: &dyn Fetch, service: Service, base: &str) -> Found {
    let path = match service {
        Service::GitLab => "/api/v4/version",
        Service::Bitbucket => "/rest/api/1.0/application-properties",
        Service::GitHub => "/api/v3/meta",
        Service::Jira => "/rest/api/2/serverInfo",
        // None runs on a company's own server.
        Service::Linear | Service::Trello | Service::ClickUp => return Found::Other,
    };
    let Some(answer) = ask(fetch, &format!("{base}{path}")).await else {
        return Found::Nothing;
    };
    let here = |product: Product, is: bool| {
        if is {
            Found::One(product, base.to_owned())
        } else {
            Found::Other
        }
    };
    match service {
        Service::GitLab => {
            let marked = answer.headers.has("x-gitlab-meta");
            here(
                Product::GitLab,
                marked || GitLabVersion::fits(&answer.json).is_some(),
            )
        }
        Service::Bitbucket => {
            let named = BitbucketProperties::fits(&answer.json);
            let named =
                named.is_some_and(|its| its.display_name.to_lowercase().contains("bitbucket"));
            here(Product::BitbucketDataCenter, named)
        }
        Service::GitHub => here(Product::GitHub, GitHubMeta::fits(&answer.json).is_some()),
        _ => {
            let info = (answer.status == 200).then(|| JiraInfo::fits(&answer.json));
            let Some(info) = info.flatten() else {
                return Found::Other;
            };
            // Jira says where it lives; kept only where that is the server asked, never another host a token would go to.
            let said = without_trailing_slashes(&info.base_url);
            let web_url = if same_server(said, base) { said } else { base };
            let product = if info.deployment_type.as_deref() == Some("Cloud") {
                Product::JiraCloud
            } else {
                Product::JiraDataCenter
            };
            Found::One(product, web_url.to_owned())
        }
    }
}

/// Where a Jira Cloud site answers its API: on its own domain (`jira.northwind.dev`), Atlassian serves the site's pages but
/// not its REST API, which stays at the site's atlassian.net address. Its server info says that address, which is kept only
/// where it is an Atlassian site over HTTPS, the only host its Atlassian token goes to. Anywhere else, or when it doesn't
/// say, the site itself.
pub async fn jira_cloud_site_of(fetch: &dyn Fetch, site: &str) -> String {
    if atlassian_site(site).is_some() {
        return site.to_owned();
    }
    let answer = ask(fetch, &format!("{site}/rest/api/2/serverInfo")).await;
    let info = answer
        .filter(|answer| answer.status == 200)
        .and_then(|answer| JiraInfo::fits(&answer.json));
    let said = info.and_then(|info| atlassian_site(&info.base_url));
    said.unwrap_or_else(|| site.to_owned())
}

/// An Atlassian Cloud site's origin, `https://northwind.atlassian.net`; none for any other address.
fn atlassian_site(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let atlassian = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none_or(str::is_empty)
        && url.host_str()?.to_lowercase().ends_with(".atlassian.net");
    atlassian.then(|| url.origin().ascii_serialization())
}

/// Which of a service's products answers at an address, asked without signing in.
pub async fn identify(fetch: &dyn Fetch, service: Service, typed: &str) -> Identified {
    let nowhere = |web_url: String, reason: NoneThere| Identified {
        product: None,
        web_url,
        reason: Some(reason),
    };
    let Some(candidates) = candidates_of(typed) else {
        return nowhere(trim(typed).to_owned(), NoneThere::Invalid);
    };
    let mut reached = false;
    for base in &candidates {
        match answer_at(fetch, service, base).await {
            Found::Nothing => {}
            Found::Other => reached = true,
            Found::One(product, web_url) => {
                return Identified {
                    product: Some(product),
                    web_url,
                    reason: None,
                };
            }
        }
    }
    let first = candidates.into_iter().next();
    let reason = if reached {
        NoneThere::Other
    } else {
        NoneThere::Unreachable
    };
    nowhere(first.unwrap_or_else(|| trim(typed).to_owned()), reason)
}
