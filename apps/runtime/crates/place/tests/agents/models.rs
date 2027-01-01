//! What each agent's accounts offer, the room each has, and where work goes by them, step by step (packages/runtime/tests/
//! agents/models/modelVectors.test.ts).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{Connector, Transport};
use althar_agents::processes::Processes;
use althar_agents::registry::{Agent, NoLaunch};
use althar_agents::system::Variables;
use althar_kit::background::AfterOpen;
use althar_kit::clock::Clock as _;
use althar_record::json::Json;
use althar_rt_place::agents::accounts::limits::off_route::{FreshRoute, RoutedWords};
use althar_rt_place::agents::accounts::limits::words::AgentOff;
use althar_rt_place::agents::accounts::limits::{
    AccountRules, Choice, Limits, LimitsParts, Out, Pick, ProjectAccounts, Ranking, Room, Routed,
    Routing, Standing, Takeover, Unable, Why, WorkStands,
};
use althar_rt_place::agents::accounts::sign_ins::SignIns;
use althar_rt_place::agents::accounts::usage::PlanUsage;
use althar_rt_place::agents::accounts::{Accounts, Add};
use althar_rt_place::agents::installs::downloads::{Answer, Downloads};
use althar_rt_place::agents::installs::{Installs, InstallsOptions};
use althar_rt_place::agents::models::coordinator::{suggested_at_once, suggested_coordinator};
use althar_rt_place::agents::models::facts::{ModelFact, ModelFacts, facts_in};
use althar_rt_place::agents::models::missed::missed_reports;
use althar_rt_place::agents::models::moves::{Step, lighter};
use althar_rt_place::agents::models::preferences::{
    agents_off, clear_default_effort, prefer, set_agent_off, set_default_effort, set_model_blocked,
};
use althar_rt_place::agents::models::presets::choice::{ModelPick, PresetModels, ReviewerPick};
use althar_rt_place::agents::models::presets::offer::{Starts, offer_preset, plain_name};
use althar_rt_place::agents::models::presets::plan::{plan_from_preset, reviewer_of_preset};
use althar_rt_place::agents::models::presets::{Preset, describe, preset_names, presets_in};
use althar_rt_place::agents::models::rooms::model_rooms;
use althar_rt_place::agents::models::usable::{
    COORDINATORS_USE, Route, UsableModel, describe_models, route_to, usable_models,
};
use althar_rt_place::agents::models::{Models, ModelsParts};
use althar_rt_place::agents::reaching::{Reaches, Start};
use althar_rt_store::{ActError, Lane};
use althar_wire::generated::{self as wire, AccountStrategy, PresetParts, UsageLimit};
use futures_util::future::BoxFuture;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::accounts::copilot;
use crate::says_models::says_models;
use crate::support::{Ground, STARTS, numbers, refusal, said, same, vectors};
use crate::usage::Told;

const VECTORS: &str = include_str!("../vectors/models.json");

/// What each agent says it offers, by the agent and what its account adds to its environment.
#[derive(Default)]
struct Offers(Mutex<HashMap<String, Value>>);

fn key_of(agent_id: &str, env: &Variables) -> String {
    let values: Vec<&str> = env.iter().map(|(_, value)| value).collect();
    format!("{agent_id}@{}", values.join(","))
}

impl Reaches for Offers {
    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>> {
        let says = self.0.lock().unwrap();
        let says = says.get(&key_of(&agent.id, &start.env)).cloned();
        Box::pin(async move { Ok(says_models(&agent, says)) })
    }
}

/// The project's rules as a case says them.
#[derive(Default)]
struct Rules(Mutex<Value>);

impl ProjectAccounts for Rules {
    fn of<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<AccountRules, ActError>> {
        let rules = self.0.lock().unwrap().clone();
        let rotates = rules["accounts"]["rotate"] != false;
        let strategy = match rules["accounts"]["strategy"].as_str() {
            _ if !rotates => AccountStrategy::First,
            Some("least_room") => AccountStrategy::LeastRoom,
            Some("in_order") => AccountStrategy::InOrder,
            _ => AccountStrategy::MostRoom,
        };
        let only = rules["accounts"]["only"].as_object();
        let ids = |ids: &Value| serde_json::from_value(ids.clone()).unwrap();
        let only = only.into_iter().flatten();
        let only = only.map(|(agent, list)| (agent.clone(), ids(list)));
        let rules = AccountRules {
            rotates,
            strategy,
            only: only.collect(),
            usage_limit: match rules["usageLimit"].as_str() {
                Some("wait") => UsageLimit::Wait,
                _ => UsageLimit::Move,
            },
        };
        Box::pin(async move { Ok(rules) })
    }
}

/// No network: nothing here is downloaded.
struct Offline;

impl Downloads for Offline {
    fn get<'a>(
        &'a self,
        _: &'a str,
        _: &'a [(&'static str, &'static str)],
    ) -> BoxFuture<'a, Result<Answer, String>> {
        Box::pin(async { Err("no network".to_owned()) })
    }
}

/// What a case runs over.
pub struct Run {
    offers: Arc<Offers>,
    rules: Arc<Rules>,
    pub accounts: Accounts,
    pub sign_ins: SignIns,
    models: Models,
    pub limits: Limits,
    usage: PlanUsage,
}

fn some(value: &Value) -> Option<&str> {
    value.as_str()
}

fn choice(value: &Value) -> Option<Choice<'_>> {
    value.is_object().then(|| Choice {
        agent_id: value["agentId"].as_str().unwrap(),
        model: some(&value["model"]),
    })
}

fn words(value: &Value) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.map(|one| one.as_str().unwrap().to_owned()).collect()
}

fn room_json(room: &Room) -> Value {
    json!({
        "agentId": room.agent_id, "accountId": room.account_id, "leftPercent": room.left_percent,
        "resetsAt": room.resets_at, "kind": room.kind, "label": room.label,
    })
}

fn out_json(out: &Out) -> Value {
    json!({
        "agentId": out.agent_id, "accountId": out.account_id, "resetsAt": out.resets_at, "until": out.until,
    })
}

/// With what isn't so left out, as the TypeScript leaves it out.
fn with(mut value: Value, name: &str, more: Option<Value>) -> Value {
    if let Some(more) = more {
        value[name] = more;
    }
    value
}

fn takeover_json(to: &Takeover) -> Value {
    let said = json!({
        "agentId": to.agent_id, "model": to.model, "ownWork": to.own_work, "accountId": to.account_id,
    });
    with(said, "otherModel", to.other_model.then(|| json!(true)))
}

fn unable_json(unable: &Unable) -> Value {
    let why = match unable.why {
        Why::Off => "off",
        Why::SignedOut => "signed_out",
        Why::Out => "out",
        Why::Refused => "refused",
    };
    let said = json!({ "agent": unable.agent, "why": why });
    let said = with(said, "until", unable.until.as_ref().map(|at| json!(at)));
    let provider = unable.provider.as_ref();
    with(said, "provider", provider.map(|provider| json!(provider)))
}

fn standing_json(standing: Standing) -> Value {
    match standing {
        Standing::Fine => json!({ "kind": "ok" }),
        Standing::Instead { to, because } => {
            let said = json!({
                "kind": "instead", "agentId": to.agent_id, "accountId": to.account_id, "model": to.model,
                "because": unable_json(&because),
            });
            with(said, "otherModel", to.other_model.then(|| json!(true)))
        }
        Standing::Unable(unable) => json!({ "kind": "unable", "unable": unable_json(&unable) }),
    }
}

fn off_json(off: AgentOff) -> &'static str {
    match off {
        AgentOff::Off => "off",
        AgentOff::NoAccount => "no_account",
    }
}

fn routed_json(way: &Routed) -> Value {
    match way {
        Routed::Here => json!({ "kind": "here" }),
        Routed::Elsewhere(to, off) => {
            let said = json!({ "kind": "elsewhere", "to": takeover_json(to) });
            with(said, "off", off.map(|off| json!(off_json(off))))
        }
        Routed::Nowhere => json!({ "kind": "none" }),
        Routed::Off(why) => json!({ "kind": "off", "why": off_json(*why) }),
    }
}

pub fn fact_json(fact: &ModelFact) -> Value {
    let price = fact.price.map(|price| {
        let said = json!({ "input": price.input, "output": price.output });
        with(said, "cacheRead", price.cache_read.map(|read| json!(read)))
    });
    json!({
        "slug": fact.slug, "intelligence": fact.intelligence, "coding": fact.coding, "agentic": fact.agentic,
        "price": price, "context": fact.context,
    })
}

fn route_json(route: &Route) -> Value {
    let effort = |one: &althar_rt_place::agents::models::offered::Effort| json!({ "id": one.id, "name": one.name });
    let said = json!({
        "agentId": route.agent_id, "agentName": route.agent_name, "model": route.model, "plan": route.plan,
        "efforts": route.efforts.iter().map(effort).collect::<Vec<_>>(), "effort": route.effort,
        "defaultEffort": route.default_effort, "room": route.room.as_ref().map(room_json),
    });
    let refused = route.refused_provider.as_ref().map(|one| json!(one));
    let said = with(said, "refusedProvider", refused);
    with(
        said,
        "missed",
        (route.missed > 0).then(|| json!(route.missed)),
    )
}

fn usable_json(one: &UsableModel) -> Value {
    json!({
        "name": one.name, "maker": one.maker, "fact": one.fact.as_ref().map(fact_json),
        "routes": one.routes.iter().map(route_json).collect::<Vec<_>>(),
    })
}

fn preset_json(preset: &Preset, known: &PresetModels<'_>) -> Value {
    let (lead, reviewer) = preset_names(&preset.parts, known);
    let names = with(json!({}), "leadName", lead.map(|lead| json!(lead)));
    let names = with(names, "reviewerName", reviewer.map(|one| json!(one)));
    let said = json!({
        "id": preset.id, "name": preset.name, "parts": preset.parts, "builtin": preset.builtin,
        "projectId": preset.project_id, "said": describe(&preset.parts, known),
        "bare": describe(&preset.parts, &PresetModels::default()), "names": names,
        "plain": plain_name(&preset.parts),
    });
    let said = with(said, "tuned", preset.tuned.then(|| json!(true)));
    let from = (!preset.builtin).then(|| json!(preset.from_project_id));
    with(said, "fromProjectId", from)
}

impl Run {
    pub fn over(ground: &Ground, facts: &Value) -> Self {
        let base = &ground.base;
        let (offers, rules) = (Arc::new(Offers::default()), Arc::new(Rules::default()));
        let copilot = copilot(ground);
        let accounts = Accounts::new(base.clone(), Arc::new(copilot.clone()));
        let sign_ins = SignIns::new(base.clone(), accounts.clone(), copilot);
        let installs = Installs::new(InstallsOptions {
            root: None,
            computer: base.computer.clone(),
            dirs: Some(Vec::new()),
            on_device: None,
            downloads: Arc::new(Offline),
            spawner: base.spawner.clone(),
            clock: ground.clock.shared(),
        });
        let processes = Processes::new(&base.background, base.computer.env.clone());
        let parts = ModelsParts {
            accounts: accounts.clone(),
            sign_ins: sign_ins.clone(),
            installs: installs.clone(),
            reaches: offers.clone(),
            connector: Connector::new(&processes),
        };
        let models = Models::new(base.clone(), parts);
        models.begin();
        let parts = LimitsParts {
            accounts: accounts.clone(),
            sign_ins: sign_ins.clone(),
            rules: rules.clone(),
            models: models.clone(),
            facts: ModelFacts::of(facts_in(facts)),
            installs,
        };
        let usage = PlanUsage::new(
            base.clone(),
            accounts.clone(),
            sign_ins.clone(),
            Arc::new(Told::default()),
        );
        Self {
            offers,
            rules,
            accounts,
            sign_ins,
            models,
            limits: Limits::new(base.clone(), parts),
            usage,
        }
    }

    /// A step with each account it names, `$codex0`, as the id of that agent's account there now.
    async fn named(&self, step: &Value) -> Value {
        let mut written = step.to_string();
        for agent in ["codex", "claude-code", "opencode"] {
            let accounts = self.accounts.of(agent).await.unwrap();
            for (place, account) in accounts.iter().enumerate() {
                written = written.replace(&format!("${agent}{place}"), &account.id);
            }
        }
        serde_json::from_str(&written).unwrap()
    }

    async fn preferring(&self, ground: &Ground, input: &Value, does: &str) -> Result<(), ActError> {
        let agent = ground
            .base
            .agents
            .get(input["agentId"].as_str().unwrap())?
            .clone();
        let (does, input) = (does.to_owned(), input.clone());
        let write = ground.base.ledger.write(None, move |writing| {
            let model = input["model"].as_str().unwrap_or_default();
            prefer(writing, &agent.id, |writing| {
                match (does.as_str(), input["effort"].as_str()) {
                    ("off", _) => set_agent_off(writing, &agent.id, input["off"] == true),
                    ("block", _) => {
                        set_model_blocked(writing, &agent.id, model, input["blocked"] == true)
                    }
                    (_, Some(effort)) => set_default_effort(writing, &agent.id, model, effort),
                    (_, None) => clear_default_effort(writing, &agent.id, model),
                }
            })
            .map_err(ActError::from)
        });
        write.await
    }

    async fn take(&self, ground: &Ground, step: &Value) -> Result<Value, ActError> {
        let (does, given) = (step[0].as_str().unwrap(), &step[1]);
        let text = || given.as_str().unwrap();
        let more = || step[2].as_str().unwrap();
        match does {
            "offers" => {
                let account = self.accounts.get(text()).await?;
                let key = key_of(&account.agent_id, &self.accounts.env(&account));
                let mut offers = self.offers.0.lock().unwrap();
                offers.insert(key, step[2].clone());
            }
            "rules" => *self.rules.0.lock().unwrap() = given.clone(),
            "write" => std::fs::write(format!("{}/{}", ground.at(), text()), more()).unwrap(),
            "sql" => {
                let beside = Connection::open(ground.store()).unwrap();
                beside.pragma_update(None, "foreign_keys", false).unwrap();
                beside.execute_batch(text()).unwrap();
            }
            "advance" => {
                let by = Duration::from_millis(given.as_u64().unwrap());
                ground.clock.advance(by).await;
            }
            "add" => {
                let add = Add {
                    agent_id: text().to_owned(),
                    name: more().to_owned(),
                    folder: None,
                };
                self.accounts.add(add).await?;
            }
            "remove" => self.accounts.remove(text(), true).await?,
            "order" => self.accounts.order(text(), words(&step[2])).await?,
            "recheck" => {
                let account = self.accounts.get(text()).await?;
                self.sign_ins.account(&account, true).await;
            }
            "forget" => self.models.forget(text()),
            "forgetAccount" => self.models.forget_account(text()),
            "signingIn" => self.models.signing_in(text()),
            "signInChecked" => self.models.sign_in_checked(text()),
            "refreshed" => self.models.refresh(text()),
            "gone" => self.models.gone(text(), more()),
            "block" | "off" | "effort" => self.preferring(ground, given, does).await?,
            _ => return self.read(ground, does, given, step).await,
        }
        Ok(Value::Null)
    }

    /// The steps that only ask.
    async fn read(
        &self,
        ground: &Ground,
        does: &str,
        given: &Value,
        step: &Value,
    ) -> Result<Value, ActError> {
        let limits = &self.limits;
        let project = given["projectId"].as_str();
        let model = given["model"].as_str();
        let agent = given["agentId"].as_str().unwrap_or_default();
        let besides = words(&given["besides"]);
        let ranking = Ranking {
            project_id: project,
            planned: choice(&given["planned"]),
            other: choice(&given["other"]).or_else(|| choice(&given["reviewing"])),
            besides: &besides,
            only: given["agentId"].as_str(),
            with_room: given["withRoom"] == true,
            reviewing: given["reviewing"] == true || given["reviewing"].is_object(),
            ..Ranking::default()
        };
        Ok(match does {
            "catalog" => {
                let wanted = words(given);
                let catalog = self.models.catalog().await?.into_iter();
                let catalog: Vec<wire::AgentModels> = catalog.map(Into::into).collect();
                let mut catalog = serde_json::to_value(catalog).unwrap();
                let all = catalog.as_array_mut().unwrap();
                all.retain(|one| wanted.contains(&one["agentId"].as_str().unwrap().to_owned()));
                catalog
            }
            "lacking" => {
                let agent = given.as_str().unwrap();
                let lacking = self.models.lacking(agent, step[2].as_str().unwrap());
                let accounts = self.accounts.of(agent).await?.into_iter();
                let accounts = accounts.map(|account| account.id);
                accounts.filter(|id| lacking.contains(id)).collect()
            }
            "pick" => {
                let pick = Pick {
                    agent_id: agent,
                    project_id: project,
                    thread_id: some(&given["threadId"]),
                    account_id: some(&given["accountId"]),
                    prefer_account_id: some(&given["preferAccountId"]),
                    model,
                    reserve: given["reserve"].as_f64(),
                };
                json!(limits.pick(pick).await?.id)
            }
            "out" => {
                let out = limits.out(given.as_str().unwrap(), some(&step[2])).await?;
                json!(out.as_ref().map(out_json))
            }
            "outAccount" => {
                let out = limits.out_account(given.as_str().unwrap()).await?;
                json!(out.as_ref().map(out_json))
            }
            "room" => {
                let room = limits.room(given.as_str().unwrap(), some(&step[2])).await?;
                json!(room.as_ref().map(room_json))
            }
            "nearlyOut" => {
                let agent = given[0].as_str().unwrap();
                let room = limits.nearly_out(agent, some(&given[1]), some(&given[2]));
                json!(room.await?.as_ref().map(room_json))
            }
            "spent" => {
                let account = some(&given["accountId"]);
                let out = limits
                    .spent(agent, account, model, project.unwrap())
                    .await?;
                json!(out.as_ref().map(out_json))
            }
            "free" => {
                let ranking = Ranking {
                    only: None,
                    ..ranking
                };
                json!(limits.free(ranking).await?.as_ref().map(takeover_json))
            }
            "modelFor" => json!(limits.model_for(ranking).await?),
            "choices" => {
                let (account, rather) = (some(&given["accountId"]), words(&given["rather"]));
                let planned = choice(&given["planned"]);
                let choices = limits
                    .choices(account, project.unwrap(), &rather, planned, None)
                    .await?;
                let said = |(agent, account, model): (String, String, Option<String>)| json!({ "agentId": agent, "accountId": account, "model": model });
                choices.into_iter().map(said).collect()
            }
            "canTakeOver" => {
                let both = |one: &Value| {
                    let of = |name: &str| one[name].as_str().unwrap().to_owned();
                    (of("agentId"), of("accountId"))
                };
                let choices: Vec<_> = given.as_array().unwrap().iter().map(both).collect();
                json!(limits.can_take_over(&choices).await?)
            }
            "standing" => {
                let stands = WorkStands {
                    planned: choice(given).unwrap(),
                    project_id: project.unwrap(),
                    other: choice(&given["other"]),
                    reviewing: given["reviewing"] == true,
                };
                standing_json(limits.standing(stands).await?)
            }
            "sameModel" => {
                let (a, b) = (choice(given).unwrap(), choice(&step[2]).unwrap());
                json!(limits.same_model(a, b).await?)
            }
            "named" => {
                let agent = given[0].as_str().unwrap();
                let called = limits
                    .named(agent, some(&given[1]), some(&given[2]))
                    .await?;
                json!({ "agent": called.agent, "model": called.model })
            }
            "route" => {
                let routing = Routing {
                    agent_id: agent,
                    model,
                    project_id: project.unwrap(),
                    gone: given["gone"] == true,
                    besides: &besides,
                    ..Routing::default()
                };
                let way = limits.route(routing).await?;
                let from = limits.named(agent, model, None).await?;
                let words = match limits.routed_words(&from, &way).await? {
                    RoutedWords::Nothing => json!({}),
                    RoutedWords::Went(said) => json!({ "said": said }),
                    RoutedWords::Refused(refused) => json!({ "refused": refused }),
                };
                json!({ "way": routed_json(&way), "words": words })
            }
            "freshRoute" => {
                let routing = Routing {
                    agent_id: given[0].as_str().unwrap(),
                    model: some(&given[1]),
                    project_id: given[2].as_str().unwrap(),
                    ..Routing::default()
                };
                match limits.fresh_route(routing).await? {
                    None => Value::Null,
                    Some(FreshRoute::Refused(refused)) => json!({ "refused": refused }),
                    Some(FreshRoute::To {
                        agent_id,
                        account_id,
                        model,
                        said,
                    }) => with(
                        json!({ "agentId": agent_id, "accountId": account_id, "model": model }),
                        "said",
                        said.map(|said| json!(said)),
                    ),
                }
            }
            "usable" => {
                let usable = usable_models(limits, &self.usage, given.as_str()).await?;
                let face = ground.base.face();
                let said = describe_models(&usable, STARTS, &face, COORDINATORS_USE);
                let route = |asked: &Value| {
                    let agent = asked[1].as_str();
                    route_to(&usable, asked[0].as_str().unwrap(), agent).map(route_json)
                };
                let routes = step[2].as_array().into_iter().flatten();
                json!({
                    "usable": usable.iter().map(usable_json).collect::<Vec<_>>(), "said": said,
                    "routes": routes.map(route).collect::<Vec<_>>(),
                })
            }
            "rooms" => {
                let rooms = model_rooms(limits, given.as_str()).await?.into_iter();
                let said = rooms.map(|one| {
                    let mut said = room_json(&one.room);
                    said["model"] = json!(one.model);
                    said["accountName"] = json!(one.account_name);
                    said["several"] = json!(one.several);
                    with(said, "outUntil", one.out_until.map(|until| json!(until)))
                });
                said.collect()
            }
            "missed" => {
                let now = ground.clock.now_millis();
                let read = move |connection: &Connection| missed_reports(connection, now);
                let missed = ground.base.reads.run(Lane::Interactive, read).await?;
                let missed = missed.into_iter();
                let said = |one: althar_rt_place::agents::models::missed::Missed| json!({ "agentId": one.agent_id, "model": one.model, "count": one.count });
                missed.map(said).collect()
            }
            "coordinator" => {
                let of = suggested_coordinator(limits, given.as_str().unwrap()).await?;
                json!(of.map(|one| json!({
                    "threadId": one.thread_id, "agentId": one.agent_id, "agentName": one.agent_name,
                    "model": one.model, "effort": one.effort, "available": one.available,
                })))
            }
            "lighter" => self.lighter(ground, given).await?,
            _ => return self.preset(ground, does, given, step).await,
        })
    }

    /// The steps about presets.
    async fn preset(
        &self,
        ground: &Ground,
        does: &str,
        given: &Value,
        step: &Value,
    ) -> Result<Value, ActError> {
        let base = &ground.base;
        if does == "offer" {
            let given = given.clone();
            let offer = base.ledger.write(None, move |writing| {
                let of = |name: &str| given[name].as_str().unwrap();
                let starts = Starts {
                    project_id: of("projectId"),
                    task_id: of("taskId"),
                    person_id: of("personId"),
                    actor_id: of("actorId"),
                };
                offer_preset(writing, starts)
            });
            offer.await?;
            let said = "SELECT payload, aggregate_revision FROM record_events
                WHERE type = 'project.preset_offered' ORDER BY sequence";
            return Ok(ground.rows(said).await);
        }
        let project = given.as_str().map(str::to_owned);
        let usable = usable_models(&self.limits, &self.usage, project.as_deref()).await?;
        let off = base.reads.run(Lane::Interactive, agents_off).await?;
        let known = PresetModels::new(&usable, &off);
        let picked = |value: &Value| ModelPick {
            agent_id: value["agentId"].as_str().unwrap().to_owned(),
            model: value["model"].as_str().map(str::to_owned),
        };
        let pick_json = |pick: &ModelPick| json!({ "agentId": pick.agent_id, "model": pick.model });
        let reviewer_json = |reviewer: ReviewerPick| {
            let note = reviewer.note.map(|note| json!(note));
            with(pick_json(&reviewer.pick), "note", note)
        };
        Ok(match does {
            "presets" => {
                let read =
                    move |connection: &Connection| presets_in(connection, project.as_deref());
                let presets = base.reads.run(Lane::Interactive, read).await?;
                let said = presets.iter().map(|one| preset_json(one, &known));
                said.collect()
            }
            "reviewer" => {
                let planned = step[2].is_object().then(|| picked(&step[2]));
                let reviewer = known.reviewer_for(&picked(given), planned.as_ref());
                json!(reviewer.map(reviewer_json))
            }
            "pickNamed" => {
                let pick = picked(given);
                json!({ "named": pick_json(&known.named(&pick)), "name": known.name_of(&pick) })
            }
            "planFrom" => {
                let before = Json::parse(&given["before"].to_string()).unwrap();
                let parts: PresetParts = serde_json::from_value(given["parts"].clone()).unwrap();
                let models = (given["bare"] != true).then_some(&known);
                let end = given.get("end").map(Value::as_str);
                let plan = plan_from_preset(&before, &parts, models, end);
                let reviewer = reviewer_of_preset(&before, &parts, models);
                json!({ "plan": plan.text(), "reviewer": reviewer.map(reviewer_json) })
            }
            step => panic!("no step {step}"),
        })
    }

    /// A step moved, its line said in its thread as whoever starts the step says it.
    async fn lighter(&self, ground: &Ground, given: &Value) -> Result<Value, ActError> {
        let of = |name: &str| given[name].as_str().unwrap();
        // What its worker has of the agent's models, where it runs on one.
        let there = given["there"].as_array();
        let accepts = |choice: Choice<'_>| {
            there.is_none_or(|there| there.iter().any(|one| one.as_str() == choice.model))
        };
        let step = Step {
            accepts: there.is_some().then_some(&accepts),
            task_id: of("taskId"),
            project_id: of("projectId"),
            thread_id: of("threadId"),
            agent_id: of("agentId"),
            model: given["model"].as_str(),
        };
        let moved = lighter(&self.limits, step).await?;
        if let Some(said) = moved.as_ref().and_then(|moved| moved.said.as_ref()) {
            let beside = Connection::open(ground.store()).unwrap();
            let insert = "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
                SELECT printf('item_%032d', count(*) + 1), ?1, ?2, count(*) + 1, 'model_move', ?3, '2026-11-02T09:00:00.000Z'
                FROM thread_items";
            let row = [of("projectId"), of("threadId"), &said.text()];
            beside.execute(insert, row).unwrap();
        }
        let lines = "SELECT content FROM thread_items WHERE kind = 'model_move' ORDER BY sequence";
        let lines = ground.rows(lines).await;
        let line = |row: &Value| serde_json::from_str::<Value>(row[0].as_str().unwrap()).unwrap();
        let lines: Vec<Value> = lines.as_array().unwrap().iter().map(line).collect();
        let moved = moved.map(|moved| {
            json!({ "agentId": of("agentId"), "model": moved.model, "accountId": moved.account_id })
        });
        Ok(json!({ "moved": moved, "said": lines }))
    }
}

/// A screen is told at once, before the first screen shows and any agent's command is run; and where the check says otherwise,
/// the windows read the project again.
#[tokio::test]
async fn a_coordinators_screen_waits_for_no_sign_in_check() {
    const PROJECT: &str = "proj_00000000000000000000000000000001";
    let signed_out = "the coordinator, where none was used before or the last one is gone";
    let mut cases = vectors(VECTORS).into_iter();
    let (_, input, _) = cases.find(|(name, ..)| name == signed_out).unwrap();
    let mut ground = Ground::of(&input["ground"]).await;
    ground.with_programs();
    let (gate, opener) = AfterOpen::gate();
    ground.base.after_open = gate;
    let run = Run::over(&ground, &input["facts"]);
    let told = "SELECT count(*) FROM change_log WHERE aggregate_type = 'project'";
    let before = ground.rows(told).await;
    // Asked twice, it is checked once.
    for _ in 0..2 {
        let said = suggested_at_once(&run.limits, PROJECT).await.unwrap();
        assert!(said.unwrap().available);
    }
    ground.base.background.settled().await;
    assert_eq!(ground.rows(told).await, before);
    opener.open();
    ground.base.background.settled().await;
    let after = ground.rows(told).await;
    assert_eq!(
        after[0][0].as_i64().unwrap(),
        before[0][0].as_i64().unwrap() + 1
    );
    let said = suggested_at_once(&run.limits, PROJECT).await.unwrap();
    assert!(!said.unwrap().available);
    ground.base.background.settled().await;
    // Sure of it now, nothing is checked or told again.
    assert_eq!(ground.rows(told).await, after);
}

#[tokio::test]
async fn work_goes_where_the_typescript_sends_it() {
    for (name, input, output) in vectors(VECTORS) {
        let ground = Ground::of(&input["ground"]).await;
        ground.with_programs();
        let run = Run::over(&ground, &input["facts"]);
        let mut each = Vec::new();
        for step in input["steps"].as_array().unwrap() {
            let step = run.named(step).await;
            let gave = run.take(&ground, &step).await;
            ground.base.background.settled().await;
            each.push(match gave {
                Ok(gave) => json!({ "gave": gave }),
                Err(error) => json!({ "refused": refusal(&error) }),
            });
        }
        let mine = said(&json!({ "steps": each }), &ground.at());
        same(&name, &numbers(mine), &numbers(output));
    }
}
