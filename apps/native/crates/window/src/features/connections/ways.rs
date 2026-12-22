//! The services Althar reaches, and what the list says of each (the renderer's `features/connections/ways.ts`, and what
//! `ConnectionsView.tsx` works out of the list for the kit); and the ways in to one, and the steps of each, from what the
//! runtime found: the service's own sign-in in the browser where Althar's app is set up for it, gh's or glab's sign-in
//! where the tool is signed in on this device, a token made on a page opened filled in, and a company's own server, by
//! the address a project's remote names or one the person types. Only ways that can work here are offered.

use althar_contract::{
    CliSignIn, ConnectGuide, ConnectPlace, ConnectionList, ConnectionSummary,
    ConnectionSummaryAuth, ConnectionSummaryState, HeardConnectPlace, HeardConnectionSummary,
    HeardProductOption, Product, ProductOption, ProductOptionTokenNeeds, Service,
};
use althar_words::words;

use crate::shared::repositories::remotes::hostname_of;
use crate::shared::words::Brand;

/// The services, in the order they are offered.
pub const SERVICES: [Service; 7] = [
    Service::Github,
    Service::Gitlab,
    Service::Bitbucket,
    Service::Linear,
    Service::Jira,
    Service::Trello,
    Service::Clickup,
];

pub fn service_name(service: Service) -> &'static str {
    match service {
        Service::Github => "GitHub",
        Service::Gitlab => "GitLab",
        Service::Bitbucket => "Bitbucket",
        Service::Linear => "Linear",
        Service::Jira => "Jira",
        Service::Trello => "Trello",
        Service::Clickup => "ClickUp",
    }
}

pub fn service_brand(service: Service) -> Brand {
    match service {
        Service::Github => Brand::GitHub,
        Service::Gitlab => Brand::GitLab,
        Service::Bitbucket => Brand::Bitbucket,
        Service::Linear => Brand::Linear,
        Service::Jira => Brand::Jira,
        Service::Trello => Brand::Trello,
        Service::Clickup => Brand::ClickUp,
    }
}

/// A service as the wire names it: what the kit's list knows it by.
pub fn service_id(service: Service) -> &'static str {
    match service {
        Service::Github => "github",
        Service::Gitlab => "gitlab",
        Service::Bitbucket => "bitbucket",
        Service::Linear => "linear",
        Service::Jira => "jira",
        Service::Trello => "trello",
        Service::Clickup => "clickup",
    }
}

pub fn service_named(id: &str) -> Option<Service> {
    SERVICES.into_iter().find(|one| service_id(*one) == id)
}

/// It hosts code, rather than tracking issues.
pub fn hosts_code(service: Service) -> bool {
    matches!(
        service,
        Service::Github | Service::Gitlab | Service::Bitbucket
    )
}

/// The products this client knows of those the workspace lists.
pub fn products_of(list: &ConnectionList) -> impl Iterator<Item = &ProductOption> {
    list.products.iter().filter_map(|product| match product {
        HeardProductOption::ProductOption(product) => Some(product),
        _ => None,
    })
}

/// The connections this client knows of those the workspace lists.
pub fn connections_in(list: &ConnectionList) -> impl Iterator<Item = &ConnectionSummary> {
    list.connections.iter().filter_map(|one| match one {
        HeardConnectionSummary::ConnectionSummary(one) => Some(one),
        _ => None,
    })
}

/// Where the projects' code is, of the places this client knows.
pub fn places_in(list: &ConnectionList) -> impl Iterator<Item = &ConnectPlace> {
    list.places.iter().filter_map(|place| match place {
        HeardConnectPlace::ConnectPlace(place) => Some(place),
        _ => None,
    })
}

/// The service a product is an edition of, as the list says.
pub fn service_of(list: &ConnectionList, product: Product) -> Option<Service> {
    products_of(list)
        .find(|option| option.product == product)
        .map(|option| option.service)
}

/// Whether anything connected hosts code.
pub fn host_connected(list: &ConnectionList) -> bool {
    connections_in(list).any(|one| service_of(list, one.product).is_some_and(hosts_code))
}

/// Whether a tracker can be connected; until the list is read, as though one can.
pub fn trackers_offered(list: Option<&ConnectionList>) -> bool {
    list.is_none_or(|list| products_of(list).any(|product| !hosts_code(product.service)))
}

/// One kind of service: the code hosts, or the trackers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServiceKind {
    Hosts,
    Trackers,
}

impl ServiceKind {
    pub fn has(self, service: Service) -> bool {
        hosts_code(service) == (self == ServiceKind::Hosts)
    }
}

/// A service as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceShown {
    pub service: Service,
    /// Where the projects' code is on it, or what it is for.
    pub what: Option<String>,
    pub self_hosted: bool,
    pub workspaces: bool,
}

/// Where the projects' code is on a service, in a few words: Kestrel's code is here.
fn where_of(list: &ConnectionList, service: Service) -> Option<String> {
    let t = &words().app.connections.connections_view;
    let place = places_in(list).find(|one| service_of(list, one.product) == Some(service))?;
    let hosted = [
        "https://github.com",
        "https://gitlab.com",
        "https://bitbucket.org",
    ]
    .contains(&place.web_url.as_str());
    Some(if hosted {
        t.here(&place.project)
    } else {
        t.on(&place.project, &hostname_of(&place.web_url))
    })
}

/// The services as the kit lists them, in their order; `what` says what each is for where no project's code is on it.
pub fn services_of(list: &ConnectionList, what: bool) -> Vec<ServiceShown> {
    let t = &words().app.connections.connections_view;
    SERVICES
        .into_iter()
        .filter_map(|service| {
            let mut products = products_of(list)
                .filter(|product| product.service == service)
                .peekable();
            products.peek()?;
            let (self_hosted, workspaces) = products.fold((false, false), |(own, many), one| {
                (own || one.self_hosted, many || one.workspaces == Some(true))
            });
            Some(ServiceShown {
                service,
                what: where_of(list, service).or_else(|| {
                    what.then(|| {
                        if hosts_code(service) {
                            t.what.host
                        } else {
                            t.what.tracker
                        }
                        .to_owned()
                    })
                }),
                self_hosted,
                workspaces,
            })
        })
        .collect()
}

/// A connection as the list shows it: who, and where, when it isn't the hosted service, or in which workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionShown {
    pub id: String,
    pub service: Service,
    pub account: String,
    pub instance: Option<String>,
    pub workspace: Option<String>,
    pub needs_sign_in: bool,
}

pub fn connections_of(list: &ConnectionList) -> Vec<ConnectionShown> {
    connections_in(list)
        .filter_map(|one| {
            let product = products_of(list).find(|option| option.product == one.product)?;
            Some(ConnectionShown {
                id: one.id.clone(),
                service: product.service,
                account: one.account.login.clone(),
                instance: (Some(&one.web_url) != product.hosted_url.as_ref())
                    .then(|| one.web_url.clone()),
                workspace: one
                    .workspace
                    .as_ref()
                    .map(|workspace| workspace.name.clone()),
                needs_sign_in: one.state == ConnectionSummaryState::ReauthRequired,
            })
        })
        .collect()
}

/// How a way signs in.
#[derive(Clone, Debug, PartialEq)]
pub enum WayKind {
    Browser,
    /// gh's or glab's own sign-in, which the way takes.
    Cli(CliSignIn),
    Token,
    /// A company's own server, by the project's remote that named it, or until the person types one.
    Server(Option<ConnectPlace>),
    Site,
    /// A token made for a key of the person's: Trello's.
    Key,
}

/// A step of a way: what it asks, on a screen of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Code,
    Install,
    Approve,
    Cli,
    Server,
    Site,
    Key,
    Make,
    Allow,
    Paste,
    Check,
}

/// A way in.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// Unique among a service's ways.
    pub id: String,
    pub kind: WayKind,
    /// The product it connects. A server's is the service's own-server product until the server answers as another.
    pub product: Product,
    /// Where: the hosted service, a server a remote names, or none until the person types one.
    pub web_url: Option<String>,
    pub steps: Vec<StepKind>,
}

/// The ways in to a service, and the way to a company's own server where one can be added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ways {
    pub ways: Vec<Way>,
    pub server: Option<Way>,
}

/// An address's host: git.halyard.dev; the address itself where it isn't one.
pub fn host_of(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit('@').next().unwrap_or(host).to_lowercase();
    let host = host
        .strip_suffix(":443")
        .filter(|_| url.starts_with("https:"))
        .unwrap_or(&host);
    if host.is_empty() {
        url.to_owned()
    } else {
        host.to_owned()
    }
}

/// A product as the wire names it, in a way's id.
fn product_id(product: Product) -> String {
    serde_json::to_value(product)
        .ok()
        .and_then(|name| name.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A token's steps: made on the service's page, pasted here, and checked.
fn token_steps(product: Product, products: &[&ProductOption]) -> Vec<StepKind> {
    let keyed = products.iter().any(|option| {
        option.product == product && option.token_needs == Some(ProductOptionTokenNeeds::Key)
    });
    if keyed {
        vec![
            StepKind::Key,
            StepKind::Allow,
            StepKind::Paste,
            StepKind::Check,
        ]
    } else {
        vec![StepKind::Make, StepKind::Paste, StepKind::Check]
    }
}

/// A token made for an instance already known: on its page, pasted here, and checked; the way to put right what another
/// way's sign-in can't do.
pub fn token_way(product: Product, web_url: &str, products: &[&ProductOption]) -> Way {
    Way {
        id: format!("token {} {web_url}", product_id(product)),
        kind: if product == Product::Trello {
            WayKind::Key
        } else {
            WayKind::Token
        },
        product,
        web_url: Some(web_url.to_owned()),
        steps: token_steps(product, products),
    }
}

fn browser_way(product: Product, web_url: &str) -> Way {
    Way {
        id: format!("browser {}", product_id(product)),
        kind: WayKind::Browser,
        product,
        web_url: Some(web_url.to_owned()),
        // GitHub's sign-in is its app's, which is then let in to the projects' owner; Linear's and Trello's are approved on
        // a page that comes back here.
        steps: match product {
            Product::Github => vec![StepKind::Code, StepKind::Install, StepKind::Check],
            Product::Linear | Product::Trello => vec![StepKind::Approve, StepKind::Check],
            _ => vec![StepKind::Code, StepKind::Check],
        },
    }
}

fn cli_way(cli: &CliSignIn) -> Way {
    Way {
        id: format!("cli {} {}", product_id(cli.product), cli.web_url),
        product: cli.product,
        web_url: Some(cli.web_url.clone()),
        steps: vec![StepKind::Cli, StepKind::Check],
        kind: WayKind::Cli(cli.clone()),
    }
}

/// A server's walk asks its address first, and makes a token there.
fn server_way(product: Product, place: Option<&ConnectPlace>, products: &[&ProductOption]) -> Way {
    let mut steps = vec![StepKind::Server];
    steps.extend(token_steps(product, products));
    let id = format!("server {}", product_id(product));
    Way {
        id: match place {
            Some(place) => format!("{id} {}", place.web_url),
            None => id,
        },
        kind: WayKind::Server(place.cloned()),
        product,
        web_url: place.map(|place| place.web_url.clone()),
        steps,
    }
}

/// Where the projects' code is on a service, of what connecting it starts from.
pub fn places_of(guide: Option<&ConnectGuide>) -> &[ConnectPlace] {
    guide.map_or(&[], |guide| &guide.places)
}

/// The ways in to a service, in the order they are offered; for a connection signed in `again`, only its own instance, by
/// its own sign-in or a new token.
pub fn ways_of(
    service: Service,
    list: &ConnectionList,
    guide: Option<&ConnectGuide>,
    again: Option<&ConnectionSummary>,
) -> Ways {
    let products: Vec<&ProductOption> = products_of(list).collect();
    let clis: &[CliSignIn] = guide.map_or(&[], |guide| &guide.clis);
    if let Some(again) = again {
        let option = products.iter().find(|one| one.product == again.product);
        let mut ways = Vec::new();
        if option.is_some_and(|option| {
            option.browser_sign_in
                && again.auth != ConnectionSummaryAuth::Token
                && Some(&again.web_url) == option.hosted_url.as_ref()
        }) {
            ways.push(browser_way(again.product, &again.web_url));
        }
        ways.extend(
            clis.iter()
                .filter(|cli| cli.product == again.product && cli.web_url == again.web_url)
                .map(cli_way),
        );
        ways.push(token_way(again.product, &again.web_url, &products));
        return Ways { ways, server: None };
    }
    let mine: Vec<&&ProductOption> = products
        .iter()
        .filter(|option| option.service == service)
        .collect();
    let hosted = mine
        .iter()
        .find_map(|option| Some((**option, option.hosted_url.as_deref()?)));
    let hosted_url = hosted.map(|(_, url)| url);
    let own = mine
        .iter()
        .find(|option| option.self_hosted && option.hosted_url.is_none())
        .or_else(|| mine.iter().find(|option| option.self_hosted));
    let servers: Vec<Way> = places_of(guide)
        .iter()
        .filter(|place| Some(place.web_url.as_str()) != hosted_url)
        .map(|place| server_way(place.product, Some(place), &products))
        .collect();
    let mut ways = Vec::new();
    // GitLab's own servers come first: the code a project names there is where it is.
    if service == Service::Gitlab {
        ways.extend(servers.iter().cloned());
    }
    if let Some((option, url)) = hosted.filter(|(option, _)| option.browser_sign_in) {
        ways.push(browser_way(option.product, url));
    }
    let (at_hosted, elsewhere): (Vec<_>, Vec<_>) = clis
        .iter()
        .partition(|cli| Some(cli.web_url.as_str()) == hosted_url);
    ways.extend(at_hosted.into_iter().map(cli_way));
    // A token made on the hosted service's page; Trello's for a Power-Up key of the person's, beside Althar's app or
    // without it.
    if let Some((option, url)) = hosted {
        ways.push(token_way(option.product, url, &products));
    }
    // gh or glab signed in to a server a remote names is a way to that server too.
    ways.extend(elsewhere.into_iter().map(cli_way));
    if service != Service::Gitlab {
        ways.extend(servers);
    }
    // Jira is reached by its site, Cloud or Data Center alike, which says which it is once it answers.
    if service == Service::Jira && !mine.is_empty() {
        ways.push(Way {
            id: "site".to_owned(),
            kind: WayKind::Site,
            product: Product::JiraCloud,
            web_url: None,
            steps: vec![
                StepKind::Site,
                StepKind::Make,
                StepKind::Paste,
                StepKind::Check,
            ],
        });
    }
    Ways {
        ways,
        server: own
            .filter(|_| service != Service::Jira)
            .map(|own| server_way(own.product, None, &products)),
    }
}

/// The places of a service's code on one instance.
pub fn places_at(places: &[ConnectPlace], product: Product, web_url: &str) -> Vec<ConnectPlace> {
    places
        .iter()
        .filter(|place| place.product == product && place.web_url == web_url)
        .cloned()
        .collect()
}

/// The one owner of these places' repositories: northwind; none where they have several, or none.
pub fn owner_of(places: &[ConnectPlace]) -> Option<String> {
    let mut owners = places
        .iter()
        .flat_map(|place| &place.repositories)
        .map(|path| path.split('/').next().unwrap_or_default());
    let first = owners.next().filter(|owner| !owner.is_empty())?;
    owners.all(|owner| owner == first).then(|| first.to_owned())
}
