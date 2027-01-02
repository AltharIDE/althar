//! The agents a person connects themselves, step by step (packages/runtime/tests/agents/installs/catalogVectors.test.ts),
//! and a check that is let go of before it ends.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use althar_agents::connection::Transport;
use althar_agents::native::Natives;
use althar_agents::processes::Processes;
use althar_agents::registry::{AcpConnection, Adapters, Registry};
use althar_kit::machine::spawner::Lanes;
use althar_rt_place::agents::installs::catalog::{AgentCatalog, CatalogParts, ConnectionRefused};
use althar_rt_place::agents::installs::downloads::{Answer, Downloads};
use althar_rt_place::agents::installs::{Installs, InstallsOptions};
use althar_rt_place::agents::reaching::{Reaches as _, Reaching, Start};
use althar_web::{Proxies, Web};
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::iter;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::support::{Ground, numbers, said, same, vectors};

const VECTORS: &str = include_str!("../vectors/catalog.json");

/// The registry's answers, each given once.
#[derive(Default)]
struct Network(Mutex<VecDeque<(u16, String)>>);

impl Downloads for Network {
    fn get<'a>(
        &'a self,
        _: &'a str,
        _: &'a [(&'static str, &'static str)],
    ) -> BoxFuture<'a, Result<Answer, String>> {
        let answer = self.0.lock().unwrap().pop_front();
        Box::pin(async move {
            let (status, text) = answer.ok_or("offline")?;
            let pieces: Vec<Result<Vec<u8>, String>> = text
                .into_bytes()
                .chunks(1 << 16)
                .map(|piece| Ok(piece.to_vec()))
                .collect();
            Ok(Answer {
                status,
                length: None,
                body: iter(pieces).boxed(),
            })
        })
    }
}

fn reaching(ground: &Ground) -> Reaching {
    let (base, web) = (&ground.base, Web::new(Proxies::default()));
    let processes = Processes::new(&base.background, base.computer.env.clone());
    let none = Arc::new(|_: &str| unreachable!("no agent of a case is Althar's own"));
    Reaching::new(Natives::new(&processes, &web), none, None)
}

async fn opened(ground: &Ground, network: &Arc<Network>) -> AgentCatalog {
    let installs = Installs::new(InstallsOptions {
        root: None,
        computer: ground.base.computer.clone(),
        dirs: Some(Vec::new()),
        on_device: None,
        downloads: network.clone(),
        spawner: Arc::new(Lanes::new()),
        clock: ground.clock.shared(),
    });
    opened_over(ground, installs, network.clone()).await
}

/// The catalog over these installs and this network.
pub async fn opened_over(
    ground: &Ground,
    installs: Installs,
    downloads: Arc<dyn Downloads>,
) -> AgentCatalog {
    let base = ground.base.clone();
    let computer = base.computer.clone();
    let registry = Registry::new((*computer).clone(), Adapters::new("node", "/nowhere"));
    let parts = CatalogParts {
        registry: Arc::new(registry.unwrap()),
        installs,
        reaches: Arc::new(reaching(ground)),
        processes: Processes::new(&base.background, computer.env.clone()),
        downloads,
        base,
    };
    AgentCatalog::opened(parts).await.unwrap()
}

fn gave(result: Result<i64, ConnectionRefused>) -> Value {
    match result {
        Ok(revision) => json!({ "gave": revision }),
        Err(refused) => {
            let mut gives = json!({
                "refused": { "_tag": "AgentConnectionRefused", "why": refused.why },
            });
            if let Some(said) = refused.said {
                gives["words"] = json!(said);
            }
            gives
        }
    }
}

async fn take(step: &Value, catalog: &AgentCatalog, ground: &Ground, network: &Network) -> Value {
    let id = step["id"].as_str().unwrap_or_default();
    match step["do"].as_str().unwrap() {
        "save" => {
            let connection: AcpConnection =
                serde_json::from_value(step["connection"].clone()).unwrap();
            gave(catalog.save(connection).await)
        }
        "check" => gave(catalog.check(id).await),
        "remove" => gave(catalog.remove(id).await),
        "sql" => {
            let beside = Connection::open(ground.store()).unwrap();
            beside.execute_batch(step["sql"].as_str().unwrap()).unwrap();
            json!({ "gave": null })
        }
        "refresh" => {
            let text = step["text"].as_str().map(str::to_owned);
            let text = text.unwrap_or_else(|| step["json"].to_string());
            let text = text + &" ".repeat(step["spaces"].as_u64().unwrap_or(0) as usize);
            let status = step["status"].as_u64().unwrap_or(200) as u16;
            network.0.lock().unwrap().push_back((status, text));
            json!({ "gave": catalog.read(true).refreshing })
        }
        _ => json!({ "gave": null }),
    }
}

/// Those the person connected that are among the agents, each with the version it is held to.
async fn connected(ground: &Ground) -> Value {
    let mut all = Vec::new();
    for agent in ground.base.agents.all().iter() {
        if agent.id.starts_with("acp-") {
            let start = Start::of("/", althar_agents::system::Variables::none());
            let reached = reaching(ground).reach(agent.clone(), start).await.unwrap();
            let Transport::Process {
                expected_version, ..
            } = reached
            else {
                panic!("{} is reached another way", agent.id);
            };
            all.push(json!([agent.id, expected_version]));
        }
    }
    json!(all)
}

#[tokio::test]
async fn each_case_is_the_typescripts() {
    for (name, input, mut output) in vectors(VECTORS) {
        let ground = Ground::of(&input["ground"]).await;
        let network = Arc::new(Network::default());
        let mut each = Vec::new();
        for steps in input["opened"].as_array().unwrap() {
            for agent in ground.base.agents.all().iter() {
                if agent.id.starts_with("acp-") {
                    ground.base.agents.remove(&agent.id);
                }
            }
            let catalog = opened(&ground, &network).await;
            let mut gives = Vec::new();
            for step in steps.as_array().unwrap() {
                let mut gave = take(step, &catalog, &ground, &network).await;
                ground.base.background.settled().await;
                gave["view"] = serde_json::to_value(catalog.read(false)).unwrap();
                gave["settings"] = ground
                    .rows("SELECT key, value, updated_at FROM settings ORDER BY key")
                    .await;
                gave["processes"] = ground.rows("SELECT executable, args_redacted, purpose, state, pid, launched_at, ended_at FROM processes ORDER BY rowid").await;
                gave["told"] = ground.rows("SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY rowid").await;
                gave["agents"] = connected(&ground).await;
                gives.push(gave);
            }
            each.push(gives);
        }
        // A code's own words are the API's to say; those of an agent refused are the catalog's.
        for gave in output.as_array_mut().unwrap().iter_mut() {
            for gave in gave.as_array_mut().unwrap() {
                if gave["refused"].is_object() && gave["refused"]["why"] != "blocked" {
                    gave.as_object_mut().unwrap().remove("words");
                }
            }
        }
        // The registry kept is a copy of what is read again, its fields in no order that matters.
        let mut each = json!(each);
        for gave in [&mut each, &mut output] {
            for gave in gave.as_array_mut().unwrap().iter_mut() {
                gave.as_array_mut().unwrap().iter_mut().for_each(parsed);
            }
        }
        let mine = numbers(said(&each, &ground.at()));
        same(&name, &mine, &numbers(output));
    }
}

fn parsed(gave: &mut Value) {
    for setting in gave["settings"].as_array_mut().unwrap() {
        if setting[0].as_str().unwrap().starts_with("acp-registry:") {
            setting[1] = serde_json::from_str(setting[1].as_str().unwrap()).unwrap();
        }
    }
}

fn connection(command: &str, args: &[&str]) -> AcpConnection {
    serde_json::from_value(json!({
        "id": "acp-example", "name": "Example", "command": command, "args": args, "mode": "ask", "readerMode": "read",
        "modeOption": "mode", "modelOption": "model", "effortOption": null, "held": {}, "registryId": null,
        "registryVersion": null,
    }))
    .unwrap()
}

async fn a_ground() -> Ground {
    let launch = crate::support::LAUNCH;
    let device = crate::support::DEVICE;
    let launched = format!(
        "INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{launch}', '{device}', 1, 'test', '2026-11-02T09:00:00.000Z')"
    );
    Ground::of(&json!({ "seed": [launched] })).await
}

const PROBES: &str = "SELECT state, args_redacted, pid IS NULL, ended_at IS NULL FROM processes";

#[tokio::test]
async fn a_connection_removed_while_it_is_checked_stays_gone_and_its_process_is_ended() {
    let ground = a_ground().await;
    let catalog = opened(&ground, &Arc::default()).await;
    let spec = connection("/bin/sh", &["-c", "sleep 1000"]);
    catalog.save(spec.clone()).await.unwrap();
    let revision = catalog.check(&spec.id).await.unwrap();
    assert_eq!(catalog.check(&spec.id).await, Ok(revision));
    let refused = catalog.save(spec.clone()).await.unwrap_err();
    assert_eq!(gave(Err(refused))["refused"]["why"], "checking");
    while ground.rows(PROBES).await == json!([]) {
        tokio::task::yield_now().await;
    }
    catalog.remove(&spec.id).await.unwrap();
    ground.base.background.settled().await;
    let ended = json!([["unknown", r#"["-c","sleep 1000"]"#, 1, 0]]);
    assert_eq!(ground.rows(PROBES).await, ended);
    assert_eq!(catalog.read(false).connections, []);
    assert_eq!(connected(&ground).await, json!([]));
}

#[tokio::test]
async fn a_key_among_the_arguments_is_kept_out_of_the_store_and_stops_no_check() {
    let ground = a_ground().await;
    let catalog = opened(&ground, &Arc::default()).await;
    let spec = connection(
        "/nowhere/missing-agent",
        &["acp", "token=made-up-for-a-test"],
    );
    catalog.save(spec.clone()).await.unwrap();
    catalog.check(&spec.id).await.unwrap();
    ground.base.background.settled().await;
    let failed = catalog.read(false).connections;
    let why = failed[0].reason.as_deref();
    assert_eq!(why, Some("spawn /nowhere/missing-agent ENOENT"));
    let ended = json!([["unknown", r#"["acp","token=[REDACTED]"]"#, 1, 0]]);
    assert_eq!(ground.rows(PROBES).await, ended);
}

#[tokio::test]
async fn the_registry_is_read_once_at_a_time() {
    let ground = a_ground().await;
    let network = Arc::new(Network::default());
    let catalog = opened(&ground, &network).await;
    let answers = (0..2).map(|_| (503, String::new()));
    network.0.lock().unwrap().extend(answers);
    assert!(catalog.read(true).refreshing);
    assert!(catalog.read(true).refreshing);
    ground.base.background.settled().await;
    assert_eq!(network.0.lock().unwrap().len(), 1);
    let problem = "The agent registry returned 503. The last available catalog is still shown.";
    assert_eq!(catalog.read(false).problem.as_deref(), Some(problem));
}
