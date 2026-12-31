//! Who leads a thread, who stands in for them, where a thread's session starts, and what is written where a start failed or
//! waits for its worker, held to the TypeScript's (packages/runtime/tests/sessions/leadVectors.test.ts).

mod common;

use std::fmt;
use std::sync::Arc;

use althar_record::json::Json;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::never_started::{NeverStarted, Unstarted};
use althar_rt_sessions::stand_in::{StandIn, is_back, stand_in_of, when_back};
use althar_rt_sessions::team_lead::{HeldLead, team_leads_of};
use althar_rt_sessions::thread_place::{lead_worker_of, place_of};
use althar_rt_sessions::worker_wait::say_waiting;
use althar_rt_store::ActError;
use althar_rt_store::items::At;
use althar_rt_store::plan_parameters::{PlanStep, StepKey};
use althar_rt_store::reserve::{OutOfRoom, Reserve, TRY_EVERY};
use althar_rt_store::worker_wait::WaitWords;
use serde_json::{Value, json};

use common::place::{part, read_as, same};
use common::support::home::{Home, PROJECT, SESSION, STARTS, THREAD};
use common::support::{Vector, vectors};
use common::{home, instance};

fn step(step: &PlanStep) -> Value {
    let key = match step.key {
        StepKey::Implement => "implement",
        StepKey::Review => "review",
    };
    let mut said = json!({ "key": key, "agentId": step.agent_id, "model": step.model, "skipped": step.skipped });
    if let Some(effort) = &step.effort {
        said["effort"] = json!(effort);
    }
    said
}

fn team(home: &Home, input: &Json) -> Value {
    let held = input.get("held").map(|held| HeldLead {
        session_id: held.text_of("sessionId").unwrap().to_owned(),
        next_lead: held.get("nextLead").map(read_as),
    });
    let planned = read_as(input.get("planned").unwrap());
    let changed_at = input.text_of("changedAt");
    let team = team_leads_of(&home.beside, THREAD, planned, changed_at, held.as_ref()).unwrap();
    json!({ "current": team.current.as_ref().map(step), "next": step(&team.next), "untold": team.untold })
}

fn stands_in(home: &Home) -> Value {
    let last = |one: &LeadChoice| {
        let model = one.model.as_deref()?;
        model.rsplit('/').next().map(str::to_owned)
    };
    let Some(standing) = stand_in_of(&home.beside, SESSION).unwrap() else {
        return json!({ "found": null, "models": false });
    };
    let models = standing.needs_models();
    json!({ "found": standing.read(|a, b| last(a) == last(b)), "models": models })
}

fn back(home: &Home, input: &Json) -> Value {
    let stands_in: StandIn = part(input, "standsIn").unwrap();
    let out = |_: &StandIn| Ok(input.text_of("out").map(str::to_owned));
    json!({
        "when": when_back(&home.beside, &stands_in, out).unwrap(),
        "back": is_back(&home.beside, &stands_in, STARTS, out).unwrap(),
    })
}

fn place(home: &Home, input: &Json) -> Value {
    let live = |thread: &str| {
        let live = input.text_of("live").filter(|_| thread == THREAD);
        live.map(str::to_owned)
    };
    let place = place_of(&home.beside, input.text_of("thread").unwrap(), live).unwrap();
    let Some(place) = place else {
        return Value::Null;
    };
    let mut said = json!({ "projectId": place.project_id });
    if let Some(lead) = place.lead {
        said["lead"] = json!({ "agentId": lead.agent_id, "model": lead.model });
    }
    said
}

fn worker(home: &Home, input: &Json) -> Value {
    let worker = lead_worker_of(&home.beside, input.text_of("thread").unwrap()).unwrap();
    json!(worker.map(|one| json!({ "projectId": one.project_id, "workerId": one.worker_id })))
}

/// A start that failed, with the disk full or not.
#[derive(Debug)]
struct Failed {
    full: bool,
}

impl fmt::Display for Failed {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str("Gone")
    }
}

impl OutOfRoom for Failed {
    fn out_of_room(&self) -> bool {
        self.full
    }
}

async fn unstarted(home: &Home, input: &Json) -> Value {
    let given = |name: &str| input.text_of(name).map(str::to_owned);
    let holds = given("holds");
    let background = home.background.clone();
    let never = NeverStarted {
        reserve: Reserve::new(background.clone(), &home.scope, None, |_| None, TRY_EVERY),
        background,
        scope: Arc::clone(&home.scope),
        ledger: home.ledger.clone(),
        system_id: instance().system_id,
        holds: Arc::new(move |_| holds.clone()),
    };
    let start = Unstarted {
        project_id: PROJECT.to_owned(),
        thread_id: THREAD.to_owned(),
        session_id: SESSION.to_owned(),
        agent_id: "codex".to_owned(),
        agent_name: "Codex".to_owned(),
        model: given("model"),
        effort: given("effort"),
    };
    let full = part(input, "full").unwrap();
    let _written = never.record(start, &Failed { full });
    home.background.settled().await;
    written(home, input)
}

/// What a case's reads give of what was written.
fn written(home: &Home, input: &Json) -> Value {
    let rows = Json::Fields(home.rows(input.get("reads").unwrap()));
    serde_json::from_str(&home.said(&rows).text()).unwrap()
}

async fn waiting(home: &Home, input: &Json) -> Value {
    let words = input.get("words").unwrap();
    let words = WaitWords {
        title: words.text_of("title").unwrap().to_owned(),
        description: words.text_of("description").map(str::to_owned),
    };
    let said = home.ledger.write::<_, ActError>(None, move |writing| {
        let at = At {
            project_id: PROJECT.to_owned(),
            thread_id: THREAD.to_owned(),
            ..At::default()
        };
        say_waiting(writing, &at, "worker_1", words)
    });
    said.await.unwrap();
    written(home, input)
}

#[tokio::test]
async fn who_leads_and_what_a_start_says_is_the_typescripts() {
    let base = &vectors("briefs.json")[0].input;
    for Vector {
        name,
        input,
        output,
    } in vectors("leads.json")
    {
        let home = home(base, &input);
        let mine = match input.text_of("does").unwrap() {
            "team" => team(&home, &input),
            "stands in" => stands_in(&home),
            "back" => back(&home, &input),
            "place" => place(&home, &input),
            "worker" => worker(&home, &input),
            "unstarted" => unstarted(&home, &input).await,
            _ => waiting(&home, &input).await,
        };
        same(&name, &Json::parse(&mine.to_string()).unwrap(), &output);
    }
}
