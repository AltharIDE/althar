//! What each product is, as data: before it is connected, what its host does its own way, and what its adapters can do.

use althar_connectors::model::Product;
use althar_connectors::products::{Beside, Browser, SentAs, TokenMade, address_of, info_of};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::replay::{Play, Step, ok, read};

/// What the products say.
pub struct Facts;

impl Play for Facts {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        let product = || read::<Product>(&step.input[0]);
        let web_url = || step.input[1].as_str().expect("an address");
        let said = match step.call.as_str() {
            "factsOf" => ok(facts_of(product())),
            "pagesOf" => ok(pages_of(product(), web_url(), &step.input[2])),
            _ => None,
        };
        Box::pin(std::future::ready(said))
    }
}

fn facts_of(product: Product) -> Value {
    let info = info_of(product);
    let hosted = info
        .hosted
        .map(|hosted| json!({ "webUrl": hosted.web_url, "apiUrl": hosted.api_url }));
    let browser = info.browser.map(|browser| match browser {
        Browser::Device { scope, .. } => {
            let mut said = json!({ "kind": "device" });
            if let Some(scope) = scope {
                said["scope"] = json!(scope);
            }
            said
        }
        Browser::Pkce {
            authorize_url,
            token_url,
            scope,
        } => json!({
            "kind": "pkce", "authorizeUrl": authorize_url, "tokenUrl": token_url, "scope": scope,
        }),
    });
    let token = info.token;
    let kind = match token.kind {
        SentAs::Bearer => "bearer",
        SentAs::Key => "key",
        SentAs::Basic => "basic",
        SentAs::App => "app",
    };
    let needs = token.needs.map(|needs| match needs {
        Beside::Email => "email",
        Beside::Key => "key",
    });
    let checks = token.key_checks.iter();
    let checks = checks.map(|check| json!({ "pattern": check.pattern, "says": check.says }));
    json!({
        "service": info.service,
        "name": info.name,
        "host": info.host,
        "tracker": info.tracker,
        "hosted": hosted,
        "selfHosted": info.self_hosted,
        "workspaces": info.workspaces,
        "paced": info.paced,
        "browser": browser,
        "token": { "kind": kind, "needs": needs, "prefixes": token.prefixes, "helpForKey": token.help_for_key },
        "keyChecks": checks.collect::<Vec<_>>(),
    })
}

fn pages_of(product: Product, web_url: &str, made: &Value) -> Value {
    let info = info_of(product);
    let made = TokenMade {
        name: made["name"].as_str().expect("a name"),
        owner: made["owner"].as_str(),
    };
    let device = match info.browser {
        Some(Browser::Device {
            code_url,
            token_url,
            ..
        }) => Some([code_url(web_url), token_url(web_url)]),
        _ => None,
    };
    json!({
        "address": address_of(info, web_url),
        "api": (info.api_for)(web_url),
        "page": (info.token.page)(web_url, made),
        "settings": (info.token.settings)(web_url),
        "device": device,
    })
}
