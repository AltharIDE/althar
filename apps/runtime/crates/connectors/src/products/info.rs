//! What Althar knows of each product before it is connected.

use std::sync::Arc;

use althar_kit::js::slice_to;
use futures_util::future::BoxFuture;
use url::Url;
use url::form_urlencoded::Serializer;

use super::links::KnownHosts;
use super::servers::jira_cloud_site_of;
use crate::checks::access::Access;
use crate::code_hosts::bitbucket::cloud::{
    BITBUCKET_CLOUD_HOSTING, BitbucketCloud, access_bitbucket_cloud,
};
use crate::code_hosts::bitbucket::data_center::{
    BITBUCKET_DC_HOSTING, BitbucketDataCenter, access_bitbucket_data_center,
};
use crate::code_hosts::github::{GITHUB_HOSTING, GitHub, access_github};
use crate::code_hosts::gitlab::{GITLAB_HOSTING, GitLab, access_gitlab};
use crate::credentials::AdapterOptions;
use crate::http::{Fetch, without_trailing_slashes};
use crate::model::{CodeHost, Hosting, Product, Service, Tracker};
use crate::trackers::clickup::{ClickUp, access_clickup};
use crate::trackers::jira::{Jira, access_jira};
use crate::trackers::linear::{Linear, access_linear};
use crate::trackers::trello::{Trello, access_trello};

/// A product's hosted service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hosted {
    /// Its pages.
    pub web_url: &'static str,
    /// Its API's root.
    pub api_url: &'static str,
}

/// The browser sign-in a product gives a desktop app without a secret: a code the person types on its page, or a page they
/// approve that comes back here. Each needs Althar's app registered with the service; until it is, the product takes a
/// pasted token.
#[derive(Clone, Copy, Debug)]
pub enum Browser {
    /// A code the person types on its page.
    Device {
        /// Where a code is asked for.
        code_url: fn(&str) -> String,
        /// Where its token is.
        token_url: fn(&str) -> String,
        /// What is asked for.
        scope: Option<&'static str>,
    },
    /// A page they approve.
    Pkce {
        /// The page.
        authorize_url: &'static str,
        /// Where its token is.
        token_url: &'static str,
        /// What is asked for.
        scope: &'static str,
    },
}

/// How a token is sent (`Credential`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentAs {
    /// As a bearer's.
    Bearer,
    /// As it is.
    Key,
    /// With the account's name.
    Basic,
    /// With an app's key.
    App,
}

/// What goes with a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// The account's email.
    Email,
    /// The API key it was made for.
    Key,
}

/// What a typed key is checked against before it is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCheck {
    /// The pattern of a key that is wrong, for the window, which runs it.
    pub pattern: &'static str,
    /// What is wrong with it.
    pub says: &'static str,
}

/// What a token page is filled in with, where it takes it: the token's name, and the owner of the repositories it is for.
#[derive(Clone, Copy, Debug)]
pub struct TokenMade<'a> {
    /// The token's name.
    pub name: &'a str,
    /// The owner.
    pub owner: Option<&'a str>,
}

/// A pasted token.
#[derive(Clone, Copy, Debug)]
pub struct PastedToken {
    /// How it is sent.
    pub kind: SentAs,
    /// What goes with it.
    pub needs: Option<Beside>,
    /// Where the person makes one, filled in where the service's page takes it.
    pub page: fn(&str, TokenMade<'_>) -> String,
    /// Where their tokens are listed, to change one.
    pub settings: fn(&str) -> String,
    /// What its tokens start with, to notice one on the clipboard.
    pub prefixes: &'static [&'static str],
    /// With an API key, where a token is made for the key typed (`{key}` in its place).
    pub help_for_key: Option<&'static str>,
    /// What the key is checked against before it is sent: the first pattern it matches says what is wrong with it.
    pub key_checks: &'static [KeyCheck],
}

/// A product's adapter, as a code host, a tracker, or both.
#[derive(Clone, Default)]
pub struct Adapter {
    /// As a code host.
    pub host: Option<Arc<dyn CodeHost>>,
    /// As a tracker.
    pub tracker: Option<Arc<dyn Tracker>>,
}

/// An instance's API root, asked of the instance.
pub type ApiAt = for<'a> fn(&'a dyn Fetch, &'a str) -> BoxFuture<'a, String>;

/// A product Althar connects to.
#[derive(Clone, Copy)]
pub struct ProductInfo {
    /// Which it is.
    pub product: Product,
    /// The service it is an edition of, as the person connects it: Bitbucket for Bitbucket Cloud and Data Center alike.
    pub service: Service,
    /// What it is called.
    pub name: &'static str,
    /// It hosts code, and changes to it.
    pub host: bool,
    /// It tracks issues.
    pub tracker: bool,
    /// The hosted service; none for a product that only runs on people's own servers.
    pub hosted: Option<Hosted>,
    /// An instance on a company's own server can be connected, by its address.
    pub self_hosted: bool,
    /// A sign-in reaches one workspace of it, and another is connected beside it, each told apart by its account's workspace
    /// (ADR-059): Linear's.
    pub workspaces: bool,
    /// An instance's API root, from its address.
    pub api_for: fn(&str) -> String,
    /// An instance's API root where its address alone can't say, asked of it as a connection is made: a Jira Cloud site on
    /// its own domain answers its API at its atlassian.net address. Asked without signing in.
    pub api_at: Option<ApiAt>,
    /// The address a connection keeps, from what the person typed, where the product says more than trimming it.
    pub address: Option<fn(&str) -> String>,
    /// Its browser sign-in.
    pub browser: Option<Browser>,
    /// Its pasted token.
    pub token: PastedToken,
    /// How long a batch of issue changes waits between one issue and the next, in milliseconds, where the service limits
    /// writes so; none where a batch goes at once.
    pub paced: Option<u64>,
    /// What it does its own way as a code host, the same on every connection to it; none for a tracker alone.
    pub hosting: Option<&'static Hosting>,
    /// Its adapter, once built.
    pub make: Option<fn(AdapterOptions) -> Adapter>,
    /// What a connection to it can do, asked of the service; none where nothing is asked beyond who it signs in as.
    pub access: Option<Access>,
}

/// What a token Althar asks for says it is for, on the pages that take a description.
const PURPOSE: &str =
    "Althar pushes task branches, opens their pull requests and reads their checks.";

/// Where an Atlassian account's API tokens are made and listed, for Jira Cloud and Bitbucket Cloud alike.
pub(crate) const ATLASSIAN_TOKENS: &str =
    "https://id.atlassian.com/manage-profile/security/api-tokens";

/// github.com, whose pages and API are not at the places a company's own server has them.
const GITHUB: &str = "https://github.com";

/// An address without its last slashes, with a path under it.
fn under(web_url: &str, path: &str) -> String {
    format!("{}{path}", without_trailing_slashes(web_url))
}

/// Names and values as a form or an address's query writes them.
fn query_of(pairs: &[(&str, &str)]) -> String {
    Serializer::new(String::new()).extend_pairs(pairs).finish()
}

/// GitHub's page for a fine-grained token, filled in: its name, what it is for, the owner of the repositories, 90 days, and
/// the permissions Althar uses (docs.github.com, "Pre-filling fine-grained personal access token details using URL
/// parameters"). Which repositories can't be filled in; the person picks them. Fine-grained tokens get no Checks permission.
fn fine_grained(web_url: &str, made: TokenMade<'_>) -> String {
    let name = slice_to(made.name, 40);
    let mut pairs = vec![("name", name.as_ref()), ("description", PURPOSE)];
    pairs.extend(made.owner.map(|owner| ("target_name", owner)));
    pairs.extend([
        ("expires_in", "90"),
        ("contents", "write"),
        ("pull_requests", "write"),
        ("issues", "write"),
        ("statuses", "read"),
        ("actions", "read"),
        ("workflows", "write"),
    ]);
    let page = under(web_url, "/settings/personal-access-tokens/new");
    format!("{page}?{}", query_of(&pairs))
}

/// GitHub's page for a classic token, filled in; a check links to it too.
pub fn classic_token_page(web_url: &str) -> String {
    let filled = query_of(&[("description", "Althar"), ("scopes", "repo,workflow")]);
    format!("{}?{filled}", under(web_url, "/settings/tokens/new"))
}

/// A Jira Data Center account's personal access tokens.
fn jira_tokens(web_url: &str) -> String {
    under(
        web_url,
        "/secure/ViewProfile.jspa?selectedTab=com.atlassian.pats.pats-plugin:jira-user-personal-access-tokens",
    )
}

/// A Jira Cloud site's address: its origin alone. A site has no path of its own, so a board's address pasted for it
/// (`/jira/software/projects/PAY/boards/3`) is the same site. Data Center's servers do live under paths.
pub fn site_of(web_url: &str) -> String {
    Url::parse(web_url).map_or_else(
        |_| without_trailing_slashes(web_url).to_owned(),
        |url| url.origin().ascii_serialization(),
    )
}

/// An adapter that is a code host alone.
fn host_alone(made: impl CodeHost + 'static) -> Adapter {
    Adapter {
        host: Some(Arc::new(made)),
        tracker: None,
    }
}

/// An adapter that is a tracker alone.
fn tracker_alone(made: impl Tracker + 'static) -> Adapter {
    Adapter {
        host: None,
        tracker: Some(Arc::new(made)),
    }
}

/// An adapter that is a code host and a tracker.
fn both(made: impl CodeHost + Tracker + 'static) -> Adapter {
    let made = Arc::new(made);
    Adapter {
        host: Some(made.clone()),
        tracker: Some(made),
    }
}

/// A product with nothing of its own yet, for the ones below to say what is theirs.
const fn plain(product: Product, service: Service, name: &'static str) -> ProductInfo {
    ProductInfo {
        product,
        service,
        name,
        host: false,
        tracker: false,
        hosted: None,
        self_hosted: false,
        workspaces: false,
        api_for: str::to_owned,
        api_at: None,
        address: None,
        browser: None,
        token: PastedToken {
            kind: SentAs::Bearer,
            needs: None,
            page: |web_url, _| web_url.to_owned(),
            settings: str::to_owned,
            prefixes: &[],
            help_for_key: None,
            key_checks: &[],
        },
        paced: None,
        hosting: None,
        make: None,
        access: None,
    }
}

/// An Atlassian account's API token. Atlassian's page takes nothing filled in: the person names the token and ticks its
/// scopes.
const ATLASSIAN_TOKEN: PastedToken = PastedToken {
    kind: SentAs::Basic,
    needs: Some(Beside::Email),
    page: |_, _| ATLASSIAN_TOKENS.to_owned(),
    settings: |_| ATLASSIAN_TOKENS.to_owned(),
    prefixes: &["ATATT"],
    help_for_key: None,
    key_checks: &[],
};

static GITHUB_INFO: ProductInfo = ProductInfo {
    host: true,
    tracker: true,
    hosted: Some(Hosted {
        web_url: GITHUB,
        api_url: "https://api.github.com",
    }),
    self_hosted: true,
    api_for: |web_url| {
        if without_trailing_slashes(web_url) == GITHUB {
            "https://api.github.com".to_owned()
        } else {
            under(web_url, "/api/v3")
        }
    },
    browser: Some(Browser::Device {
        code_url: |web_url| under(web_url, "/login/device/code"),
        token_url: |web_url| under(web_url, "/login/oauth/access_token"),
        scope: None,
    }),
    token: PastedToken {
        // A company's own server may predate fine-grained tokens: a classic one there.
        page: |web_url, made| {
            if without_trailing_slashes(web_url) == GITHUB {
                fine_grained(web_url, made)
            } else {
                classic_token_page(web_url)
            }
        },
        settings: |web_url| {
            if without_trailing_slashes(web_url) == GITHUB {
                under(web_url, "/settings/personal-access-tokens")
            } else {
                under(web_url, "/settings/tokens")
            }
        },
        prefixes: &["github_pat_", "ghp_"],
        ..plain(Product::GitHub, Service::GitHub, "GitHub").token
    },
    // GitHub asks a second between writes (its secondary limits).
    paced: Some(1_000),
    hosting: Some(&GITHUB_HOSTING),
    make: Some(|options| both(GitHub::new(&options))),
    access: Some(access_github),
    ..plain(Product::GitHub, Service::GitHub, "GitHub")
};

static GITLAB_INFO: ProductInfo = ProductInfo {
    host: true,
    tracker: true,
    hosted: Some(Hosted {
        web_url: "https://gitlab.com",
        api_url: "https://gitlab.com/api/v4",
    }),
    self_hosted: true,
    api_for: |web_url| under(web_url, "/api/v4"),
    browser: Some(Browser::Device {
        code_url: |web_url| under(web_url, "/oauth/authorize_device"),
        token_url: |web_url| under(web_url, "/oauth/token"),
        scope: Some("api"),
    }),
    token: PastedToken {
        // GitLab's page takes a name, a description and scopes (docs.gitlab.com, "Prefill personal access token name and
        // scopes"); `api` covers git over HTTPS too.
        page: |web_url, made| {
            let filled = [
                ("name", made.name),
                ("description", PURPOSE),
                ("scopes", "api"),
            ];
            let page = under(web_url, "/-/user_settings/personal_access_tokens");
            format!("{page}?{}", query_of(&filled))
        },
        settings: |web_url| under(web_url, "/-/user_settings/personal_access_tokens"),
        prefixes: &["glpat-"],
        ..plain(Product::GitLab, Service::GitLab, "GitLab").token
    },
    hosting: Some(&GITLAB_HOSTING),
    make: Some(|options| both(GitLab::new(&options))),
    access: Some(access_gitlab),
    ..plain(Product::GitLab, Service::GitLab, "GitLab")
};

static BITBUCKET_CLOUD_INFO: ProductInfo = ProductInfo {
    host: true,
    hosted: Some(Hosted {
        web_url: "https://bitbucket.org",
        api_url: "https://api.bitbucket.org/2.0",
    }),
    api_for: |_| "https://api.bitbucket.org/2.0".to_owned(),
    token: ATLASSIAN_TOKEN,
    hosting: Some(&BITBUCKET_CLOUD_HOSTING),
    make: Some(|options| host_alone(BitbucketCloud::new(&options))),
    access: Some(access_bitbucket_cloud),
    ..plain(Product::BitbucketCloud, Service::Bitbucket, "Bitbucket")
};

static BITBUCKET_DC_INFO: ProductInfo = ProductInfo {
    host: true,
    self_hosted: true,
    api_for: |web_url| under(web_url, "/rest/api/latest"),
    token: PastedToken {
        page: |web_url, _| under(web_url, "/plugins/servlet/access-tokens/manage"),
        settings: |web_url| under(web_url, "/plugins/servlet/access-tokens/manage"),
        ..plain(Product::BitbucketDataCenter, Service::Bitbucket, "").token
    },
    hosting: Some(&BITBUCKET_DC_HOSTING),
    make: Some(|options| host_alone(BitbucketDataCenter::new(&options))),
    access: Some(access_bitbucket_data_center),
    ..plain(
        Product::BitbucketDataCenter,
        Service::Bitbucket,
        "Bitbucket Data Center",
    )
};

static LINEAR_INFO: ProductInfo = ProductInfo {
    tracker: true,
    hosted: Some(Hosted {
        web_url: "https://linear.app",
        api_url: "https://api.linear.app",
    }),
    workspaces: true,
    api_for: |_| "https://api.linear.app".to_owned(),
    browser: Some(Browser::Pkce {
        authorize_url: "https://linear.app/oauth/authorize",
        token_url: "https://api.linear.app/oauth/token",
        scope: "read,write",
    }),
    token: PastedToken {
        kind: SentAs::Key,
        page: |_, _| "https://linear.app/settings/account/security".to_owned(),
        settings: |_| "https://linear.app/settings/account/security".to_owned(),
        prefixes: &["lin_api_"],
        ..plain(Product::Linear, Service::Linear, "Linear").token
    },
    make: Some(|options| tracker_alone(Linear::new(&options))),
    access: Some(access_linear),
    ..plain(Product::Linear, Service::Linear, "Linear")
};

static JIRA_CLOUD_INFO: ProductInfo = ProductInfo {
    tracker: true,
    api_for: |web_url| format!("{}/rest/api/3", site_of(web_url)),
    api_at: Some(|fetch, web_url| {
        Box::pin(async move {
            let site = jira_cloud_site_of(fetch, &site_of(web_url)).await;
            format!("{site}/rest/api/3")
        })
    }),
    // A site is its origin, whatever page of it was pasted.
    address: Some(site_of),
    token: ATLASSIAN_TOKEN,
    make: Some(|options| tracker_alone(Jira::cloud(&options))),
    access: Some(access_jira),
    // Jira Cloud counts calls’ cost a while.
    paced: Some(100),
    ..plain(Product::JiraCloud, Service::Jira, "Jira")
};

static JIRA_DC_INFO: ProductInfo = ProductInfo {
    tracker: true,
    self_hosted: true,
    api_for: |web_url| under(web_url, "/rest/api/2"),
    token: PastedToken {
        page: |web_url, _| jira_tokens(web_url),
        settings: jira_tokens,
        ..plain(Product::JiraDataCenter, Service::Jira, "").token
    },
    make: Some(|options| tracker_alone(Jira::data_center(&options))),
    access: Some(access_jira),
    ..plain(Product::JiraDataCenter, Service::Jira, "Jira Data Center")
};

static TRELLO_INFO: ProductInfo = ProductInfo {
    tracker: true,
    hosted: Some(Hosted {
        web_url: "https://trello.com",
        api_url: "https://api.trello.com/1",
    }),
    api_for: |_| "https://api.trello.com/1".to_owned(),
    // OAuth 2.0 on Atlassian's sign-in, for Althar's app on Trello: a public client, so no secret, and not a Power-Up, so a
    // sign-in reaches every workspace the person is in. Cards are on boards; the account is a member; a refresh token is
    // given only with offline_access, and each is spent once.
    browser: Some(Browser::Pkce {
        authorize_url: "https://auth.atlassian.com/authorize",
        token_url: "https://auth.atlassian.com/oauth/token",
        scope: "read:board:trello write:board:trello read:member:trello offline_access",
    }),
    // Without Althar's app, the person's own Power-Up key, with a token made for it.
    token: PastedToken {
        kind: SentAs::App,
        needs: Some(Beside::Key),
        page: |_, _| "https://trello.com/power-ups/admin".to_owned(),
        // A member's tokens, each with the app it was made for, where one is revoked.
        settings: |_| "https://trello.com/my/account".to_owned(),
        prefixes: &["ATTA"],
        // Trello shows the token it makes there, to copy.
        help_for_key: Some(
            "https://trello.com/1/authorize?expiration=never&name=Althar&scope=read,write&response_type=token&key={key}",
        ),
        key_checks: &[
            // A Power-Up's page shows its secret beside its key.
            KeyCheck {
                pattern: "^[0-9a-fA-F]{64}$",
                says: "That’s the Power-Up’s secret; paste its API key",
            },
            KeyCheck {
                pattern: "^(?![0-9a-fA-F]{32}$)",
                says: "An API key is 32 characters",
            },
        ],
    },
    make: Some(|options| tracker_alone(Trello::new(&options))),
    access: Some(access_trello),
    // Trello allows a hundred calls in ten seconds a token.
    paced: Some(150),
    ..plain(Product::Trello, Service::Trello, "Trello")
};

static CLICKUP_INFO: ProductInfo = ProductInfo {
    tracker: true,
    hosted: Some(Hosted {
        web_url: "https://app.clickup.com",
        api_url: "https://api.clickup.com/api/v2",
    }),
    api_for: |_| "https://api.clickup.com/api/v2".to_owned(),
    // ClickUp's OAuth takes a client secret, which a desktop app can't keep: a personal token, pasted.
    token: PastedToken {
        kind: SentAs::Key,
        page: |_, _| "https://app.clickup.com/settings/apps".to_owned(),
        settings: |_| "https://app.clickup.com/settings/apps".to_owned(),
        prefixes: &["pk_"],
        ..plain(Product::ClickUp, Service::ClickUp, "ClickUp").token
    },
    make: Some(|options| tracker_alone(ClickUp::new(&options))),
    access: Some(access_clickup),
    // ClickUp allows a hundred calls a minute on most of its plans.
    paced: Some(600),
    ..plain(Product::ClickUp, Service::ClickUp, "ClickUp")
};

/// What Althar knows of a product.
pub fn info_of(product: Product) -> &'static ProductInfo {
    match product {
        Product::GitHub => &GITHUB_INFO,
        Product::GitLab => &GITLAB_INFO,
        Product::BitbucketCloud => &BITBUCKET_CLOUD_INFO,
        Product::BitbucketDataCenter => &BITBUCKET_DC_INFO,
        Product::Linear => &LINEAR_INFO,
        Product::JiraCloud => &JIRA_CLOUD_INFO,
        Product::JiraDataCenter => &JIRA_DC_INFO,
        Product::Trello => &TRELLO_INFO,
        Product::ClickUp => &CLICKUP_INFO,
    }
}

/// The address a connection to a product keeps, from what the person typed: without a trailing slash, and as the product
/// says.
pub fn address_of(info: &ProductInfo, typed: &str) -> String {
    let plainly = || without_trailing_slashes(typed).to_owned();
    info.address.map_or_else(plainly, |address| address(typed))
}

/// A product by its id, as a store or an answer names it: none for one this build doesn't know, as a store a newer Althar
/// wrote can name, so what reads it does as for a product it has nothing to say of.
pub fn product_info(product: &str) -> Option<&'static ProductInfo> {
    Product::from_text(product).map(info_of)
}

/// The products Althar can connect to now: those with an adapter.
pub fn available() -> impl Iterator<Item = &'static ProductInfo> {
    let all = Product::ALL.iter().copied().map(info_of);
    all.filter(|info| info.make.is_some())
}

/// Whether a product is signed in to by a code typed in any browser, so that it can be from another computer than this.
pub fn takes_a_code(product: Product) -> bool {
    let browser = available().find(|info| info.product == product);
    matches!(
        browser.and_then(|info| info.browser),
        Some(Browser::Device { .. })
    )
}

/// The hosts of these products' hosted services, for reading their links and remotes.
pub fn hosted_of<'a>(infos: impl IntoIterator<Item = &'a ProductInfo>) -> KnownHosts {
    let host = |info: &ProductInfo| {
        let url = Url::parse(info.hosted?.web_url).ok()?;
        Some((url.host_str()?.to_owned(), info.product))
    };
    infos.into_iter().filter_map(host).collect()
}
