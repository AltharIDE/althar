//! What connecting a service starts from: where the projects' code is on it, gh's or glab's sign-in to each of its
//! instances, the email the projects commit with, and where a token is made.

use std::collections::HashSet;

use althar_connectors::checks::access::SignedInBy;
use althar_connectors::credentials::Credential;
use althar_connectors::model::{Product, Service};
use althar_connectors::products::{Beside, NoneThere, TokenMade, address_of, available, identify};
use althar_kit::clock::iso_of_millis;
use althar_rt_store::ReadError;
use futures_util::StreamExt;
use futures_util::stream;
use url::Url;

use super::checking::Asking;
use super::offered::CliTool;
use super::places::{At, Place, each_once};
use super::{ConnectionError, Connections, hostname_of};

/// How many instances a tool is asked of at once.
const ASKED_AT_ONCE: usize = 2;

/// A command-line tool's sign-in on this device, for an instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliSignIn {
    /// The product.
    pub product: Product,
    /// The instance.
    pub web_url: String,
    /// The tool.
    pub tool: CliTool,
    /// Who it is signed in as.
    pub account: String,
    /// What it may do, where the service says.
    pub scopes: Option<Vec<String>>,
}

/// The email a project commits with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitsAs {
    /// The email.
    pub address: String,
    /// The project whose repository says it; none where it is git's own.
    pub project: Option<String>,
}

/// Where a token is made on an instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenPage {
    /// The product.
    pub product: Product,
    /// The instance.
    pub web_url: String,
    /// The page.
    pub url: String,
}

/// What connecting a service starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guide {
    /// The service.
    pub service: Service,
    /// Where the projects' code is on it.
    pub places: Vec<Place>,
    /// The sign-ins of its command line.
    pub clis: Vec<CliSignIn>,
    /// The email the projects commit with, where the service wants one with a token.
    pub email: Option<CommitsAs>,
    /// Where a token is made, at each instance.
    pub token_pages: Vec<TokenPage>,
}

/// What answered at an address, and where a token is made there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The product that did.
    pub product: Option<Product>,
    /// The address a connection keeps.
    pub web_url: String,
    /// Why none did.
    pub reason: Option<NoneThere>,
    /// Where a token is made.
    pub token_page: Option<String>,
}

/// The command line of a service's code host, whose sign-in a connection can take: gh's, glab's.
pub(super) fn tool_of(service: Service) -> Option<CliTool> {
    let mut clis = available().filter(|info| info.service == service);
    CliTool::from_text(clis.find_map(|info| info.hosting?.cli)?.tool)
}

/// The start of a text, as many JavaScript characters of it.
fn cut(text: &str, units: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(units).collect();
    String::from_utf16_lossy(&units)
}

/// The token's name on a service's page: Althar, for the one project it is for, and the day, since GitHub wants each name
/// once.
fn token_name(projects: &[&str], today: &str) -> String {
    /// As long as a token's name may be on GitHub's page, without the words before the project's.
    const PROJECT: usize = 40 - "Althar for ".len();
    let day = format!(" ({today})");
    match projects {
        [only] => format!("Althar for {}{day}", cut(only, PROJECT - day.len())),
        _ => format!("Althar{day}"),
    }
}

impl Connections {
    /// Where a token is made on an instance, filled in for its places: the projects it is for, and their repositories' one
    /// owner.
    fn token_page_of(
        &self,
        product: Product,
        web_url: &str,
        places: &[Place],
        today: &str,
    ) -> Option<String> {
        let info = self.connectors().of(product)?.info;
        let here = || {
            let places = places.iter();
            places.filter(|place| place.product == product && place.web_url == web_url)
        };
        let paths = here().flat_map(|place| &place.repositories);
        let owners = each_once(paths.map(|path| path.split('/').next().unwrap_or_default()));
        let owner = match owners.as_slice() {
            [owner] if !owner.is_empty() => Some(*owner),
            _ => None,
        };
        let projects = each_once(here().map(|place| place.project.as_str()));
        let name = &token_name(&projects, today);
        Some((info.token.page)(web_url, TokenMade { name, owner }))
    }

    /// The day it is, as the world's clock has it.
    fn today(&self) -> String {
        iso_of_millis(self.now()).chars().take(10).collect()
    }

    /// Where gh's or glab's sign-in may go, as the instance's own address: over HTTPS only, to the hosted service at its own
    /// address however it was written, or to a server connected or found where a project's remote names it. None anywhere
    /// else, before the tool is asked for its token.
    pub(super) async fn cli_destination(
        &self,
        product: Product,
        typed: &str,
    ) -> Result<Option<String>, ReadError> {
        let Some(info) = self.connectors().of(product).map(|one| one.info) else {
            return Ok(None);
        };
        let Ok(url) = Url::parse(typed) else {
            return Ok(None);
        };
        let plain = url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none_or(str::is_empty)
            && url.query().is_none_or(str::is_empty)
            && url.fragment().is_none_or(str::is_empty);
        if !plain {
            return Ok(None);
        }
        if let Some(hosted) = info.hosted.map(|hosted| hosted.web_url)
            && url.host_str() == Some(hostname_of(hosted).as_str())
        {
            let own = Url::parse(hosted).is_ok_and(|own| own.origin() == url.origin());
            let root = url.path().trim_end_matches('/').is_empty();
            return Ok((own && root).then(|| hosted.to_owned()));
        }
        let web_url = address_of(&info, typed);
        let rows = self.rows().await?;
        let connected =
            (rows.iter()).any(|row| row.product == product.as_str() && row.web_url == web_url);
        let here = At { product, web_url };
        let known = connected || self.servers_found().contains(&here);
        Ok(known.then_some(here.web_url))
    }

    /// gh's or glab's sign-in to an instance here, and who it is: none where the tool isn't signed in there, or its token no
    /// longer works.
    async fn cli_sign_in(
        &self,
        tool: CliTool,
        at: At,
    ) -> Result<Option<CliSignIn>, ConnectionError> {
        let At { product, web_url } = at;
        let connectors = self.connectors();
        let info = connectors.of(product).map(|one| one.info);
        let to = self.cli_destination(product, &web_url).await?;
        let (Some(info), Some(web_url)) = (info, to) else {
            return Ok(None);
        };
        let token = connectors.clis.token(tool, &hostname_of(&web_url)).await?;
        let Some(token) = token else {
            return Ok(None);
        };
        let api_url = (info.api_for)(&web_url);
        let report = self.access_of(Asking {
            product,
            web_url: &web_url,
            api_url: &api_url,
            credential: Credential::Bearer { token },
            auth: SignedInBy::Token,
            repositories: Vec::new(),
            pushes: None,
            scopes: None,
        });
        let report = report.await;
        Ok(report.account.map(|account| CliSignIn {
            product,
            web_url,
            tool,
            account: account.login,
            scopes: report.scopes,
        }))
    }

    /// The email the projects commit with: a place's repository's git config, else git's own.
    async fn email_of(&self, places: Vec<(String, std::path::PathBuf)>) -> Option<CommitsAs> {
        let git = &self.0.parts.git;
        for (project, path) in places {
            let said = git.git(&path, ["config", "user.email"]).await;
            if let Some(address) = said.ok().filter(|said| said.contains('@')) {
                let project = Some(project);
                return Some(CommitsAs { address, project });
            }
        }
        let home = git.environment().home();
        let said = git.git(&home, ["config", "--global", "user.email"]).await;
        let address = said.ok().filter(|said| said.contains('@'))?;
        Some(CommitsAs {
            address,
            project: None,
        })
    }

    /// What connecting a service starts from.
    pub async fn guide(&self, service: Service) -> Result<Guide, ConnectionError> {
        let connectors = self.connectors();
        let found = self.places_of(true, Some(service)).await?;
        let places: Vec<Place> = found.iter().map(|entry| entry.place.clone()).collect();
        let mut instances: Vec<At> = Vec::new();
        for one in connectors.of_service(service) {
            instances.extend(one.info.hosted.map(|hosted| At {
                product: one.info.product,
                web_url: hosted.web_url.to_owned(),
            }));
        }
        instances.extend(places.iter().map(|place| At {
            product: place.product,
            web_url: place.web_url.clone(),
        }));
        // Each connection's own instance too, for its token to be made again there.
        for row in self.rows().await? {
            let product = row.known().and_then(|product| connectors.of(product));
            if let Some(one) = product.filter(|one| one.info.service == service) {
                instances.push(At {
                    product: one.info.product,
                    web_url: row.web_url,
                });
            }
        }
        let instances = each_once(instances);
        let clis = match tool_of(service) {
            None => Vec::new(),
            Some(tool) => {
                let asked = instances.iter().cloned();
                let asked = asked.map(|at| self.cli_sign_in(tool, at));
                let said = stream::iter(asked).buffered(ASKED_AT_ONCE);
                // One instance whose CLI didn't answer offers no sign-in of its own; the others still do.
                let said = said.filter_map(|said| async {
                    said.unwrap_or_else(|error| {
                        if !matches!(error, ConnectionError::CliUnanswered(_)) {
                            tracing::warn!(place = "GetConnectGuide.cli", %error, "Could not read gh’s or glab’s sign-in");
                        }
                        None
                    })
                });
                said.collect().await
            }
        };
        // Bitbucket Cloud and Jira Cloud take the Atlassian account's email with a token.
        let mut of_service = connectors.of_service(service);
        let email = if of_service.any(|one| one.info.token.needs == Some(Beside::Email)) {
            let mut here: Vec<(String, std::path::PathBuf)> = Vec::new();
            if found.is_empty() {
                let bindings = self.bindings().await?.into_iter();
                here.extend(bindings.filter_map(|binding| Some((binding.project, binding.path?))));
            }
            for entry in &found {
                let paths = entry.paths.iter().cloned();
                here.extend(paths.map(|path| (entry.place.project.clone(), path)));
            }
            let mut seen = HashSet::new();
            here.retain(|one| seen.insert(one.clone()));
            self.email_of(here).await
        } else {
            None
        };
        let today = self.today();
        let token_pages = instances.into_iter().filter_map(|at| {
            Some(TokenPage {
                url: self.token_page_of(at.product, &at.web_url, &places, &today)?,
                product: at.product,
                web_url: at.web_url,
            })
        });
        Ok(Guide {
            service,
            clis,
            email,
            token_pages: token_pages.collect(),
            places,
        })
    }

    /// Which of a service's servers answers at an address.
    pub async fn find_server(
        &self,
        service: Service,
        typed: &str,
    ) -> Result<Found, ConnectionError> {
        let connectors = self.connectors();
        let found = identify(connectors.fetch.as_ref(), service, typed).await;
        // A product this runtime has no adapter for is something else, as far as connecting goes.
        let product = found
            .product
            .filter(|product| connectors.of(*product).is_some());
        let places = self.places_of(false, Some(service)).await?;
        let places: Vec<Place> = places.into_iter().map(|entry| entry.place).collect();
        let today = self.today();
        Ok(Found {
            product,
            reason: match product {
                None => Some(found.reason.unwrap_or(NoneThere::Other)),
                Some(_) => None,
            },
            token_page: product
                .and_then(|product| self.token_page_of(product, &found.web_url, &places, &today)),
            web_url: found.web_url,
        })
    }
}
