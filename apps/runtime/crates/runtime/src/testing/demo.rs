//! Every service, for seeing the walks in on a demo profile (`ALTHAR_FAKE_CONNECTORS=demo`; `demoConnectors`,
//! apps/desktop/src/runtime/fakeConnectors.ts): each answered by a fake on its own hosted address, which no network reaches,
//! with the accounts of the people in the design's world. gh is signed in to github.com and glab to gitlab.com; a company's
//! GitLab answers at git.halyard.dev, and Jira at northwind.atlassian.net. Linear has two workspaces, Northwind and, for a
//! key with `halyard` in it, Halyard, side by side (ADR-059). A GitHub token with `readonly` in it can't open pull requests
//! the first time it is checked; a tracker's token with `old` in it ran out. Given `ALTHAR_TRELLO_CLIENT_ID`, Trello signs in
//! through Althar's app in the browser, whose page comes back to the loopback address as Atlassian's would.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use althar_connectors::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState, SignedInBy,
};
use althar_connectors::credentials::{AdapterOptions, Credential};
use althar_connectors::errors::Reason;
use althar_connectors::http::{Fetch, Headers, NoReply, Request, Response};
use althar_connectors::json::Num;
use althar_connectors::model::{Account, Product, Workspace};
use althar_connectors::products::{Adapter, available};
use althar_connectors::testing::{FakeFailure, FakeService, FakeServiceOptions, routed};
use althar_rt_place::connections::{
    Apps, Checks, CliTokens, CliTool, CliUnanswered, Connectors, Makes, Offered,
};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use serde_json::json;

use super::connectors::NoCopies;
use super::is_faked;

/// gh's own sign-in, and glab's.
const GH: &str = "made-up-sign-in-of-gh";
const GLAB: &str = "made-up-sign-in-of-glab";

/// The demo's services.
pub struct Demo {
    services: HashMap<Product, Arc<FakeService>>,
    /// Linear's other workspace, which a key with `halyard` in it signs in to.
    halyard: Arc<FakeService>,
    /// Tokens checked once, so a token changed on its page reads as changed when checked again.
    checked: Mutex<HashSet<String>>,
}

fn fake(
    product: Product,
    login: &str,
    repositories: &[[&str; 2]],
    workspace: Option<(&str, &str)>,
) -> Arc<FakeService> {
    let id = workspace.map_or_else(|| login.to_owned(), |(key, _)| format!("{login}@{key}"));
    let service = FakeService::new(FakeServiceOptions {
        account: Some(Account {
            id,
            login: login.to_owned(),
            name: None,
            workspace: workspace.map(|(key, name)| Workspace {
                key: key.to_owned(),
                name: name.to_owned(),
            }),
        }),
        ..FakeServiceOptions::of(product)
    });
    for path in repositories {
        service.add_repository(path);
    }
    Arc::new(service)
}

/// A tracker a token ran out for: who it signs in as is refused each time it is asked.
fn ran_out(product: Product) -> Arc<FakeService> {
    let itself: Arc<OnceLock<Weak<FakeService>>> = Arc::default();
    let known = itself.clone();
    let service = Arc::new(FakeService::new(FakeServiceOptions {
        waits_for: Some(Arc::new(move |method| {
            let service = known.get().and_then(Weak::upgrade);
            if let Some(service) = service.filter(|_| method == "account") {
                let failure = FakeFailure {
                    status: Some(401),
                    message: Some("Unauthorized".to_owned()),
                    ..FakeFailure::default()
                };
                service.fail_next("account", Reason::Unauthorized, failure);
            }
            Box::pin(async {})
        })),
        ..FakeServiceOptions::of(product)
    }));
    let _ = itself.set(Arc::downgrade(&service));
    service
}

impl Demo {
    /// Whether a test's environment asks for it.
    pub fn is_asked(text: &impl Fn(&str) -> Option<String>) -> bool {
        is_faked(text) && text("ALTHAR_FAKE_CONNECTORS").as_deref() == Some("demo")
    }

    /// It, as it starts.
    pub fn new() -> Arc<Self> {
        let northwind = Some(("northwind", "Northwind"));
        let kestrel = [["northwind", "kestrel-api"], ["northwind", "kestrel-web"]];
        let gateway = [["halyard", "gateway"]];
        let tessera = [["tessera-studio", "tessera-app"]];
        let services = [
            (
                Product::GitHub,
                fake(Product::GitHub, "balazs", &kestrel, None),
            ),
            (
                Product::GitLab,
                fake(Product::GitLab, "balazs.k", &gateway, None),
            ),
            (
                Product::BitbucketCloud,
                fake(
                    Product::BitbucketCloud,
                    "balazs@tessera.studio",
                    &tessera,
                    None,
                ),
            ),
            (
                Product::BitbucketDataCenter,
                fake(Product::BitbucketDataCenter, "balazs", &[], None),
            ),
            (
                Product::Linear,
                fake(Product::Linear, "balazs", &[], northwind),
            ),
            (
                Product::JiraCloud,
                fake(Product::JiraCloud, "balazs@northwind.io", &[], None),
            ),
            (
                Product::JiraDataCenter,
                fake(Product::JiraDataCenter, "balazs", &[], None),
            ),
            (Product::Trello, fake(Product::Trello, "balazsk", &[], None)),
            (
                Product::ClickUp,
                fake(Product::ClickUp, "balazs", &[], None),
            ),
        ];
        Arc::new(Self {
            services: services.into(),
            halyard: fake(Product::Linear, "balazs", &[], Some(("halyard", "Halyard"))),
            checked: Mutex::default(),
        })
    }

    /// The fake a token signs in to: Linear's by its workspace, every other product's own.
    fn service(&self, product: Product, token: &str) -> Arc<FakeService> {
        if product == Product::Linear && token.contains("halyard") {
            return self.halyard.clone();
        }
        self.services[&product].clone()
    }

    fn adapter(self: &Arc<Self>, product: Product, options: AdapterOptions) -> Adapter {
        let own = self.services[&product].adapter();
        if own.host.is_some() {
            return own;
        }
        let (demo, expired) = (self.clone(), ran_out(product));
        let by_token = routed(move |token| {
            if token.contains("old") {
                expired.clone()
            } else {
                demo.service(product, token)
            }
        });
        Adapter {
            host: None,
            tracker: Some(Arc::new(by_token.tracker(options.credentials))),
        }
    }

    /// A product's check, as its service would answer on the demo's world.
    async fn access(&self, product: Product, input: AccessInput) -> AccessReport {
        let token = input.credential.token().told().to_owned();
        let report = self.service(product, &token).access(&input).await;
        let first = {
            let mut checked = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
            checked.insert(token.clone())
        };
        let host = input.web_url.split("://").nth(1).unwrap_or_default();
        let host = host.split('/').next().unwrap_or_default();
        let found = |need, fact: &str| AccessLine {
            fact: Some(fact.to_owned()),
            ..AccessLine::new(need, AccessState::Ok)
        };
        let mut lines = Vec::new();
        if !input.hosted && matches!(product, Product::GitLab | Product::BitbucketDataCenter) {
            lines.push(found(AccessNeed::Server, host));
        }
        if matches!(product, Product::JiraCloud | Product::JiraDataCenter) {
            lines.push(found(AccessNeed::Site, host));
        }
        if let (Product::Trello, Credential::App { key, .. }) = (product, &input.credential) {
            let key = key.told();
            let end = &key[key.len().saturating_sub(4)..];
            lines.push(found(AccessNeed::Key, &format!("····{end}")));
        }
        for said in report.lines {
            lines.push(match said.need {
                AccessNeed::Reach if said.state == AccessState::Ok => AccessLine {
                    fact: match product {
                        Product::GitLab => Some("Developer".to_owned()),
                        Product::BitbucketCloud => Some("write".to_owned()),
                        _ => said.fact,
                    },
                    ..said
                },
                AccessNeed::Read => AccessLine {
                    count: Some(Num(match product {
                        Product::Trello => 4.0,
                        Product::Linear => 3.0,
                        _ => 6.0,
                    })),
                    ..said
                },
                AccessNeed::Changes
                    if product == Product::GitHub && token.contains("readonly") && first =>
                {
                    let url = "https://github.com/settings/personal-access-tokens";
                    AccessLine {
                        reason: Some(AccessReason::Permission {
                            permission: "Pull requests".to_owned(),
                            url: Some(url.to_owned()),
                        }),
                        ..AccessLine::new(AccessNeed::Changes, AccessState::No)
                    }
                }
                _ => said,
            });
        }
        let pasted = input.auth == SignedInBy::Token && token.starts_with("github_pat_");
        let expires_at = match product {
            Product::GitHub if pasted => Some("2027-01-08T00:00:00.000Z"),
            Product::GitLab => Some("2026-12-31T00:00:00.000Z"),
            _ => None,
        };
        // gh's sign-in is an OAuth token, which says its scopes.
        let scopes = ["repo", "workflow", "read:org", "gist"].map(str::to_owned);
        AccessReport {
            lines,
            expires_at: expires_at.map(str::to_owned),
            scopes: if token == GH {
                Some(scopes.into())
            } else {
                report.scopes
            },
            ..report
        }
    }

    /// Every service, as what there is to connect to.
    pub fn connectors(self: &Arc<Self>, given: &Apps) -> Connectors {
        // Trello's sign-in through Althar's app where the run gives its id, as a build given one does; every other service's
        // by a token.
        let trello = given.client_ids.get(&Product::Trello).cloned();
        let apps = Apps {
            client_ids: (trello.into_iter().map(|id| (Product::Trello, id))).collect(),
            github: None,
        };
        let offered = |info: &'static _| {
            let info: &'static althar_connectors::products::ProductInfo = info;
            let product = info.product;
            let (made, asked) = (self.clone(), self.clone());
            let make: Makes = Arc::new(move |options| made.adapter(product, options));
            let access: Checks = Arc::new(move |input| {
                let demo = asked.clone();
                Box::pin(async move { demo.access(product, input).await })
            });
            Offered {
                info: *info,
                make: Some(make),
                access: Some(access),
            }
        };
        Connectors {
            products: available().map(offered).collect(),
            callback_port: 0,
            ..Connectors::live(apps, Arc::new(Answers), Arc::new(Clis), Arc::new(NoCopies))
        }
    }
}

/// What the demo's servers answer, asked without signing in.
struct Answers;

impl Fetch for Answers {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        let whole = |status, headers: Headers, body: serde_json::Value| {
            Ok(Response::whole(status, headers, body.to_string()))
        };
        let answered = match request.url.as_str() {
            // Atlassian's token endpoint, for Trello's sign-in through Althar's app: a token for every scope it asks, renewed
            // for an hour.
            "https://auth.atlassian.com/oauth/token" => whole(
                200,
                Headers::default(),
                json!({
                    "access_token": "trello-oauth-demo",
                    "refresh_token": "trello-refresh-demo",
                    "expires_in": 3_600,
                    "scope": "read:board:trello write:board:trello read:member:trello offline_access",
                }),
            ),
            "https://git.halyard.dev/api/v4/version" => whole(
                401,
                Headers::from_iter([("x-gitlab-meta", "{}")]),
                json!({ "message": "401 Unauthorized" }),
            ),
            "https://northwind.atlassian.net/rest/api/2/serverInfo" => whole(
                200,
                Headers::default(),
                json!({
                    "deploymentType": "Cloud",
                    "baseUrl": "https://northwind.atlassian.net",
                    "version": "1001.0.0",
                    "versionNumbers": [1001, 0, 0],
                }),
            ),
            _ => Err(NoReply("Error: The demo reaches no network")),
        };
        Box::pin(async move { answered })
    }
}

/// gh and glab, each signed in to its own service.
struct Clis;

impl CliTokens for Clis {
    fn token<'a>(
        &'a self,
        tool: CliTool,
        host: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        let token = match (tool, host) {
            (CliTool::Gh, "github.com") => Some(GH),
            (CliTool::Glab, "gitlab.com") => Some(GLAB),
            _ => None,
        };
        Box::pin(async move { Ok(token.map(Secret::new)) })
    }
}
