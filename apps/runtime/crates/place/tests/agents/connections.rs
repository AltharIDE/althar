//! Connections, step by step as the TypeScript's vectors do them (packages/runtime/tests/connections/
//! connectionVectors.test.ts): every product's own adapter and check over a network each case answers for, gh and glab as
//! the case says, and the keychain read whole.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::code_hosts::branch_copy::{CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::errors::ConnectorFailed;
use althar_connectors::http::{Fetch, Headers, NoReply, Request, Response};
use althar_connectors::model::{Product, Service, Workspace};
use althar_git::Git;
use althar_git::environment::Environment;
use althar_rt_place::connections::{
    Apps, By, CliTokens, CliTool, CliUnanswered, ConnectionError, ConnectionInfo, Connections,
    Connectors, HostOf, Parts, Pasted, Place, PushCause, SignInAt, SignInStart, SignInState, State,
    TakenFrom, WhyEnded,
};
use althar_rt_place::secrets::{Secrets, SecretsUnavailable};
use althar_rt_store::{ActError, ReadError};
use althar_web::Secret;
use futures_util::future::{BoxFuture, join_all};
use serde_json::{Value, json};

use crate::support::{Ground, PERSON, numbers, said, same, vectors};

/// The network, the tools and the keychain of a case, as it says them.
#[derive(Default)]
pub struct World {
    pub routes: Mutex<Value>,
    pub clis: Mutex<Value>,
    /// How many times each list was read from.
    pub read: Mutex<HashMap<String, usize>>,
    pub sent: Mutex<Vec<String>>,
    pub keychain: Mutex<BTreeMap<String, String>>,
    /// Told as a secret is put in the keychain.
    pub kept: tokio::sync::Notify,
    pub away: Mutex<Option<String>>,
    /// What waits to be let on, by what it is of: a token on its way to its service, or to the keychain.
    pub holds: Mutex<HashMap<&'static str, Arc<Held>>>,
}

/// Something held on its way, until it is let on.
#[derive(Default)]
pub struct Held {
    pub came: tokio::sync::Notify,
    pub on: tokio::sync::Notify,
}

impl World {
    /// Holds the next that carries a token, as `sent <token>` to the network or `kept <token>` to the keychain.
    pub fn hold(&self, what: &'static str) -> Arc<Held> {
        let held = Arc::<Held>::default();
        self.holds.lock().unwrap().insert(what, held.clone());
        held
    }

    async fn passes(&self, way: &str, carries: &str) {
        let held = {
            let mut holds = self.holds.lock().unwrap();
            let is = |of: &&str| of.strip_prefix(way).is_some_and(|of| carries.contains(of));
            let of = holds.keys().copied().find(is);
            of.and_then(|of| holds.remove(of))
        };
        if let Some(held) = held {
            held.came.notify_one();
            held.on.notified().await;
        }
    }

    /// The next of a list that is said in turn, the last from there on.
    fn next(&self, name: &str, says: &Value) -> Value {
        let all = says.as_array().unwrap();
        let mut read = self.read.lock().unwrap();
        // A list is its own each time the case says one.
        let at = read.entry(name.to_owned()).or_default();
        *at += 1;
        all[(*at - 1).min(all.len() - 1)].clone()
    }

    fn answers(&self, request: &Request) -> Response {
        let signed = request
            .authorization
            .as_ref()
            .map(|by| by.told().to_owned());
        let on = format!("{} {}", request.method, request.url);
        let body = request.body.as_deref().unwrap_or_default();
        let body = match String::from_utf8_lossy(body) {
            none if none.is_empty() => String::new(),
            said => format!(" {said}"),
        };
        let as_ = signed.as_ref().map(|by| format!(" as {by}"));
        let as_ = as_.unwrap_or_default();
        self.sent.lock().unwrap().push(format!("{on}{as_}{body}"));
        let token = signed.unwrap_or_default();
        let token = token
            .split_once(' ')
            .map_or(token.as_str(), |(_, token)| token);
        let routes = self.routes.lock().unwrap();
        let mut each = routes.as_array().unwrap().iter().enumerate();
        let route = each.find(|(_, one)| {
            one["on"] == on.as_str() && one.get("token").is_none_or(|only| only == token)
        });
        let answer = match route {
            None => json!({ "status": 404, "json": { "message": "Not Found" } }),
            Some((at, route)) => self.next(&format!("route {at}"), &route["says"]),
        };
        let json = answer.get("json").cloned().unwrap_or(json!({}));
        let mut headers = Headers::from_iter([("content-type", "application/json")]);
        for (name, value) in answer["headers"].as_object().into_iter().flatten() {
            headers.add(name, value.as_str().unwrap());
        }
        let status = answer["status"].as_u64().unwrap_or(200);
        Response::whole(status.try_into().unwrap(), headers, json.to_string())
    }

    fn here<T>(&self, work: impl FnOnce(&mut BTreeMap<String, String>) -> T) -> Keychain<T> {
        match self.away.lock().unwrap().clone() {
            None => Ok(work(&mut self.keychain.lock().unwrap())),
            Some(reason) => Err(SecretsUnavailable {
                reason,
                keyring: false,
                unreadable: false,
            }),
        }
    }
}

type Keychain<T> = Result<T, SecretsUnavailable>;

struct Net(Arc<World>);

impl Fetch for Net {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        let by = request
            .authorization
            .as_ref()
            .map(|by| by.told().to_owned());
        let answer = self.0.answers(&request);
        Box::pin(async move {
            tokio::task::yield_now().await;
            self.0.passes("sent ", &by.unwrap_or_default()).await;
            Ok(answer)
        })
    }
}

struct Clis(Arc<World>);

impl CliTokens for Clis {
    fn token<'a>(
        &'a self,
        tool: CliTool,
        host: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        Box::pin(async move {
            let name = format!("{tool} {host}");
            let clis = self.0.clis.lock().unwrap().clone();
            let Some(says) = clis.get(&name) else {
                return Ok(None);
            };
            match self.0.next(&name, says) {
                Value::Bool(_) => Err(CliUnanswered {
                    tool,
                    why: "SIGTERM".to_owned(),
                }),
                says => Ok(says.as_str().map(Secret::new)),
            }
        })
    }
}

struct Kept(Arc<World>);

impl Secrets for Kept {
    fn set<'a>(&'a self, name: &'a str, value: Secret) -> BoxFuture<'a, Keychain<()>> {
        Box::pin(async move {
            self.0.passes("kept ", value.told()).await;
            self.0.here(|all| {
                all.insert(name.to_owned(), value.told().to_owned());
                self.0.kept.notify_one();
            })
        })
    }

    fn get<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Keychain<Option<Secret>>> {
        let got = self.0.here(|all| all.get(name).map(Secret::new));
        Box::pin(async move { got })
    }

    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Keychain<()>> {
        let removed = self.0.here(|all| {
            all.remove(name);
        });
        Box::pin(async move { removed })
    }
}

struct NoCopies;

impl MergeInCopy for NoCopies {
    fn merge(&self, _: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        unreachable!("no case merges")
    }
}

/// A case under way.
pub struct Case {
    pub ground: Ground,
    pub world: Arc<World>,
    pub connections: Connections,
    /// What its connections stand on.
    pub parts: Parts,
    flows: Mutex<Vec<String>>,
}

fn text(step: &Value, name: &str) -> Option<String> {
    step[name].as_str().map(str::to_owned)
}

fn product(step: &Value) -> Product {
    Product::from_text(step["product"].as_str().unwrap()).unwrap()
}

fn service(step: &Value) -> Service {
    Service::from_text(step["service"].as_str().unwrap()).unwrap()
}

pub fn by() -> By {
    By {
        actor_id: PERSON.to_owned(),
        cause: None,
    }
}

fn workspace(workspace: Option<&Workspace>) -> Value {
    serde_json::to_value(workspace).unwrap()
}

pub fn info(of: &ConnectionInfo) -> Value {
    json!({
        "id": of.id,
        "product": of.product,
        "name": of.name,
        "webUrl": of.web_url,
        "account": { "id": of.account_id, "login": of.login, "name": of.account_name },
        "auth": of.auth,
        "state": if of.state == State::Ready { "ready" } else { "reauth_required" },
        "workspace": workspace(of.workspace.as_ref()),
    })
}

fn place(of: &Place) -> Value {
    json!({
        "product": of.product,
        "webUrl": of.web_url,
        "project": of.project,
        "remote": of.remote,
        "repositories": of.repositories,
    })
}

fn failed(of: &ConnectorFailed) -> Value {
    json!({ "failed": of.reason, "message": of.message, "status": of.status })
}

fn failure(error: &ConnectionError) -> Value {
    match error {
        ConnectionError::Failed(of) => failed(of),
        ConnectionError::Secrets(away) => json!({ "secrets": away.reason }),
        ConnectionError::OtherAccount(of) => {
            json!({ "login": of.login, "expected": of.expected })
        }
        ConnectionError::WouldLoseReach(of) => {
            json!({ "message": of.message, "install": of.install })
        }
        ConnectionError::CliSignedOut { tool, host } => {
            json!({ "signedOut": tool.as_str(), "host": host })
        }
        ConnectionError::CliElsewhere { tool, address } => {
            json!({ "elsewhere": tool.as_str(), "address": address })
        }
        ConnectionError::CliUnanswered(of) => {
            json!({ "error": "CliUnanswered", "words": format!("CliUnanswered: {of}") })
        }
        ConnectionError::NotConnected { product } => json!({ "notConnected": product }),
        ConnectionError::SignInUnavailable { product } => json!({ "unavailable": product }),
        ConnectionError::Act(ActError::Read(ReadError::NotFound { kind, .. })) => {
            json!({ "notFound": kind })
        }
        other => json!({ "error": other.to_string() }),
    }
}

/// Waits for what the runtime does by itself, a moment at a time, and gives up rather than hang.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..2000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{what} never came");
}

impl Case {
    pub async fn of(given: &Value) -> Self {
        Self::with(given, |_| {}).await
    }

    /// One whose services are a test's own, as `theirs` puts them.
    pub async fn with(given: &Value, theirs: impl FnOnce(&mut Connectors)) -> Self {
        let ground = Ground::of(given).await;
        let world = Arc::new(World::default());
        *world.routes.lock().unwrap() = given.get("routes").cloned().unwrap_or(json!([]));
        *world.clis.lock().unwrap() = given.get("clis").cloned().unwrap_or(json!({}));
        for (name, holds) in given["keychain"].as_object().into_iter().flatten() {
            let holds = holds.as_str().unwrap().to_owned();
            let mut keychain = world.keychain.lock().unwrap();
            keychain.insert(name.clone(), holds);
        }
        let ids = given["clientIds"].as_object().into_iter().flatten();
        let apps = Apps {
            client_ids: ids
                .map(|(product, id)| {
                    let id = id.as_str().unwrap().to_owned();
                    (Product::from_text(product).unwrap(), id)
                })
                .collect(),
            github: text(given, "appSlug"),
        };
        let fetch = Arc::new(Net(world.clone()));
        let clis = Arc::new(Clis(world.clone()));
        let mut connectors = Connectors {
            callback_port: 0,
            ..Connectors::live(apps, fetch, clis, Arc::new(NoCopies))
        };
        theirs(&mut connectors);
        let base = &ground.base;
        let variables = base.computer.env.iter();
        let variables = variables.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let git = Git::new(althar_git::Parts {
            spawner: base.spawner.clone(),
            clock: ground.clock.shared(),
            opened: base.after_open.clone(),
            environment: Environment::of(variables),
        });
        let parts = Parts {
            ledger: base.ledger.clone(),
            reads: base.reads.clone(),
            instance: base.instance.clone(),
            secrets: Arc::new(Kept(world.clone())),
            connectors: Arc::new(connectors),
            git,
            background: base.background.clone(),
            scope: base.scope.clone(),
            after_open: base.after_open.clone(),
        };
        let connections = Connections::begin(parts.clone()).await;
        base.background.settled().await;
        world.sent.lock().unwrap().clear();
        Self {
            ground,
            world,
            connections,
            parts,
            flows: Mutex::default(),
        }
    }

    async fn connection(&self, at: &Value) -> String {
        let at = usize::try_from(at.as_u64().unwrap()).unwrap();
        let all = self
            .ground
            .rows("SELECT id FROM connections ORDER BY rowid")
            .await;
        let nowhere = format!("conn_{}99", "0".repeat(30));
        all[at][0].as_str().map_or(nowhere, str::to_owned)
    }

    async fn again(&self, step: &Value) -> Option<String> {
        match step.get("again") {
            Some(at) => Some(self.connection(at).await),
            None => None,
        }
    }

    fn flow(&self, step: &Value) -> String {
        let at = usize::try_from(step["flow"].as_u64().unwrap()).unwrap();
        let flows = self.flows.lock().unwrap();
        flows.get(at).cloned().unwrap_or("none".to_owned())
    }

    fn waits(&self) -> bool {
        let flows = self.flows.lock().unwrap();
        let mut states = flows.iter().map(|flow| self.connections.sign_in(flow));
        states.any(|state| matches!(state, Ok(SignInState::Waiting)))
    }

    /// The clock moved on, until as much was sent as the vector says.
    async fn advance(&self, ms: u64, sent: usize) {
        if self.waits() {
            until("the sleep", || self.ground.clock.sleeping() > 0).await;
        }
        self.ground.clock.advance(Duration::from_millis(ms)).await;
        let there = || self.world.sent.lock().unwrap().len() >= sent;
        until("what is sent", there).await;
        self.ground.base.background.settled().await;
    }

    fn take<'a>(
        &'a self,
        step: &'a Value,
        sent: usize,
    ) -> BoxFuture<'a, Result<Value, ConnectionError>> {
        Box::pin(self.taken(step, sent))
    }

    async fn taken(&self, step: &Value, sent: usize) -> Result<Value, ConnectionError> {
        let all = &self.connections;
        Ok(match step["do"].as_str().unwrap() {
            "routes" => {
                *self.world.routes.lock().unwrap() = step["routes"].clone();
                self.world.read.lock().unwrap().clear();
                Value::Null
            }
            "clis" => {
                *self.world.clis.lock().unwrap() = step["clis"].clone();
                let mut read = self.world.read.lock().unwrap();
                read.retain(|name, _| name.starts_with("route "));
                Value::Null
            }
            "token" => {
                let pasted = Pasted {
                    product: product(step),
                    web_url: text(step, "webUrl"),
                    user: text(step, "user"),
                    key: text(step, "key").map(Secret::new),
                    token: Secret::new(text(step, "token").unwrap()),
                    connection_id: self.again(step).await,
                };
                info(&all.connect_token(pasted, by()).await?)
            }
            "cli" => {
                let from = TakenFrom {
                    product: product(step),
                    web_url: text(step, "webUrl").unwrap(),
                    connection_id: self.again(step).await,
                };
                info(&all.connect_cli(from, by()).await?)
            }
            "sign in" => {
                let at = SignInAt {
                    product: product(step),
                    web_url: text(step, "webUrl"),
                    connection_id: self.again(step).await,
                };
                let begun = all.start_sign_in(at, PERSON.to_owned()).await?;
                self.flows.lock().unwrap().push(begun.flow_id.clone());
                match begun.start {
                    SignInStart::Device {
                        user_code,
                        verification_uri,
                        expires_at,
                    } => json!({
                        "flowId": begun.flow_id,
                        "kind": "device",
                        "userCode": user_code,
                        "verificationUri": verification_uri,
                        "expiresAt": expires_at,
                    }),
                    SignInStart::Browser { url } => {
                        let (page, query) = url.split_once('?').unwrap();
                        let own = ["state=", "code_challenge=", "redirect_uri="];
                        let query = query.split('&');
                        let query = query.filter(|one| !own.iter().any(|own| one.starts_with(own)));
                        let query: Vec<&str> = query.collect();
                        json!({ "kind": "browser", "url": format!("{page}?{}", query.join("&")) })
                    }
                }
            }
            "flow" => {
                let flow = self.flow(step);
                if step["ended"] == true {
                    let over = || !matches!(all.sign_in(&flow), Ok(SignInState::Waiting));
                    until("its end", over).await;
                }
                match all.sign_in(&flow)? {
                    SignInState::Waiting => json!({ "state": "waiting" }),
                    SignInState::Done { connection_id } => {
                        json!({ "state": "done", "connectionId": connection_id })
                    }
                    SignInState::Ended {
                        reason,
                        message,
                        install,
                    } => {
                        let reason = match reason {
                            WhyEnded::Denied => "denied",
                            WhyEnded::Expired => "expired",
                            WhyEnded::Failed => "failed",
                        };
                        let mut ended =
                            json!({ "state": "ended", "reason": reason, "message": message });
                        if let Some(install) = install {
                            ended["install"] = json!(install);
                        }
                        ended
                    }
                }
            }
            "cancel" => {
                all.cancel_sign_in(&self.flow(step)).await;
                Value::Null
            }
            "advance" => {
                self.advance(step["ms"].as_u64().unwrap(), sent).await;
                Value::Null
            }
            "check" => {
                let id = self.connection(&step["connection"]).await;
                let check = all.check(&id, step["project"].as_str(), None).await?;
                json!({
                    "connectionId": check.connection_id,
                    "lines": check.lines,
                    "expiresAt": check.expires_at,
                    "renews": check.renews,
                    "settings": check.settings,
                })
            }
            "push cause" => {
                let id = self.connection(&step["connection"]).await;
                let path: Vec<String> = serde_json::from_value(step["path"].clone()).unwrap();
                match all.push_cause(&id, &path).await {
                    None => Value::Null,
                    Some(PushCause::Role) => json!("role"),
                    Some(PushCause::Token) => json!("token"),
                }
            }
            "account" => {
                let id = self.connection(&step["connection"]).await;
                let (_, adapters) = all.adapters(&id).await?;
                let account = match (&adapters.host, &adapters.tracker) {
                    (Some(host), _) => host.account().await?,
                    (_, Some(tracker)) => tracker.account().await?,
                    _ => return Ok(Value::Null),
                };
                serde_json::to_value(account).unwrap()
            }
            "remove" => {
                let id = self.connection(&step["connection"]).await;
                all.remove(&id, by()).await?;
                Value::Null
            }
            "while there" => {
                let id = self.connection(&step["connection"]).await;
                json!(all.while_there(&id, async { "there" }).await?)
            }
            "guide" => {
                let guide = all.guide(service(step)).await?;
                let clis = guide.clis.iter().map(|cli| {
                    json!({
                        "product": cli.product,
                        "webUrl": cli.web_url,
                        "tool": cli.tool.as_str(),
                        "account": cli.account,
                        "scopes": cli.scopes,
                    })
                });
                let pages = guide.token_pages.iter().map(|page| {
                    json!({ "product": page.product, "webUrl": page.web_url, "url": page.url })
                });
                let email = guide
                    .email
                    .as_ref()
                    .map(|email| json!({ "address": email.address, "project": email.project }));
                json!({
                    "service": guide.service,
                    "places": guide.places.iter().map(place).collect::<Value>(),
                    "clis": clis.collect::<Value>(),
                    "email": email,
                    "tokenPages": pages.collect::<Value>(),
                })
            }
            "find" => {
                let found = all.find_server(service(step), step["typed"].as_str().unwrap());
                let found = found.await?;
                json!({
                    "product": found.product,
                    "webUrl": found.web_url,
                    "reason": found.reason,
                    "tokenPage": found.token_page,
                })
            }
            "list" => all.list().await?.iter().map(info).collect(),
            "places" => all.places().await?.iter().map(place).collect(),
            "trackers" => {
                let trackers = all.trackers().await?.into_iter();
                let trackers = trackers.map(|one| {
                    json!({
                        "connectionId": one.connection_id,
                        "product": one.product,
                        "workspace": workspace(one.workspace.as_ref()),
                    })
                });
                trackers.collect()
            }
            "host of" => {
                let remotes: Vec<String> = serde_json::from_value(step["remotes"].clone()).unwrap();
                let how = HostOf {
                    from_cli: step["fromCli"] == true,
                };
                match all.host_of(&remotes, how).await? {
                    None => Value::Null,
                    Some(found) => json!({
                        "connectionId": found.connection_id,
                        "path": found.path,
                        "remote": found.remote,
                    }),
                }
            }
            "place of" => match all.place_of(step["of"].as_str().unwrap()).await? {
                None => Value::Null,
                Some(at) => {
                    let code = at.code.map(|code| {
                        json!({
                            "product": code.product,
                            "name": code.name,
                            "hosted": code.hosted,
                        })
                    });
                    json!({
                        "host": at.host,
                        "path": at.path,
                        "code": code,
                        "url": at.url,
                        "connection": at.connection.as_ref().map(info),
                    })
                }
            },
            "resolve" => match all.resolve(step["of"].as_str().unwrap()).await? {
                None => Value::Null,
                Some(found) => json!({
                    "connectionId": found.connection_id,
                    "ref": found.reference,
                    "host": found.adapters.host.is_some(),
                    "tracker": found.adapters.tracker.is_some(),
                }),
            },
            "keychain" => {
                *self.world.away.lock().unwrap() = text(step, "away");
                if let Some(at) = step.get("lose") {
                    let name = self.connection(at).await;
                    self.world.keychain.lock().unwrap().remove(&name);
                }
                if let Some(keep) = step.get("keep") {
                    let name = self.connection(&keep[0]).await;
                    let holds = keep[1].as_str().unwrap().to_owned();
                    self.world.keychain.lock().unwrap().insert(name, holds);
                }
                Value::Null
            }
            "sql" => {
                let beside = rusqlite::Connection::open(self.ground.store()).unwrap();
                beside.execute_batch(step["sql"].as_str().unwrap()).unwrap();
                Value::Null
            }
            "together" => {
                let steps = step["steps"].as_array().unwrap();
                join_all(steps.iter().map(|step| self.told(step, 0)))
                    .await
                    .into()
            }
            other => panic!("no step {other}"),
        })
    }

    async fn told(&self, step: &Value, sent: usize) -> Value {
        self.take(step, sent)
            .await
            .unwrap_or_else(|error| failure(&error))
    }
}

/// Runs one case, and gives what came of it as the vector says it.
async fn run(given: &Value, theirs: &Value) -> Value {
    let case = Case::of(given).await;
    let mut steps = Vec::new();
    let each = given["steps"].as_array().unwrap().iter();
    for (step, theirs) in each.zip(theirs["steps"].as_array().unwrap()) {
        let expected = theirs["sent"].as_array().unwrap().len();
        let gave = case.told(step, expected).await;
        let mut sent = std::mem::take(&mut *case.world.sent.lock().unwrap());
        sent.sort();
        steps.push(json!({ "gave": gave, "sent": sent }));
    }
    case.ground.base.background.settled().await;
    let ground = &case.ground;
    let keychain = case.world.keychain.lock().unwrap().clone();
    let keychain = keychain
        .into_iter()
        .map(|(name, holds)| json!([name, holds]));
    let output = json!({
        "steps": steps,
        "connections": ground.rows("SELECT * FROM connections ORDER BY rowid").await,
        "facts": ground
            .rows("SELECT type, project_id, aggregate_type, aggregate_id, aggregate_revision, payload, actor_id, command_id FROM record_events ORDER BY sequence")
            .await,
        "held": ground
            .rows("SELECT id, connection_id, revision FROM external_links UNION ALL SELECT id, connection_id, revision FROM issue_drafts ORDER BY 1")
            .await,
        "keychain": keychain.collect::<Value>(),
    });
    let at = ground.at();
    ground.base.scope.close().await;
    said(&output, &at)
}

#[tokio::test]
async fn connections_are_made_kept_and_used_as_the_typescript_does() {
    let cases = vectors(include_str!("../vectors/connections.json"));
    assert_eq!(cases.len(), 12);
    for (name, given, theirs) in cases {
        let mine = run(&given, &theirs).await;
        same(&name, &numbers(mine), &numbers(theirs));
    }
}
