//! The calls that stand alone: the model's, a link's or a remote's, a server's, and signing in.

use althar_connectors::credentials::sign_in::{
    DeviceAuthorization, Pkce, SignIn, TokenSet, authorize_url,
};
use althar_connectors::http::{
    Headers, failure_of, graphql_failure, message_of, without_trailing_slashes,
};
use althar_connectors::model::{Issue, IssueChange, IssueQuery, TrackerCapabilities, page_at};
use althar_connectors::products::{
    KnownHosts, identify, jira_cloud_site_of, links_in, looks_like_jira, new_pull_request_link,
    parse_link, parse_remote,
};
use althar_connectors::secret::Secret;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::replay::{Play, Stage, Step, credential, ended, ok, read};

/// The calls that are of no adapter.
pub struct Alone(pub Stage);

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

impl Play for Alone {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        Box::pin(async move {
            let input = &step.input;
            match step.call.as_str() {
                "parseRemote" => ok(parse_remote(text(&input[0]))),
                "parseLink" => ok(parse_link(text(&input[0]), &known(input.get(1)))),
                "looksLikeJira" => ok(looks_like_jira(text(&input[0]))),
                "linksIn" => ok(links_in(text(&input[0]))),
                "newPullRequestLink" => ok(new_pull_request_link(
                    text(&input[0]),
                    text(&input[1]),
                    text(&input[2]),
                    &known(input.get(3)),
                )),
                "authorizationOf" => ok(credential(&input[0]).authorization().told()),
                "identify" => ok(identify(&self.0, read(&input[0]), text(&input[1])).await),
                "jiraCloudSiteOf" => ok(jira_cloud_site_of(&self.0, text(&input[0])).await),
                "filtersOf" => ok(read::<IssueQuery>(&input[0]).filters()),
                "issueMatches" => {
                    let account = input.get(2).and_then(|account| account["id"].as_str());
                    ok(read::<IssueQuery>(&input[1]).matches(&read(&input[0]), account))
                }
                "pageAt" => {
                    let issues: Vec<Issue> = read(&input[0]);
                    let (cursor, limit) = (input[1]["cursor"].as_str(), read(&input[1]["limit"]));
                    ok(page_at(&issues, cursor, limit))
                }
                "splitForCreate" => {
                    let can: TrackerCapabilities = read(&input[0]);
                    let change: IssueChange = read(&input[1]);
                    let (on_create, after) = change.split_for_create(&can.creates);
                    Some(json!({ "ok": { "onCreate": on_create, "after": after } }))
                }
                "unfindable" => {
                    let can: TrackerCapabilities = read(&input[0]);
                    ok(can.unfindable(&read(&input[1])))
                }
                "withoutTrailingSlashes" => ok(without_trailing_slashes(text(&input[0]))),
                "messageOf" => ok(message_of(text(&input[0]), text(&input[1]))),
                "failureOf" => {
                    let headers = input[2].as_object().expect("headers").iter();
                    let headers: Headers =
                        headers.map(|(name, value)| (name, text(value))).collect();
                    let now = input.get(4).and_then(Value::as_i64).expect("a time");
                    failed(&failure_of(
                        read(&input[0]),
                        read(&input[1]),
                        &headers,
                        text(&input[3]),
                        now,
                        None,
                    ))
                }
                "graphqlFailure" => {
                    use althar_connectors::shape::Shape as _;
                    let error =
                        althar_connectors::http::GraphqlError::fits(&input[1]).expect("an error");
                    failed(&graphql_failure(read(&input[0]), &error, read(&input[2])))
                }
                _ => self.sign_in(step).await,
            }
        })
    }
}

/// A failure that is itself what a call gives.
fn failed(failure: &impl crate::replay::Failed) -> Option<Value> {
    Some(json!({ "ok": failure.kept() }))
}

/// The hosts a call is given, or the hosted services' own.
fn known(hosts: Option<&Value>) -> KnownHosts {
    hosts.map_or_else(althar_connectors::products::hosted, read)
}

fn tokens(set: TokenSet) -> Value {
    json!({
        "accessToken": set.access_token.told(),
        "refreshToken": set.refresh_token.as_ref().map(Secret::told),
        "expiresAt": set.expires_at,
        "scope": set.scope,
    })
}

/// What a service asks beside the rest in its page's address.
fn extra(kept: &Value) -> Vec<(&str, &str)> {
    let pairs = kept.as_object().into_iter().flatten();
    pairs
        .map(|(name, value)| (name.as_str(), text(value)))
        .collect()
}

fn pkce(kept: &Value) -> Pkce {
    Pkce {
        verifier: Secret::new(text(&kept["verifier"])),
        challenge: text(&kept["challenge"]).to_owned(),
        state: text(&kept["state"]).to_owned(),
    }
}

impl Alone {
    async fn sign_in(&self, step: &Step) -> Option<Value> {
        let input = &step.input[0];
        let given = |name: &str| input[name].as_str();
        let service = || SignIn {
            product: read(&input["product"]),
            fetch: std::sync::Arc::new(self.0.clone()),
            clock: self.0.clock.shared(),
            client_id: given("clientId").expect("a client").to_owned(),
        };
        match step.call.as_str() {
            "startDeviceFlow" => {
                let begun = service()
                    .start_device_flow(given("codeUrl")?, given("scope"))
                    .await
                    .map(|code| {
                        json!({
                            "deviceCode": code.device_code.told(),
                            "userCode": code.user_code,
                            "verificationUri": code.verification_uri,
                            "verificationUriComplete": code.verification_uri_complete,
                            "expiresAt": code.expires_at,
                            "interval": code.interval,
                        })
                    });
                ended(begun)
            }
            "awaitDeviceFlow" => {
                let code = &input["authorization"];
                let code = DeviceAuthorization {
                    device_code: Secret::new(text(&code["deviceCode"])),
                    user_code: text(&code["userCode"]).to_owned(),
                    verification_uri: text(&code["verificationUri"]).to_owned(),
                    verification_uri_complete: None,
                    expires_at: text(&code["expiresAt"]).to_owned(),
                    interval: read(&code["interval"]),
                };
                let signed_in = service().await_device_flow(given("tokenUrl")?, &code).await;
                ended(signed_in.map(tokens))
            }
            "refreshToken" => {
                let spent = Secret::new(given("refreshToken")?);
                ended(
                    service()
                        .refresh_token(given("tokenUrl")?, &spent)
                        .await
                        .map(tokens),
                )
            }
            "exchangeCode" => {
                let exchanged = service()
                    .exchange_code(
                        given("tokenUrl")?,
                        given("redirectUri")?,
                        &Secret::new(given("code")?),
                        &pkce(&input["pkce"]),
                    )
                    .await;
                ended(exchanged.map(tokens))
            }
            "authorizeUrl" => ok(authorize_url(
                given("authorizeUrl")?,
                given("clientId")?,
                given("redirectUri")?,
                given("scope")?,
                &pkce(&input["pkce"]),
                &extra(&input["extra"]),
            )),
            _ => None,
        }
    }
}
